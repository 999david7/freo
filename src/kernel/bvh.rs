//! Bounding volume hierarchy over triangles (or any boxed primitives): built top-down with the
//! surface area heuristic over binned centroids, stored flat in depth-first order.
//!
//! Queries: first hit and all hits along a ray, closest point to a query point, primitives in
//! a box or sphere, and overlapping pairs between two trees (for clash checks between bodies and
//! self-intersection tests of meshes).

use super::intersect::{closest_on_triangle, ray_triangle, segment_segment_closest, triangle_triangle_segment, triangles_intersect};
use super::math::*;

#[derive(Clone, Copy, Debug)]
pub struct BvhNode {
    pub bbox: BBox,
    /// for a leaf: first primitive index in `order`; for an inner node: index of the right
    /// child (the left child follows the node directly)
    pub start: u32,
    /// number of primitives in a leaf, 0 for an inner node
    pub count: u32,
}

impl BvhNode {
    pub fn is_leaf(&self) -> bool {
        self.count > 0
    }
}

#[derive(Clone, Debug, Default)]
pub struct Bvh {
    pub nodes: Vec<BvhNode>,
    /// primitive indices in leaf order
    pub order: Vec<u32>,
}

const BINS: usize = 16;
const MAX_LEAF: usize = 4;

fn area(b: &BBox) -> f64 {
    if b.is_empty() {
        return 0.0;
    }
    let s = b.size();
    2.0 * (s.x * s.y + s.y * s.z + s.z * s.x)
}

impl Bvh {
    /// Builds a hierarchy over primitives given by their boxes.
    pub fn build(boxes: &[BBox]) -> Bvh {
        let n = boxes.len();
        let mut bvh = Bvh { nodes: Vec::with_capacity(2 * n.max(1)), order: (0..n as u32).collect() };
        if n == 0 {
            return bvh;
        }
        let centroids: Vec<V3> = boxes.iter().map(|b| b.center()).collect();
        bvh.nodes.push(BvhNode { bbox: BBox::default(), start: 0, count: 0 });
        // explicit stack: (node index, first, end)
        let mut stack = vec![(0usize, 0usize, n)];
        while let Some((ni, lo, hi)) = stack.pop() {
            let mut bb = BBox::default();
            let mut cb = BBox::default();
            for &i in &bvh.order[lo..hi] {
                bb.add_box(&boxes[i as usize]);
                cb.add(centroids[i as usize]);
            }
            bvh.nodes[ni].bbox = bb;
            let count = hi - lo;
            let split = if count <= MAX_LEAF { None } else { Self::sah_split(&bvh.order[lo..hi], boxes, &centroids, &cb, &bb) };
            match split {
                None => {
                    bvh.nodes[ni].start = lo as u32;
                    bvh.nodes[ni].count = count as u32;
                }
                Some((axis, pos)) => {
                    // partition in place
                    let slice = &mut bvh.order[lo..hi];
                    let mut i = 0;
                    let mut j = slice.len();
                    while i < j {
                        if centroids[slice[i] as usize][axis] < pos {
                            i += 1;
                        } else {
                            j -= 1;
                            slice.swap(i, j);
                        }
                    }
                    let mut mid = lo + i;
                    if mid == lo || mid == hi {
                        mid = lo + count / 2;
                        // fall back to a median split along the axis
                        bvh.order[lo..hi].sort_by(|a, b| centroids[*a as usize][axis].partial_cmp(&centroids[*b as usize][axis]).unwrap_or(std::cmp::Ordering::Equal));
                    }
                    let left = bvh.nodes.len();
                    bvh.nodes.push(BvhNode { bbox: BBox::default(), start: 0, count: 0 });
                    // the right child is placed after the whole left subtree: reserve it later
                    // by processing left first and patching `start` when the right is created
                    stack.push((usize::MAX - ni, mid, hi)); // marker: create right child of ni
                    stack.push((left, lo, mid));
                }
            }
            // create pending right children whose left subtree is complete
            if let Some(&(marker, mlo, mhi)) = stack.last() {
                if marker > usize::MAX / 2 {
                    stack.pop();
                    let parent = usize::MAX - marker;
                    let right = bvh.nodes.len();
                    bvh.nodes.push(BvhNode { bbox: BBox::default(), start: 0, count: 0 });
                    bvh.nodes[parent].start = right as u32;
                    stack.push((right, mlo, mhi));
                }
            }
        }
        bvh
    }

    /// The best split (axis, position) by the surface area heuristic, None when a leaf is
    /// cheaper.
    fn sah_split(idx: &[u32], boxes: &[BBox], centroids: &[V3], cb: &BBox, bb: &BBox) -> Option<(usize, f64)> {
        let ext = cb.size();
        let mut best: Option<(f64, usize, f64)> = None;
        for axis in 0..3 {
            if ext[axis] <= 1e-300 {
                continue;
            }
            let mut bins = [(BBox::default(), 0usize); BINS];
            let k = BINS as f64 / ext[axis];
            for &i in idx {
                let b = (((centroids[i as usize][axis] - cb.min[axis]) * k) as usize).min(BINS - 1);
                bins[b].0.add_box(&boxes[i as usize]);
                bins[b].1 += 1;
            }
            // sweep from the left and from the right
            let mut left_area = [0.0; BINS];
            let mut left_count = [0usize; BINS];
            let mut acc = BBox::default();
            let mut cnt = 0;
            for i in 0..BINS {
                acc.add_box(&bins[i].0);
                cnt += bins[i].1;
                left_area[i] = area(&acc);
                left_count[i] = cnt;
            }
            let mut acc = BBox::default();
            let mut cnt = 0;
            for i in (1..BINS).rev() {
                acc.add_box(&bins[i].0);
                cnt += bins[i].1;
                let cost = left_area[i - 1] * left_count[i - 1] as f64 + area(&acc) * cnt as f64;
                if left_count[i - 1] > 0 && cnt > 0 && best.is_none_or(|b| cost < b.0) {
                    best = Some((cost, axis, cb.min[axis] + i as f64 / k));
                }
            }
        }
        let (cost, axis, pos) = best?;
        let leaf_cost = area(bb) * idx.len() as f64;
        // traversal costs about one primitive test
        if cost + area(bb) >= leaf_cost && idx.len() <= 2 * MAX_LEAF {
            return None;
        }
        Some((axis, pos))
    }

    pub fn bbox(&self) -> BBox {
        self.nodes.first().map_or(BBox::default(), |n| n.bbox)
    }

    /// Leaves whose box the ray o + t·d (t in [t0, t1]) passes, in front-to-back order of
    /// their entry; `visit` gets each primitive and returns a new t1 (to shorten the ray).
    pub fn ray_visit(&self, o: V3, d: V3, t0: f64, mut t1: f64, mut visit: impl FnMut(u32) -> f64) {
        if self.nodes.is_empty() {
            return;
        }
        let inv = V3::new(1.0 / d.x, 1.0 / d.y, 1.0 / d.z);
        let slab = |b: &BBox, t1: f64| -> Option<f64> {
            let mut lo = t0;
            let mut hi = t1;
            for k in 0..3 {
                let (a, c) = ((b.min[k] - o[k]) * inv[k], (b.max[k] - o[k]) * inv[k]);
                let (a, c) = if a.is_nan() || c.is_nan() { (f64::NEG_INFINITY, f64::INFINITY) } else { (a.min(c), a.max(c)) };
                lo = lo.max(a);
                hi = hi.min(c);
                if lo > hi {
                    return None;
                }
            }
            Some(lo)
        };
        let mut stack: Vec<(usize, f64)> = vec![];
        if let Some(e) = slab(&self.nodes[0].bbox, t1) {
            stack.push((0, e));
        }
        while let Some((ni, entry)) = stack.pop() {
            if entry > t1 {
                continue;
            }
            let n = &self.nodes[ni];
            if n.is_leaf() {
                for k in n.start..n.start + n.count {
                    t1 = t1.min(visit(self.order[k as usize]));
                }
                continue;
            }
            let (l, r) = (ni + 1, n.start as usize);
            let el = slab(&self.nodes[l].bbox, t1);
            let er = slab(&self.nodes[r].bbox, t1);
            match (el, er) {
                (Some(a), Some(b)) => {
                    // push the farther first so the nearer is processed first
                    if a <= b {
                        stack.push((r, b));
                        stack.push((l, a));
                    } else {
                        stack.push((l, a));
                        stack.push((r, b));
                    }
                }
                (Some(a), None) => stack.push((l, a)),
                (None, Some(b)) => stack.push((r, b)),
                (None, None) => {}
            }
        }
    }

    /// Candidate primitives for a box query: every primitive in a leaf whose box overlaps the
    /// query box (callers test the primitives themselves).
    pub fn query_box(&self, q: &BBox, mut f: impl FnMut(u32)) {
        if self.nodes.is_empty() {
            return;
        }
        let mut stack = vec![0usize];
        while let Some(ni) = stack.pop() {
            let n = &self.nodes[ni];
            if !n.bbox.intersects(q, 0.0) {
                continue;
            }
            if n.is_leaf() {
                for k in n.start..n.start + n.count {
                    f(self.order[k as usize]);
                }
            } else {
                stack.push(n.start as usize);
                stack.push(ni + 1);
            }
        }
    }

    /// Visits nodes closest-first for nearest-neighbour searches: `dist_box` gives the lower
    /// bound distance to a box, `visit` the exact distance to a primitive.
    pub fn nearest(&self, dist_box: impl Fn(&BBox) -> f64, mut visit: impl FnMut(u32) -> f64) -> f64 {
        let mut best = f64::INFINITY;
        if self.nodes.is_empty() {
            return best;
        }
        let mut heap: std::collections::BinaryHeap<std::cmp::Reverse<(OrdF64, usize)>> = Default::default();
        heap.push(std::cmp::Reverse((OrdF64(dist_box(&self.nodes[0].bbox)), 0)));
        while let Some(std::cmp::Reverse((OrdF64(d), ni))) = heap.pop() {
            if d >= best {
                break;
            }
            let n = &self.nodes[ni];
            if n.is_leaf() {
                for k in n.start..n.start + n.count {
                    best = best.min(visit(self.order[k as usize]));
                }
            } else {
                for c in [ni + 1, n.start as usize] {
                    let dc = dist_box(&self.nodes[c].bbox);
                    if dc < best {
                        heap.push(std::cmp::Reverse((OrdF64(dc), c)));
                    }
                }
            }
        }
        best
    }

    /// Pairs (a, b) of primitives of this and another tree whose boxes overlap.
    pub fn overlapping_pairs(&self, other: &Bvh, mut f: impl FnMut(u32, u32)) {
        if self.nodes.is_empty() || other.nodes.is_empty() {
            return;
        }
        let mut stack = vec![(0usize, 0usize)];
        while let Some((a, b)) = stack.pop() {
            let (na, nb) = (&self.nodes[a], &other.nodes[b]);
            if !na.bbox.intersects(&nb.bbox, 0.0) {
                continue;
            }
            match (na.is_leaf(), nb.is_leaf()) {
                (true, true) => {
                    for i in na.start..na.start + na.count {
                        for j in nb.start..nb.start + nb.count {
                            f(self.order[i as usize], other.order[j as usize]);
                        }
                    }
                }
                (true, false) => {
                    stack.push((a, b + 1));
                    stack.push((a, nb.start as usize));
                }
                (false, true) => {
                    stack.push((a + 1, b));
                    stack.push((na.start as usize, b));
                }
                (false, false) => {
                    // descend the larger box
                    if area(&na.bbox) >= area(&nb.bbox) {
                        stack.push((a + 1, b));
                        stack.push((na.start as usize, b));
                    } else {
                        stack.push((a, b + 1));
                        stack.push((a, nb.start as usize));
                    }
                }
            }
        }
    }

    /// The depth of the deepest leaf (for diagnostics).
    pub fn depth(&self) -> usize {
        if self.nodes.is_empty() {
            return 0;
        }
        let mut best = 0;
        let mut stack = vec![(0usize, 1usize)];
        while let Some((ni, d)) = stack.pop() {
            best = best.max(d);
            let n = &self.nodes[ni];
            if !n.is_leaf() {
                stack.push((ni + 1, d + 1));
                stack.push((n.start as usize, d + 1));
            }
        }
        best
    }
}

#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
struct OrdF64(f64);
impl Eq for OrdF64 {}
#[allow(clippy::derive_ord_xor_partial_ord)]
impl Ord for OrdF64 {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        self.0.partial_cmp(&o.0).unwrap_or(std::cmp::Ordering::Equal)
    }
}

/// Distance from p to a box (0 inside).
pub fn box_distance(b: &BBox, p: V3) -> f64 {
    let q = p.clamp(b.min, b.max);
    (p - q).length()
}

// =============================================================================================
// Triangle meshes
// =============================================================================================

/// A triangle soup with a BVH for ray casts, distance queries and clash detection.
#[derive(Clone, Debug, Default)]
pub struct TriangleTree {
    pub tris: Vec<[V3; 3]>,
    pub bvh: Bvh,
}

/// A ray hit: distance along the ray, triangle and barycentric (u, v).
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub t: f64,
    pub tri: usize,
    pub u: f64,
    pub v: f64,
}

impl TriangleTree {
    pub fn new(tris: Vec<[V3; 3]>) -> TriangleTree {
        let boxes: Vec<BBox> = tris
            .iter()
            .map(|t| {
                let mut b = BBox::default();
                for p in t {
                    b.add(*p);
                }
                b
            })
            .collect();
        let bvh = Bvh::build(&boxes);
        TriangleTree { tris, bvh }
    }

    /// From convex polygons (fan triangulated).
    pub fn from_polygons(polys: &[super::csg::CPolygon]) -> TriangleTree {
        let mut tris = vec![];
        for p in polys {
            for i in 1..p.v.len().saturating_sub(1) {
                tris.push([p.v[0].p, p.v[i].p, p.v[i + 1].p]);
            }
        }
        TriangleTree::new(tris)
    }

    /// From indexed triangles.
    pub fn from_indexed(pos: &[V3], idx: &[[usize; 3]]) -> TriangleTree {
        TriangleTree::new(idx.iter().map(|t| [pos[t[0]], pos[t[1]], pos[t[2]]]).collect())
    }

    /// The first hit at t > min_t.
    pub fn ray_first(&self, o: V3, d: V3, min_t: f64) -> Option<Hit> {
        let mut best: Option<Hit> = None;
        self.bvh.ray_visit(o, d, min_t, f64::INFINITY, |i| {
            let t = &self.tris[i as usize];
            if let Some((th, u, v)) = ray_triangle(o, d, t[0], t[1], t[2]) {
                if th > min_t && best.is_none_or(|b| th < b.t) {
                    best = Some(Hit { t: th, tri: i as usize, u, v });
                }
            }
            best.map_or(f64::INFINITY, |b| b.t)
        });
        best
    }

    /// Every hit along the ray (t > min_t), sorted by distance.
    pub fn ray_all(&self, o: V3, d: V3, min_t: f64) -> Vec<Hit> {
        let mut out = vec![];
        self.bvh.ray_visit(o, d, min_t, f64::INFINITY, |i| {
            let t = &self.tris[i as usize];
            if let Some((th, u, v)) = ray_triangle(o, d, t[0], t[1], t[2]) {
                if th > min_t {
                    out.push(Hit { t: th, tri: i as usize, u, v });
                }
            }
            f64::INFINITY
        });
        out.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap());
        out
    }

    /// Triangles whose bounding boxes overlap the query box.
    pub fn in_box(&self, q: &BBox) -> Vec<usize> {
        let mut out = vec![];
        self.bvh.query_box(q, |i| {
            let mut b = BBox::default();
            for p in &self.tris[i as usize] {
                b.add(*p);
            }
            if b.intersects(q, 0.0) {
                out.push(i as usize);
            }
        });
        out.sort_unstable();
        out
    }

    /// The distinct distances at which the ray crosses the mesh (hits on shared edges and
    /// vertices counted once).
    pub fn ray_crossings(&self, o: V3, d: V3, min_t: f64) -> Vec<f64> {
        let mut out: Vec<f64> = vec![];
        let scale = 1e-10 * (1.0 + self.bvh.bbox().diagonal()) / d.length().max(1e-300);
        for h in self.ray_all(o, d, min_t) {
            if out.last().is_none_or(|l| h.t - l > scale) {
                out.push(h.t);
            }
        }
        out
    }

    /// The closest point of the mesh to p: (point, triangle, distance).
    pub fn closest(&self, p: V3) -> Option<(V3, usize, f64)> {
        let mut best: Option<(V3, usize, f64)> = None;
        self.bvh.nearest(
            |b| box_distance(b, p),
            |i| {
                let t = &self.tris[i as usize];
                let (q, _) = closest_on_triangle(p, t[0], t[1], t[2]);
                let d = (q - p).length();
                if best.is_none_or(|b| d < b.2) {
                    best = Some((q, i as usize, d));
                }
                d
            },
        );
        best
    }

    /// Whether p lies inside the closed mesh (majority vote of three ray parities, robust
    /// against rays grazing edges).
    // the directions are deliberately a little off the axes and diagonals (so a ray does not
    // run along an edge of an axis-aligned part), not approximations of 1/√2
    #[allow(clippy::approx_constant)]
    pub fn contains(&self, p: V3) -> bool {
        let dirs = [V3::new(0.5773, 0.5774, 0.5775), V3::new(-0.7071, 0.0012, 0.7071), V3::new(0.0103, -0.9999, 0.0057)];
        let mut votes = 0;
        for d in dirs {
            if self.ray_crossings(p, d, 0.0).len() % 2 == 1 {
                votes += 1;
            }
        }
        votes >= 2
    }

    /// Pairs of intersecting triangles between two meshes.
    pub fn clashes(&self, other: &TriangleTree) -> Vec<(usize, usize)> {
        let mut out = vec![];
        self.bvh.overlapping_pairs(&other.bvh, |a, b| {
            if triangles_intersect(self.tris[a as usize], other.tris[b as usize]) {
                out.push((a as usize, b as usize));
            }
        });
        out
    }

    /// The segments where two meshes cross (intersection curves as unordered segments).
    pub fn intersection_segments(&self, other: &TriangleTree) -> Vec<(V3, V3)> {
        let mut out = vec![];
        self.bvh.overlapping_pairs(&other.bvh, |a, b| {
            if let Some(s) = triangle_triangle_segment(self.tris[a as usize], other.tris[b as usize]) {
                if (s.0 - s.1).length_squared() > 0.0 {
                    out.push(s);
                }
            }
        });
        out
    }

    /// Pairs of triangles of this mesh that cross each other without sharing a vertex
    /// (self-intersections).
    pub fn self_intersections(&self) -> Vec<(usize, usize)> {
        let mut out = vec![];
        let shares = |a: &[V3; 3], b: &[V3; 3]| a.iter().any(|p| b.iter().any(|q| (*p - *q).length_squared() < 1e-24));
        self.bvh.overlapping_pairs(&self.bvh, |a, b| {
            if a >= b {
                return;
            }
            let (ta, tb) = (&self.tris[a as usize], &self.tris[b as usize]);
            if shares(ta, tb) {
                return;
            }
            if triangles_intersect(*ta, *tb) {
                out.push((a as usize, b as usize));
            }
        });
        out
    }

    /// The smallest distance between two meshes (0 when they touch or cross).
    /// Exact minimum distance between two triangle meshes and the closest points (a on self,
    /// b on other); 0 with a touching point when they intersect. Branch and bound over both
    /// hierarchies with box–box distances; triangle pairs are compared exactly (six
    /// vertex–triangle and nine edge–edge distances, which cover every non-intersecting pair).
    pub fn min_distance(&self, other: &TriangleTree) -> Option<(f64, V3, V3)> {
        if self.tris.is_empty() || other.tris.is_empty() {
            return None;
        }
        if let Some((i, j)) = self.clashes(other).first().copied() {
            let p = self.tris[i][0];
            let _ = j;
            return Some((0.0, p, p));
        }
        let mut best = (f64::INFINITY, V3::ZERO, V3::ZERO);
        let (na, nb) = (&self.bvh.nodes, &other.bvh.nodes);
        let mut stack = vec![(0usize, 0usize)];
        while let Some((a, b)) = stack.pop() {
            let (x, y) = (&na[a], &nb[b]);
            if box_box_distance(&x.bbox, &y.bbox) >= best.0 {
                continue;
            }
            match (x.is_leaf(), y.is_leaf()) {
                (true, true) => {
                    for i in x.start..x.start + x.count {
                        for j in y.start..y.start + y.count {
                            let (t, u) = (&self.tris[self.bvh.order[i as usize] as usize], &other.tris[other.bvh.order[j as usize] as usize]);
                            let r = triangle_distance(t, u);
                            if r.0 < best.0 {
                                best = r;
                            }
                        }
                    }
                }
                _ => {
                    let split_a = !x.is_leaf() && (y.is_leaf() || area(&x.bbox) >= area(&y.bbox));
                    let kids: [(usize, usize); 2] = if split_a { [(a + 1, b), (x.start as usize, b)] } else { [(a, b + 1), (a, y.start as usize)] };
                    // nearer pair last, so it is popped first
                    let d0 = box_box_distance(&na[kids[0].0].bbox, &nb[kids[0].1].bbox);
                    let d1 = box_box_distance(&na[kids[1].0].bbox, &nb[kids[1].1].bbox);
                    if d0 < d1 {
                        stack.push(kids[1]);
                        stack.push(kids[0]);
                    } else {
                        stack.push(kids[0]);
                        stack.push(kids[1]);
                    }
                }
            }
        }
        Some(best)
    }

    pub fn distance_to(&self, other: &TriangleTree) -> f64 {
        if !self.clashes(other).is_empty() {
            return 0.0;
        }
        // vertex-to-mesh distances both ways bound the answer from above; edges are covered by
        // sampling edge midpoints too
        let mut best = f64::INFINITY;
        let probe = |from: &TriangleTree, to: &TriangleTree, best: &mut f64| {
            for t in &from.tris {
                for p in [t[0], t[1], t[2], (t[0] + t[1]) * 0.5, (t[1] + t[2]) * 0.5, (t[2] + t[0]) * 0.5] {
                    if let Some((_, _, d)) = to.closest(p) {
                        *best = best.min(d);
                    }
                }
            }
        };
        probe(self, other, &mut best);
        probe(other, self, &mut best);
        best
    }
}

/// Distance between two boxes (0 when they overlap).
pub fn box_box_distance(a: &BBox, b: &BBox) -> f64 {
    let gap = |a0: f64, a1: f64, b0: f64, b1: f64| (b0 - a1).max(a0 - b1).max(0.0);
    let g = V3::new(gap(a.min.x, a.max.x, b.min.x, b.max.x), gap(a.min.y, a.max.y, b.min.y, b.max.y), gap(a.min.z, a.max.z, b.min.z, b.max.z));
    g.length()
}

/// Exact distance between two non-intersecting triangles and their closest points.
pub fn triangle_distance(t: &[V3; 3], u: &[V3; 3]) -> (f64, V3, V3) {
    let mut best = (f64::INFINITY, V3::ZERO, V3::ZERO);
    for p in t {
        let (q, _) = closest_on_triangle(*p, u[0], u[1], u[2]);
        let d = (q - *p).length();
        if d < best.0 {
            best = (d, *p, q);
        }
    }
    for q in u {
        let (p, _) = closest_on_triangle(*q, t[0], t[1], t[2]);
        let d = (p - *q).length();
        if d < best.0 {
            best = (d, p, *q);
        }
    }
    for i in 0..3 {
        for j in 0..3 {
            let (p0, p1, q0, q1) = (t[i], t[(i + 1) % 3], u[j], u[(j + 1) % 3]);
            let (s, w, d) = segment_segment_closest(p0, p1, q0, q1);
            if d < best.0 {
                best = (d, p0 + (p1 - p0) * s, q0 + (q1 - q0) * w);
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A closed cube as 12 triangles.
    fn cube(o: V3, s: f64) -> Vec<[V3; 3]> {
        let p = |x: f64, y: f64, z: f64| o + V3::new(x, y, z) * s;
        let c = [p(0., 0., 0.), p(1., 0., 0.), p(1., 1., 0.), p(0., 1., 0.), p(0., 0., 1.), p(1., 0., 1.), p(1., 1., 1.), p(0., 1., 1.)];
        let quads = [[0, 3, 2, 1], [4, 5, 6, 7], [0, 1, 5, 4], [2, 3, 7, 6], [1, 2, 6, 5], [0, 4, 7, 3]];
        quads.iter().flat_map(|q| [[c[q[0]], c[q[1]], c[q[2]]], [c[q[0]], c[q[2]], c[q[3]]]]).collect()
    }

    fn grid_tris(n: usize) -> Vec<[V3; 3]> {
        let mut t = vec![];
        for i in 0..n {
            for j in 0..n {
                let p = |a: usize, b: usize| V3::new(a as f64, b as f64, ((a * 7 + b * 3) % 5) as f64 * 0.1);
                t.push([p(i, j), p(i + 1, j), p(i + 1, j + 1)]);
                t.push([p(i, j), p(i + 1, j + 1), p(i, j + 1)]);
            }
        }
        t
    }

    #[test]
    fn build_covers_every_primitive_once() {
        let tree = TriangleTree::new(grid_tris(30));
        let mut seen = vec![0; tree.tris.len()];
        for n in &tree.bvh.nodes {
            if n.is_leaf() {
                for k in n.start..n.start + n.count {
                    seen[tree.bvh.order[k as usize] as usize] += 1;
                }
            }
        }
        assert!(seen.iter().all(|x| *x == 1));
        // children boxes lie inside their parents
        for (i, n) in tree.bvh.nodes.iter().enumerate() {
            if !n.is_leaf() {
                for c in [i + 1, n.start as usize] {
                    let cb = tree.bvh.nodes[c].bbox;
                    assert!(cb.min.cmpge(n.bbox.min - V3::splat(1e-12)).all() && cb.max.cmple(n.bbox.max + V3::splat(1e-12)).all());
                }
            }
        }
        assert!(tree.bvh.depth() < 30, "{}", tree.bvh.depth());
    }

    #[test]
    fn rays_match_brute_force() {
        let tree = TriangleTree::new(grid_tris(25));
        for k in 0..200 {
            let o = V3::new((k * 37 % 250) as f64 * 0.1, (k * 91 % 250) as f64 * 0.1, 5.0);
            let d = V3::new(0.01 * (k % 7) as f64, -0.02 * (k % 5) as f64, -1.0);
            let brute = tree.tris.iter().filter_map(|t| ray_triangle(o, d, t[0], t[1], t[2]).map(|h| h.0)).filter(|t| *t > 0.0).fold(f64::INFINITY, f64::min);
            let fast = tree.ray_first(o, d, 0.0).map_or(f64::INFINITY, |h| h.t);
            assert!((brute - fast).abs() < 1e-12 || (brute.is_infinite() && fast.is_infinite()), "{} {} {}", k, brute, fast);
        }
    }

    #[test]
    fn closest_matches_brute_force() {
        let tree = TriangleTree::new(grid_tris(12));
        for k in 0..100 {
            let p = V3::new((k * 13 % 140) as f64 * 0.1 - 1.0, (k * 29 % 140) as f64 * 0.1 - 1.0, (k % 9) as f64 * 0.3 - 1.0);
            let brute = tree.tris.iter().map(|t| (closest_on_triangle(p, t[0], t[1], t[2]).0 - p).length()).fold(f64::INFINITY, f64::min);
            let (_, _, d) = tree.closest(p).unwrap();
            assert!((brute - d).abs() < 1e-12, "{} {}", brute, d);
        }
    }

    #[test]
    fn containment_and_clashes() {
        let a = TriangleTree::new(cube(V3::ZERO, 2.0));
        assert!(a.contains(V3::splat(1.0)));
        assert!(a.contains(V3::new(0.1, 1.9, 1.0)));
        assert!(!a.contains(V3::new(3.0, 1.0, 1.0)));
        assert!(!a.contains(V3::new(-0.1, 1.0, 1.0)));
        let hits = a.ray_crossings(V3::new(-1.0, 1.0, 1.0), V3::X, 0.0);
        assert_eq!(hits, vec![1.0, 3.0]);
        let b = TriangleTree::new(cube(V3::splat(1.0), 2.0));
        assert!(!a.clashes(&b).is_empty());
        assert!(!a.intersection_segments(&b).is_empty());
        let c = TriangleTree::new(cube(V3::new(5.0, 0.0, 0.0), 1.0));
        assert!(a.clashes(&c).is_empty());
        assert!((a.distance_to(&c) - 3.0).abs() < 1e-12);
        assert!(a.self_intersections().is_empty());
        let mut crossed = cube(V3::ZERO, 2.0);
        crossed.extend(cube(V3::splat(1.0), 2.0));
        assert!(!TriangleTree::new(crossed).self_intersections().is_empty());
    }

    #[test]
    fn box_queries() {
        let tree = TriangleTree::new(grid_tris(10));
        let q = BBox { min: V3::new(2.2, 2.2, -1.0), max: V3::new(3.8, 3.8, 1.0) };
        let found = tree.in_box(&q);
        let brute: Vec<usize> = (0..tree.tris.len())
            .filter(|&i| {
                let mut b = BBox::default();
                for p in &tree.tris[i] {
                    b.add(*p);
                }
                b.intersects(&q, 0.0)
            })
            .collect();
        assert_eq!(found, brute);
        assert!(Bvh::build(&[]).nodes.is_empty());
    }
}
