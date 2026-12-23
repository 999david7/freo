//! Path order optimisation within a layer (B07) and thermal-aware island ordering (H08).
//!
//! B07: runs of consecutive sparse-infill or support paths (the order of walls, surfaces and
//! monotonic fills carries meaning and is never touched) are reordered by nearest neighbour
//! and improved with 2-opt on the travel distance; open paths may be reversed. Starts, stops
//! and the deposition of every path stay as planned.
//!
//! H08: the planar planner prints the island nearest to the nozzle first, which often
//! repeats the island printed last on the layer below: that island gets almost no time to
//! cool. Thermal ordering prints the islands of every layer in one fixed order (sorted by
//! position), so each island waits about one full layer time between visits.

use crate::slicer::config::Settings;
use crate::slicer::plan::{Layer, Path, Role};
use crate::slicer::poly::{self, Pt};

fn travel(paths: &[Path], start: Pt) -> f64 {
    let mut pos = start;
    let mut t = 0.0;
    for p in paths {
        t += poly::dist(pos, p.start());
        pos = p.end();
    }
    t
}

fn reorderable(r: Role) -> bool {
    matches!(r, Role::SparseInfill | Role::Support)
}

/// Reorders runs of free paths. Returns the travel saved (mm).
pub fn optimize(layers: &mut [Layer]) -> f64 {
    let mut saved = 0.0;
    for l in layers.iter_mut() {
        let n = l.paths.len();
        let mut i = 0;
        while i < n {
            let r = l.paths[i].role;
            if !reorderable(r) || !l.paths[i].ext.is_plain() {
                i += 1;
                continue;
            }
            let mut j = i + 1;
            while j < n && l.paths[j].role == r && l.paths[j].ext.is_plain() {
                j += 1;
            }
            if j - i >= 3 {
                let start = if i > 0 { l.paths[i - 1].end() } else { l.paths[i].start() };
                let end_next = if j < n { Some(l.paths[j].start()) } else { None };
                let run: Vec<Path> = l.paths[i..j].to_vec();
                let before = travel(&run, start) + end_next.map(|e| poly::dist(run.last().unwrap().end(), e)).unwrap_or(0.0);
                let mut best = nearest(run.clone(), start);
                two_opt(&mut best, start);
                let after = travel(&best, start) + end_next.map(|e| poly::dist(best.last().unwrap().end(), e)).unwrap_or(0.0);
                if after + 1e-6 < before {
                    saved += before - after;
                    for (k, p) in best.into_iter().enumerate() {
                        l.paths[i + k] = p;
                    }
                }
            }
            i = j;
        }
    }
    saved
}

fn reversed(mut p: Path) -> Path {
    if p.closed {
        return p;
    }
    p.pts.reverse();
    for v in [&mut p.ext.z, &mut p.ext.w, &mut p.ext.h, &mut p.ext.flow] {
        v.reverse();
    }
    p.ext.dir.reverse();
    p
}

fn nearest(mut left: Vec<Path>, start: Pt) -> Vec<Path> {
    let mut out = Vec::with_capacity(left.len());
    let mut pos = start;
    while !left.is_empty() {
        let mut best = (0, false, f64::INFINITY);
        for (k, p) in left.iter().enumerate() {
            let d0 = poly::dist2(pos, p.start());
            if d0 < best.2 {
                best = (k, false, d0);
            }
            if !p.closed {
                let d1 = poly::dist2(pos, *p.pts.last().unwrap());
                if d1 < best.2 {
                    best = (k, true, d1);
                }
            }
        }
        let p = left.swap_remove(best.0);
        let p = if best.1 { reversed(p) } else { p };
        pos = p.end();
        out.push(p);
    }
    out
}

/// 2-opt on the sequence (segment reversal also reverses the paths in it).
fn two_opt(seq: &mut [Path], start: Pt) {
    let n = seq.len();
    if !(4..=600).contains(&n) {
        return;
    }
    let mut improved = true;
    let mut rounds = 0;
    while improved && rounds < 20 {
        improved = false;
        rounds += 1;
        for a in 0..n - 1 {
            for b in a + 1..n {
                let prev = if a == 0 { start } else { seq[a - 1].end() };
                let next = if b + 1 < n { Some(seq[b + 1].start()) } else { None };
                if seq[a..=b].iter().any(|p| p.closed) {
                    continue;
                }
                let old = poly::dist(prev, seq[a].start()) + next.map(|x| poly::dist(seq[b].end(), x)).unwrap_or(0.0);
                // reversed segment: prev → end of b (reversed), start of a (reversed) → next
                let new = poly::dist(prev, *seq[b].pts.last().unwrap()) + next.map(|x| poly::dist(seq[a].pts[0], x)).unwrap_or(0.0);
                if new + 1e-9 < old {
                    let seg: Vec<Path> = seq[a..=b].iter().rev().cloned().map(reversed).collect();
                    for (k, p) in seg.into_iter().enumerate() {
                        seq[a + k] = p;
                    }
                    improved = true;
                }
            }
        }
    }
}

/// Prints every layer's islands in one fixed order (H08). Paths are grouped by the outline
/// shape containing their start; skirt, brim and support stay where they are.
pub fn thermal(layers: &mut [Layer], _s: &Settings) {
    for l in layers.iter_mut() {
        if l.outline.len() < 2 {
            continue;
        }
        let key_of = |p: &Path| -> usize {
            let a = p.start();
            l.outline.iter().position(|sh| poly::in_shape(sh, a) || poly::in_shape(sh, p.end())).unwrap_or(usize::MAX)
        };
        // group order: by the island's lowest-left corner (stable across layers)
        let mut order: Vec<(usize, [f64; 2])> = l
            .outline
            .iter()
            .enumerate()
            .map(|(i, sh)| {
                let c = &sh[0];
                let x = c.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
                let y = c.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
                (i, [x, y])
            })
            .collect();
        order.sort_by(|a, b| (a.1[0] + a.1[1] * 1e-3).partial_cmp(&(b.1[0] + b.1[1] * 1e-3)).unwrap_or(std::cmp::Ordering::Equal));
        let rank: std::collections::HashMap<usize, usize> = order.iter().enumerate().map(|(r, (i, _))| (*i, r)).collect();
        let mut fixed_front: Vec<Path> = vec![];
        let mut grouped: Vec<(usize, usize, Path)> = vec![];
        for (k, p) in l.paths.drain(..).enumerate() {
            if matches!(p.role, Role::Skirt | Role::Brim | Role::Support | Role::SupportInterface) {
                fixed_front.push(p);
            } else {
                let g = key_of(&p);
                grouped.push((rank.get(&g).copied().unwrap_or(usize::MAX), k, p));
            }
        }
        grouped.sort_by_key(|(r, k, _)| (*r, *k));
        l.paths = fixed_front;
        l.paths.extend(grouped.into_iter().map(|(_, _, p)| p));
    }
}
