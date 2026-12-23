//! Planar polygons and polylines: section properties (area, centroid, second moments) of
//! regions with holes, robust point classification by winding number, simplicity and
//! convexity tests, simplification, resampling and smoothing, convex clipping and Minkowski
//! sums, convex decomposition, and the pole of inaccessibility for placing labels.

use super::math::*;
use super::predicates::{orient2d, segments_cross_properly2, segments_intersect2};
use super::triangulate::triangulate;

/// Where a point lies relative to a region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Location {
    Inside,
    Boundary,
    Outside,
}

/// The winding number of the closed polygon around p (exact orientation tests). Points on
/// the boundary return None.
pub fn winding_number(p: V2, poly: &[V2]) -> Option<i32> {
    let n = poly.len();
    let mut w = 0;
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        let o = orient2d(a, b, p);
        if o == 0.0 && p.x >= a.x.min(b.x) && p.x <= a.x.max(b.x) && p.y >= a.y.min(b.y) && p.y <= a.y.max(b.y) {
            return None;
        }
        if a.y <= p.y {
            if b.y > p.y && o > 0.0 {
                w += 1;
            }
        } else if b.y <= p.y && o < 0.0 {
            w -= 1;
        }
    }
    Some(w)
}

/// Classifies p against a polygon (non-zero winding).
pub fn locate(p: V2, poly: &[V2]) -> Location {
    match winding_number(p, poly) {
        None => Location::Boundary,
        Some(0) => Location::Outside,
        Some(_) => Location::Inside,
    }
}

/// Classifies p against a region (outer boundary and holes, any orientation).
pub fn locate_region(p: V2, outer: &[V2], holes: &[Vec<V2>]) -> Location {
    match locate(p, outer) {
        Location::Outside => Location::Outside,
        Location::Boundary => Location::Boundary,
        Location::Inside => {
            for h in holes {
                match locate(p, h) {
                    Location::Inside => return Location::Outside,
                    Location::Boundary => return Location::Boundary,
                    Location::Outside => {}
                }
            }
            Location::Inside
        }
    }
}

pub fn perimeter(poly: &[V2], closed: bool) -> f64 {
    let n = poly.len();
    if n < 2 {
        return 0.0;
    }
    let m = if closed { n } else { n - 1 };
    (0..m).map(|i| (poly[(i + 1) % n] - poly[i]).length()).sum()
}

/// Area, first and second moments of a region about the origin.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SectionProps {
    pub area: f64,
    /// ∫ x dA, ∫ y dA
    pub sx: f64,
    pub sy: f64,
    /// ∫ x² dA, ∫ y² dA, ∫ xy dA
    pub ixx: f64,
    pub iyy: f64,
    pub ixy: f64,
}

impl SectionProps {
    /// Signed properties of one closed polygon (positive for counter-clockwise).
    pub fn of_polygon(poly: &[V2]) -> SectionProps {
        let n = poly.len();
        let mut s = SectionProps::default();
        if n < 3 {
            return s;
        }
        for i in 0..n {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            let c = a.x * b.y - b.x * a.y;
            s.area += c;
            s.sx += (a.x + b.x) * c;
            s.sy += (a.y + b.y) * c;
            s.ixx += (a.x * a.x + a.x * b.x + b.x * b.x) * c;
            s.iyy += (a.y * a.y + a.y * b.y + b.y * b.y) * c;
            s.ixy += (a.x * b.y + 2.0 * a.x * a.y + 2.0 * b.x * b.y + b.x * a.y) * c;
        }
        s.area /= 2.0;
        s.sx /= 6.0;
        s.sy /= 6.0;
        s.ixx /= 12.0;
        s.iyy /= 12.0;
        s.ixy /= 24.0;
        s
    }

    /// Properties of a region: the outer boundary minus its holes, whatever their orientation.
    pub fn of_region(outer: &[V2], holes: &[Vec<V2>]) -> SectionProps {
        let mut s = SectionProps::of_polygon(outer);
        if s.area < 0.0 {
            s = s.scaled(-1.0);
        }
        for h in holes {
            let mut hp = SectionProps::of_polygon(h);
            if hp.area < 0.0 {
                hp = hp.scaled(-1.0);
            }
            s = s.add(&hp.scaled(-1.0));
        }
        s
    }

    fn scaled(&self, k: f64) -> SectionProps {
        SectionProps { area: self.area * k, sx: self.sx * k, sy: self.sy * k, ixx: self.ixx * k, iyy: self.iyy * k, ixy: self.ixy * k }
    }

    fn add(&self, o: &SectionProps) -> SectionProps {
        SectionProps { area: self.area + o.area, sx: self.sx + o.sx, sy: self.sy + o.sy, ixx: self.ixx + o.ixx, iyy: self.iyy + o.iyy, ixy: self.ixy + o.ixy }
    }

    pub fn centroid(&self) -> V2 {
        if self.area.abs() < 1e-300 {
            return V2::ZERO;
        }
        V2::new(self.sx / self.area, self.sy / self.area)
    }

    /// Second moments about the centroid: (∫ x'² dA, ∫ y'² dA, ∫ x'y' dA).
    pub fn central(&self) -> (f64, f64, f64) {
        let c = self.centroid();
        (self.ixx - self.area * c.x * c.x, self.iyy - self.area * c.y * c.y, self.ixy - self.area * c.x * c.y)
    }

    /// Area moments of inertia about the centroidal axes parallel to x and y (I about x uses
    /// y², engineering convention): (Ix, Iy, Ixy).
    pub fn inertia(&self) -> (f64, f64, f64) {
        let (xx, yy, xy) = self.central();
        (yy, xx, xy)
    }

    /// Principal moments (largest first) and the angle of the first principal axis from x.
    pub fn principal(&self) -> (f64, f64, f64) {
        let (ix, iy, ixy) = self.inertia();
        let avg = 0.5 * (ix + iy);
        let r = (0.25 * (ix - iy).powi(2) + ixy * ixy).sqrt();
        let angle = 0.5 * (-2.0 * ixy).atan2(ix - iy);
        (avg + r, avg - r, angle)
    }

    /// Polar moment about the centroid.
    pub fn polar(&self) -> f64 {
        let (ix, iy, _) = self.inertia();
        ix + iy
    }

    /// Radii of gyration about the centroidal x and y axes.
    pub fn gyration(&self) -> (f64, f64) {
        let (ix, iy, _) = self.inertia();
        if self.area.abs() < 1e-300 {
            return (0.0, 0.0);
        }
        ((ix / self.area).abs().sqrt(), (iy / self.area).abs().sqrt())
    }
}

/// Centroid of a closed polygon (the mean of its points when it has no area).
pub fn centroid(poly: &[V2]) -> V2 {
    let s = SectionProps::of_polygon(poly);
    if s.area.abs() < 1e-300 {
        return poly.iter().fold(V2::ZERO, |a, p| a + *p) / poly.len().max(1) as f64;
    }
    s.centroid()
}

/// Whether the closed polygon is convex (collinear points allowed).
pub fn is_convex(poly: &[V2]) -> bool {
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut sign = 0.0;
    for i in 0..n {
        let o = orient2d(poly[i], poly[(i + 1) % n], poly[(i + 2) % n]);
        if o != 0.0 {
            if sign == 0.0 {
                sign = o.signum();
            } else if o.signum() != sign {
                return false;
            }
        }
    }
    // a convex polygon also turns only once
    let mut turn = 0.0;
    for i in 0..n {
        let (a, b, c) = (poly[i], poly[(i + 1) % n], poly[(i + 2) % n]);
        let (d1, d2) = (b - a, c - b);
        if d1.length_squared() > 0.0 && d2.length_squared() > 0.0 {
            turn += cross2(d1, d2).atan2(d1.dot(d2));
        }
    }
    sign != 0.0 && (turn.abs() - std::f64::consts::TAU).abs() < 1e-6
}

/// The pairs of edges of a closed polygon that cross or touch, other than neighbours sharing
/// their common vertex. Edge i runs from poly[i] to poly[i + 1].
pub fn self_intersections(poly: &[V2]) -> Vec<(usize, usize)> {
    let n = poly.len();
    let mut out = vec![];
    if n < 4 {
        return out;
    }
    // sweep in x: edges sorted by their left end, active list pruned by right end
    let mut order: Vec<usize> = (0..n).collect();
    let minx = |i: usize| poly[i].x.min(poly[(i + 1) % n].x);
    let maxx = |i: usize| poly[i].x.max(poly[(i + 1) % n].x);
    order.sort_by(|&a, &b| minx(a).partial_cmp(&minx(b)).unwrap());
    let mut active: Vec<usize> = vec![];
    for &e in &order {
        let x = minx(e);
        active.retain(|&a| maxx(a) >= x);
        for &a in &active {
            let (i, j) = (a.min(e), a.max(e));
            let adjacent = j == i + 1 || (i == 0 && j == n - 1);
            let (p1, p2) = (poly[i], poly[(i + 1) % n]);
            let (q1, q2) = (poly[j], poly[(j + 1) % n]);
            let hit = if adjacent {
                // neighbours share a vertex; they only clash when they overlap collinearly
                let (shared, other_i, other_j) = if j == i + 1 { (p2, p1, q2) } else { (p1, p2, q1) };
                orient2d(other_i, shared, other_j) == 0.0 && (other_i - shared).dot(other_j - shared) > 0.0
            } else {
                segments_intersect2(p1, p2, q1, q2)
            };
            if hit {
                out.push((i, j));
            }
        }
        active.push(e);
    }
    out.sort();
    out
}

/// Whether the closed polygon is simple (no edge crosses or touches another).
pub fn is_simple(poly: &[V2]) -> bool {
    self_intersections(poly).is_empty()
}

/// Whether two closed polygons' boundaries properly cross.
pub fn boundaries_cross(a: &[V2], b: &[V2]) -> bool {
    for i in 0..a.len() {
        for j in 0..b.len() {
            if segments_cross_properly2(a[i], a[(i + 1) % a.len()], b[j], b[(j + 1) % b.len()]) {
                return true;
            }
        }
    }
    false
}

/// Removes repeated points and points on the straight line between their neighbours
/// (within `tol`), for closed or open chains.
pub fn clean(pts: &[V2], closed: bool, tol: f64) -> Vec<V2> {
    let mut out: Vec<V2> = vec![];
    for &p in pts {
        if out.last().is_none_or(|l: &V2| (p - *l).length() > tol) {
            out.push(p);
        }
    }
    if closed && out.len() > 1 && (out[0] - *out.last().unwrap()).length() <= tol {
        out.pop();
    }
    let mut changed = true;
    while changed && out.len() > 2 {
        changed = false;
        let n = out.len();
        let mut keep = vec![true; n];
        let range: Box<dyn Iterator<Item = usize>> = if closed { Box::new(0..n) } else { Box::new(1..n - 1) };
        for i in range {
            let (a, b, c) = (out[(i + n - 1) % n], out[i], out[(i + 1) % n]);
            if !keep[(i + n - 1) % n] {
                continue;
            }
            if dist_point_segment2(b, a, c) <= tol {
                keep[i] = false;
                changed = true;
            }
        }
        out = out.into_iter().zip(keep).filter(|q| q.1).map(|q| q.0).collect();
    }
    out
}

/// Douglas–Peucker simplification of an open polyline: keeps the end points and every point
/// needed to stay within `tol`.
pub fn simplify(pts: &[V2], tol: f64) -> Vec<V2> {
    let n = pts.len();
    if n < 3 {
        return pts.to_vec();
    }
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;
    let mut stack = vec![(0usize, n - 1)];
    while let Some((a, b)) = stack.pop() {
        let mut best = (0.0, 0usize);
        for i in a + 1..b {
            let d = dist_point_segment2(pts[i], pts[a], pts[b]);
            if d > best.0 {
                best = (d, i);
            }
        }
        if best.0 > tol {
            keep[best.1] = true;
            stack.push((a, best.1));
            stack.push((best.1, b));
        }
    }
    pts.iter().zip(keep).filter(|q| q.1).map(|q| *q.0).collect()
}

/// Douglas–Peucker for a closed polygon: split at the two farthest-apart points.
pub fn simplify_closed(pts: &[V2], tol: f64) -> Vec<V2> {
    let n = pts.len();
    if n < 4 {
        return pts.to_vec();
    }
    let far = (1..n).max_by(|&a, &b| (pts[a] - pts[0]).length_squared().partial_cmp(&(pts[b] - pts[0]).length_squared()).unwrap()).unwrap();
    let mut first: Vec<V2> = pts[..=far].to_vec();
    let mut second: Vec<V2> = pts[far..].to_vec();
    second.push(pts[0]);
    first = simplify(&first, tol);
    second = simplify(&second, tol);
    first.pop();
    second.pop();
    first.extend(second);
    first
}

/// Points evenly spaced by arc length along a polyline (n ≥ 2 points, ends included).
pub fn resample(pts: &[V2], n: usize, closed: bool) -> Vec<V2> {
    let mut path = pts.to_vec();
    if closed && !pts.is_empty() {
        path.push(pts[0]);
    }
    let m = path.len();
    if m < 2 || n < 2 {
        return pts.to_vec();
    }
    let mut cum = vec![0.0];
    for w in path.windows(2) {
        cum.push(cum.last().unwrap() + (w[1] - w[0]).length());
    }
    let total = *cum.last().unwrap();
    let count = if closed { n } else { n - 1 };
    let mut out = vec![];
    let mut seg = 0;
    for k in 0..n {
        let s = total * k as f64 / count as f64;
        while seg + 1 < m - 1 && cum[seg + 1] < s {
            seg += 1;
        }
        let l = cum[seg + 1] - cum[seg];
        let f = if l > 0.0 { ((s - cum[seg]) / l).clamp(0.0, 1.0) } else { 0.0 };
        out.push(path[seg] + (path[seg + 1] - path[seg]) * f);
    }
    out
}

/// Chaikin corner cutting, `iterations` times (converges to a quadratic B-spline).
pub fn chaikin(pts: &[V2], closed: bool, iterations: usize) -> Vec<V2> {
    let mut cur = pts.to_vec();
    for _ in 0..iterations {
        let n = cur.len();
        if n < 3 {
            break;
        }
        let mut out = vec![];
        if !closed {
            out.push(cur[0]);
        }
        let m = if closed { n } else { n - 1 };
        for i in 0..m {
            let (a, b) = (cur[i], cur[(i + 1) % n]);
            out.push(a * 0.75 + b * 0.25);
            out.push(a * 0.25 + b * 0.75);
        }
        if !closed {
            out.push(cur[n - 1]);
        }
        cur = out;
    }
    cur
}

/// Clips a polygon against a convex counter-clockwise polygon (Sutherland–Hodgman).
pub fn clip_convex(subject: &[V2], clip: &[V2]) -> Vec<V2> {
    let mut out = subject.to_vec();
    let m = clip.len();
    for i in 0..m {
        if out.is_empty() {
            break;
        }
        let (a, b) = (clip[i], clip[(i + 1) % m]);
        let input = std::mem::take(&mut out);
        let n = input.len();
        let inside = |p: V2| orient2d(a, b, p) >= 0.0;
        for k in 0..n {
            let (p, q) = (input[k], input[(k + 1) % n]);
            let (ip, iq) = (inside(p), inside(q));
            if ip {
                out.push(p);
            }
            if ip != iq {
                let d = q - p;
                let e = b - a;
                let den = cross2(d, e);
                if den.abs() > 1e-300 {
                    let t = cross2(a - p, e) / den;
                    out.push(p + d * t);
                }
            }
        }
    }
    out
}

/// The Minkowski sum of two convex counter-clockwise polygons.
pub fn minkowski_convex(a: &[V2], b: &[V2]) -> Vec<V2> {
    if a.is_empty() || b.is_empty() {
        return vec![];
    }
    // start both at their lowest (then leftmost) point and merge edges by angle
    let start = |p: &[V2]| (0..p.len()).min_by(|&i, &j| p[i].y.partial_cmp(&p[j].y).unwrap().then(p[i].x.partial_cmp(&p[j].x).unwrap())).unwrap();
    let (sa, sb) = (start(a), start(b));
    let (n, m) = (a.len(), b.len());
    let mut out = vec![];
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        out.push(a[(sa + i) % n] + b[(sb + j) % m]);
        let ea = a[(sa + i + 1) % n] - a[(sa + i) % n];
        let eb = b[(sb + j + 1) % m] - b[(sb + j) % m];
        let c = if i >= n {
            -1.0
        } else if j >= m {
            1.0
        } else {
            cross2(ea, eb)
        };
        if c > 0.0 {
            i += 1;
        } else if c < 0.0 {
            j += 1;
        } else {
            i += 1;
            j += 1;
        }
    }
    clean(&out, true, 1e-12)
}

/// Splits a simple polygon with holes into convex pieces (Hertel–Mehlhorn: triangulate, then
/// drop every diagonal whose removal keeps both sides convex).
pub fn convex_decomposition(outer: &[V2], holes: &[Vec<V2>]) -> Vec<Vec<V2>> {
    let mut all: Vec<V2> = outer.to_vec();
    for h in holes {
        all.extend_from_slice(h);
    }
    let tris = triangulate(outer, holes);
    let mut polys: Vec<Vec<usize>> = tris
        .iter()
        .map(|t| {
            let mut v = t.to_vec();
            if orient2d(all[v[0]], all[v[1]], all[v[2]]) < 0.0 {
                v.swap(1, 2);
            }
            v
        })
        .collect();
    let convex_at = |poly: &[usize], all: &[V2]| -> bool {
        let n = poly.len();
        (0..n).all(|i| orient2d(all[poly[i]], all[poly[(i + 1) % n]], all[poly[(i + 2) % n]]) >= 0.0)
    };
    let mut merged = true;
    while merged {
        merged = false;
        'outer: for a in 0..polys.len() {
            for b in a + 1..polys.len() {
                if polys[a].is_empty() || polys[b].is_empty() {
                    continue;
                }
                // a shared diagonal: edge (x, y) in a and (y, x) in b
                let (pa, pb) = (&polys[a], &polys[b]);
                let na = pa.len();
                for i in 0..na {
                    let (x, y) = (pa[i], pa[(i + 1) % na]);
                    let nb = pb.len();
                    if let Some(j) = (0..nb).find(|&j| pb[j] == y && pb[(j + 1) % nb] == x) {
                        // merge: a's vertices from y around to x, then b's from x around to y
                        let mut m: Vec<usize> = (0..na).map(|k| pa[(i + 1 + k) % na]).collect(); // y … x
                        m.extend((1..nb - 1).map(|k| pb[(j + 1 + k) % nb])); // after x … before y
                        if convex_at(&m, &all) {
                            polys[a] = m;
                            polys[b].clear();
                            merged = true;
                            break 'outer;
                        }
                    }
                }
            }
        }
        polys.retain(|p| !p.is_empty());
    }
    polys.into_iter().map(|p| p.into_iter().map(|i| all[i]).collect()).collect()
}

/// Distance from p to the polygon's boundary and the closest boundary point.
pub fn boundary_distance(p: V2, poly: &[V2], closed: bool) -> (f64, V2) {
    let n = poly.len();
    let mut best = (f64::INFINITY, p);
    let m = if closed { n } else { n.saturating_sub(1) };
    for i in 0..m {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let ab = b - a;
        let l2 = ab.length_squared();
        let t = if l2 > 0.0 { ((p - a).dot(ab) / l2).clamp(0.0, 1.0) } else { 0.0 };
        let q = a + ab * t;
        let d = (p - q).length();
        if d < best.0 {
            best = (d, q);
        }
    }
    best
}

/// The pole of inaccessibility: the interior point farthest from the boundary of a region
/// (polylabel: quad-tree search with a priority queue), within `precision`. Returns the
/// point and its distance to the boundary.
pub fn pole_of_inaccessibility(outer: &[V2], holes: &[Vec<V2>], precision: f64) -> (V2, f64) {
    let mut lo = V2::splat(f64::INFINITY);
    let mut hi = V2::splat(f64::NEG_INFINITY);
    for p in outer {
        lo = lo.min(*p);
        hi = hi.max(*p);
    }
    let size = hi - lo;
    let cell = size.x.min(size.y);
    if cell <= 0.0 {
        return (lo, 0.0);
    }
    // signed distance: positive inside
    let sd = |p: V2| -> f64 {
        let mut d = boundary_distance(p, outer, true).0;
        for h in holes {
            d = d.min(boundary_distance(p, h, true).0);
        }
        if locate_region(p, outer, holes) == Location::Inside {
            d
        } else {
            -d
        }
    };
    #[derive(PartialEq)]
    struct Cell {
        c: V2,
        h: f64,
        d: f64,
        max: f64,
    }
    impl Eq for Cell {}
    impl PartialOrd for Cell {
        fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
            Some(self.cmp(o))
        }
    }
    impl Ord for Cell {
        fn cmp(&self, o: &Self) -> std::cmp::Ordering {
            self.max.partial_cmp(&o.max).unwrap_or(std::cmp::Ordering::Equal)
        }
    }
    let make = |c: V2, h: f64| {
        let d = sd(c);
        Cell { c, h, d, max: d + h * std::f64::consts::SQRT_2 }
    };
    let mut heap = std::collections::BinaryHeap::new();
    let h = cell / 2.0;
    let mut x = lo.x;
    while x < hi.x {
        let mut y = lo.y;
        while y < hi.y {
            heap.push(make(V2::new(x + h, y + h), h));
            y += cell;
        }
        x += cell;
    }
    let mut best = make(centroid(outer), 0.0);
    let bb = make(lo + size * 0.5, 0.0);
    if bb.d > best.d {
        best = bb;
    }
    let mut iterations = 0;
    while let Some(c) = heap.pop() {
        iterations += 1;
        if c.d > best.d {
            best = Cell { c: c.c, h: 0.0, d: c.d, max: c.d };
        }
        if c.max - best.d <= precision || iterations > 100_000 {
            continue;
        }
        let h2 = c.h / 2.0;
        for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            heap.push(make(c.c + V2::new(dx * h2, dy * h2), h2));
        }
    }
    (best.c, best.d)
}

/// Offsets an open polyline by d to its left (negative: right), joining segments with round
/// arcs on the outer side of each corner (`arc_steps` points per quarter turn).
pub fn offset_polyline(pts: &[V2], d: f64, arc_steps: usize) -> Vec<V2> {
    let n = pts.len();
    if n < 2 {
        return pts.to_vec();
    }
    let mut out = vec![];
    let normal = |a: V2, b: V2| perp_left(safe_norm2(b - a, V2::X)) * d;
    out.push(pts[0] + normal(pts[0], pts[1]));
    for i in 1..n - 1 {
        let (a, b, c) = (pts[i - 1], pts[i], pts[i + 1]);
        let (n1, n2) = (normal(a, b), normal(b, c));
        let turn = cross2(b - a, c - b);
        // outer corner when the offset side is on the outside of the turn
        if turn * d < 0.0 {
            let a1 = n1.y.atan2(n1.x);
            let mut a2 = n2.y.atan2(n2.x);
            if d > 0.0 {
                while a2 > a1 {
                    a2 -= std::f64::consts::TAU;
                }
            } else {
                while a2 < a1 {
                    a2 += std::f64::consts::TAU;
                }
            }
            let steps = (((a2 - a1).abs() / std::f64::consts::FRAC_PI_2) * arc_steps as f64).ceil().max(1.0) as usize;
            for k in 0..=steps {
                let t = a1 + (a2 - a1) * k as f64 / steps as f64;
                out.push(b + V2::new(t.cos(), t.sin()) * d.abs());
            }
        } else {
            // inner corner: meet the two offset lines
            let p1 = a + n1;
            let p2 = c + n2;
            let (d1, d2) = (b - a, c - b);
            let den = cross2(d1, d2);
            if den.abs() < 1e-14 * d1.length() * d2.length() {
                out.push(b + n1);
            } else {
                let t = cross2(p2 - p1, d2) / den;
                out.push(p1 + d1 * t);
            }
        }
    }
    out.push(pts[n - 1] + normal(pts[n - 2], pts[n - 1]));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(s: f64) -> Vec<V2> {
        vec![V2::new(0.0, 0.0), V2::new(s, 0.0), V2::new(s, s), V2::new(0.0, s)]
    }

    #[test]
    fn location_and_winding() {
        let sq = square(2.0);
        assert_eq!(locate(V2::new(1.0, 1.0), &sq), Location::Inside);
        assert_eq!(locate(V2::new(3.0, 1.0), &sq), Location::Outside);
        assert_eq!(locate(V2::new(2.0, 1.0), &sq), Location::Boundary);
        assert_eq!(locate(V2::new(0.0, 0.0), &sq), Location::Boundary);
        let hole = vec![V2::new(0.5, 0.5), V2::new(0.5, 1.5), V2::new(1.5, 1.5), V2::new(1.5, 0.5)];
        assert_eq!(locate_region(V2::new(1.0, 1.0), &sq, std::slice::from_ref(&hole)), Location::Outside);
        assert_eq!(locate_region(V2::new(0.25, 1.0), &sq, std::slice::from_ref(&hole)), Location::Inside);
        assert_eq!(locate_region(V2::new(0.5, 1.0), &sq, &[hole]), Location::Boundary);
        let mut rev = sq.clone();
        rev.reverse();
        assert_eq!(winding_number(V2::new(1.0, 1.0), &rev), Some(-1));
    }

    #[test]
    fn section_properties() {
        // 4 × 2 rectangle at the origin: Ix = b h³ / 12 about its centroid
        let r = vec![V2::new(0.0, 0.0), V2::new(4.0, 0.0), V2::new(4.0, 2.0), V2::new(0.0, 2.0)];
        let s = SectionProps::of_polygon(&r);
        assert!((s.area - 8.0).abs() < 1e-12);
        assert!((s.centroid() - V2::new(2.0, 1.0)).length() < 1e-12);
        let (ix, iy, ixy) = s.inertia();
        assert!((ix - 4.0 * 8.0 / 12.0).abs() < 1e-12 && (iy - 2.0 * 64.0 / 12.0).abs() < 1e-12 && ixy.abs() < 1e-12);
        // hollow square tube 10 × 10 with an 8 × 8 hole
        let outer = vec![V2::new(-5.0, -5.0), V2::new(5.0, -5.0), V2::new(5.0, 5.0), V2::new(-5.0, 5.0)];
        let hole = vec![V2::new(-4.0, -4.0), V2::new(4.0, -4.0), V2::new(4.0, 4.0), V2::new(-4.0, 4.0)];
        let s = SectionProps::of_region(&outer, &[hole]);
        assert!((s.area - 36.0).abs() < 1e-12);
        let (ix, _, _) = s.inertia();
        assert!((ix - (10f64.powi(4) - 8f64.powi(4)) / 12.0).abs() < 1e-9);
        // rotated rectangle: principal moments equal the axis-aligned ones
        let a: f64 = 0.6;
        let rot: Vec<V2> = r.iter().map(|p| V2::new(p.x * a.cos() - p.y * a.sin(), p.x * a.sin() + p.y * a.cos())).collect();
        let (i1, i2, ang) = SectionProps::of_polygon(&rot).principal();
        assert!((i1 - 64.0 * 2.0 / 12.0).abs() < 1e-9 && (i2 - 8.0 * 4.0 / 12.0).abs() < 1e-9);
        assert!(((ang - a).rem_euclid(std::f64::consts::PI) - std::f64::consts::FRAC_PI_2).abs() < 1e-9 || (ang - a).rem_euclid(std::f64::consts::PI).abs() < 1e-9 || ((ang - a).rem_euclid(std::f64::consts::PI) - std::f64::consts::PI).abs() < 1e-9);
    }

    #[test]
    fn simplicity_and_convexity() {
        assert!(is_convex(&square(1.0)));
        let l = vec![V2::new(0.0, 0.0), V2::new(2.0, 0.0), V2::new(2.0, 1.0), V2::new(1.0, 1.0), V2::new(1.0, 2.0), V2::new(0.0, 2.0)];
        assert!(!is_convex(&l));
        assert!(is_simple(&l));
        let bowtie = vec![V2::new(0.0, 0.0), V2::new(1.0, 1.0), V2::new(1.0, 0.0), V2::new(0.0, 1.0)];
        assert!(!is_simple(&bowtie));
        assert_eq!(self_intersections(&bowtie), vec![(0, 2)]);
        // a star (pentagram) is not convex though every turn has one sign
        let star: Vec<V2> = (0..5).map(|k| V2::from_angle(k as f64 * 4.0 * std::f64::consts::PI / 5.0)).collect();
        assert!(!is_convex(&star));
        assert!(!is_simple(&star));
    }

    #[test]
    fn simplification_and_resampling() {
        let pts: Vec<V2> = (0..=100).map(|i| V2::new(i as f64 * 0.1, (i as f64 * 0.1).sin() * 1e-4)).collect();
        assert_eq!(simplify(&pts, 1e-3).len(), 2);
        let wave: Vec<V2> = (0..=100).map(|i| V2::new(i as f64 * 0.1, (i as f64 * 0.1).sin())).collect();
        let s = simplify(&wave, 0.01);
        assert!(s.len() > 5 && s.len() < 40);
        for p in &wave {
            assert!(boundary_distance(*p, &s, false).0 <= 0.01 + 1e-12);
        }
        let c = clean(&[V2::ZERO, V2::ZERO, V2::new(1.0, 0.0), V2::new(2.0, 0.0), V2::new(2.0, 2.0), V2::new(0.0, 2.0)], true, 1e-9);
        assert_eq!(c.len(), 4);
        let r = resample(&square(1.0), 8, true);
        assert_eq!(r.len(), 8);
        assert!((r[1] - V2::new(0.5, 0.0)).length() < 1e-12);
        let ch = chaikin(&square(1.0), true, 3);
        assert_eq!(ch.len(), 32);
        assert!(SectionProps::of_polygon(&ch).area < 1.0);
        let sc = simplify_closed(&chaikin(&square(10.0), true, 1), 1.5);
        assert!(sc.len() <= 8 && sc.len() >= 4);
    }

    #[test]
    fn clipping_and_minkowski() {
        let a = square(2.0);
        let b: Vec<V2> = square(2.0).into_iter().map(|p| p + V2::splat(1.0)).collect();
        let c = clip_convex(&a, &b);
        assert!((SectionProps::of_polygon(&c).area - 1.0).abs() < 1e-12);
        let m = minkowski_convex(&square(1.0), &square(2.0));
        assert_eq!(m.len(), 4);
        assert!((SectionProps::of_polygon(&m).area - 9.0).abs() < 1e-12);
        let tri = vec![V2::new(0.0, 0.0), V2::new(1.0, 0.0), V2::new(0.0, 1.0)];
        let m = minkowski_convex(&tri, &square(1.0));
        assert_eq!(m.len(), 5);
        assert!((SectionProps::of_polygon(&m).area - 3.5).abs() < 1e-12);
    }

    #[test]
    fn convex_pieces() {
        let l = vec![V2::new(0.0, 0.0), V2::new(2.0, 0.0), V2::new(2.0, 1.0), V2::new(1.0, 1.0), V2::new(1.0, 2.0), V2::new(0.0, 2.0)];
        let parts = convex_decomposition(&l, &[]);
        assert!(parts.len() <= 3 && parts.len() >= 2, "{}", parts.len());
        let total: f64 = parts.iter().map(|p| SectionProps::of_polygon(p).area.abs()).sum();
        assert!((total - 3.0).abs() < 1e-12);
        assert!(parts.iter().all(|p| is_convex(p) || p.len() == 3));
        let hole = vec![V2::new(0.8, 0.8), V2::new(0.8, 1.2), V2::new(1.2, 1.2), V2::new(1.2, 0.8)];
        let parts = convex_decomposition(&square(2.0), &[hole]);
        let total: f64 = parts.iter().map(|p| SectionProps::of_polygon(p).area.abs()).sum();
        assert!((total - (4.0 - 0.16)).abs() < 1e-12);
    }

    #[test]
    fn pole_and_offsets() {
        let (p, d) = pole_of_inaccessibility(&square(10.0), &[], 1e-3);
        assert!((p - V2::splat(5.0)).length() < 1e-2 && (d - 5.0).abs() < 1e-2);
        // an L shape: the pole sits in the thick corner
        let l = vec![V2::new(0.0, 0.0), V2::new(10.0, 0.0), V2::new(10.0, 2.0), V2::new(2.0, 2.0), V2::new(2.0, 10.0), V2::new(0.0, 10.0)];
        let (p, d) = pole_of_inaccessibility(&l, &[], 1e-3);
        assert!(locate(p, &l) == Location::Inside && d > 0.99, "{:?} {}", p, d);
        let path = vec![V2::new(0.0, 0.0), V2::new(10.0, 0.0), V2::new(10.0, 10.0)];
        let left = offset_polyline(&path, 1.0, 4);
        assert!((left[0] - V2::new(0.0, 1.0)).length() < 1e-12);
        assert!((*left.last().unwrap() - V2::new(9.0, 10.0)).length() < 1e-12);
        assert!(left.iter().any(|q| (*q - V2::new(9.0, 1.0)).length() < 1e-12));
        let right = offset_polyline(&path, -1.0, 4);
        for q in &right {
            assert!((boundary_distance(*q, &path, false).0 - 1.0).abs() < 1e-9);
        }
    }
}
