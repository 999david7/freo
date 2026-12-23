//! Convex hulls and bounding shapes: the 2D hull (monotone chain), the 3D hull (incremental
//! with exact orientation tests), minimum-area rectangles (rotating calipers), small oriented
//! bounding boxes, and smallest enclosing circles and spheres (Welzl, in expected linear time).

use super::intersect::{circle_through3, sphere_through4};
use super::linalg::Matrix;
use super::math::*;
use super::predicates::{orient2d, orient3d};

// =============================================================================================
// 2D
// =============================================================================================

/// The convex hull of points in the plane, counter-clockwise, without collinear points.
/// Returns indices into `pts`.
pub fn hull2(pts: &[V2]) -> Vec<usize> {
    let n = pts.len();
    if n < 3 {
        return (0..n).collect();
    }
    let mut idx: Vec<usize> = (0..n).collect();
    idx.sort_by(|&a, &b| pts[a].x.partial_cmp(&pts[b].x).unwrap().then(pts[a].y.partial_cmp(&pts[b].y).unwrap()));
    idx.dedup_by(|a, b| pts[*a] == pts[*b]);
    if idx.len() < 3 {
        return idx;
    }
    let mut lower: Vec<usize> = vec![];
    for &i in &idx {
        while lower.len() >= 2 && orient2d(pts[lower[lower.len() - 2]], pts[lower[lower.len() - 1]], pts[i]) <= 0.0 {
            lower.pop();
        }
        lower.push(i);
    }
    let mut upper: Vec<usize> = vec![];
    for &i in idx.iter().rev() {
        while upper.len() >= 2 && orient2d(pts[upper[upper.len() - 2]], pts[upper[upper.len() - 1]], pts[i]) <= 0.0 {
            upper.pop();
        }
        upper.push(i);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// A rectangle in the plane: centre, unit direction of its first axis, half extents.
#[derive(Clone, Copy, Debug)]
pub struct Rect2 {
    pub center: V2,
    pub axis: V2,
    pub half: V2,
}

impl Rect2 {
    pub fn area(&self) -> f64 {
        4.0 * self.half.x * self.half.y
    }
    pub fn corners(&self) -> [V2; 4] {
        let (u, v) = (self.axis * self.half.x, perp_left(self.axis) * self.half.y);
        [self.center - u - v, self.center + u - v, self.center + u + v, self.center - u + v]
    }
}

/// The smallest-area rectangle around the points (rotating calipers over the hull edges).
pub fn min_area_rect(pts: &[V2]) -> Option<Rect2> {
    let h: Vec<V2> = hull2(pts).into_iter().map(|i| pts[i]).collect();
    if h.is_empty() {
        return None;
    }
    if h.len() == 1 {
        return Some(Rect2 { center: h[0], axis: V2::X, half: V2::ZERO });
    }
    let mut best: Option<(f64, Rect2)> = None;
    let n = h.len();
    for i in 0..n {
        let e = h[(i + 1) % n] - h[i];
        let l = e.length();
        if l < 1e-300 {
            continue;
        }
        let u = e / l;
        let v = perp_left(u);
        let (mut lo, mut hi) = (V2::splat(f64::INFINITY), V2::splat(f64::NEG_INFINITY));
        for p in &h {
            let q = V2::new(p.dot(u), p.dot(v));
            lo = lo.min(q);
            hi = hi.max(q);
        }
        let area = (hi.x - lo.x) * (hi.y - lo.y);
        if best.is_none_or(|b| area < b.0) {
            let c = (lo + hi) * 0.5;
            best = Some((area, Rect2 { center: u * c.x + v * c.y, axis: u, half: (hi - lo) * 0.5 }));
        }
    }
    best.map(|b| b.1)
}

/// The diameter of a point set (the farthest pair), by rotating calipers on the hull.
pub fn diameter2(pts: &[V2]) -> Option<(usize, usize, f64)> {
    let h = hull2(pts);
    let n = h.len();
    if n == 0 {
        return None;
    }
    if n == 1 {
        return Some((h[0], h[0], 0.0));
    }
    let mut best = (h[0], h[1], (pts[h[0]] - pts[h[1]]).length());
    let mut j = 1;
    for i in 0..n {
        let a = pts[h[i]];
        let b = pts[h[(i + 1) % n]];
        // advance j while the area grows
        loop {
            let nj = (j + 1) % n;
            let cur = cross2(b - a, pts[h[j]] - a).abs();
            let nxt = cross2(b - a, pts[h[nj]] - a).abs();
            if nxt > cur {
                j = nj;
            } else {
                break;
            }
        }
        for &k in &[i, (i + 1) % n] {
            let d = (pts[h[k]] - pts[h[j]]).length();
            if d > best.2 {
                best = (h[k], h[j], d);
            }
        }
    }
    Some(best)
}

/// The smallest circle around the points (Welzl's algorithm, iterative form).
pub fn min_circle(pts: &[V2]) -> Option<(V2, f64)> {
    if pts.is_empty() {
        return None;
    }
    // a deterministic shuffle keeps the expected linear time on sorted input
    let mut p: Vec<V2> = pts.to_vec();
    let n = p.len();
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
    for i in (1..n).rev() {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        p.swap(i, (seed % (i as u64 + 1)) as usize);
    }
    let inside = |c: V2, r: f64, q: V2| (q - c).length() <= r * (1.0 + 1e-12) + 1e-12;
    let mut c = p[0];
    let mut r = 0.0;
    for i in 1..n {
        if inside(c, r, p[i]) {
            continue;
        }
        c = p[i];
        r = 0.0;
        for j in 0..i {
            if inside(c, r, p[j]) {
                continue;
            }
            c = (p[i] + p[j]) * 0.5;
            r = (p[i] - c).length();
            for k in 0..j {
                if inside(c, r, p[k]) {
                    continue;
                }
                match circle_through3(p[i], p[j], p[k]) {
                    Some((cc, rr)) => {
                        c = cc;
                        r = rr;
                    }
                    None => {
                        // collinear: the circle on the farthest pair
                        let cand = [(p[i], p[j]), (p[i], p[k]), (p[j], p[k])];
                        let (a, b) = cand.iter().copied().max_by(|x, y| (x.0 - x.1).length().partial_cmp(&(y.0 - y.1).length()).unwrap()).unwrap();
                        c = (a + b) * 0.5;
                        r = (a - c).length();
                    }
                }
            }
        }
    }
    Some((c, r))
}

// =============================================================================================
// 3D hull
// =============================================================================================

/// A closed convex polyhedron: points and counter-clockwise (seen from outside) triangles.
#[derive(Clone, Debug, Default)]
pub struct Hull3 {
    pub points: Vec<V3>,
    pub tris: Vec<[usize; 3]>,
}

impl Hull3 {
    pub fn volume(&self) -> f64 {
        self.tris.iter().map(|t| self.points[t[0]].dot(self.points[t[1]].cross(self.points[t[2]]))).sum::<f64>() / 6.0
    }

    pub fn area(&self) -> f64 {
        self.tris.iter().map(|t| (self.points[t[1]] - self.points[t[0]]).cross(self.points[t[2]] - self.points[t[0]]).length()).sum::<f64>() * 0.5
    }

    /// Whether q lies inside or on the hull.
    pub fn contains(&self, q: V3) -> bool {
        self.tris.iter().all(|t| orient3d(self.points[t[0]], self.points[t[1]], self.points[t[2]], q) >= 0.0)
    }

    /// The indices of the original points that are hull vertices.
    pub fn vertex_indices(&self) -> Vec<usize> {
        let mut v: Vec<usize> = self.tris.iter().flat_map(|t| t.iter().copied()).collect();
        v.sort();
        v.dedup();
        v
    }

    /// Unit outward normals of the faces.
    pub fn face_normals(&self) -> Vec<V3> {
        self.tris.iter().map(|t| safe_norm((self.points[t[1]] - self.points[t[0]]).cross(self.points[t[2]] - self.points[t[0]]), V3::Z)).collect()
    }
}

/// The convex hull of points in space (incremental, exact visibility tests). Returns None when
/// all points are coplanar (the hull has no volume).
pub fn hull3(pts: &[V3]) -> Option<Hull3> {
    let n = pts.len();
    if n < 4 {
        return None;
    }
    // initial tetrahedron from extreme points
    let i0 = (0..n).min_by(|&a, &b| pts[a].x.partial_cmp(&pts[b].x).unwrap())?;
    let i1 = (0..n).max_by(|&a, &b| (pts[a] - pts[i0]).length_squared().partial_cmp(&(pts[b] - pts[i0]).length_squared()).unwrap())?;
    let line = pts[i1] - pts[i0];
    let i2 = (0..n).max_by(|&a, &b| line.cross(pts[a] - pts[i0]).length_squared().partial_cmp(&line.cross(pts[b] - pts[i0]).length_squared()).unwrap())?;
    let i3 = (0..n).max_by(|&a, &b| orient3d(pts[i0], pts[i1], pts[i2], pts[a]).abs().partial_cmp(&orient3d(pts[i0], pts[i1], pts[i2], pts[b]).abs()).unwrap())?;
    if orient3d(pts[i0], pts[i1], pts[i2], pts[i3]) == 0.0 {
        return None;
    }
    // faces as [a, b, c] counter-clockwise from outside: orient3d(a, b, c, inside) > 0
    let mut faces: Vec<Option<[usize; 3]>> = vec![];
    let base = [i0, i1, i2, i3];
    for k in 0..4 {
        let mut f: Vec<usize> = base.iter().copied().filter(|&x| x != base[k]).collect();
        if orient3d(pts[f[0]], pts[f[1]], pts[f[2]], pts[base[k]]) < 0.0 {
            f.swap(1, 2);
        }
        faces.push(Some([f[0], f[1], f[2]]));
    }
    // assign each remaining point to one face it sees (conflict lists)
    let sees = |f: &[usize; 3], q: V3| orient3d(pts[f[0]], pts[f[1]], pts[f[2]], q) < 0.0;
    let mut conflict: Vec<Vec<usize>> = vec![vec![]; 4];
    for i in 0..n {
        if base.contains(&i) {
            continue;
        }
        for (fi, f) in faces.iter().enumerate() {
            if sees(f.as_ref().unwrap(), pts[i]) {
                conflict[fi].push(i);
                break;
            }
        }
    }
    // pick a face with outside points and its farthest point
    while let Some(fi) = (0..faces.len()).find(|&f| faces[f].is_some() && !conflict[f].is_empty()) {
        let f = faces[fi].unwrap();
        let eye = *conflict[fi].iter().max_by(|&&a, &&b| (-orient3d(pts[f[0]], pts[f[1]], pts[f[2]], pts[a])).partial_cmp(&(-orient3d(pts[f[0]], pts[f[1]], pts[f[2]], pts[b]))).unwrap()).unwrap();
        // every face the eye sees
        let visible: Vec<usize> = (0..faces.len()).filter(|&g| faces[g].is_some_and(|t| sees(&t, pts[eye]))).collect();
        // horizon: directed edges of visible faces whose reverse is not in a visible face
        let mut edges: Vec<(usize, usize)> = vec![];
        for &g in &visible {
            let t = faces[g].unwrap();
            for k in 0..3 {
                edges.push((t[k], t[(k + 1) % 3]));
            }
        }
        let horizon: Vec<(usize, usize)> = edges.iter().copied().filter(|&(a, b)| !edges.contains(&(b, a))).collect();
        let mut orphans: Vec<usize> = vec![];
        for &g in &visible {
            orphans.extend(conflict[g].drain(..).filter(|&q| q != eye));
            faces[g] = None;
        }
        let mut new_faces = vec![];
        for (a, b) in horizon {
            faces.push(Some([a, b, eye]));
            conflict.push(vec![]);
            new_faces.push(faces.len() - 1);
        }
        for q in orphans {
            for &g in &new_faces {
                if sees(&faces[g].unwrap(), pts[q]) {
                    conflict[g].push(q);
                    break;
                }
            }
        }
    }
    let tris: Vec<[usize; 3]> = faces.into_iter().flatten().collect();
    Some(Hull3 { points: pts.to_vec(), tris })
}

// =============================================================================================
// Bounding boxes and spheres
// =============================================================================================

/// An oriented box: centre, three orthonormal axes and half extents along them.
#[derive(Clone, Copy, Debug)]
pub struct Obb {
    pub center: V3,
    pub axes: [V3; 3],
    pub half: V3,
}

impl Obb {
    pub fn volume(&self) -> f64 {
        8.0 * self.half.x * self.half.y * self.half.z
    }

    pub fn corners(&self) -> [V3; 8] {
        let mut out = [V3::ZERO; 8];
        for (i, c) in out.iter_mut().enumerate() {
            let s = |b: usize| if i & (1 << b) != 0 { 1.0 } else { -1.0 };
            *c = self.center + self.axes[0] * (s(0) * self.half.x) + self.axes[1] * (s(1) * self.half.y) + self.axes[2] * (s(2) * self.half.z);
        }
        out
    }

    pub fn contains(&self, p: V3, tol: f64) -> bool {
        let d = p - self.center;
        (0..3).all(|k| d.dot(self.axes[k]).abs() <= self.half[k] + tol)
    }

    /// The box with the given axes fitted tightly around the points.
    pub fn fit(pts: &[V3], axes: [V3; 3]) -> Obb {
        let (mut lo, mut hi) = (V3::splat(f64::INFINITY), V3::splat(f64::NEG_INFINITY));
        for p in pts {
            let q = V3::new(p.dot(axes[0]), p.dot(axes[1]), p.dot(axes[2]));
            lo = lo.min(q);
            hi = hi.max(q);
        }
        let c = (lo + hi) * 0.5;
        Obb { center: axes[0] * c.x + axes[1] * c.y + axes[2] * c.z, axes, half: (hi - lo) * 0.5 }
    }
}

/// A small oriented bounding box: the best of the principal axes and of every hull face normal
/// combined with the minimum-area rectangle of the points projected onto that face.
pub fn min_obb(pts: &[V3]) -> Option<Obb> {
    if pts.is_empty() {
        return None;
    }
    // principal axes
    let n = pts.len() as f64;
    let c = pts.iter().fold(V3::ZERO, |s, p| s + *p) / n;
    let mut cov = Matrix::zeros(3, 3);
    for p in pts {
        let d = *p - c;
        for r in 0..3 {
            for k in 0..3 {
                cov[(r, k)] += d[r] * d[k];
            }
        }
    }
    let (_, v) = cov.sym_eigen();
    let ax = |k: usize| safe_norm(V3::new(v[(0, k)], v[(1, k)], v[(2, k)]), V3::X);
    let a0 = ax(2);
    let a1 = safe_norm(ax(1) - a0 * ax(1).dot(a0), a0.any_orthonormal_vector());
    let mut best = Obb::fit(pts, [a0, a1, a0.cross(a1)]);
    let Some(h) = hull3(pts) else { return Some(best) };
    let hv: Vec<V3> = h.vertex_indices().into_iter().map(|i| pts[i]).collect();
    let mut normals = h.face_normals();
    // merge near-duplicate normals (coplanar hull triangles)
    normals.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap());
    normals.dedup_by(|a, b| a.dot(*b) > 1.0 - 1e-12);
    for nz in normals {
        let f = Frame::from_normal(V3::ZERO, nz);
        let flat: Vec<V2> = hv.iter().map(|p| f.to_local(*p)).collect();
        let Some(r) = min_area_rect(&flat) else { continue };
        let ux = f.dir_to_world(r.axis);
        let uy = nz.cross(ux);
        let b = Obb::fit(&hv, [ux, uy, nz]);
        if b.volume() < best.volume() {
            best = b;
        }
    }
    Some(best)
}

/// The smallest sphere around the points (Welzl, iterative with move-to-front loops).
pub fn min_sphere(pts: &[V3]) -> Option<(V3, f64)> {
    if pts.is_empty() {
        return None;
    }
    let mut p: Vec<V3> = pts.to_vec();
    let n = p.len();
    let mut seed: u64 = 0x2545_F491_4F6C_DD1D;
    for i in (1..n).rev() {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        p.swap(i, (seed % (i as u64 + 1)) as usize);
    }
    let inside = |c: V3, r: f64, q: V3| (q - c).length() <= r * (1.0 + 1e-10) + 1e-12;
    let circ3 = |a: V3, b: V3, c: V3| -> (V3, f64) {
        // circumcircle of three points in space (falls back to the longest edge)
        let (ab, ac) = (b - a, c - a);
        let n = ab.cross(ac);
        let nl2 = n.length_squared();
        if nl2 < 1e-24 * ab.length_squared() * ac.length_squared() {
            let cand = [(a, b), (a, c), (b, c)];
            let (x, y) = cand.iter().copied().max_by(|u, v| (u.0 - u.1).length().partial_cmp(&(v.0 - v.1).length()).unwrap()).unwrap();
            return ((x + y) * 0.5, (x - y).length() * 0.5);
        }
        let o = (n.cross(ab) * ac.length_squared() + ac.cross(n) * ab.length_squared()) / (2.0 * nl2);
        (a + o, o.length())
    };
    let mut c = p[0];
    let mut r = 0.0;
    for i in 1..n {
        if inside(c, r, p[i]) {
            continue;
        }
        c = p[i];
        r = 0.0;
        for j in 0..i {
            if inside(c, r, p[j]) {
                continue;
            }
            c = (p[i] + p[j]) * 0.5;
            r = (p[i] - c).length();
            for k in 0..j {
                if inside(c, r, p[k]) {
                    continue;
                }
                let (cc, rr) = circ3(p[i], p[j], p[k]);
                c = cc;
                r = rr;
                for l in 0..k {
                    if inside(c, r, p[l]) {
                        continue;
                    }
                    if let Some((cc, rr)) = sphere_through4(p[i], p[j], p[k], p[l]) {
                        c = cc;
                        r = rr;
                    }
                }
            }
        }
    }
    Some((c, r))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cloud(n: usize) -> Vec<V3> {
        let mut s: u64 = 12345;
        let mut rnd = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s % 1_000_000) as f64 / 1_000_000.0
        };
        (0..n).map(|_| V3::new(rnd() * 2.0 - 1.0, rnd() * 2.0 - 1.0, rnd() * 2.0 - 1.0)).collect()
    }

    #[test]
    fn hull_2d() {
        let pts = vec![V2::new(0.0, 0.0), V2::new(1.0, 0.0), V2::new(0.5, 0.5), V2::new(1.0, 1.0), V2::new(0.0, 1.0), V2::new(0.5, 0.0), V2::new(0.5, 1.0)];
        let h = hull2(&pts);
        assert_eq!(h.len(), 4);
        let poly: Vec<V2> = h.iter().map(|&i| pts[i]).collect();
        assert!(polygon_area2(&poly) > 0.0);
        let r = min_area_rect(&pts).unwrap();
        assert!((r.area() - 1.0).abs() < 1e-12);
        // a rotated rectangle
        let rot: Vec<V2> = [(0.0, 0.0), (4.0, 0.0), (4.0, 1.0), (0.0, 1.0), (2.0, 0.5)].iter().map(|&(x, y)| {
            let a: f64 = 0.4;
            V2::new(x * a.cos() - y * a.sin(), x * a.sin() + y * a.cos())
        }).collect();
        let r = min_area_rect(&rot).unwrap();
        assert!((r.area() - 4.0).abs() < 1e-9);
        let (_, _, d) = diameter2(&rot).unwrap();
        assert!((d - 17f64.sqrt()).abs() < 1e-12);
        let (c, rad) = min_circle(&[V2::new(-1.0, 0.0), V2::new(1.0, 0.0), V2::new(0.0, 0.5), V2::new(0.2, -0.3)]).unwrap();
        assert!(c.length() < 1e-12 && (rad - 1.0).abs() < 1e-12);
    }

    #[test]
    fn hull_3d_of_a_cloud() {
        let mut pts = cloud(500);
        // the cube corners are certainly hull vertices
        for i in 0..8 {
            pts.push(V3::new(if i & 1 == 0 { -1.5 } else { 1.5 }, if i & 2 == 0 { -1.5 } else { 1.5 }, if i & 4 == 0 { -1.5 } else { 1.5 }));
        }
        let h = hull3(&pts).unwrap();
        assert!((h.volume() - 27.0).abs() < 1e-9, "{}", h.volume());
        assert!((h.area() - 54.0).abs() < 1e-9);
        assert_eq!(h.vertex_indices().len(), 8);
        for p in &pts {
            assert!(h.contains(*p));
        }
        assert!(!h.contains(V3::splat(2.0)));
        // Euler: closed triangulated sphere has E = 3F/2, V − E + F = 2
        let f = h.tris.len() as i64;
        assert_eq!(8 - 3 * f / 2 + f, 2);
        assert!(hull3(&[V3::ZERO, V3::X, V3::Y, V3::new(1.0, 1.0, 0.0)]).is_none());
    }

    #[test]
    fn hull_of_a_sphere_cloud() {
        let pts: Vec<V3> = cloud(2000).into_iter().filter(|p| p.length() > 0.1).map(|p| p.normalize()).collect();
        let h = hull3(&pts).unwrap();
        let v = h.volume();
        assert!(v < 4.0 / 3.0 * std::f64::consts::PI && v > 3.9, "{}", v);
        for t in &h.tris {
            for p in pts.iter().step_by(37) {
                assert!(orient3d(h.points[t[0]], h.points[t[1]], h.points[t[2]], *p) >= 0.0);
            }
        }
    }

    #[test]
    fn bounding_shapes() {
        // a long thin rotated box of points
        let rot = glam::DMat3::from_axis_angle(V3::new(1.0, 1.0, 0.3).normalize(), 0.8);
        let pts: Vec<V3> = cloud(400).into_iter().map(|p| rot * V3::new(p.x * 5.0, p.y * 1.0, p.z * 0.2)).collect();
        let obb = min_obb(&pts).unwrap();
        for p in &pts {
            assert!(obb.contains(*p, 1e-9));
        }
        let aabb_vol = {
            let mut b = BBox::default();
            for p in &pts {
                b.add(*p);
            }
            let s = b.size();
            s.x * s.y * s.z
        };
        assert!(obb.volume() < 0.5 * aabb_vol && obb.volume() < 10.0 * 2.0 * 0.4 * 1.05, "{} {}", obb.volume(), aabb_vol);
        let (c, r) = min_sphere(&[V3::X, -V3::X, V3::Y, -V3::Y, V3::Z, -V3::Z, V3::splat(0.1)]).unwrap();
        assert!(c.length() < 1e-9 && (r - 1.0).abs() < 1e-9);
        let pts = cloud(300);
        let (c, r) = min_sphere(&pts).unwrap();
        for p in &pts {
            assert!((*p - c).length() <= r * (1.0 + 1e-9));
        }
        assert!(r < 3f64.sqrt());
    }
}
