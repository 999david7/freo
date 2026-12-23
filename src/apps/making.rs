//! What a shape must respect to be made: a smallest thickness, and for 3D printing no
//! overhang flatter than 45°, so that it needs no support inside. Works on the cells of the
//! optimisation: scores are changed so that every selection by score respects the rules, and
//! what is still missing in a selection is added.

use crate::kernel::math::V3;
use crate::sim::voxel8::mesh::{Mesh, NONE};
use crate::slicer;

/// How the part is going to be made.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Print {
    /// not printed, or support does not matter
    #[default]
    Free,
    /// printed; the side to stand on is chosen here
    Best,
    /// printed with this axis up (true: its positive direction)
    Up(usize, bool),
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Make {
    /// smallest thickness, mm (0: any)
    pub thick: f64,
    pub print: Print,
}

/// mm² that need support when printed like this, as the slicer of the app sees it: layers that
/// reach out flatter than 35°, summed up, without what can be bridged.
pub fn hangs(tris: impl Iterator<Item = [V3; 3]>, (axis, up): (usize, bool)) -> f64 {
    let (b, c) = ((axis + 1) % 3, (axis + 2) % 3);
    let turn = |p: V3| if up { V3::new(p[b], p[c], p[axis]) } else { V3::new(p[c], p[b], -p[axis]) };
    let mut m = slicer::mesh::Mesh { v: vec![], t: vec![] };
    let mut index = std::collections::HashMap::new();
    let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
    for t in tris {
        let ids = t.map(turn).map(|p| {
            (low, high) = (low.min(p.z), high.max(p.z));
            *index.entry(p.to_array().map(|v| (v * 1e5).round() as i64)).or_insert_with(|| {
                m.v.push(p);
                m.v.len() as u32 - 1
            })
        });
        if ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2] {
            m.t.push(ids);
        }
    }
    if m.t.is_empty() {
        return 0.0;
    }
    let h = ((high - low) / 400.0).max(0.2);
    let planes: Vec<f64> = (0..((high - low) / h) as usize).map(|i| low + (i as f64 + 0.5) * h).collect();
    let slices = slicer::slice::slice_mesh(&m, &planes, 0.01);
    let q = slicer::config::Process { support_threshold: 35.0, ..Default::default() };
    slicer::support::analyse(&slices, &vec![h; planes.len()], &q, 0.42).1.overhang_area
}

pub struct Rules {
    /// the axis that points up when printed
    pub up: Option<(usize, bool)>,
    ijk: Vec<[i32; 3]>,
    n: [i32; 3],
    cell: Vec<u32>,
    /// the smallest block a shape is made of
    block: Vec<[i32; 3]>,
    size: [i32; 3],
    /// places where the part itself is thinner than the block
    slight: Vec<bool>,
    /// cells below that can carry a cell (none: the bed, or an overhang of the part itself)
    below: Vec<Vec<u32>>,
    /// from the bed upwards
    order: Vec<u32>,
}

impl Rules {
    pub fn new(mesh: &Mesh, make: &Make) -> Rules {
        let g = &mesh.grid;
        let ne = mesh.elems.len();
        let mut r = Rules {
            up: None,
            ijk: mesh.elem_ijk.iter().map(|q| q.map(|v| v as i32)).collect(),
            n: g.n.map(|n| n as i32),
            cell: mesh.cell_elem.clone(),
            block: vec![],
            size: [1; 3],
            slight: vec![false; ne],
            below: vec![vec![]; ne],
            order: vec![],
        };
        r.up = match make.print {
            Print::Free => None,
            Print::Up(a, s) => Some((a, s)),
            Print::Best => {
                // the least overhang the part itself brings along, then the widest stand
                let rate = |d: (usize, bool)| {
                    let below = r.carriers(d);
                    let area = g.h.x * g.h.y * g.h.z / g.h[d.0];
                    let bed = |e: usize| r.ijk[e][d.0] == if d.1 { 0 } else { r.n[d.0] - 1 };
                    let stand = (0..ne).filter(|&e| bed(e)).count() as f64 * area;
                    let hang = (0..ne).filter(|&e| below[e].is_empty() && !bed(e)).count() as f64 * area;
                    hang - 0.1 * stand + 0.01 * (r.n[d.0] as f64 * g.h[d.0]).powi(2)
                };
                [(1, true), (1, false), (2, true), (2, false), (0, true), (0, false)].into_iter().min_by(|a, b| rate(*a).total_cmp(&rate(*b)))
            }
        };
        if let Some(d) = r.up {
            r.below = r.carriers(d);
            r.order = (0..ne as u32).collect();
            r.order.sort_by_key(|&e| r.ijk[e as usize][d.0] * if d.1 { 1 } else { -1 });
        }
        // (printed diagonals of single cells would only touch at their edges)
        let least = if r.up.is_some() { 2 } else { 1 };
        r.size = [0, 1, 2].map(|a| ((make.thick / g.h[a] - 0.15).ceil() as i32).clamp(least, r.n[a].max(1)));
        let half = r.size.map(|s| s as f64 / 2.0);
        for k in 0..r.size[2] {
            for j in 0..r.size[1] {
                for i in 0..r.size[0] {
                    let o = [i, j, k];
                    if (0..3).map(|a| ((o[a] as f64 + 0.5 - half[a]) / half[a]).powi(2)).sum::<f64>() < 1.05 {
                        r.block.push(o);
                    }
                }
            }
        }
        if r.block.len() > 1 {
            let whole = r.covered(&vec![true; ne]);
            r.slight = whole.iter().map(|c| !c).collect();
        }
        r
    }

    /// Is there anything to respect?
    pub fn any(&self) -> bool {
        self.up.is_some() || self.block.len() > 1
    }

    fn at(&self, q: [i32; 3]) -> Option<usize> {
        let inside = (0..3).all(|a| q[a] >= 0 && q[a] < self.n[a]);
        let e = if inside { self.cell[(q[0] + self.n[0] * (q[1] + self.n[1] * q[2])) as usize] } else { NONE };
        (e != NONE).then_some(e as usize)
    }

    fn carriers(&self, (a, up): (usize, bool)) -> Vec<Vec<u32>> {
        let (b, c) = ((a + 1) % 3, (a + 2) % 3);
        let find = |q: &[i32; 3]| {
            [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)]
                .iter()
                .filter_map(|&(x, y)| {
                    let mut p = *q;
                    p[a] -= if up { 1 } else { -1 };
                    p[b] += x;
                    p[c] += y;
                    self.at(p).map(|e| e as u32)
                })
                .collect()
        };
        self.ijk.iter().map(find).collect()
    }

    /// The cells of the block at `p`. Where the part is thinner than the block, what is there
    /// of it counts; elsewhere all of it has to lie in the part.
    fn place(&self, p: [i32; 3], out: &mut Vec<usize>) -> bool {
        out.clear();
        let mut slight = false;
        for o in &self.block {
            if let Some(e) = self.at([p[0] + o[0], p[1] + o[1], p[2] + o[2]]) {
                slight |= self.slight[e];
                out.push(e);
            }
        }
        !out.is_empty() && (out.len() == self.block.len() || slight)
    }

    fn places(&self, mut f: impl FnMut(&[usize])) {
        let mut cells = vec![];
        for k in 1 - self.size[2]..self.n[2] {
            for j in 1 - self.size[1]..self.n[1] {
                for i in 1 - self.size[0]..self.n[0] {
                    if self.place([i, j, k], &mut cells) {
                        f(&cells);
                    }
                }
            }
        }
    }

    /// Cells that lie in a block that is there as a whole.
    fn covered(&self, alive: &[bool]) -> Vec<bool> {
        let mut on = vec![false; alive.len()];
        self.places(|c| {
            if c.iter().all(|&e| alive[e]) {
                c.iter().for_each(|&e| on[e] = true);
            }
        });
        on
    }

    /// Changes scores so that taking the best cells gives a shape that respects the rules:
    /// a cell counts as much as the best block around it, and what carries a cell at least as
    /// much as the cell.
    pub fn rank(&self, s: &mut [f64], keep: &[bool]) {
        if !self.any() {
            return;
        }
        s.iter_mut().zip(keep).filter(|x| *x.1).for_each(|x| *x.0 = f64::INFINITY);
        self.carry(s);
        if self.block.len() > 1 {
            let mut best = vec![f64::NEG_INFINITY; s.len()];
            self.places(|c| {
                let low = c.iter().map(|&e| s[e]).fold(f64::INFINITY, f64::min);
                c.iter().for_each(|&e| best[e] = best[e].max(low));
            });
            s.iter_mut().zip(&best).zip(keep).filter(|x| !x.1).for_each(|((s, b), _)| *s = *b);
            self.carry(s);
        }
    }

    fn carry(&self, s: &mut [f64]) {
        for layer in self.layers() {
            for &e in layer {
                if s[e as usize] < f64::INFINITY {
                    if let Some(&b) = self.below[e as usize].iter().rev().max_by(|a, b| s[**a as usize].total_cmp(&s[**b as usize])) {
                        s[b as usize] = s[b as usize].max(s[e as usize]);
                    }
                }
            }
            for b in self.props(layer, |e| s[e] == f64::INFINITY, s) {
                s[b] = f64::INFINITY;
            }
        }
    }

    /// The cells layer by layer, from the top.
    fn layers(&self) -> impl Iterator<Item = &[u32]> {
        let a = self.up.map_or(0, |u| u.0);
        self.order.chunk_by(move |x, y| self.ijk[*x as usize][a] == self.ijk[*y as usize][a]).collect::<Vec<_>>().into_iter().rev()
    }

    /// Few cells that carry what is there of a layer and carried by nothing yet: first those
    /// that carry the most, so that supports grow together like the branches of a tree.
    fn props(&self, layer: &[u32], there: impl Fn(usize) -> bool, s: &[f64]) -> Vec<usize> {
        let mut need: Vec<&Vec<u32>> = layer.iter().filter(|&&e| there(e as usize)).map(|&e| &self.below[e as usize]).filter(|b| !b.is_empty() && !b.iter().any(|&b| there(b as usize))).collect();
        let mut new = vec![];
        while !need.is_empty() {
            let mut count = std::collections::BTreeMap::<u32, usize>::new();
            need.iter().flat_map(|b| b.iter()).for_each(|&b| *count.entry(b).or_default() += 1);
            let most = *count.values().max().unwrap();
            // all that carry this many, as long as they do not share what they carry
            let mut picks: Vec<u32> = count.into_iter().filter(|c| c.1 == most).map(|c| c.0).collect();
            picks.sort_by(|a, b| s[*b as usize].total_cmp(&s[*a as usize]).then(a.cmp(b)));
            for p in picks {
                if need.iter().filter(|b| b.contains(&p)).count() == most {
                    need.retain(|b| !b.contains(&p));
                    new.push(p as usize);
                }
            }
        }
        new
    }

    /// Adds what the rules still ask for; the best cells by score first.
    pub fn complete(&self, alive: &mut [bool], s: &[f64], mirrors: &[Vec<u32>]) {
        if !self.any() {
            return;
        }
        let mut cells = vec![];
        for _ in 0..40 {
            let before = alive.iter().filter(|a| **a).count();
            if self.block.len() > 1 {
                let on = self.covered(alive);
                for e in 0..alive.len() {
                    if !alive[e] || on[e] {
                        continue;
                    }
                    // the block that needs the least new material
                    let mut best: Option<(usize, f64, Vec<usize>)> = None;
                    for o in &self.block {
                        let q = self.ijk[e];
                        if !self.place([q[0] - o[0], q[1] - o[1], q[2] - o[2]], &mut cells) {
                            continue;
                        }
                        let new = cells.iter().filter(|&&c| !alive[c]).count();
                        let worth = cells.iter().map(|&c| s[c].clamp(-1e30, 1e30)).sum::<f64>();
                        if best.as_ref().is_none_or(|b| new < b.0 || new == b.0 && worth > b.1) {
                            best = Some((new, worth, cells.clone()));
                        }
                    }
                    best.into_iter().flat_map(|b| b.2).for_each(|c| alive[c] = true);
                }
            }
            for layer in self.layers() {
                for b in self.props(layer, |e| alive[e], s) {
                    alive[b] = true;
                }
            }
            for m in mirrors {
                for e in 0..alive.len() {
                    if alive[e] && m[e] != NONE {
                        alive[m[e] as usize] = true;
                    }
                }
            }
            if alive.iter().filter(|a| **a).count() == before {
                break;
            }
        }
    }

    /// At most `goal` cells, what stays and the best by score, that respect the rules; None if
    /// the rules ask for more.
    pub fn select(&self, s: &[f64], keep: &[bool], goal: usize, mirrors: &[Vec<u32>]) -> Option<Vec<bool>> {
        let mut order: Vec<usize> = (0..s.len()).filter(|&e| !keep[e]).collect();
        order.sort_by(|&a, &b| s[b].total_cmp(&s[a]).then(a.cmp(&b)));
        let take = |n: usize| {
            let mut alive = keep.to_vec();
            order.iter().take(n).for_each(|&e| alive[e] = true);
            self.complete(&mut alive, s, mirrors);
            let count = alive.iter().filter(|a| **a).count();
            (alive, count)
        };
        let room = goal.saturating_sub(keep.iter().filter(|k| **k).count());
        let full = take(room);
        if !self.any() || full.1 <= goal {
            return Some(full.0);
        }
        // what the rules add counts too: fewer by score
        let (mut lo, mut hi, mut best) = (0, room, None);
        for _ in 0..9 {
            let mid = (lo + hi) / 2;
            let (alive, count) = take(mid);
            if count <= goal {
                (lo, best) = (mid, Some(alive));
            } else {
                hi = mid;
            }
        }
        best
    }

    /// Do these cells respect the rules?
    pub fn holds(&self, alive: &[bool]) -> bool {
        let thick = self.block.len() <= 1 || self.covered(alive).iter().zip(alive).all(|(c, a)| *c || !a);
        thick && (0..alive.len()).all(|e| !alive[e] || self.below[e].is_empty() || self.below[e].iter().any(|&b| alive[b as usize]))
    }

    /// Densities as printed: a cell is at most as dense as what carries it (Langelaar 2017).
    pub fn printed(&self, x: &[f64]) -> Vec<f64> {
        let mut y = x.to_vec();
        for &e in &self.order {
            let e = e as usize;
            if !self.below[e].is_empty() {
                let (low, ..) = soft_min(x[e], self.base(e, &y).0);
                y[e] = low;
            }
        }
        y
    }

    /// Soft maximum of the cells below, and the sum it is made of.
    fn base(&self, e: usize, y: &[f64]) -> (f64, f64, f64) {
        let b = &self.below[e];
        let q = P - (b.len() as f64).log2();
        let sum = b.iter().map(|&b| y[b as usize].powf(P)).sum::<f64>().max(1e-200);
        (sum.powf(1.0 / q), sum, q)
    }

    /// Derivatives by the printed densities → by the densities before.
    pub fn back(&self, x: &[f64], y: &[f64], mut d: Vec<f64>) -> Vec<f64> {
        for &e in self.order.iter().rev() {
            let e = e as usize;
            if self.below[e].is_empty() {
                continue;
            }
            let (s, sum, q) = self.base(e, y);
            let (_, dx, ds) = soft_min(x[e], s);
            for &b in &self.below[e] {
                d[b as usize] += d[e] * ds * P / q * y[b as usize].powf(P - 1.0) * sum.powf(1.0 / q - 1.0);
            }
            d[e] *= dx;
        }
        d
    }
}

const P: f64 = 40.0;

/// Smooth minimum and its two derivatives.
fn soft_min(a: f64, b: f64) -> (f64, f64, f64) {
    const E: f64 = 1e-4;
    let r = ((a - b).powi(2) + E).sqrt();
    (0.5 * (a + b - r + E.sqrt()), 0.5 * (1.0 - (a - b) / r), 0.5 * (1.0 + (a - b) / r))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kernel::math::V3;
    use crate::kernel::topology::Topology;

    fn block() -> Mesh {
        let b = crate::kernel::mesh::box_mesh(V3::ZERO, V3::new(20.0, 12.0, 8.0));
        Mesh::build(&Topology::new(&b.to_polygons(0)), 1920).unwrap()
    }

    #[test]
    fn derivatives_of_the_printed_densities_are_right() {
        let mesh = block();
        let r = Rules::new(&mesh, &Make { thick: 0.0, print: Print::Up(1, true) });
        let mut seed = 7u64;
        let mut rnd = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as f64 / (1u64 << 31) as f64
        };
        let x: Vec<f64> = (0..mesh.elems.len()).map(|_| 0.2 + 0.7 * rnd()).collect();
        let w: Vec<f64> = x.iter().map(|_| rnd()).collect();
        let f = |x: &[f64]| r.printed(x).iter().zip(&w).map(|(a, b)| a * b).sum::<f64>();
        let d = r.back(&x, &r.printed(&x), w.clone());
        for e in (0..x.len()).step_by(97) {
            let (mut a, mut b) = (x.clone(), x.clone());
            a[e] += 1e-6;
            b[e] -= 1e-6;
            let num = (f(&a) - f(&b)) / 2e-6;
            assert!((num - d[e]).abs() < 1e-4 * (1.0 + num.abs()), "{e}: {num} {}", d[e]);
        }
    }

    #[test]
    fn any_selection_ends_up_thick_and_carried() {
        let mesh = block();
        let ne = mesh.elems.len();
        for make in [Make { thick: 3.0, print: Print::Free }, Make { thick: 0.0, print: Print::Up(1, true) }, Make { thick: 3.0, print: Print::Up(0, false) }] {
            let r = Rules::new(&mesh, &make);
            // a thin plate at the top, and a thin stick
            let keep: Vec<bool> = mesh.elem_ijk.iter().map(|q| q[1] as usize == mesh.grid.n[1] - 1 || q[0] == 4 && q[2] == 4).collect();
            let mut s = vec![0.0; ne];
            r.rank(&mut s, &keep);
            let mut alive = keep.clone();
            assert!(!r.holds(&alive));
            r.complete(&mut alive, &s, &[]);
            assert!(r.holds(&alive));
            let share = alive.iter().filter(|a| **a).count() as f64 / ne as f64;
            println!("{make:?}: {share:.2}");
            assert!(share < 0.75 && keep.iter().zip(&alive).all(|(k, a)| !k || *a));
        }
    }
}
