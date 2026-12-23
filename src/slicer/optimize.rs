//! Manufacturing optimisation (§7): several objectives at once, a Pareto front of real slices.
//!
//! Every candidate is sliced and written to G-code, so time and filament are the slicer's own
//! numbers, not a model. Strength and surface quality are *indices*, not predictions:
//! * strength index: perimeter share (walls carry bending) plus infill by the Gibson–Ashby
//!   scaling of cellular solids, relative strength ∝ (relative density)^1.5;
//! * quality index: layer height (stair-stepping ∝ layer height).
//!
//! Search: a deterministic sample of the parameter box (Latin hypercube) evaluated in
//! parallel, constraints filtered, then non-dominated sorting (as in NSGA-II, Deb et al.
//! 2002) for the front. The budget bounds the number of slices.

use super::mesh::Mesh;
use super::{gcode, plan, Progress, Settings};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub layer_height: f64,
    pub walls: u32,
    pub density: f64,
    /// multiplier on every print speed
    pub speed: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Objectives {
    pub time_s: f64,
    pub grams: f64,
    pub cost: f64,
    /// higher is better (index, dimensionless)
    pub strength: f64,
    /// layer height (mm): lower is better
    pub roughness: f64,
}

impl Objectives {
    /// All as "smaller is better".
    fn vec(&self) -> [f64; 4] {
        [self.time_s, self.cost, -self.strength, self.roughness]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub p: Params,
    pub o: Objectives,
    pub rank: usize,
}

#[derive(Clone, Debug)]
pub struct Problem {
    pub layer: (f64, f64),
    pub walls: (u32, u32),
    pub density: (f64, f64),
    pub speed: (f64, f64),
    pub budget: usize,
    /// constraints (None = free)
    pub max_time_s: Option<f64>,
    pub max_grams: Option<f64>,
    pub min_strength: Option<f64>,
    /// machine time cost per hour (currency of the filament price)
    pub machine_per_hour: f64,
    pub seed: u64,
}

impl Default for Problem {
    fn default() -> Self {
        Problem { layer: (0.12, 0.28), walls: (2, 5), density: (0.1, 0.5), speed: (0.7, 1.0), budget: 24, max_time_s: None, max_grams: None, min_strength: None, machine_per_hour: 0.5, seed: 7 }
    }
}

/// `a` dominates `b`: no worse in every objective, better in one.
pub fn dominates(a: &[f64; 4], b: &[f64; 4]) -> bool {
    a.iter().zip(b).all(|(x, y)| x <= y) && a.iter().zip(b).any(|(x, y)| x < y)
}

/// Non-dominated sorting: rank 0 = Pareto front.
pub fn ranks(v: &[[f64; 4]]) -> Vec<usize> {
    let n = v.len();
    let mut rank = vec![usize::MAX; n];
    let mut left: Vec<usize> = (0..n).collect();
    let mut r = 0;
    while !left.is_empty() {
        let front: Vec<usize> = left.iter().cloned().filter(|&i| !left.iter().any(|&j| j != i && dominates(&v[j], &v[i]))).collect();
        for &i in &front {
            rank[i] = r;
        }
        left.retain(|i| !front.contains(i));
        r += 1;
    }
    rank
}

fn strength_index(s: &Settings, p: &Params) -> f64 {
    // walls: each loop of ~a line width adds a load-bearing skin share; infill by ρ^1.5
    let skin = (p.walls as f64 * s.process.inner_wall_width / 4.0).min(1.0);
    skin + (1.0 - skin) * p.density.powf(1.5)
}

fn apply(s: &Settings, p: &Params) -> Settings {
    let mut s = s.clone();
    let q = &mut s.process;
    q.layer_height = p.layer_height;
    q.wall_loops = p.walls;
    q.infill_density = p.density;
    for v in [&mut q.outer_wall_speed, &mut q.inner_wall_speed, &mut q.sparse_speed, &mut q.solid_speed, &mut q.top_speed, &mut q.support_speed] {
        *v *= p.speed;
    }
    s
}

fn lhs(pr: &Problem) -> Vec<Params> {
    let n = pr.budget.max(2);
    let mut rng = pr.seed.max(1);
    let mut next = move || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        (rng >> 11) as f64 / (1u64 << 53) as f64
    };
    let mut perm = |n: usize| {
        let mut v: Vec<usize> = (0..n).collect();
        for i in (1..n).rev() {
            let j = (next() * (i + 1) as f64) as usize;
            v.swap(i, j.min(i));
        }
        v
    };
    let (a, b, c, d) = (perm(n), perm(n), perm(n), perm(n));
    (0..n)
        .map(|i| {
            let t = |k: usize| (k as f64 + 0.5) / n as f64;
            let lh = pr.layer.0 + (pr.layer.1 - pr.layer.0) * t(a[i]);
            Params {
                layer_height: (lh * 100.0).round() / 100.0,
                walls: pr.walls.0 + ((pr.walls.1 - pr.walls.0 + 1) as f64 * t(b[i])).floor().min((pr.walls.1 - pr.walls.0) as f64) as u32,
                density: pr.density.0 + (pr.density.1 - pr.density.0) * t(c[i]),
                speed: pr.speed.0 + (pr.speed.1 - pr.speed.0) * t(d[i]),
            }
        })
        .collect()
}

/// Slices every sample and returns all feasible candidates with their Pareto rank.
pub fn run(mesh: &Mesh, base: &Settings, pr: &Problem, prog: &Progress) -> Result<Vec<Candidate>, String> {
    if pr.layer.0 <= 0.0 || pr.layer.1 > base.printer.nozzle * 0.85 || pr.layer.0 > pr.layer.1 {
        return Err(format!("Schichthöhe: zwischen 0 und {:.2} mm.", base.printer.nozzle * 0.85));
    }
    let samples = lhs(pr);
    let results: Vec<Option<Result<Objectives, String>>> = {
        let mut slots: Vec<Option<Result<Objectives, String>>> = vec![None; samples.len()];
        let threads = std::thread::available_parallelism().map(|x| x.get()).unwrap_or(4).clamp(1, 8);
        let chunk = samples.len().div_ceil(threads);
        std::thread::scope(|sc| {
            for (ci, part) in slots.chunks_mut(chunk).enumerate() {
                let samples = &samples;
                sc.spawn(move || {
                    for (k, out) in part.iter_mut().enumerate() {
                        if prog.cancelled() {
                            return;
                        }
                        let p = samples[ci * chunk + k];
                        let s = apply(base, &p);
                        let local = Progress::default();
                        *out = Some(plan::plan(mesh, &s, &local).map(|pl| {
                            let g = gcode::write(&pl, &s, None, "");
                            let st = g.stats;
                            Objectives {
                                time_s: st.time,
                                grams: st.grams,
                                cost: st.cost + st.time / 3600.0 * pr.machine_per_hour,
                                strength: strength_index(&s, &p),
                                roughness: p.layer_height,
                            }
                        }));
                    }
                });
            }
        });
        slots
    };
    if prog.cancelled() {
        return Err("Optimierung abgebrochen.".into());
    }
    let mut cands = vec![];
    let mut first_err = None;
    for (p, r) in samples.into_iter().zip(results) {
        match r {
            Some(Ok(o)) => {
                if pr.max_time_s.is_some_and(|m| o.time_s > m) || pr.max_grams.is_some_and(|m| o.grams > m) || pr.min_strength.is_some_and(|m| o.strength < m) {
                    continue;
                }
                cands.push(Candidate { p, o, rank: 0 });
            }
            Some(Err(e)) => first_err = first_err.or(Some(e)),
            None => {}
        }
    }
    if cands.is_empty() {
        return Err(first_err.unwrap_or_else(|| "Keine Variante erfüllt die Bedingungen.".into()));
    }
    let r = ranks(&cands.iter().map(|c| c.o.vec()).collect::<Vec<_>>());
    for (c, k) in cands.iter_mut().zip(r) {
        c.rank = k;
    }
    cands.sort_by(|a, b| a.rank.cmp(&b.rank).then(a.o.time_s.partial_cmp(&b.o.time_s).unwrap()));
    Ok(cands)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::slicer::advanced::fixtures;

    #[test]
    fn sorting() {
        let v = [[1.0, 1.0, 1.0, 1.0], [2.0, 2.0, 2.0, 2.0], [0.5, 3.0, 1.0, 1.0], [1.0, 1.0, 1.0, 1.0]];
        assert_eq!(ranks(&v), vec![0, 1, 0, 0]);
        assert!(dominates(&v[0], &v[1]) && !dominates(&v[0], &v[2]) && !dominates(&v[0], &v[3]));
    }

    #[test]
    fn front_of_real_slices() {
        let (bx, by) = Settings::default().printer.bed_size();
        let m = fixtures::moved(&fixtures::cube(15.0), [bx / 2.0 - 7.5, by / 2.0 - 7.5, 0.0]);
        let pr = Problem { budget: 10, ..Default::default() };
        let c = run(&m, &Settings::default(), &pr, &Progress::default()).unwrap();
        assert_eq!(c.len(), 10);
        let front: Vec<_> = c.iter().filter(|c| c.rank == 0).collect();
        assert!(front.len() >= 2);
        for a in &front {
            assert!(!c.iter().any(|b| dominates(&b.o.vec(), &a.o.vec())));
        }
        // the trade-off is real: the fastest candidate is not the strongest
        let fastest = c.iter().min_by(|a, b| a.o.time_s.partial_cmp(&b.o.time_s).unwrap()).unwrap();
        let strongest = c.iter().max_by(|a, b| a.o.strength.partial_cmp(&b.o.strength).unwrap()).unwrap();
        assert!(fastest.p != strongest.p);
        // a constraint removes candidates; deterministic for the same seed
        let pr2 = Problem { budget: 10, max_time_s: Some(fastest.o.time_s * 1.05), ..Default::default() };
        let c2 = run(&m, &Settings::default(), &pr2, &Progress::default()).unwrap();
        assert!(c2.len() < c.len() && c2.iter().all(|x| x.o.time_s <= fastest.o.time_s * 1.05));
        assert_eq!(lhs(&pr), lhs(&pr));
    }
}
