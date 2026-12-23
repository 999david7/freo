//! Surface–surface intersection (SSI): the curves two exact surfaces share.
//!
//! The first stage of the exact B-rep kernel: everything that splits faces along true curves
//! (booleans, rounds that meet, section cuts, edge curves written to STEP) starts here.
//!
//! - `field`: every surface as a signed distance field with gradient and Hessian;
//! - `analytic`: the closed forms (lines, circles and conics of planes and quadrics, circles of
//!   coaxial surfaces of revolution, lines of parallel cylinders);
//! - `march`: predictor–corrector tracing of curves without a closed form, with curvature-based
//!   steps, closure, target and singularity detection;
//! - `fit`: cubic B-splines through traced points within a tolerance;
//! - `edge`: the exact curve of an edge between two faces from the points of a mesh edge chain;
//! - `trim`: face–face intersection of trimmed faces (an exact surface plus the triangles it
//!   covers and its neighbours' surfaces): curves clipped to both faces, with exact ends.
//!
//! `intersect` combines them: the closed form when there is one, otherwise every branch inside
//! a box, found from seeds on a grid and traced in both directions.

pub mod analytic;
pub mod edge;
pub mod field;
pub mod fit;
pub mod graph;
pub mod march;
pub mod pcurve;
pub mod trim;

pub use analytic::{analytic, Analytic};
pub use edge::{edge_curve, EdgeGeom};
pub use field::Field;
pub use graph::{build as build_graph, curve_moments, split_at_crossings, split_at_points, CurveGraph, GCurve, Moments};
pub use march::{refine, refine_all, trace, trace_until, MarchEnd, MarchOpts, Trace};
pub use pcurve::{crossings as uv_crossings, pcurve, Pcurve, UvCross};
pub use trim::{body_body, face_face, FaceCurve, TrimmedFace};

use crate::kernel::brep::Surface;
use crate::kernel::intersect::Section;
use crate::kernel::math::*;

/// One branch of an intersection inside a box.
#[derive(Clone, Debug)]
pub enum Branch {
    /// a closed-form curve (unbounded lines and open conics are not clipped to the box)
    Exact(Section),
    /// a traced curve: points on both surfaces; `closed` when the last repeats the first
    Traced { pts: Vec<V3>, closed: bool },
}

/// The intersection of two surfaces within a box.
#[derive(Clone, Debug)]
pub enum Intersection {
    Empty,
    Coincident,
    Branches(Vec<Branch>),
}

impl Intersection {
    pub fn branches(&self) -> &[Branch] {
        match self {
            Intersection::Branches(b) => b,
            _ => &[],
        }
    }
}

/// Seeds for tracing: points of a grid over the box pulled onto both surfaces.
fn seeds(f1: &Field, f2: &Field, b: &BBox, n: usize, tol: f64) -> Vec<V3> {
    let size = b.size();
    let mut out = vec![];
    for i in 0..n {
        for j in 0..n {
            for k in 0..n {
                let s = V3::new((i as f64 + 0.5) / n as f64, (j as f64 + 0.5) / n as f64, (k as f64 + 0.5) / n as f64);
                let p = b.min + size * s;
                if let Some(q) = refine(f1, f2, p, tol) {
                    let inside = q.cmpge(b.min - V3::splat(tol)).all() && q.cmple(b.max + V3::splat(tol)).all();
                    if inside && march::tangent(f1, f2, q).is_some() {
                        out.push(q);
                    }
                }
            }
        }
    }
    out
}

/// Distance from p to the polyline.
fn near_polyline(p: V3, pts: &[V3]) -> f64 {
    let mut d = f64::INFINITY;
    for w in pts.windows(2) {
        d = d.min(closest_on_segment(p, w[0], w[1]).0.distance(p));
    }
    if pts.len() == 1 {
        d = pts[0].distance(p);
    }
    d
}

/// Every branch of the intersection of `s1` and `s2` inside `bounds`: the closed form when the
/// pair has one, otherwise traced from seeds on an `n³` grid (n = 0 picks 10).
pub fn intersect(s1: &Surface, s2: &Surface, bounds: &BBox, n: usize) -> Intersection {
    let (f1, f2) = (Field::of(s1), Field::of(s2));
    match analytic(&f1, &f2) {
        Analytic::Empty => return Intersection::Empty,
        Analytic::Coincident => return Intersection::Coincident,
        Analytic::Curves(cs) => return Intersection::Branches(cs.into_iter().map(Branch::Exact).collect()),
        Analytic::Unknown => {}
    }
    let size = bounds.diagonal().max(1e-9);
    let mut o = MarchOpts::for_size(size);
    o.chord = 1e-4 * size;
    o.bounds = Some(*bounds);
    let n = if n == 0 { 10 } else { n };
    let mut out: Vec<Branch> = vec![];
    let covered = |p: V3, out: &[Branch]| {
        out.iter().any(|b| match b {
            Branch::Traced { pts, .. } => near_polyline(p, pts) <= 0.5 * size / n as f64,
            Branch::Exact(_) => false,
        })
    };
    for s in seeds(&f1, &f2, bounds, n, o.tol) {
        if covered(s, &out) {
            continue;
        }
        let t = march::tangent(&f1, &f2, s).unwrap_or(V3::X);
        let fwd = trace(&f1, &f2, s, t, None, &o);
        if fwd.end == MarchEnd::Closed {
            out.push(Branch::Traced { pts: fwd.pts, closed: true });
            continue;
        }
        let back = trace(&f1, &f2, s, -t, None, &o);
        let mut pts: Vec<V3> = back.pts.into_iter().rev().collect();
        pts.pop();
        pts.extend(fwd.pts);
        if pts.len() >= 2 {
            out.push(Branch::Traced { pts, closed: false });
        }
    }
    if out.is_empty() {
        Intersection::Empty
    } else {
        Intersection::Branches(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cylinder(o: V3, z: V3, r: f64) -> Surface {
        let z = z.normalize();
        let x = z.any_orthonormal_vector();
        Surface::Cylinder { o, x, y: z.cross(x), z, r }
    }

    #[test]
    fn crossing_cylinders_have_two_loops() {
        let a = cylinder(V3::ZERO, V3::Z, 2.0);
        let b = cylinder(V3::ZERO, V3::X, 1.0);
        let bx = BBox { min: V3::splat(-3.0), max: V3::splat(3.0) };
        let r = intersect(&a, &b, &bx, 8);
        let loops: Vec<&Branch> = r.branches().iter().filter(|b| matches!(b, Branch::Traced { closed: true, .. })).collect();
        assert_eq!(loops.len(), 2, "{:?}", r.branches().len());
    }

    #[test]
    fn cylinder_through_a_sphere_off_axis() {
        // a cylinder of radius 1 whose axis passes 0.5 from the centre of a sphere of radius 3:
        // two closed loops, one above and one below
        let s = Surface::Sphere { o: V3::ZERO, x: V3::X, y: V3::Y, z: V3::Z, r: 3.0 };
        let c = cylinder(V3::new(0.5, 0.0, 0.0), V3::Z, 1.0);
        let bx = BBox { min: V3::splat(-4.0), max: V3::splat(4.0) };
        let r = intersect(&s, &c, &bx, 10);
        let loops: Vec<&Branch> = r.branches().iter().filter(|b| matches!(b, Branch::Traced { closed: true, .. })).collect();
        assert_eq!(loops.len(), 2);
        let (fs, fc) = (Field::of(&s), Field::of(&c));
        for b in loops {
            if let Branch::Traced { pts, .. } = b {
                assert!(pts.iter().all(|p| fs.value(*p).abs() < 1e-8 && fc.value(*p).abs() < 1e-8));
            }
        }
    }

    #[test]
    fn closed_forms_pass_through() {
        let s = Surface::Sphere { o: V3::ZERO, x: V3::X, y: V3::Y, z: V3::Z, r: 3.0 };
        let c = cylinder(V3::ZERO, V3::Z, 1.0);
        let bx = BBox { min: V3::splat(-4.0), max: V3::splat(4.0) };
        let r = intersect(&s, &c, &bx, 4);
        assert_eq!(r.branches().len(), 2);
        assert!(r.branches().iter().all(|b| matches!(b, Branch::Exact(Section::Circle { .. }))));
    }
}
