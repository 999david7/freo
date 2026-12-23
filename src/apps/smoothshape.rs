//! The finished surface of an optimised shape. The search works with cubes; here the cubes
//! that stay become a smooth field, and the shape is what lies both in the original part and
//! in that field. It is meshed by dual contouring with the exact surface of the part, so flat
//! faces stay flat, bores stay round and edges stay sharp; only the cuts inside are free-form.

use crate::kernel::math::*;
use crate::kernel::mesh::TriMesh;
use crate::kernel::topology::Topology;
use crate::sim::voxel8::mesh::{tris_of, Grid, Mesh, NONE};

/// Smooth field over the cells of a mesh: 1 where material stays, 0 where it goes.
pub struct Blob {
    origin: V3,
    h: V3,
    n: [usize; 3],
    c: Vec<f32>,
}

const PAD: usize = 5;

impl Blob {
    /// `busy`: cells that carry a good part of what they may; there nothing is rounded off.
    /// `firm`: thin struts keep the full width of their cells.
    pub fn new(mesh: &Mesh, alive: &[bool], busy: &[bool], firm: bool) -> Blob {
        let g = &mesh.grid;
        let n = g.n.map(|n| n + 2 * PAD);
        let step = [1, n[0], n[0] * n[1]];
        let len = n[0] * n[1] * n[2];
        let mut c = vec![0.0f32; len];
        let mut known = vec![false; len];
        for (e, q) in mesh.elem_ijk.iter().enumerate() {
            let i = (0..3).map(|a| (q[a] as usize + PAD) * step[a]).sum::<usize>();
            c[i] = if alive[e] { 1.0 } else { 0.0 };
            known[i] = true;
        }
        // beyond the part it goes on as at its surface: the cut meets the surface squarely
        let at = |i: usize, a: usize| i / step[a] % n[a];
        let mut rim: Vec<usize> = (0..len).filter(|&i| known[i]).collect();
        while !rim.is_empty() {
            let mut next = vec![];
            for &i in &rim {
                for a in 0..3 {
                    if at(i, a) > 0 && !known[i - step[a]] {
                        next.push(i - step[a]);
                    }
                    if at(i, a) + 1 < n[a] && !known[i + step[a]] {
                        next.push(i + step[a]);
                    }
                }
            }
            next.sort_unstable();
            next.dedup();
            let vals: Vec<f32> = next
                .iter()
                .map(|&i| {
                    let (mut s, mut k) = (0.0, 0.0);
                    for a in 0..3 {
                        for j in [(at(i, a) > 0).then(|| i - step[a]), (at(i, a) + 1 < n[a]).then(|| i + step[a])].into_iter().flatten() {
                            if known[j] {
                                s += c[j];
                                k += 1.0;
                            }
                        }
                    }
                    s / k
                })
                .collect();
            for (&i, v) in next.iter().zip(vals) {
                c[i] = v;
                known[i] = true;
            }
            rim = next;
        }
        // Smoothed so that the steps of the cubes go. Thick places may round off freely; in thin
        // struts and where the stress is high the centre of every cell stays inside (plain blurring would eat them).
        let mut thick = vec![false; len];
        let near = |i: usize| (0..27).map(move |m| i + m % 3 + m / 3 % 3 * step[1] + m / 9 * step[2]);
        for i in (0..len).filter(|&i| (0..3).all(|a| at(i, a) + 2 < n[a])) {
            if near(i).all(|j| c[j] >= 0.5) {
                near(i).for_each(|j| thick[j] = true);
            }
        }
        let filter = |c: &mut Vec<f32>, side: f32| {
            for a in 0..3 {
                let old = c.clone();
                crate::sim::voxel8::mesh::par_chunks(c, step[2], |start, part| {
                    for (l, v) in part.iter_mut().enumerate() {
                        let i = start + l;
                        let lo = if at(i, a) > 0 { old[i - step[a]] } else { old[i] };
                        let hi = if at(i, a) + 1 < n[a] { old[i + step[a]] } else { old[i] };
                        *v = side * (lo + hi) + (1.0 - 2.0 * side) * old[i];
                    }
                });
            }
        };
        // (and just outside such struts the cells stay outside, or they would grow fat)
        for (e, q) in mesh.elem_ijk.iter().enumerate() {
            thick[(0..3).map(|a| (q[a] as usize + PAD) * step[a]).sum::<usize>()] &= !busy[e];
        }
        // (the cells beyond the part as well, or its edges would come out wavy)
        let cells: Vec<bool> = c.iter().map(|v| *v >= 0.5).collect();
        let slim: Vec<bool> = (0..len).map(|i| cells[i] && !thick[i]).collect();
        let tight: Vec<bool> = (0..len).map(|i| (0..3).any(|a| at(i, a) > 0 && slim[i - step[a]] || at(i, a) + 1 < n[a] && slim[i + step[a]])).collect();
        let (lean, extra, pull) = if firm { (0.55f32, 12, 1.0) } else { (0.51, 0, 1.5) };
        let gap = 1.0 - lean;
        // struts and what is next to them get more rounds
        let fine: Vec<bool> = (0..len).map(|i| slim[i] || tight[i]).collect();
        for round in 0..7 + extra {
            let old = if round >= 3 { c.clone() } else { vec![] };
            if round < 3 + extra {
                filter(&mut c, 0.25);
            }
            if round >= 3 {
                (0..len).filter(|&i| !fine[i]).for_each(|i| c[i] = old[i]);
            }
            // what `at` gives at the centres
            let mut seen = c.clone();
            filter(&mut seen, 1.0 / 6.0);
            for (i, &stays) in cells.iter().enumerate() {
                let miss = match (stays, thick[i]) {
                    (true, false) => (lean - seen[i]).max(0.0),
                    (true, true) => (0.4 - seen[i]).max(0.0),
                    _ => (if tight[i] { gap } else { 0.6 } - seen[i]).min(0.0),
                };
                c[i] += pull * miss;
            }
        }
        Blob { origin: g.origin - g.h * PAD as f64, h: g.h, n, c }
    }

    /// Value and slope (cubic B-spline over the cell centres).
    pub fn at(&self, p: V3) -> (f64, V3) {
        let r = (p - self.origin) / self.h - V3::splat(0.5);
        let (mut w, mut d, mut i0) = ([[0.0; 4]; 3], [[0.0; 4]; 3], [0i64; 3]);
        for a in 0..3 {
            let f = r[a].floor();
            let t = r[a] - f;
            i0[a] = f as i64 - 1;
            let s = 1.0 - t;
            w[a] = [s * s * s / 6.0, (3.0 * t * t * t - 6.0 * t * t + 4.0) / 6.0, (3.0 * s * s * s - 6.0 * s * s + 4.0) / 6.0, t * t * t / 6.0];
            d[a] = [-0.5 * s * s, 1.5 * t * t - 2.0 * t, -1.5 * s * s + 2.0 * s, 0.5 * t * t];
        }
        let idx = |a: usize, k: usize| (i0[a] + k as i64).clamp(0, self.n[a] as i64 - 1) as usize;
        let (mut v, mut g) = (0.0, V3::ZERO);
        for k in 0..4 {
            let kk = idx(2, k) * self.n[0] * self.n[1];
            for j in 0..4 {
                let jj = kk + idx(1, j) * self.n[0];
                let (mut row, mut slope) = (0.0, 0.0);
                for i in 0..4 {
                    let c = self.c[jj + idx(0, i)] as f64;
                    row += w[0][i] * c;
                    slope += d[0][i] * c;
                }
                v += w[1][j] * w[2][k] * row;
                g += V3::new(w[1][j] * w[2][k] * slope, d[1][j] * w[2][k] * row, w[1][j] * d[2][k] * row);
            }
        }
        (v, g / self.h)
    }
}

/// Where the lines of a grid along one axis pass through the surface: (position, normal).
struct Lines {
    n: usize,
    hits: Vec<Vec<(f64, V3)>>,
}

impl Lines {
    fn new(tris: &[[V3; 3]], ax: usize, origin: V3, step: V3, n: [usize; 3]) -> Lines {
        let (b, c) = ((ax + 1) % 3, (ax + 2) % 3);
        let mut hits = vec![vec![]; n[b] * n[c]];
        for t in tris {
            let nrm = (t[1] - t[0]).cross(t[2] - t[0]);
            if nrm[ax].abs() < 1e-14 {
                continue;
            }
            let unit = nrm.normalize();
            let range = |a: usize| {
                let (lo, hi) = (t[0][a].min(t[1][a]).min(t[2][a]), t[0][a].max(t[1][a]).max(t[2][a]));
                (((lo - origin[a]) / step[a]).ceil().max(0.0) as usize, (((hi - origin[a]) / step[a]).floor()).min(n[a] as f64 - 1.0))
            };
            let ((j0, j1), (k0, k1)) = (range(b), range(c));
            let (e1, e2) = (t[1] - t[0], t[2] - t[0]);
            let det = e1[b] * e2[c] - e1[c] * e2[b];
            let mut k = k0;
            while k as f64 <= k1 {
                let mut j = j0;
                while j as f64 <= j1 {
                    let (y, z) = (origin[b] + j as f64 * step[b] - t[0][b], origin[c] + k as f64 * step[c] - t[0][c]);
                    let (u, v) = ((y * e2[c] - z * e2[b]) / det, (e1[b] * z - e1[c] * y) / det);
                    if u >= 0.0 && v >= 0.0 && u + v <= 1.0 {
                        hits[j + n[b] * k].push((t[0][ax] + u * e1[ax] + v * e2[ax], unit));
                    }
                    j += 1;
                }
                k += 1;
            }
        }
        hits.iter_mut().for_each(|h| h.sort_by(|a, b| a.0.total_cmp(&b.0)));
        Lines { n: n[b], hits }
    }
    fn line(&self, j: usize, k: usize) -> &[(f64, V3)] {
        &self.hits[j + self.n * k]
    }
}

/// The point that lies best on all the planes; the mean of their points where they leave it open.
fn meet(planes: &[(V3, V3)]) -> V3 {
    let mean = planes.iter().map(|p| p.0).sum::<V3>() / planes.len() as f64;
    let mut m = glam::DMat3::ZERO;
    let mut r = V3::ZERO;
    for (p, n) in planes {
        m += glam::DMat3::from_cols(*n * n.x, *n * n.y, *n * n.z);
        r += *n * n.dot(*p - mean);
    }
    let soft = 0.03 * planes.len() as f64;
    let inv = (m + glam::DMat3::from_diagonal(V3::splat(soft))).inverse();
    // (repeated: exact where the planes fix the point, unmoved where they do not)
    let mut x = V3::ZERO;
    for _ in 0..6 {
        x += inv * (r - m * x);
    }
    mean + x
}

const EDGES: [(usize, usize); 12] = [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)];

/// What lies in the part and where the field is at least `iso`; its largest piece.
/// `keep`: instead of `iso`, the share of the part that is to stay.
pub struct Shape<'a> {
    pub blob: &'a Blob,
    tris: Vec<[V3; 3]>,
    origin: V3,
    step: V3,
    n: [usize; 3],
    lines: [Lines; 3],
    inside: Vec<bool>,
    value: Vec<f32>,
}

impl<'a> Shape<'a> {
    pub fn new(topo: &Topology, mesh: &Mesh, blob: &'a Blob) -> Shape<'a> {
        let tris = tris_of(topo);
        let size = topo.bbox.size();
        let mut step = mesh.grid.h.min_element() * 0.4;
        let nodes = |s: f64| (0..3).map(|a| size[a] / s + 4.0).product::<f64>();
        while nodes(step) > 3.0e6 {
            step *= 1.1;
        }
        // The outermost nodes lie a hair inside the outer faces: edges there come out exact.
        // (not the same hair on both sides, or the middle would fall on round numbers)
        let m = [0, 1, 2].map(|a| (size[a] / step).ceil().max(2.0));
        let step = V3::from_array([0, 1, 2].map(|a| size[a] / (m[a] + 0.0237)));
        let origin = topo.bbox.min - step * 0.99;
        let n = m.map(|m| m as usize + 3);
        let lines = [0, 1, 2].map(|a| Lines::new(&tris, a, origin, step, n));
        let mut inside = vec![false; n[0] * n[1] * n[2]];
        for k in 0..n[2] {
            for j in 0..n[1] {
                for w in lines[0].line(j, k).chunks_exact(2) {
                    let first = ((w[0].0 - origin.x) / step.x).ceil().max(0.0) as usize;
                    for i in first..n[0] {
                        if origin.x + i as f64 * step.x > w[1].0 {
                            break;
                        }
                        inside[i + n[0] * (j + n[1] * k)] = true;
                    }
                }
            }
        }
        let mut value = vec![0.0f32; inside.len()];
        let (n0, n1) = (n[0], n[1]);
        crate::sim::voxel8::mesh::par_chunks(&mut value, n0 * n1, |start, layer| {
            for (l, v) in layer.iter_mut().enumerate() {
                let q = start + l;
                if inside[q] {
                    *v = blob.at(origin + V3::new((q % n0) as f64, (q / n0 % n1) as f64, (q / (n0 * n1)) as f64) * step).0 as f32;
                }
            }
        });
        Shape { blob, tris, origin, step, n, lines, inside, value }
    }

    /// The level at which this share of the part stays.
    pub fn level(&self, share: f64) -> f64 {
        let mut v: Vec<f32> = self.value.iter().zip(&self.inside).filter(|x| *x.1).map(|x| *x.0).collect();
        if v.is_empty() {
            return 0.5;
        }
        v.sort_by(|a, b| b.total_cmp(a));
        (v[((share * v.len() as f64) as usize).min(v.len() - 1)] as f64).clamp(0.02, 0.98)
    }

    /// Its cells in a grid, for the solver.
    pub fn cells(&self, origin: V3, h: V3, n: [usize; 3], iso: f64) -> Grid {
        let mut g = Grid::voxelize(&self.tris, origin, h, n);
        for k in 0..n[2] {
            for j in 0..n[1] {
                for i in 0..n[0] {
                    let c = g.cell(i, j, k);
                    if g.solid[c] {
                        g.solid[c] = self.blob.at(g.center(i, j, k)).0 >= iso;
                    }
                }
            }
        }
        g
    }

    /// Thickness of the thinnest strut or wall under `least` mm. Where the part itself is
    /// that thin does not count, nor do edges, which run out to nothing.
    pub fn thinnest(&self, iso: f64, least: f64) -> Option<f64> {
        let on: Vec<bool> = self.inside.iter().zip(&self.value).map(|(i, v)| *i && *v as f64 >= iso).collect();
        let (d, own) = (depth(&on, self.n, self.step), depth(&self.inside, self.n, self.step));
        let fine = self.step.min_element();
        let size = |d: f64| 2.0 * d - 0.5 * fine;
        let n = self.n.map(|n| n as i64);
        let mut thin: Option<f64> = None;
        for q in 0..d.len() {
            let here = d[q] as f64;
            if !on[q] || size(here) >= least || own[q] as f64 <= 1.1 * here || thin.is_some_and(|t| t <= size(here)) {
                continue;
            }
            // the middle of a strut: nothing deeper close by
            let at = [q % self.n[0], q / self.n[0] % self.n[1], q / (self.n[0] * self.n[1])].map(|v| v as i64);
            let r = [0, 1, 2].map(|a| (1.5 * here / self.step[a]).ceil() as i64);
            let mut middle = true;
            'look: for k in -r[2]..=r[2] {
                for j in -r[1]..=r[1] {
                    for i in -r[0]..=r[0] {
                        let p = [at[0] + i, at[1] + j, at[2] + k];
                        if (0..3).any(|a| p[a] < 0 || p[a] >= n[a]) || (V3::new(i as f64, j as f64, k as f64) * self.step).length() > 1.5 * here {
                            continue;
                        }
                        if d[(p[0] + n[0] * (p[1] + n[1] * p[2])) as usize] as f64 > 1.15 * here + 0.1 * fine {
                            middle = false;
                            break 'look;
                        }
                    }
                }
            }
            if middle {
                thin = Some(size(here).max(0.0));
            }
        }
        thin
    }

    pub fn mesh(&self, iso: f64) -> TriMesh {
        let n = self.n;
        let stride = [1, n[0], n[0] * n[1]];
        let len = self.inside.len();
        let pos = |q: usize| self.origin + V3::new((q % n[0]) as f64, (q / n[0] % n[1]) as f64, (q / stride[2]) as f64) * self.step;
        let mut on: Vec<bool> = (0..len).map(|q| self.inside[q] && self.value[q] as f64 >= iso).collect();
        // the largest piece (the border of the grid is always empty)
        let mut piece = vec![0u32; len];
        let mut sizes = vec![0usize];
        for start in 0..len {
            if !on[start] || piece[start] != 0 {
                continue;
            }
            let id = sizes.len() as u32;
            let (mut todo, mut size) = (vec![start], 0);
            piece[start] = id;
            while let Some(q) = todo.pop() {
                size += 1;
                for s in stride {
                    for o in [q - s, q + s] {
                        if on[o] && piece[o] == 0 {
                            piece[o] = id;
                            todo.push(o);
                        }
                    }
                }
            }
            sizes.push(size);
        }
        let main = (0..sizes.len()).max_by_key(|&i| sizes[i]).unwrap() as u32;
        on.iter_mut().zip(&piece).for_each(|(o, p)| *o = *o && *p == main);

        // where the surface crosses the edge from node q along an axis, and its normal there
        let cross = |q: usize, ax: usize| -> (V3, V3, bool) {
            let (a, b) = if on[q] { (pos(q), pos(q + stride[ax])) } else { (pos(q + stride[ax]), pos(q)) };
            let at = [q % n[0], q / n[0] % n[1], q / stride[2]];
            let (lo, hi) = (a[ax].min(b[ax]), a[ax].max(b[ax]));
            let hits = self.lines[ax].line(at[(ax + 1) % 3], at[(ax + 2) % 3]);
            let from = |x: &(f64, V3)| (x.0 - a[ax]).abs();
            let part = hits.iter().filter(|x| x.0 >= lo && x.0 <= hi).min_by(|x, y| from(x).total_cmp(&from(y)));
            let end = part.map_or(1.0, |x| from(x) / self.step[ax]);
            if self.blob.at(a + (b - a) * end).0 < iso {
                let (mut l, mut r) = (0.0, end);
                for _ in 0..24 {
                    let m = 0.5 * (l + r);
                    if self.blob.at(a + (b - a) * m).0 >= iso {
                        l = m;
                    } else {
                        r = m;
                    }
                }
                let p = a + (b - a) * r;
                return (p, safe_norm(-self.blob.at(p).1, safe_norm(b - a, V3::X)), true);
            }
            match part {
                Some(x) => (a + (b - a) * end, x.1, false),
                None => (a + (b - a) * 0.5, safe_norm(b - a, V3::X), false),
            }
        };
        let mut planes = std::collections::HashMap::new();
        for q in 0..len {
            for ax in 0..3 {
                let at = [q % n[0], q / n[0] % n[1], q / stride[2]];
                if at[ax] + 1 < n[ax] && on[q] != on[q + stride[ax]] {
                    planes.insert((q, ax), cross(q, ax));
                }
            }
        }
        // one point per sheet of surface in each cell
        let corner = |q: usize, c: usize| q + (c & 1) * stride[0] + (c >> 1 & 1) * stride[1] + (c >> 2 & 1) * stride[2];
        let edge_of = |a: usize, b: usize| EDGES.iter().position(|e| *e == (a.min(b), a.max(b))).unwrap();
        let mut verts = vec![];
        let mut free = vec![]; // on the cut only, away from the faces of the part
        let mut sheet = std::collections::HashMap::new();
        for k in 0..n[2] - 1 {
            for j in 0..n[1] - 1 {
                for i in 0..n[0] - 1 {
                    let q = i + n[0] * (j + n[1] * k);
                    let s: [bool; 8] = std::array::from_fn(|c| on[corner(q, c)]);
                    if s.iter().all(|v| *v == s[0]) {
                        continue;
                    }
                    let mut root: [usize; 12] = std::array::from_fn(|e| e);
                    fn find(root: &[usize; 12], mut e: usize) -> usize {
                        while root[e] != e {
                            e = root[e];
                        }
                        e
                    }
                    for ax in 0..3 {
                        let (b, c) = (1usize << ((ax + 1) % 3), 1usize << ((ax + 2) % 3));
                        for side in [0, 1usize << ax] {
                            let f = [side, side + b, side + b + c, side + c];
                            let cut: Vec<usize> = (0..4).filter(|&m| s[f[m]] != s[f[(m + 1) % 4]]).collect();
                            let mut join = |m: usize, o: usize| {
                                let (x, y) = (find(&root, edge_of(f[m], f[(m + 1) % 4])), find(&root, edge_of(f[o], f[(o + 1) % 4])));
                                root[x] = y;
                            };
                            match cut.len() {
                                2 => join(cut[0], cut[1]),
                                // two corners across: each stays on its own, in both cells alike
                                4 => (0..4).filter(|&m| s[f[m]]).for_each(|m| join(m, (m + 3) % 4)),
                                _ => {}
                            }
                        }
                    }
                    let cell = pos(q);
                    for r in 0..12 {
                        let mine: Vec<usize> = (0..12).filter(|&e| s[EDGES[e].0] != s[EDGES[e].1] && find(&root, e) == r).collect();
                        if mine.is_empty() {
                            continue;
                        }
                        let cuts: Vec<(V3, V3, bool)> = mine.iter().map(|&e| planes[&(corner(q, EDGES[e].0), e / 4)]).collect();
                        let ps: Vec<(V3, V3)> = cuts.iter().map(|c| (c.0, c.1)).collect();
                        let p = meet(&ps).clamp(cell, cell + self.step);
                        mine.iter().for_each(|&e| {
                            sheet.insert((q, e), verts.len() as u32);
                        });
                        verts.push(p);
                        free.push(cuts.iter().all(|c| c.2));
                    }
                }
            }
        }
        let mut keys: Vec<(usize, usize)> = planes.keys().copied().collect();
        keys.sort_unstable();
        let mut tris = vec![];
        for (q, ax) in keys {
            let (b, c) = ((ax + 1) % 3, (ax + 2) % 3);
            // the four cells around the edge, counter-clockwise seen against the axis
            let around = [(1, 1), (0, 1), (0, 0), (1, 0)].map(|(x, y)| {
                let cell = q - x * stride[b] - y * stride[c];
                sheet[&(cell, edge_of((x << b) + (y << c), (x << b) + (y << c) + (1 << ax)))]
            });
            let mut v = around;
            if !on[q] {
                v.reverse();
            }
            let normal = |t: [u32; 3]| {
                let [a, b, c] = t.map(|i| verts[i as usize]);
                (b - a).cross(c - a).normalize_or_zero()
            };
            let split = [[[v[0], v[1], v[2]], [v[0], v[2], v[3]]], [[v[1], v[2], v[3]], [v[1], v[3], v[0]]]];
            let bend = split.map(|t| normal(t[0]).dot(normal(t[1])));
            tris.extend(split[if bend[0] >= bend[1] { 0 } else { 1 }]);
        }
        // the points of the cut spread evenly over it: no slivers, no crooked triangles
        let mut near = vec![vec![]; verts.len()];
        for t in &tris {
            (0..3).for_each(|k| near[t[k] as usize].extend([t[(k + 1) % 3], t[(k + 2) % 3]]));
        }
        let far = self.step.min_element();
        for _ in 0..4 {
            let old: Vec<V3> = verts.clone();
            for v in (0..verts.len()).filter(|&v| free[v]) {
                let mut p = old[v].lerp(near[v].iter().map(|&o| old[o as usize]).sum::<V3>() / near[v].len() as f64, 0.6);
                for _ in 0..3 {
                    let (f, g) = self.blob.at(p);
                    p += (g * (iso - f) / g.length_squared().max(1e-12)).clamp_length_max(0.3 * far);
                }
                if (p - old[v]).length() < far {
                    verts[v] = p;
                }
            }
        }
        TriMesh::new(verts, tris)
    }
}

/// Distance of each node inside to the nearest one outside (exact, axis by axis:
/// Felzenszwalb and Huttenlocher).
fn depth(on: &[bool], n: [usize; 3], step: V3) -> Vec<f32> {
    let mut d: Vec<f64> = on.iter().map(|o| if *o { 1e12 } else { 0.0 }).collect();
    let stride = [1, n[0], n[0] * n[1]];
    for a in 0..3 {
        let (m, s, h) = (n[a], stride[a], step[a]);
        let (mut line, mut low, mut from) = (vec![0.0; m], vec![0usize; m], vec![0.0; m + 1]);
        for start in (0..d.len()).filter(|q| q / s % m == 0) {
            (0..m).for_each(|i| line[i] = d[start + i * s]);
            let x = |i: usize| i as f64 * h;
            let mut k = 0;
            (low[0], from[0], from[1]) = (0, f64::NEG_INFINITY, f64::INFINITY);
            for i in 1..m {
                loop {
                    let v = low[k];
                    let meet = ((line[i] + x(i) * x(i)) - (line[v] + x(v) * x(v))) / (2.0 * (x(i) - x(v)));
                    if meet <= from[k] && k > 0 {
                        k -= 1;
                        continue;
                    }
                    k += 1;
                    (low[k], from[k], from[k + 1]) = (i, meet, f64::INFINITY);
                    break;
                }
            }
            k = 0;
            for i in 0..m {
                while from[k + 1] < x(i) {
                    k += 1;
                }
                d[start + i * s] = (x(i) - x(low[k])).powi(2) + line[low[k]];
            }
        }
    }
    d.into_iter().map(|v| v.sqrt() as f32).collect()
}

/// Fewer triangles for a file: flat stretches need only a few.
pub fn stl(mesh: &TriMesh, tolerance: f64) -> Vec<u8> {
    let mut m = mesh.clone();
    m.decimate(200, tolerance);
    m.compact();
    let mut out = vec![0u8; 80];
    out.extend((m.tris.len() as u32).to_le_bytes());
    for f in 0..m.tris.len() {
        let t = m.tri(f);
        let n = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero();
        out.extend([n, t[0], t[1], t[2]].iter().flat_map(|v| [v.x as f32, v.y as f32, v.z as f32]).flat_map(|v| v.to_le_bytes()));
        out.extend([0, 0]);
    }
    out
}

/// Normals for each corner of each triangle: soft on round surfaces, hard at edges.
pub fn normals(m: &TriMesh) -> Vec<V3> {
    let mut at = vec![vec![]; m.pos.len()];
    let mut face = vec![];
    for (f, t) in m.tris.iter().enumerate() {
        let [a, b, c] = m.tri(f);
        face.push((b - a).cross(c - a));
        t.iter().for_each(|&v| at[v as usize].push(f));
    }
    let unit: Vec<V3> = face.iter().map(|n| n.normalize_or_zero()).collect();
    let soft = |f: usize, v: u32| safe_norm(at[v as usize].iter().filter(|&&o| unit[o].dot(unit[f]) > 0.8).map(|&o| face[o]).sum(), unit[f]);
    m.tris.iter().enumerate().flat_map(|(f, t)| t.map(|v| soft(f, v))).collect()
}

/// True if every one of these cells of `mesh` has something left in the finer mesh.
pub fn covers(fine: &Mesh, mesh: &Mesh, cells: impl Iterator<Item = usize>) -> bool {
    cells.into_iter().all(|e| {
        let q = mesh.elem_ijk[e].map(|v| 2 * v as usize);
        (0..8).any(|a| fine.cell_elem[fine.grid.cell(q[0] + (a & 1), q[1] + (a >> 1 & 1), q[2] + (a >> 2 & 1))] != NONE)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn depth_is_the_distance_to_the_outside() {
        let (n, step) = ([14, 11, 9], V3::new(0.5, 0.7, 0.6));
        let at = |q: usize| V3::new((q % n[0]) as f64, (q / n[0] % n[1]) as f64, (q / (n[0] * n[1])) as f64) * step;
        let on: Vec<bool> = (0..n[0] * n[1] * n[2]).map(|q| (at(q) - V3::new(3.0, 3.4, 2.4)).length() < 2.2 && q % 37 != 0).collect();
        let d = depth(&on, n, step);
        for q in 0..on.len() {
            let near = (0..on.len()).filter(|&o| !on[o]).map(|o| (at(o) - at(q)).length()).fold(f64::INFINITY, f64::min);
            assert!((d[q] as f64 - near).abs() < 1e-5, "{q}: {} {near}", d[q]);
        }
    }

    use crate::kernel::csg::CPolygon;

    /// A slanted cut through a plate: how far its edge strays from a line, and the mesh.
    fn slanted(slope: f64) -> (TriMesh, f64) {
        let b = crate::kernel::mesh::box_mesh(V3::ZERO, V3::new(60.0, 40.0, 10.0));
        let polys: Vec<CPolygon> = b.to_polygons(0);
        let topo = Topology::new(&polys);
        let mesh = Mesh::build(&topo, 6000).unwrap();
        let g = &mesh.grid;
        let alive: Vec<bool> = mesh.elem_ijk.iter().map(|q| g.center(q[0] as usize, q[1] as usize, q[2] as usize)).map(|c| c.y < 8.0 + slope * c.x).collect();
        let blob = Blob::new(&mesh, &alive, &alive, false);
        (Shape::new(&topo, &mesh, &blob).mesh(0.5), g.h.min_element())
    }

    /// Distance of the points on the sharp edge of the cut from their straight line.
    fn stray(m: &TriMesh, slope: f64) -> f64 {
        let ids: std::collections::BTreeSet<u32> = m.feature_edges(0.6).into_iter().flat_map(|e| [e.0, e.1]).collect();
        let rim: Vec<V3> = ids.into_iter().map(|v| m.pos[v as usize]).filter(|p| p.z > 9.0 && p.x > 8.0 && p.x < 38.0 && (p.y - 8.0 - slope * p.x).abs() < 3.0).collect();
        let line = |p: &V3| (p.y - slope * p.x) / slope.hypot(1.0);
        let mean = rim.iter().map(line).sum::<f64>() / rim.len() as f64;
        rim.iter().map(|p| (line(p) - mean).abs().max((p.z - 10.0).abs())).fold(0.0, f64::max)
    }

    #[test]
    fn a_slanted_cut_has_a_straight_edge() {
        for slope in [0.0, 0.3, 0.5, 0.62] {
            let (m, h) = slanted(slope);
            let raw = stray(&m, slope);
            let file = stl(&m, h * 0.01);
            let f = |o: usize| f32::from_le_bytes(file[o..o + 4].try_into().unwrap()) as f64;
            let n = (file.len() - 84) / 50;
            let pos = (0..3 * n).map(|k| 84 + 50 * (k / 3) + 12 + 12 * (k % 3)).map(|o| V3::new(f(o), f(o + 4), f(o + 8))).collect();
            let mut few = TriMesh::new(pos, (0..n as u32).map(|k| [3 * k, 3 * k + 1, 3 * k + 2]).collect());
            few.weld(1e-5);
            let few = stray(&few, slope);
            println!("slope {slope} h {h:.2}: stray {raw:.3} raw, {few:.3} in the file ({} -> {n} triangles)", m.tris.len());
            // the steps of the cubes would be up to 0.7 of a cell
            assert!(raw < 0.2 * h && few < 0.2 * h);
        }
    }
}
