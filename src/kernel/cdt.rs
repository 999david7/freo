//! Constrained Delaunay triangulation in the plane, with quality refinement.
//!
//! Points are inserted one by one (walk to the containing triangle, split it, restore the
//! Delaunay property by Lawson flips); constraint segments are then forced in by flipping the
//! edges they cross (Sloan's method) and kept from later flips. Triangles inside the
//! constraint loops are found by flood fill, counting how many constraints lie between a
//! triangle and the outside, so nested holes and islands work. Refinement inserts the
//! circumcentres of poorly shaped or oversized triangles and splits constraint segments those
//! centres would encroach (Ruppert), giving well-shaped meshes for faces and simulation.
//!
//! All decisions use the exact predicates of `predicates`, so the result is a valid
//! triangulation for any input, including many collinear and cocircular points.

use super::math::*;
use super::predicates::{incircle, orient2d};

const NONE: usize = usize::MAX;

#[derive(Clone, Debug)]
pub struct Cdt {
    /// the three super-triangle vertices first, then the inserted points
    pts: Vec<V2>,
    tris: Vec<[usize; 3]>,
    /// nbr[t][k]: the triangle across edge (tris[t][k], tris[t][k+1])
    nbr: Vec<[usize; 3]>,
    fixed: Vec<[bool; 3]>,
    vtri: Vec<usize>,
    last: usize,
    /// depth (constraints crossed from the outside) per triangle after `classify`
    depth: Vec<u32>,
}

/// Where a point was found.
enum Located {
    Inside(usize),
    OnEdge(usize, usize),
    Vertex(usize),
}

impl Cdt {
    /// An empty triangulation able to take points inside the given box (with generous room).
    pub fn new(lo: V2, hi: V2) -> Cdt {
        let c = (lo + hi) * 0.5;
        let r = (hi - lo).length().max(1.0) * 1e3;
        let pts = vec![c + V2::new(-3.0 * r, -3.0 * r), c + V2::new(3.0 * r, -3.0 * r), c + V2::new(0.0, 3.0 * r)];
        Cdt { pts, tris: vec![[0, 1, 2]], nbr: vec![[NONE; 3]], fixed: vec![[false; 3]], vtri: vec![0, 0, 0], last: 0, depth: vec![] }
    }

    /// A triangulation of points (indices in the result are 0-based into `pts`) with the given
    /// constraint segments.
    pub fn build(points: &[V2], segments: &[(usize, usize)]) -> Cdt {
        let (mut lo, mut hi) = (V2::splat(f64::INFINITY), V2::splat(f64::NEG_INFINITY));
        for p in points {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
        if points.is_empty() {
            lo = V2::ZERO;
            hi = V2::ONE;
        }
        let mut cdt = Cdt::new(lo, hi);
        let mut ids = Vec::with_capacity(points.len());
        for p in points {
            ids.push(cdt.insert_point(*p));
        }
        for &(a, b) in segments {
            cdt.add_constraint(ids[a], ids[b]);
        }
        cdt
    }

    /// Inserted points (without the super triangle): index i here is point i of the input,
    /// followed by any points refinement added.
    pub fn points(&self) -> &[V2] {
        &self.pts[3..]
    }

    fn opp(&self, t: usize, k: usize) -> usize {
        self.tris[t][(k + 2) % 3]
    }

    /// The edge slot of t running from x to y.
    fn edge_index(&self, t: usize, x: usize, y: usize) -> Option<usize> {
        (0..3).find(|&k| self.tris[t][k] == x && self.tris[t][(k + 1) % 3] == y)
    }

    fn replace_nbr(&mut self, t: usize, old: usize, new: usize) {
        if t == NONE {
            return;
        }
        for k in 0..3 {
            if self.nbr[t][k] == old {
                self.nbr[t][k] = new;
                return;
            }
        }
    }

    fn locate(&mut self, p: V2) -> Located {
        let mut t = if self.last < self.tris.len() { self.last } else { 0 };
        let mut steps = 0;
        'walk: loop {
            steps += 1;
            if steps > 4 * self.tris.len() + 10 {
                // fall back to a full scan (cannot happen with exact predicates, kept as a guard)
                for (i, tr) in self.tris.iter().enumerate() {
                    if (0..3).all(|k| orient2d(self.pts[tr[k]], self.pts[tr[(k + 1) % 3]], p) >= 0.0) {
                        t = i;
                        break;
                    }
                }
                break 'walk;
            }
            // visit edges starting at a varying index so the walk cannot cycle
            let start = steps % 3;
            for kk in 0..3 {
                let k = (start + kk) % 3;
                let (a, b) = (self.pts[self.tris[t][k]], self.pts[self.tris[t][(k + 1) % 3]]);
                if orient2d(a, b, p) < 0.0 {
                    let n = self.nbr[t][k];
                    if n == NONE {
                        break 'walk;
                    }
                    t = n;
                    continue 'walk;
                }
            }
            break;
        }
        self.last = t;
        let tr = self.tris[t];
        for k in 0..3 {
            if self.pts[tr[k]] == p {
                return Located::Vertex(tr[k]);
            }
        }
        for k in 0..3 {
            if orient2d(self.pts[tr[k]], self.pts[tr[(k + 1) % 3]], p) == 0.0 {
                return Located::OnEdge(t, k);
            }
        }
        Located::Inside(t)
    }

    /// Inserts a point and returns its index among `points()`. A point equal to an existing one
    /// returns that one's index.
    pub fn insert_point(&mut self, p: V2) -> usize {
        self.insert_raw(p) - 3
    }

    fn insert_raw(&mut self, p: V2) -> usize {
        let loc = self.locate(p);
        let i = match loc {
            Located::Vertex(v) => return v,
            _ => {
                self.pts.push(p);
                self.vtri.push(NONE);
                self.pts.len() - 1
            }
        };
        let mut stack: Vec<(usize, usize)> = vec![];
        match loc {
            Located::Inside(t) => {
                let [a, b, c] = self.tris[t];
                let [na, nb, nc] = self.nbr[t];
                let [fa, fb, fc] = self.fixed[t];
                let t1 = self.tris.len();
                let t2 = t1 + 1;
                self.tris[t] = [a, b, i];
                self.nbr[t] = [na, t1, t2];
                self.fixed[t] = [fa, false, false];
                self.tris.push([b, c, i]);
                self.nbr.push([nb, t2, t]);
                self.fixed.push([fb, false, false]);
                self.tris.push([c, a, i]);
                self.nbr.push([nc, t, t1]);
                self.fixed.push([fc, false, false]);
                self.replace_nbr(nb, t, t1);
                self.replace_nbr(nc, t, t2);
                self.vtri[a] = t;
                self.vtri[b] = t1;
                self.vtri[c] = t2;
                self.vtri[i] = t;
                stack.extend([(t, 0), (t1, 0), (t2, 0)]);
            }
            Located::OnEdge(t, k) => {
                let a = self.tris[t][k];
                let b = self.tris[t][(k + 1) % 3];
                let c = self.tris[t][(k + 2) % 3];
                let n_bc = self.nbr[t][(k + 1) % 3];
                let n_ca = self.nbr[t][(k + 2) % 3];
                let f_ab = self.fixed[t][k];
                let f_bc = self.fixed[t][(k + 1) % 3];
                let f_ca = self.fixed[t][(k + 2) % 3];
                let u = self.nbr[t][k];
                // t becomes (a, i, c); t1 = (i, b, c)
                let t1 = self.tris.len();
                self.tris[t] = [a, i, c];
                self.fixed[t] = [f_ab, false, f_ca];
                self.tris.push([i, b, c]);
                self.fixed.push([f_ab, f_bc, false]);
                self.nbr.push([NONE, n_bc, t]);
                self.replace_nbr(n_bc, t, t1);
                self.vtri[a] = t;
                self.vtri[c] = t;
                self.vtri[b] = t1;
                self.vtri[i] = t;
                if u != NONE {
                    let j = self.edge_index(u, b, a).expect("twin edge");
                    let d = self.tris[u][(j + 2) % 3];
                    let n_ad = self.nbr[u][(j + 1) % 3];
                    let n_db = self.nbr[u][(j + 2) % 3];
                    let f_ad = self.fixed[u][(j + 1) % 3];
                    let f_db = self.fixed[u][(j + 2) % 3];
                    // u becomes (b, i, d); u1 = (i, a, d)
                    let u1 = self.tris.len();
                    self.tris[u] = [b, i, d];
                    self.fixed[u] = [f_ab, false, f_db];
                    self.nbr[u] = [t1, u1, n_db];
                    self.tris.push([i, a, d]);
                    self.fixed.push([f_ab, f_ad, false]);
                    self.nbr.push([t, n_ad, u]);
                    self.replace_nbr(n_ad, u, u1);
                    self.nbr[t] = [u1, t1, n_ca];
                    self.nbr[t1][0] = u;
                    self.vtri[d] = u;
                    stack.extend([(u, 2), (u1, 1)]);
                } else {
                    self.nbr[t] = [NONE, t1, n_ca];
                }
                stack.extend([(t, 2), (t1, 1)]);
            }
            Located::Vertex(_) => unreachable!(),
        }
        self.legalize(stack);
        i
    }

    /// Flips edges that are not locally Delaunay, starting from the given (triangle, edge)
    /// slots; constrained edges are never flipped.
    fn legalize(&mut self, mut stack: Vec<(usize, usize)>) {
        while let Some((t, k)) = stack.pop() {
            if self.fixed[t][k] {
                continue;
            }
            let u = self.nbr[t][k];
            if u == NONE {
                continue;
            }
            let (a, b, c) = (self.tris[t][k], self.tris[t][(k + 1) % 3], self.opp(t, k));
            let Some(j) = self.edge_index(u, b, a) else { continue };
            let d = self.tris[u][(j + 2) % 3];
            if incircle(self.pts[a], self.pts[b], self.pts[c], self.pts[d]) > 0.0 {
                let (t2, u2) = self.flip(t, k);
                // the edges now opposite the new diagonal's ends
                for (tt, x, y) in [(t2, a, d), (u2, d, b)] {
                    if let Some(e) = self.edge_index(tt, x, y) {
                        stack.push((tt, e));
                    }
                }
            }
        }
    }

    /// Flips the edge k of t (shared with its neighbour); returns the two triangles, the first
    /// holding the old edge's start a: (c, a, d) and (d, b, c).
    fn flip(&mut self, t: usize, k: usize) -> (usize, usize) {
        let u = self.nbr[t][k];
        let (a, b, c) = (self.tris[t][k], self.tris[t][(k + 1) % 3], self.opp(t, k));
        let j = self.edge_index(u, b, a).expect("twin edge");
        let d = self.tris[u][(j + 2) % 3];
        let n_bc = self.nbr[t][(k + 1) % 3];
        let n_ca = self.nbr[t][(k + 2) % 3];
        let n_ad = self.nbr[u][(j + 1) % 3];
        let n_db = self.nbr[u][(j + 2) % 3];
        let f_bc = self.fixed[t][(k + 1) % 3];
        let f_ca = self.fixed[t][(k + 2) % 3];
        let f_ad = self.fixed[u][(j + 1) % 3];
        let f_db = self.fixed[u][(j + 2) % 3];
        self.tris[t] = [c, a, d];
        self.nbr[t] = [n_ca, n_ad, u];
        self.fixed[t] = [f_ca, f_ad, false];
        self.tris[u] = [d, b, c];
        self.nbr[u] = [n_db, n_bc, t];
        self.fixed[u] = [f_db, f_bc, false];
        self.replace_nbr(n_ad, u, t);
        self.replace_nbr(n_bc, t, u);
        self.vtri[a] = t;
        self.vtri[c] = t;
        self.vtri[d] = t;
        self.vtri[b] = u;
        (t, u)
    }

    /// The triangles around vertex v.
    fn around(&self, v: usize) -> Vec<usize> {
        let start = self.vtri[v];
        if start == NONE {
            return vec![];
        }
        let mut out = vec![];
        let mut t = start;
        // counter-clockwise: across the edge (v, next)
        loop {
            out.push(t);
            let k = (0..3).find(|&k| self.tris[t][k] == v).unwrap();
            let n = self.nbr[t][(k + 2) % 3]; // edge (prev, v)
            if n == NONE || n == start || out.len() > self.tris.len() {
                if n == NONE {
                    // open fan (on the super-triangle hull): walk the other way too
                    let mut t2 = start;
                    loop {
                        let k = (0..3).find(|&k| self.tris[t2][k] == v).unwrap();
                        let n2 = self.nbr[t2][k];
                        if n2 == NONE || out.contains(&n2) {
                            break;
                        }
                        out.push(n2);
                        t2 = n2;
                    }
                }
                break;
            }
            t = n;
        }
        out
    }

    /// The triangle and slot of the edge x → y, if the edge exists.
    fn find_edge(&self, x: usize, y: usize) -> Option<(usize, usize)> {
        for t in self.around(x) {
            if let Some(k) = self.edge_index(t, x, y) {
                return Some((t, k));
            }
        }
        None
    }

    fn mark_fixed(&mut self, x: usize, y: usize) {
        if let Some((t, k)) = self.find_edge(x, y) {
            self.fixed[t][k] = true;
        }
        if let Some((t, k)) = self.find_edge(y, x) {
            self.fixed[t][k] = true;
        }
    }

    /// Forces the segment between points a and b (indices among `points()`) into the
    /// triangulation; points lying on it split it.
    pub fn add_constraint(&mut self, a: usize, b: usize) {
        self.insert_segment(a + 3, b + 3);
    }

    fn insert_segment(&mut self, a: usize, b: usize) {
        let mut work = vec![(a, b)];
        let mut guard = 0;
        while let Some((a, b)) = work.pop() {
            guard += 1;
            if a == b || guard > 100_000 {
                continue;
            }
            if self.find_edge(a, b).is_some() || self.find_edge(b, a).is_some() {
                self.mark_fixed(a, b);
                continue;
            }
            let (pa, pb) = (self.pts[a], self.pts[b]);
            // the triangle around a that the segment leaves a through
            let mut crossing: Vec<(usize, usize)> = vec![];
            let mut split_at = None;
            let mut start = None;
            for t in self.around(a) {
                let k = (0..3).find(|&k| self.tris[t][k] == a).unwrap();
                let (x, y) = (self.tris[t][(k + 1) % 3], self.tris[t][(k + 2) % 3]);
                let ox = orient2d(pa, pb, self.pts[x]);
                let oy = orient2d(pa, pb, self.pts[y]);
                if ox == 0.0 && (self.pts[x] - pa).dot(pb - pa) > 0.0 {
                    split_at = Some(x);
                    break;
                }
                if oy == 0.0 && (self.pts[y] - pa).dot(pb - pa) > 0.0 {
                    split_at = Some(y);
                    break;
                }
                if ox < 0.0 && oy > 0.0 {
                    start = Some((t, (k + 1) % 3));
                    break;
                }
            }
            if let Some(v) = split_at {
                work.push((v, b));
                work.push((a, v));
                continue;
            }
            let Some((mut t, mut k)) = start else { continue };
            // walk to b collecting crossed edges
            let mut cross_fixed = None;
            loop {
                let (x, y) = (self.tris[t][k], self.tris[t][(k + 1) % 3]);
                if self.fixed[t][k] {
                    // another constraint crosses this one: meet at their intersection
                    cross_fixed = Some((x, y));
                    break;
                }
                crossing.push((x, y));
                let u = self.nbr[t][k];
                if u == NONE {
                    break;
                }
                let j = self.edge_index(u, y, x).unwrap();
                let w = self.tris[u][(j + 2) % 3];
                if w == b {
                    break;
                }
                let ow = orient2d(pa, pb, self.pts[w]);
                if ow == 0.0 {
                    split_at = Some(w);
                    break;
                }
                // leave through (x, w) at slot j+1 or (w, y) at slot j+2: the edge whose ends
                // lie on opposite sides of the segment
                let ox = orient2d(pa, pb, self.pts[x]);
                t = u;
                k = if (ow > 0.0) == (ox > 0.0) { (j + 2) % 3 } else { (j + 1) % 3 };
            }
            if let Some(v) = split_at {
                work.push((v, b));
                work.push((a, v));
                continue;
            }
            if let Some((x, y)) = cross_fixed {
                let (px, py) = (self.pts[x], self.pts[y]);
                let d1 = pb - pa;
                let d2 = py - px;
                let den = cross2(d1, d2);
                if den == 0.0 {
                    continue;
                }
                let s = cross2(px - pa, d2) / den;
                let p = pa + d1 * s.clamp(0.0, 1.0);
                let v = self.insert_raw(p);
                if v == a || v == b {
                    continue;
                }
                // keep both constraints whole through the new point
                work.push((x, v));
                work.push((v, y));
                work.push((v, b));
                work.push((a, v));
                continue;
            }
            // Sloan: flip crossing edges away
            let mut queue: std::collections::VecDeque<(usize, usize)> = crossing.into_iter().collect();
            let mut new_edges: Vec<(usize, usize)> = vec![];
            let mut spins = 0;
            while let Some((x, y)) = queue.pop_front() {
                spins += 1;
                if spins > 1_000_000 {
                    break;
                }
                let Some((t, k)) = self.find_edge(x, y) else { continue };
                let u = self.nbr[t][k];
                if u == NONE {
                    continue;
                }
                let c = self.opp(t, k);
                let j = self.edge_index(u, y, x).unwrap();
                let d = self.tris[u][(j + 2) % 3];
                // the quad x, d, y, c must be strictly convex for the flip
                let convex = orient2d(self.pts[c], self.pts[x], self.pts[d]) > 0.0 && orient2d(self.pts[d], self.pts[y], self.pts[c]) > 0.0;
                if !convex {
                    queue.push_back((x, y));
                    continue;
                }
                self.flip(t, k);
                let (pc, pd) = (self.pts[c], self.pts[d]);
                let o1 = orient2d(pa, pb, pc);
                let o2 = orient2d(pa, pb, pd);
                let crosses = ((o1 > 0.0 && o2 < 0.0) || (o1 < 0.0 && o2 > 0.0)) && {
                    let o3 = orient2d(pc, pd, pa);
                    let o4 = orient2d(pc, pd, pb);
                    (o3 > 0.0 && o4 < 0.0) || (o3 < 0.0 && o4 > 0.0)
                };
                if crosses {
                    queue.push_back((c, d));
                } else {
                    new_edges.push((c, d));
                }
            }
            self.mark_fixed(a, b);
            // restore the Delaunay property around the new edges
            self.restore(new_edges);
        }
    }

    /// Flips every unconstrained edge that is not locally Delaunay, starting from the given
    /// edges and spreading to the outer edges of each flipped quad.
    fn restore(&mut self, edges: Vec<(usize, usize)>) {
        let mut stack = edges;
        let mut guard = 0usize;
        while let Some((x, y)) = stack.pop() {
            guard += 1;
            if guard > 10_000_000 {
                break;
            }
            let Some((t, k)) = self.find_edge(x, y) else { continue };
            if self.fixed[t][k] {
                continue;
            }
            let u = self.nbr[t][k];
            if u == NONE {
                continue;
            }
            let c = self.opp(t, k);
            let Some(j) = self.edge_index(u, y, x) else { continue };
            let d = self.tris[u][(j + 2) % 3];
            if incircle(self.pts[x], self.pts[y], self.pts[c], self.pts[d]) > 0.0 {
                self.flip(t, k);
                stack.extend([(c, x), (x, d), (d, y), (y, c)]);
            }
        }
    }

    /// Marks triangles by how many constraints separate them from the outside (the super
    /// triangle). Inside the constraint loops: odd depth.
    pub fn classify(&mut self) {
        let n = self.tris.len();
        self.depth = vec![u32::MAX; n];
        let mut frontier: Vec<usize> = (0..n).filter(|&t| self.tris[t].iter().any(|&v| v < 3)).collect();
        for &t in &frontier {
            self.depth[t] = 0;
        }
        let mut level = 0;
        while !frontier.is_empty() {
            let mut next = vec![];
            let mut stack = frontier.clone();
            while let Some(t) = stack.pop() {
                for k in 0..3 {
                    let u = self.nbr[t][k];
                    if u == NONE || self.depth[u] != u32::MAX {
                        continue;
                    }
                    if self.fixed[t][k] {
                        next.push(u);
                    } else {
                        self.depth[u] = level;
                        stack.push(u);
                    }
                }
            }
            level += 1;
            next.retain(|&u| self.depth[u] == u32::MAX);
            next.sort_unstable();
            next.dedup();
            for &u in &next {
                self.depth[u] = level;
            }
            frontier = next;
        }
    }

    fn is_inside(&self, t: usize) -> bool {
        self.depth.get(t).is_some_and(|d| d % 2 == 1 && *d != u32::MAX)
    }

    /// Triangles inside the constraint loops (after `classify`), as indices into `points()`.
    pub fn inside_triangles(&self) -> Vec<[usize; 3]> {
        (0..self.tris.len()).filter(|&t| self.is_inside(t)).map(|t| self.tris[t].map(|v| v - 3)).collect()
    }

    /// Every triangle not touching the super triangle (the Delaunay triangulation of the
    /// convex hull), as indices into `points()`.
    pub fn hull_triangles(&self) -> Vec<[usize; 3]> {
        self.tris.iter().filter(|t| t.iter().all(|&v| v >= 3)).map(|t| t.map(|v| v - 3)).collect()
    }

    /// Constrained edges (as index pairs into `points()`, each once).
    pub fn constraints(&self) -> Vec<(usize, usize)> {
        let mut out = vec![];
        for t in 0..self.tris.len() {
            for k in 0..3 {
                if self.fixed[t][k] {
                    let (a, b) = (self.tris[t][k], self.tris[t][(k + 1) % 3]);
                    if a < b || self.nbr[t][k] == NONE {
                        out.push((a - 3, b - 3));
                    }
                }
            }
        }
        out.sort();
        out.dedup();
        out
    }

    /// Refines the inside triangles until every angle is at least `min_angle` degrees (capped
    /// at 30° for termination) and every area at most `max_area`, inserting at most
    /// `max_points` new points.
    pub fn refine(&mut self, min_angle: f64, max_area: f64, max_points: usize) {
        let min_angle = min_angle.clamp(0.0, 30.0).to_radians();
        let mut added = 0;
        self.classify();
        // first split segments encroached by existing vertices
        loop {
            let mut split_any = false;
            for (a, b) in self.constraints() {
                if added >= max_points {
                    return;
                }
                if self.segment_encroached(a + 3, b + 3) {
                    self.split_segment(a + 3, b + 3);
                    added += 1;
                    split_any = true;
                }
            }
            if !split_any {
                break;
            }
        }
        self.classify();
        for _round in 0..64 {
            let mut bad: Vec<(f64, usize)> = vec![];
            for t in 0..self.tris.len() {
                if !self.is_inside(t) {
                    continue;
                }
                let [a, b, c] = self.tris[t].map(|v| self.pts[v]);
                let area = cross2(b - a, c - a).abs() * 0.5;
                let ang = min_angle_of(a, b, c);
                if ang < min_angle - 1e-12 || area > max_area {
                    bad.push((-(area / (1.0 + ang)), t));
                }
            }
            if bad.is_empty() || added >= max_points {
                break;
            }
            bad.sort_by(|x, y| x.0.partial_cmp(&y.0).unwrap());
            let snapshot: Vec<[usize; 3]> = bad.iter().map(|x| self.tris[x.1]).collect();
            for tri in snapshot {
                if added >= max_points {
                    break;
                }
                // skip triangles already changed by earlier insertions this round
                if self.find_tri(tri).is_none() {
                    continue;
                }
                let [pa, pb, pc] = tri.map(|v| self.pts[v]);
                let Some(cc) = circumcenter(pa, pb, pc) else { continue };
                // encroached segments take priority
                let mut enc = None;
                for (a, b) in self.constraints() {
                    let (p, q) = (self.pts[a + 3], self.pts[b + 3]);
                    if (cc - (p + q) * 0.5).length() < (p - q).length() * 0.5 {
                        enc = Some((a + 3, b + 3));
                        break;
                    }
                }
                if let Some((a, b)) = enc {
                    self.split_segment(a, b);
                    added += 1;
                } else {
                    // only insert centres that land inside the domain
                    match self.locate(cc) {
                        Located::Inside(u) | Located::OnEdge(u, _) => {
                            if !self.is_inside(u) {
                                continue;
                            }
                        }
                        Located::Vertex(_) => continue,
                    }
                    self.insert_raw(cc);
                    added += 1;
                }
                self.classify();
            }
        }
        self.classify();
    }

    fn find_tri(&self, tri: [usize; 3]) -> Option<usize> {
        for t in self.around(tri[0]) {
            let r = self.tris[t];
            if (0..3).any(|s| r[s] == tri[0] && r[(s + 1) % 3] == tri[1] && r[(s + 2) % 3] == tri[2]) {
                return Some(t);
            }
        }
        None
    }

    fn segment_encroached(&self, a: usize, b: usize) -> bool {
        let (p, q) = (self.pts[a], self.pts[b]);
        let m = (p + q) * 0.5;
        let r = (p - q).length() * 0.5;
        // the vertices opposite the segment in its two triangles
        for (x, y) in [(a, b), (b, a)] {
            if let Some((t, k)) = self.find_edge(x, y) {
                let o = self.opp(t, k);
                if o >= 3 && (self.pts[o] - m).length() < r * (1.0 - 1e-12) {
                    return true;
                }
            }
        }
        false
    }

    fn split_segment(&mut self, a: usize, b: usize) {
        let m = (self.pts[a] + self.pts[b]) * 0.5;
        // the midpoint lies on the constrained edge: insertion splits it and keeps both halves
        // constrained
        self.insert_raw(m);
    }

    /// Checks the internal structure (for tests): neighbours are mutual, triangles are
    /// counter-clockwise, constrained flags agree on both sides, and every unconstrained edge
    /// is locally Delaunay.
    pub fn check(&self) -> Result<(), String> {
        for t in 0..self.tris.len() {
            let [a, b, c] = self.tris[t].map(|v| self.pts[v]);
            if orient2d(a, b, c) <= 0.0 {
                return Err(format!("triangle {} not counter-clockwise", t));
            }
            for k in 0..3 {
                let u = self.nbr[t][k];
                if u == NONE {
                    continue;
                }
                let (x, y) = (self.tris[t][k], self.tris[t][(k + 1) % 3]);
                let Some(j) = self.edge_index(u, y, x) else { return Err(format!("neighbour of {} across {} lacks the edge", t, k)) };
                if self.nbr[u][j] != t {
                    return Err(format!("neighbours {} and {} disagree", t, u));
                }
                if self.fixed[u][j] != self.fixed[t][k] {
                    return Err(format!("constraint flags of {} and {} disagree", t, u));
                }
                if !self.fixed[t][k] {
                    let d = self.tris[u][(j + 2) % 3];
                    if incircle(self.pts[x], self.pts[y], self.pts[self.opp(t, k)], self.pts[d]) > 0.0 {
                        return Err(format!("edge {}–{} is not Delaunay", x, y));
                    }
                }
            }
        }
        Ok(())
    }
}

/// The smallest interior angle of a triangle (radians).
pub fn min_angle_of(a: V2, b: V2, c: V2) -> f64 {
    let ang = |p: V2, q: V2, r: V2| {
        let (u, v) = (q - p, r - p);
        cross2(u, v).abs().atan2(u.dot(v))
    };
    ang(a, b, c).min(ang(b, c, a)).min(ang(c, a, b))
}

/// The centre of the circle through three points.
pub fn circumcenter(a: V2, b: V2, c: V2) -> Option<V2> {
    let (b, c) = (b - a, c - a);
    let d = 2.0 * cross2(b, c);
    if d.abs() < 1e-300 {
        return None;
    }
    let (bb, cc) = (b.length_squared(), c.length_squared());
    Some(a + V2::new(c.y * bb - b.y * cc, b.x * cc - c.x * bb) / d)
}

/// The Delaunay triangulation of a point set (indices into `pts`).
pub fn delaunay(pts: &[V2]) -> Vec<[usize; 3]> {
    Cdt::build(pts, &[]).hull_triangles()
}

/// A triangulated region: points (the boundary's first, then any added) and triangles.
#[derive(Clone, Debug, Default)]
pub struct Mesh2 {
    pub points: Vec<V2>,
    pub tris: Vec<[usize; 3]>,
}

impl Mesh2 {
    pub fn area(&self) -> f64 {
        self.tris.iter().map(|t| cross2(self.points[t[1]] - self.points[t[0]], self.points[t[2]] - self.points[t[0]]) * 0.5).sum()
    }

    pub fn min_angle(&self) -> f64 {
        self.tris.iter().map(|t| min_angle_of(self.points[t[0]], self.points[t[1]], self.points[t[2]])).fold(std::f64::consts::PI, f64::min)
    }
}

/// The constrained Delaunay triangulation of a region with holes (any orientation). Point
/// indices follow the input: outer first, then each hole in order.
pub fn triangulate_region(outer: &[V2], holes: &[Vec<V2>]) -> Mesh2 {
    let mut pts: Vec<V2> = outer.to_vec();
    let mut segs = vec![];
    let mut add_loop = |lp: &[V2], pts: &mut Vec<V2>| {
        let base = pts.len();
        pts.extend_from_slice(lp);
        for k in 0..lp.len() {
            segs.push((base + k, base + (k + 1) % lp.len()));
        }
    };
    pts.clear();
    add_loop(outer, &mut pts);
    for h in holes {
        add_loop(h, &mut pts);
    }
    let mut cdt = Cdt::build(&pts, &segs);
    cdt.classify();
    Mesh2 { points: cdt.points().to_vec(), tris: cdt.inside_triangles() }
}

/// A quality mesh of a region: constrained Delaunay plus refinement to `min_angle` degrees
/// and `max_area`.
pub fn quality_mesh(outer: &[V2], holes: &[Vec<V2>], min_angle: f64, max_area: f64, max_points: usize) -> Mesh2 {
    let mut pts: Vec<V2> = vec![];
    let mut segs = vec![];
    for lp in std::iter::once(outer).chain(holes.iter().map(|h| h.as_slice())) {
        let base = pts.len();
        pts.extend_from_slice(lp);
        for k in 0..lp.len() {
            segs.push((base + k, base + (k + 1) % lp.len()));
        }
    }
    let mut cdt = Cdt::build(&pts, &segs);
    cdt.refine(min_angle, max_area, max_points);
    Mesh2 { points: cdt.points().to_vec(), tris: cdt.inside_triangles() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rnd_points(n: usize, seed: u64) -> Vec<V2> {
        let mut s = seed;
        (0..n)
            .map(|_| {
                s ^= s << 13;
                s ^= s >> 7;
                s ^= s << 17;
                let x = (s % 100_000) as f64 / 1000.0;
                s ^= s << 13;
                s ^= s >> 7;
                s ^= s << 17;
                let y = (s % 100_000) as f64 / 1000.0;
                V2::new(x, y)
            })
            .collect()
    }

    #[test]
    fn delaunay_of_random_points() {
        let pts = rnd_points(500, 7);
        let cdt = Cdt::build(&pts, &[]);
        cdt.check().unwrap();
        let tris = cdt.hull_triangles();
        // the triangles tile the convex hull
        let hull: Vec<V2> = super::super::hull::hull2(&pts).into_iter().map(|i| pts[i]).collect();
        let area: f64 = tris.iter().map(|t| cross2(pts[t[1]] - pts[t[0]], pts[t[2]] - pts[t[0]]) * 0.5).sum();
        assert!((area - polygon_area2(&hull)).abs() < 1e-6 * area, "{} {}", area, polygon_area2(&hull));
        // empty circumcircles
        for t in tris.iter().step_by(7) {
            for p in pts.iter().step_by(11) {
                assert!(incircle(pts[t[0]], pts[t[1]], pts[t[2]], *p) <= 0.0);
            }
        }
    }

    #[test]
    fn degenerate_grids_and_duplicates() {
        // a regular grid: maximal cocircularity and collinearity
        let mut pts = vec![];
        for i in 0..20 {
            for j in 0..20 {
                pts.push(V2::new(i as f64, j as f64));
            }
        }
        pts.push(V2::new(3.0, 4.0)); // duplicate
        let cdt = Cdt::build(&pts, &[]);
        cdt.check().unwrap();
        assert_eq!(cdt.hull_triangles().len(), 2 * 19 * 19);
    }

    #[test]
    fn constraints_are_present() {
        let pts = rnd_points(300, 99);
        let mut all = pts.clone();
        all.push(V2::new(0.0, 0.0));
        all.push(V2::new(100.0, 100.0));
        all.push(V2::new(0.0, 100.0));
        all.push(V2::new(100.0, 0.0));
        let n = all.len();
        let cdt = Cdt::build(&all, &[(n - 4, n - 3), (n - 2, n - 1)]);
        cdt.check().unwrap();
        // the two crossing diagonals cannot both be edges: the second is split where they meet?
        // no: constraints are not intersected; but each must appear as a chain of edges
        let cons = cdt.constraints();
        assert!(!cons.is_empty());
        let has_chain = |a: usize, b: usize| {
            // walk constrained edges from a towards b
            let mut cur = a;
            let mut seen = 0;
            while cur != b && seen < 1000 {
                seen += 1;
                let dir = cdt.points()[b] - cdt.points()[cur];
                let next = cons.iter().filter_map(|&(x, y)| if x == cur { Some(y) } else if y == cur { Some(x) } else { None }).find(|&o| (cdt.points()[o] - cdt.points()[cur]).dot(dir) > 0.0 && cross2(cdt.points()[o] - cdt.points()[cur], dir).abs() < 1e-9 * dir.length_squared());
                match next {
                    Some(o) => cur = o,
                    None => return false,
                }
            }
            cur == b
        };
        assert!(has_chain(n - 4, n - 3));
    }

    #[test]
    fn regions_with_holes() {
        let outer: Vec<V2> = vec![V2::new(0.0, 0.0), V2::new(10.0, 0.0), V2::new(10.0, 10.0), V2::new(0.0, 10.0)];
        let hole: Vec<V2> = vec![V2::new(3.0, 3.0), V2::new(3.0, 7.0), V2::new(7.0, 7.0), V2::new(7.0, 3.0)];
        let island: Vec<V2> = vec![V2::new(4.0, 4.0), V2::new(6.0, 4.0), V2::new(6.0, 6.0), V2::new(4.0, 6.0)];
        let m = triangulate_region(&outer, std::slice::from_ref(&hole));
        assert!((m.area() - 84.0).abs() < 1e-9, "{}", m.area());
        assert_eq!(m.tris.len(), 8);
        // a hole with an island inside: depth 2 is outside, depth 3 inside again
        let mut pts = outer.clone();
        pts.extend(&hole);
        pts.extend(&island);
        let segs: Vec<(usize, usize)> = (0..3).flat_map(|l| (0..4).map(move |k| (l * 4 + k, l * 4 + (k + 1) % 4))).collect();
        let mut cdt = Cdt::build(&pts, &segs);
        cdt.classify();
        let area: f64 = cdt.inside_triangles().iter().map(|t| cross2(pts[t[1]] - pts[t[0]], pts[t[2]] - pts[t[0]]) * 0.5).sum();
        assert!((area - 88.0).abs() < 1e-9, "{}", area);
        // a concave comb
        let comb: Vec<V2> = vec![V2::new(0.0, 0.0), V2::new(5.0, 0.0), V2::new(5.0, 5.0), V2::new(4.0, 5.0), V2::new(4.0, 1.0), V2::new(3.0, 1.0), V2::new(3.0, 5.0), V2::new(2.0, 5.0), V2::new(2.0, 1.0), V2::new(1.0, 1.0), V2::new(1.0, 5.0), V2::new(0.0, 5.0)];
        let m = triangulate_region(&comb, &[]);
        assert!((m.area() - polygon_area2(&comb)).abs() < 1e-9);
        assert_eq!(m.tris.len(), comb.len() - 2);
    }

    #[test]
    fn refinement_improves_quality() {
        let outer: Vec<V2> = vec![V2::new(0.0, 0.0), V2::new(20.0, 0.0), V2::new(20.0, 1.0), V2::new(0.0, 1.0)];
        let raw = triangulate_region(&outer, &[]);
        assert!(raw.min_angle().to_degrees() < 5.0);
        let q = quality_mesh(&outer, &[], 25.0, 0.5, 5000);
        assert!((q.area() - 20.0).abs() < 1e-9);
        assert!(q.min_angle().to_degrees() > 20.0, "{}", q.min_angle().to_degrees());
        assert!(q.tris.iter().all(|t| cross2(q.points[t[1]] - q.points[t[0]], q.points[t[2]] - q.points[t[0]]) * 0.5 <= 0.5 + 1e-9));
        let disc: Vec<V2> = (0..40).map(|i| V2::from_angle(i as f64 / 40.0 * std::f64::consts::TAU) * 5.0).collect();
        let hole: Vec<V2> = (0..12).map(|i| V2::from_angle(i as f64 / 12.0 * std::f64::consts::TAU) * 1.0).collect();
        let q = quality_mesh(&disc, std::slice::from_ref(&hole), 28.0, 1.0, 5000);
        let want = polygon_area2(&disc) - polygon_area2(&hole);
        assert!((q.area() - want).abs() < 1e-9, "{} {}", q.area(), want);
        assert!(q.min_angle().to_degrees() > 20.0, "{}", q.min_angle().to_degrees());
    }
}
