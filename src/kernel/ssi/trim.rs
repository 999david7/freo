//! Face–face intersection: the curves two *trimmed* faces share, clipped to both faces and
//! ending exactly where they cross a face boundary.
//!
//! A trimmed face is an exact surface plus the region of it the face covers, given by the
//! face's triangles (from a tessellation or a regenerated mesh) and the surfaces of its
//! neighbours across each boundary edge. The triangles answer "is this point of the surface on
//! the face"; the neighbours make the end of a curve exact: where an intersection curve leaves a
//! face it meets the neighbouring face's surface, so the end point is the corner of three
//! surfaces, not a point on a chord.
//!
//! The curves are found from seeds where the two faces' triangles cross, pulled onto both
//! surfaces and traced in both directions (`march::trace_until`) until they leave either face,
//! close, or reach a singular point. Each curve also gets its exact geometry (`edge_curve`:
//! line, circle, ellipse or fitted spline).

use super::analytic::{analytic, Analytic};
use super::edge::{edge_curve, EdgeGeom};
use super::field::Field;
use super::march::{refine, refine_all, tangent, trace_until, MarchEnd, MarchOpts};
use crate::kernel::brep::Surface;
use crate::kernel::bvh::TriangleTree;
use crate::kernel::intersect::closest_on_triangle;
use crate::kernel::math::*;
use std::collections::HashMap;

/// A boundary edge of a trimmed face: the outward direction (in the triangle's plane, away from
/// the face) and the neighbouring face's surface, if known.
#[derive(Clone, Copy, Debug)]
struct Rim {
    out: V3,
    neighbor: Option<usize>,
}

/// The plane through the segment a–b that contains the surface's normal at its middle (for a
/// straight seam on a surface of revolution, or a meridian seam, the plane through the axis).
fn seam_plane(s: &Surface, a: V3, b: V3) -> Surface {
    let m = (a + b) * 0.5;
    let uv = s.project(m).uv;
    let n = s.normal(uv.x, uv.y);
    let x = safe_norm(b - a, V3::X);
    let y = safe_norm(n - x * n.dot(x), x.any_orthonormal_vector());
    Surface::Plane { o: a, x, y }
}

/// An exact surface trimmed to the region its triangles cover.
pub struct TrimmedFace {
    pub surface: Surface,
    pub field: Field,
    pub verts: Vec<V3>,
    pub tris: Vec<[u32; 3]>,
    tree: TriangleTree,
    rim: HashMap<(u32, u32), Rim>,
    /// the boundary edges at each boundary vertex
    rim_at_vertex: HashMap<u32, Vec<(u32, u32)>>,
    rim_segs: Vec<(V3, V3)>,
    neighbors: Vec<(Surface, Field)>,
    /// how far the triangles lie from the surface (their chord error), plus a little
    pub slack: f64,
    /// how far the boundary's chords lie from the neighbouring surfaces: a plane's triangles
    /// lie on it exactly, yet stop short of (or run past) a round boundary by this much
    rim_sag: f64,
    pub bbox: BBox,
}

fn key(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

impl TrimmedFace {
    /// The face on `surface` covered by the triangles `tris` over `verts` (a connected patch;
    /// its boundary edges are the edges used by one triangle). `neighbor(a, b)` gives the
    /// surface of the face across the boundary edge from a to b, when there is one. None for
    /// an empty face.
    pub fn new(surface: Surface, verts: Vec<V3>, tris: Vec<[u32; 3]>, neighbor: &dyn Fn(V3, V3) -> Option<Surface>) -> Option<TrimmedFace> {
        if tris.is_empty() {
            return None;
        }
        let field = Field::of(&surface);
        let mut bbox = BBox::default();
        for t in &tris {
            for &i in t {
                bbox.add(*verts.get(i as usize)?);
            }
        }
        let size = bbox.diagonal();
        // edges used once are the rim
        let mut uses: HashMap<(u32, u32), (u32, usize)> = HashMap::new();
        for (ti, t) in tris.iter().enumerate() {
            for k in 0..3 {
                let e = uses.entry(key(t[k], t[(k + 1) % 3])).or_insert((0, ti));
                e.0 += 1;
            }
        }
        let mut neighbors: Vec<(Surface, Field)> = vec![];
        let mut rim = HashMap::new();
        let mut rim_segs = vec![];
        let mut rim_sag: f64 = 0.0;
        for (&(i, j), &(n, ti)) in &uses {
            if n != 1 {
                continue;
            }
            let t = tris[ti];
            let (a, b) = (verts[i as usize], verts[j as usize]);
            let c = t.iter().map(|&k| verts[k as usize]).find(|p| *p != a && *p != b).unwrap_or(a);
            let tn = (verts[t[1] as usize] - verts[t[0] as usize]).cross(verts[t[2] as usize] - verts[t[0] as usize]);
            let mut out = safe_norm((b - a).cross(tn), V3::ZERO);
            if out.dot(c - a) > 0.0 {
                out = -out;
            }
            // across a seam (the neighbour on the same surface) a curve leaves through the seam
            // line: stand in the plane through the boundary edge along the surface normal
            let nb = neighbor(a, b).map(|s| if s == surface { seam_plane(&surface, a, b) } else { s });
            let nb = nb.map(|s| match neighbors.iter().position(|(q, _)| *q == s) {
                Some(k) => k,
                None => {
                    let f = Field::of(&s);
                    neighbors.push((s, f));
                    neighbors.len() - 1
                }
            });
            if let Some(k) = nb {
                rim_sag = rim_sag.max(neighbors[k].1.value((a + b) * 0.5).abs());
            }
            rim.insert((i, j), Rim { out, neighbor: nb });
            rim_segs.push((a, b));
        }
        // chord error: how far the triangles' centres and edge midpoints stray from the surface
        let mut dev: f64 = 0.0;
        for t in &tris {
            let p: [V3; 3] = [verts[t[0] as usize], verts[t[1] as usize], verts[t[2] as usize]];
            dev = dev.max(field.value((p[0] + p[1] + p[2]) / 3.0).abs());
            for k in 0..3 {
                dev = dev.max(field.value((p[k] + p[(k + 1) % 3]) * 0.5).abs());
            }
        }
        let slack = 1.5 * dev + 1e-9 * (1.0 + size);
        let tri3: Vec<[V3; 3]> = tris.iter().map(|t| [verts[t[0] as usize], verts[t[1] as usize], verts[t[2] as usize]]).collect();
        let tree = TriangleTree::new(tri3);
        let mut rim_at_vertex: HashMap<u32, Vec<(u32, u32)>> = HashMap::new();
        for &(i, j) in rim.keys() {
            rim_at_vertex.entry(i).or_default().push((i, j));
            rim_at_vertex.entry(j).or_default().push((i, j));
        }
        Some(TrimmedFace { surface, field, verts, tris, tree, rim, rim_at_vertex, rim_segs, neighbors, slack, rim_sag, bbox })
    }

    /// The triangles as a tree (for seeding against another face).
    pub fn tree(&self) -> &TriangleTree {
        &self.tree
    }

    /// The boundary edges the point's closest triangle point lies on, with their rim data.
    fn rims_at(&self, p: V3) -> Option<(V3, f64, Vec<Rim>)> {
        let (q, ti, d) = self.tree.closest(p)?;
        let t = self.tris[ti];
        let (a, b, c) = (self.verts[t[0] as usize], self.verts[t[1] as usize], self.verts[t[2] as usize]);
        let (_, bary) = closest_on_triangle(p, a, b, c);
        let mut out = vec![];
        if let Some(k) = (0..3).find(|&k| bary[k] >= 1.0 - 1e-9) {
            // at a corner: every boundary edge there, whichever triangle they belong to
            for e in self.rim_at_vertex.get(&t[k]).into_iter().flatten() {
                out.push(self.rim[e]);
            }
            return Some((q, d, out));
        }
        for k in 0..3 {
            if bary[k] <= 1e-9 {
                if let Some(r) = self.rim.get(&key(t[(k + 1) % 3], t[(k + 2) % 3])) {
                    out.push(*r);
                }
            }
        }
        Some((q, d, out))
    }

    /// Whether a point of the surface lies on the face: it is within the chord error of the
    /// triangles and not beyond a boundary edge.
    pub fn contains(&self, p: V3) -> bool {
        let Some((q, d, rims)) = self.rims_at(p) else { return false };
        if d > self.slack {
            return false;
        }
        let eps = 1e-12 * (1.0 + self.bbox.diagonal());
        rims.iter().all(|r| (p - q).dot(r.out) <= eps)
    }

    /// The direction the triangles nearest p face (their winding: outward for a solid's faces).
    pub fn outward_at(&self, p: V3) -> Option<V3> {
        let (_, ti, _) = self.tree.closest(p)?;
        let t = self.tris[ti];
        let (a, b, c) = (self.verts[t[0] as usize], self.verts[t[1] as usize], self.verts[t[2] as usize]);
        Some((b - a).cross(c - a))
    }

    /// The distance from p to the face's boundary.
    pub fn rim_distance(&self, p: V3) -> f64 {
        self.rim_segs.iter().map(|(a, b)| closest_on_segment(p, *a, *b).0.distance(p)).fold(f64::INFINITY, f64::min)
    }

    /// The surface of the neighbouring face across the boundary nearest p.
    pub fn neighbor_at(&self, p: V3) -> Option<&Field> {
        let (_, _, rims) = self.rims_at(p)?;
        rims.iter().find_map(|r| r.neighbor).map(|k| &self.neighbors[k].1)
    }
}

/// A curve two trimmed faces share.
#[derive(Clone, Debug)]
pub struct FaceCurve {
    /// points on both surfaces, in order; a closed curve repeats its first point at the end
    pub pts: Vec<V3>,
    pub closed: bool,
    /// whether each end lies exactly on the neighbouring surface where it leaves a face
    pub exact_ends: [bool; 2],
    /// the exact geometry (None when no curve within tolerance was found)
    pub geom: Option<EdgeGeom>,
}

impl FaceCurve {
    /// The length of the exact curve, or of the traced points when there is none.
    pub fn length(&self) -> f64 {
        match &self.geom {
            Some(g) => g.length(),
            None => self.pts.windows(2).map(|w| (w[1] - w[0]).length()).sum(),
        }
    }
}

fn near_polyline(p: V3, pts: &[V3]) -> f64 {
    let mut d = f64::INFINITY;
    for w in pts.windows(2) {
        d = d.min(closest_on_segment(p, w[0], w[1]).0.distance(p));
    }
    d
}

/// Where the curve leaves a face, between a point on both faces (`inside`) and the first one
/// that is not (`outside`): by bisection along the curve, then pulled onto the surface of the
/// neighbour across the boundary. Returns the point and whether it is exact.
fn crossing(a: &TrimmedFace, b: &TrimmedFace, mut lo: V3, mut hi: V3, o: &MarchOpts) -> (V3, bool) {
    let (fa, fb) = (&a.field, &b.field);
    for _ in 0..60 {
        if (hi - lo).length() <= 4.0 * o.tol {
            break;
        }
        let m = refine(fa, fb, (lo + hi) * 0.5, o.tol).unwrap_or((lo + hi) * 0.5);
        if a.contains(m) && b.contains(m) {
            lo = m;
        } else {
            hi = m;
        }
    }
    // the face it left, and its neighbour there
    let leaving = if !a.contains(hi) { a } else { b };
    if let Some(n) = leaving.neighbor_at(hi) {
        if let Some(x) = refine_all(&[fa, fb, n], lo, o.tol) {
            if (x - lo).length() <= 4.0 * (a.slack + b.slack + leaving.rim_sag) + 10.0 * o.tol {
                return (x, true);
            }
        }
    }
    (lo, false)
}

/// Takes out the points before the last one that lie past it, `way` being the direction the
/// curve ran there. A face's triangles reach past a round boundary by the chords' sag, so the
/// trace may have gone on beyond the point the end was put back to; left in, the curve would
/// turn back on itself and leave its end the wrong way. False when nothing of it remains: the
/// curve only ran between the chords and the boundary.
fn end_at_last(pts: &mut Vec<V3>, way: V3) -> bool {
    while let [.., p, q] = pts[..] {
        if way == V3::ZERO || (q - p).dot(way) > 0.0 {
            return true;
        }
        if pts.len() == 2 {
            return false;
        }
        pts.remove(pts.len() - 2);
    }
    false
}

/// Every curve the faces `a` and `b` share, clipped to both. `tol`: how close the exact
/// geometry must follow the curve.
pub fn face_face(a: &TrimmedFace, b: &TrimmedFace, tol: f64) -> Vec<FaceCurve> {
    if !a.bbox.intersects(&b.bbox, a.slack + b.slack) {
        return vec![];
    }
    let (fa, fb) = (&a.field, &b.field);
    if matches!(analytic(fa, fb), Analytic::Coincident | Analytic::Empty) {
        return vec![];
    }
    let mut ov = BBox::default();
    ov.add(a.bbox.min.max(b.bbox.min));
    ov.add(a.bbox.max.min(b.bbox.max));
    let size = ov.diagonal().max(a.slack + b.slack).max(1e-9);
    let mut o = MarchOpts::for_size(size);
    o.chord = (1e-4 * size).max(tol * 0.1);
    o.tol = (1e-4 * tol).max(1e-13 * (1.0 + size));
    o.max_step = 0.05 * size;
    let cover = (20.0 * o.chord).max(1e-6 * size);
    let stop = |p: V3| !(a.contains(p) && b.contains(p));
    let mut out: Vec<FaceCurve> = vec![];
    for (s0, s1) in a.tree().intersection_segments(b.tree()) {
        let Some(seed) = refine(fa, fb, (s0 + s1) * 0.5, o.tol) else { continue };
        if out.iter().any(|c| near_polyline(seed, &c.pts) <= cover) || stop(seed) {
            continue;
        }
        let Some(t) = tangent(fa, fb, seed) else { continue };
        let fwd = trace_until(fa, fb, seed, t, None, Some(&stop), &o);
        if fwd.pts.is_empty() {
            continue;
        }
        if fwd.end == MarchEnd::Closed {
            out.push(FaceCurve { pts: fwd.pts, closed: true, exact_ends: [true, true], geom: None });
            continue;
        }
        let back = trace_until(fa, fb, seed, -t, None, Some(&stop), &o);
        let mut ends = [false, false];
        // the way the curve ran at each end before it was put on the boundary
        let mut ways = [V3::ZERO; 2];
        let mut tail = |mut pts: Vec<V3>, end: MarchEnd, k: usize| -> Vec<V3> {
            if end == MarchEnd::Stopped && pts.len() >= 2 {
                let n = pts.len();
                let (x, exact) = crossing(a, b, pts[n - 2], pts[n - 1], &o);
                ways[k] = pts[n - 1] - pts[n - 2];
                pts[n - 1] = x;
                ends[k] = exact;
            }
            pts
        };
        let b_pts = tail(back.pts, back.end, 0);
        let f_pts = tail(fwd.pts, fwd.end, 1);
        let mut pts: Vec<V3> = b_pts.into_iter().rev().collect();
        pts.pop(); // the seed, which starts the forward trace too
        pts.extend(f_pts);
        if !end_at_last(&mut pts, ways[1]) {
            continue;
        }
        pts.reverse();
        let runs = end_at_last(&mut pts, ways[0]);
        pts.reverse();
        if !runs {
            continue;
        }
        pts.dedup_by(|p, q| (*p - *q).length() <= o.tol);
        if pts.len() >= 2 && pts.windows(2).map(|w| (w[1] - w[0]).length()).sum::<f64>() > tol {
            out.push(FaceCurve { pts, closed: false, exact_ends: ends, geom: None });
        }
    }
    // a curve along the boundary of either face is where the faces touch, not where they
    // cross: keep only curves that pass through the inside of both
    let margin = 1e-6 * size + a.slack + b.slack;
    out.retain(|c| {
        let n = c.pts.len();
        (0..=8).map(|k| c.pts[(k * (n - 1)) / 8]).any(|p| a.rim_distance(p) > margin && b.rim_distance(p) > margin)
    });
    // exact geometry, through about 64 of the traced points
    for c in &mut out {
        let k = (c.pts.len() / 64).max(1);
        let mut anchors: Vec<V3> = c.pts.iter().step_by(k).copied().collect();
        if anchors.last() != c.pts.last() {
            anchors.push(*c.pts.last().unwrap());
        }
        c.geom = edge_curve(&a.surface, &b.surface, &anchors, c.closed, tol);
    }
    out
}

/// The curves between the faces of two bodies: (face of a, face of b, curve).
pub fn body_body(a: &[TrimmedFace], b: &[TrimmedFace], tol: f64) -> Vec<(usize, usize, FaceCurve)> {
    let mut out = vec![];
    for (i, fa) in a.iter().enumerate() {
        for (j, fb) in b.iter().enumerate() {
            if !fa.bbox.intersects(&fb.bbox, fa.slack + fb.slack) {
                continue;
            }
            for c in face_face(fa, fb, tol) {
                out.push((i, j, c));
            }
        }
    }
    out
}

/// Triangles of a surface patch for tests and callers without a mesh: the (u, v) rectangle
/// [u0, u1] × [v0, v1] sampled n × m.
pub fn patch_triangles(s: &Surface, u: (f64, f64), v: (f64, f64), n: usize, m: usize) -> (Vec<V3>, Vec<[u32; 3]>) {
    let (n, m) = (n.max(1), m.max(1));
    let mut verts = vec![];
    for j in 0..=m {
        for i in 0..=n {
            let (uu, vv) = (u.0 + (u.1 - u.0) * i as f64 / n as f64, v.0 + (v.1 - v.0) * j as f64 / m as f64);
            verts.push(s.eval(uu, vv));
        }
    }
    let id = |i: usize, j: usize| (j * (n + 1) + i) as u32;
    let mut tris = vec![];
    for j in 0..m {
        for i in 0..n {
            tris.push([id(i, j), id(i + 1, j), id(i + 1, j + 1)]);
            tris.push([id(i, j), id(i + 1, j + 1), id(i, j + 1)]);
        }
    }
    (verts, tris)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::{PI, TAU};

    fn cylinder(o: V3, z: V3, r: f64) -> Surface {
        let z = z.normalize();
        let x = z.any_orthonormal_vector();
        Surface::Cylinder { o, x, y: z.cross(x), z, r }
    }

    fn patch(s: &Surface, u: (f64, f64), v: (f64, f64), n: usize, m: usize, nb: &dyn Fn(V3, V3) -> Option<Surface>) -> TrimmedFace {
        let (verts, tris) = patch_triangles(s, u, v, n, m);
        TrimmedFace::new(s.clone(), verts, tris, nb).expect("face")
    }

    #[test]
    fn a_square_knows_its_inside() {
        let p = Surface::Plane { o: V3::ZERO, x: V3::X, y: V3::Y };
        let f = patch(&p, (0.0, 2.0), (0.0, 1.0), 4, 2, &|_, _| None);
        assert!(f.contains(V3::new(1.0, 0.5, 0.0)));
        assert!(f.contains(V3::new(2.0, 1.0, 0.0)));
        assert!(!f.contains(V3::new(2.001, 0.5, 0.0)));
        assert!(!f.contains(V3::new(1.0, -0.001, 0.0)));
        assert!(!f.contains(V3::new(1.0, 0.5, 0.01)), "off the surface");
    }

    #[test]
    fn a_cylinder_patch_inside_follows_the_surface_not_the_chords() {
        let c = cylinder(V3::ZERO, V3::Z, 5.0);
        let f = patch(&c, (0.0, PI), (0.0, 3.0), 8, 2, &|_, _| None);
        // a point on the true surface between two chord lines bulges out by the sagitta
        let p = c.eval(PI / 16.0, 1.0);
        assert!(f.contains(p), "slack {}", f.slack);
        assert!(!f.contains(c.eval(-0.01, 1.0)));
        assert!(!f.contains(c.eval(1.0, 3.01)));
    }

    #[test]
    fn slanted_plane_through_a_cylinder_patch_is_one_ellipse() {
        // a half cylinder of radius 2 between z = 0 and z = 4, its ends capped by the planes
        // z = 0 and z = 4 (the neighbours); a slanted plane cuts it in half an ellipse
        let c = cylinder(V3::ZERO, V3::Z, 2.0);
        let bottom = Surface::Plane { o: V3::ZERO, x: V3::X, y: V3::Y };
        let top = Surface::Plane { o: V3::new(0.0, 0.0, 4.0), x: V3::X, y: V3::Y };
        let nb = |a: V3, b: V3| -> Option<Surface> {
            if a.z.abs() < 1e-9 && b.z.abs() < 1e-9 {
                Some(bottom.clone())
            } else if (a.z - 4.0).abs() < 1e-9 && (b.z - 4.0).abs() < 1e-9 {
                Some(top.clone())
            } else {
                None
            }
        };
        let cyl = patch(&c, (0.0, TAU), (0.0, 4.0), 32, 4, &nb);
        // the plane z = 2 + x/2 over a big square: it stays between the caps (1 ≤ z ≤ 3)
        let n = V3::new(-0.5, 0.0, 1.0).normalize();
        let pl = Surface::Plane { o: V3::new(0.0, 0.0, 2.0), x: V3::Y, y: n.cross(V3::Y) };
        let plane = patch(&pl, (-5.0, 5.0), (-5.0, 5.0), 4, 4, &|_, _| None);
        let curves = face_face(&cyl, &plane, 1e-7);
        assert_eq!(curves.len(), 1, "{curves:?}");
        let c0 = &curves[0];
        assert!(c0.closed);
        assert!(matches!(c0.geom, Some(EdgeGeom::Ellipse { .. })), "{:?}", c0.geom);
        // circumference of the ellipse with semi-axes 2·√1.25 and 2
        let (a, b) = (2.0 * 1.25f64.sqrt(), 2.0);
        let h = ((a - b) / (a + b)).powi(2);
        let ramanujan = PI * (a + b) * (1.0 + 3.0 * h / (10.0 + (4.0 - 3.0 * h).sqrt()));
        assert!((c0.length() - ramanujan).abs() < 1e-3 * ramanujan, "{} vs {ramanujan}", c0.length());
    }

    #[test]
    fn steep_plane_leaves_through_the_caps_exactly() {
        let c = cylinder(V3::ZERO, V3::Z, 2.0);
        let bottom = Surface::Plane { o: V3::ZERO, x: V3::X, y: V3::Y };
        let top = Surface::Plane { o: V3::new(0.0, 0.0, 4.0), x: V3::X, y: V3::Y };
        let nb = |a: V3, b: V3| -> Option<Surface> {
            if a.z.abs() < 1e-9 && b.z.abs() < 1e-9 {
                Some(bottom.clone())
            } else if (a.z - 4.0).abs() < 1e-9 && (b.z - 4.0).abs() < 1e-9 {
                Some(top.clone())
            } else {
                None
            }
        };
        let cyl = patch(&c, (0.0, TAU), (0.0, 4.0), 32, 4, &nb);
        // z = 2 + 3x: leaves the band 0 ≤ z ≤ 4 at x = ±2/3, so two open arcs
        let n = V3::new(-3.0, 0.0, 1.0).normalize();
        let pl = Surface::Plane { o: V3::new(0.0, 0.0, 2.0), x: V3::Y, y: n.cross(V3::Y) };
        let plane = patch(&pl, (-5.0, 5.0), (-5.0, 5.0), 4, 4, &|_, _| None);
        let curves = face_face(&cyl, &plane, 1e-7);
        assert_eq!(curves.len(), 2, "{curves:?}");
        for c in &curves {
            assert!(!c.closed);
            assert_eq!(c.exact_ends, [true, true]);
            for p in [c.pts[0], *c.pts.last().unwrap()] {
                assert!(p.z.abs() < 1e-9 || (p.z - 4.0).abs() < 1e-9, "end {p:?} on a cap");
                assert!(((p.x * p.x + p.y * p.y).sqrt() - 2.0).abs() < 1e-9);
                assert!((p.z - 2.0 - 3.0 * p.x).abs() < 1e-9);
            }
            assert!(matches!(c.geom, Some(EdgeGeom::Ellipse { .. })), "{:?}", c.geom);
        }
    }

    #[test]
    fn crossing_cylinder_patches_give_two_saddle_loops() {
        let a = cylinder(V3::ZERO, V3::Z, 2.0);
        let b = cylinder(V3::ZERO, V3::X, 1.0);
        let fa = patch(&a, (0.0, TAU), (-3.0, 3.0), 48, 6, &|_, _| None);
        let fb = patch(&b, (0.0, TAU), (-3.0, 3.0), 32, 6, &|_, _| None);
        let curves = face_face(&fa, &fb, 1e-6);
        assert_eq!(curves.len(), 2, "{}", curves.len());
        for c in &curves {
            assert!(c.closed);
            assert!(matches!(c.geom, Some(EdgeGeom::Spline { .. })));
            for p in &c.pts {
                assert!(fa.field.value(*p).abs() < 1e-9 && fb.field.value(*p).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn faces_meeting_along_an_edge_only_touch() {
        // an L of two squares sharing the edge x = 1, z = 0: their planes cross along it, but
        // the faces only touch there
        let floor = Surface::Plane { o: V3::ZERO, x: V3::X, y: V3::Y };
        let wall = Surface::Plane { o: V3::new(1.0, 0.0, 0.0), x: V3::Y, y: V3::Z };
        let f1 = patch(&floor, (0.0, 1.0), (0.0, 1.0), 2, 2, &|_, _| None);
        let f2 = patch(&wall, (0.0, 1.0), (0.0, 1.0), 2, 2, &|_, _| None);
        assert!(face_face(&f1, &f2, 1e-7).is_empty());
        // moved half a unit in, the wall crosses the floor in a line
        let wall2 = Surface::Plane { o: V3::new(0.5, 0.0, -0.5), x: V3::Y, y: V3::Z };
        let f3 = patch(&wall2, (0.0, 1.0), (0.0, 1.0), 2, 2, &|_, _| None);
        let cs = face_face(&f1, &f3, 1e-7);
        assert_eq!(cs.len(), 1);
        assert!(matches!(cs[0].geom, Some(EdgeGeom::Line { .. })));
        assert!((cs[0].length() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn faces_apart_or_coincident_share_no_curve() {
        let p = Surface::Plane { o: V3::ZERO, x: V3::X, y: V3::Y };
        let f1 = patch(&p, (0.0, 1.0), (0.0, 1.0), 1, 1, &|_, _| None);
        let f2 = patch(&p, (0.5, 1.5), (0.0, 1.0), 1, 1, &|_, _| None);
        assert!(face_face(&f1, &f2, 1e-7).is_empty());
        let q = Surface::Plane { o: V3::new(5.0, 0.0, 0.0), x: V3::Y, y: V3::Z };
        let f3 = patch(&q, (0.0, 1.0), (0.0, 1.0), 1, 1, &|_, _| None);
        assert!(face_face(&f1, &f3, 1e-7).is_empty());
    }
}
