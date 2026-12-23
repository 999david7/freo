//! The exact curve of an edge between two faces, from the points a mesh puts along it.
//!
//! A boolean on the polygon model leaves each edge where two exact faces meet as a chain of
//! points that lie on both surfaces (after `exact_snap`). This finds the curve that chain
//! samples: the line, circle or ellipse the closed forms give when every point is on it, or the
//! traced intersection through the points, fitted as a cubic B-spline within tolerance. The
//! curve runs in the direction of the points.

use super::analytic::{analytic, distance_to, Analytic};
use super::field::Field;
use super::fit::fit_cubic;
use super::march::{refine, trace_through, MarchOpts};
use crate::kernel::brep::Surface;
use crate::kernel::intersect::Section;
use crate::kernel::math::*;
use crate::kernel::spline::NurbsCurve;
use std::f64::consts::TAU;

/// The exact geometry of an edge. Circles and ellipses run counter-clockwise about x × y, with
/// the parameter (angle, eccentric angle) going from t0 up to t1.
#[derive(Clone, Debug)]
pub enum EdgeGeom {
    Line { a: V3, b: V3 },
    Circle { c: V3, x: V3, y: V3, r: f64, t0: f64, t1: f64 },
    Ellipse { c: V3, x: V3, y: V3, a: f64, b: f64, t0: f64, t1: f64 },
    /// a cubic B-spline through traced points; `err` is its largest distance from the true curve
    Spline { curve: NurbsCurve, err: f64 },
}

impl EdgeGeom {
    /// The point at the fraction s ∈ [0, 1] of the edge's parameter range.
    pub fn at(&self, s: f64) -> V3 {
        match self {
            EdgeGeom::Line { a, b } => *a + (*b - *a) * s,
            EdgeGeom::Circle { c, x, y, r, t0, t1 } => {
                let t = t0 + (t1 - t0) * s;
                *c + (*x * t.cos() + *y * t.sin()) * *r
            }
            EdgeGeom::Ellipse { c, x, y, a, b, t0, t1 } => {
                let t = t0 + (t1 - t0) * s;
                *c + *x * (a * t.cos()) + *y * (b * t.sin())
            }
            EdgeGeom::Spline { curve, .. } => {
                let (d0, d1) = curve.domain();
                curve.eval(d0 + (d1 - d0) * s)
            }
        }
    }

    /// The derivative d/ds of `at`.
    pub fn deriv(&self, s: f64) -> V3 {
        match self {
            EdgeGeom::Line { a, b } => *b - *a,
            EdgeGeom::Circle { x, y, r, t0, t1, .. } => {
                let t = t0 + (t1 - t0) * s;
                (*y * t.cos() - *x * t.sin()) * (*r * (t1 - t0))
            }
            EdgeGeom::Ellipse { x, y, a, b, t0, t1, .. } => {
                let t = t0 + (t1 - t0) * s;
                (*y * (b * t.cos()) - *x * (a * t.sin())) * (t1 - t0)
            }
            EdgeGeom::Spline { curve, .. } => {
                let (d0, d1) = curve.domain();
                curve.deriv(d0 + (d1 - d0) * s) * (d1 - d0)
            }
        }
    }

    /// The parameter s of the point of the edge nearest p, starting the search at `guess`.
    pub fn param_near(&self, p: V3, guess: f64) -> f64 {
        let mut s = guess;
        for _ in 0..30 {
            let (q, d) = (self.at(s), self.deriv(s));
            let h = 1e-6;
            let d2 = (self.deriv(s + h) - self.deriv(s - h)) / (2.0 * h);
            let g = (q - p).dot(d);
            let gg = d.dot(d) + (q - p).dot(d2);
            if gg.abs() < 1e-300 {
                break;
            }
            let step = g / gg;
            s -= step.clamp(-0.25, 0.25);
            if step.abs() < 1e-15 {
                break;
            }
        }
        s
    }

    /// The arc length of the edge.
    pub fn length(&self) -> f64 {
        match self {
            EdgeGeom::Line { a, b } => (*b - *a).length(),
            EdgeGeom::Circle { r, t0, t1, .. } => r * (t1 - t0).abs(),
            EdgeGeom::Ellipse { a, b, t0, t1, .. } => {
                // Gauss–Legendre on 64 pieces: |p'(t)| = √(a² sin² t + b² cos² t)
                let n = 64;
                let (g, w) = ([-0.861_136_311_594_052_6, -0.339_981_043_584_856_3, 0.339_981_043_584_856_3, 0.861_136_311_594_052_6], [0.347_854_845_137_453_9, 0.652_145_154_862_546_1, 0.652_145_154_862_546_1, 0.347_854_845_137_453_9]);
                let h = (t1 - t0) / n as f64;
                let mut s = 0.0;
                for i in 0..n {
                    let m = t0 + h * (i as f64 + 0.5);
                    for k in 0..4 {
                        let t = m + 0.5 * h * g[k];
                        s += w[k] * (a * a * t.sin().powi(2) + b * b * t.cos().powi(2)).sqrt();
                    }
                }
                (s * 0.5 * h).abs()
            }
            EdgeGeom::Spline { curve, .. } => curve.length(),
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            EdgeGeom::Line { .. } => "line",
            EdgeGeom::Circle { .. } => "circle",
            EdgeGeom::Ellipse { .. } => "ellipse",
            EdgeGeom::Spline { .. } => "spline",
        }
    }
}

/// The total signed turn of the points about the axis (c, n).
fn turn_about(pts: &[V3], c: V3, n: V3) -> f64 {
    let mut s = 0.0;
    for w in pts.windows(2) {
        s += (w[0] - c).cross(w[1] - c).dot(n);
    }
    s
}

/// Angles of the points in the frame (x, y) with axis scales (a, b), unwrapped to run
/// continuously from the first.
fn unwrapped_angles(pts: &[V3], c: V3, x: V3, y: V3, a: f64, b: f64) -> Vec<f64> {
    let mut out: Vec<f64> = Vec::with_capacity(pts.len());
    for p in pts {
        let d = *p - c;
        let t = (d.dot(y) / b).atan2(d.dot(x) / a);
        let t = match out.last() {
            Some(&prev) => prev + ((t - prev + std::f64::consts::PI).rem_euclid(TAU) - std::f64::consts::PI),
            None => t,
        };
        out.push(t);
    }
    out
}

/// A conic arc through the points (a circle when a = b): the frame turned so the points run
/// counter-clockwise, the parameter range from the first point to the last.
fn conic_arc(pts: &[V3], closed: bool, c: V3, x: V3, y: V3, a: f64, b: f64) -> Option<(V3, V3, f64, f64)> {
    let n = x.cross(y);
    let y = if turn_about(pts, c, n) < 0.0 { -y } else { y };
    let ang = unwrapped_angles(pts, c, x, y, a, b);
    let t0 = ang[0];
    let t1 = if closed { t0 + TAU } else { *ang.last()? };
    // the points must advance monotonically (no back-and-forth over the conic)
    if ang.windows(2).any(|w| w[1] < w[0] - 1e-9) || t1 <= t0 {
        return None;
    }
    Some((x, y, t0, t1))
}

fn from_section(s: &Section, pts: &[V3], closed: bool) -> Option<EdgeGeom> {
    match s {
        Section::Line(..) if !closed => Some(EdgeGeom::Line { a: pts[0], b: *pts.last()? }),
        Section::Circle { c, n, r } => {
            let n = safe_norm(*n, V3::Z);
            let x = safe_norm(pts[0] - *c - n * (pts[0] - *c).dot(n), n.any_orthonormal_vector());
            let y = n.cross(x);
            let (x, y, t0, t1) = conic_arc(pts, closed, *c, x, y, *r, *r)?;
            Some(EdgeGeom::Circle { c: *c, x, y, r: *r, t0, t1 })
        }
        Section::Ellipse { c, a, b } => {
            let (la, lb) = (a.length(), b.length());
            if la <= 0.0 || lb <= 0.0 {
                return None;
            }
            let (x, y, t0, t1) = conic_arc(pts, closed, *c, *a / la, *b / lb, la, lb)?;
            Some(EdgeGeom::Ellipse { c: *c, x, y, a: la, b: lb, t0, t1 })
        }
        _ => None,
    }
}

/// The exact curve of the edge through `pts` between the surfaces `s1` and `s2` (`closed`: the
/// last point repeats the first). `tol`: how far the points may lie from the surfaces and the
/// curve from the true intersection. None when the points are not on both surfaces, the
/// surfaces coincide, or no curve within tolerance is found.
pub fn edge_curve(s1: &Surface, s2: &Surface, pts: &[V3], closed: bool, tol: f64) -> Option<EdgeGeom> {
    if pts.len() < 2 || !(tol > 0.0) {
        return None;
    }
    let (f1, f2) = (Field::of(s1), Field::of(s2));
    if pts.iter().any(|p| f1.value(*p).abs() > tol || f2.value(*p).abs() > tol) {
        return None;
    }
    let an = analytic(&f1, &f2);
    match &an {
        Analytic::Coincident | Analytic::Empty => return None,
        Analytic::Curves(cs) => {
            for s in cs {
                if pts.iter().all(|p| distance_to(s, *p) <= tol) {
                    if let Some(g) = from_section(s, pts, closed) {
                        return Some(g);
                    }
                }
            }
        }
        Analytic::Unknown => {}
    }
    // trace the curve through the points and fit it
    let mut bb = BBox::default();
    for p in pts {
        bb.add(*p);
    }
    let size = bb.diagonal().max(tol * 1e3);
    let mut o = MarchOpts::for_size(size);
    o.chord = (1e-4 * size).max(tol);
    o.tol = (1e-4 * tol).max(1e-14 * (1.0 + size));
    let anchors: Vec<V3> = pts.iter().map(|p| refine(&f1, &f2, *p, o.tol).unwrap_or(*p)).collect();
    let dist = |p: V3| refine(&f1, &f2, p, o.tol).map_or(f64::INFINITY, |q| (q - p).length());
    // a trace too coarse for the tolerance is traced again with shorter steps (a quarter of
    // the spacing cuts the cubic's error about 256-fold)
    for _ in 0..3 {
        let dense = trace_through(&f1, &f2, &anchors, &o)?;
        let fit = fit_cubic(&dense, &dist, tol)?;
        if fit.err <= tol {
            return Some(EdgeGeom::Spline { curve: fit.curve, err: fit.err });
        }
        o.chord /= 16.0;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    fn cylinder(o: V3, z: V3, r: f64) -> Surface {
        let z = z.normalize();
        let x = z.any_orthonormal_vector();
        Surface::Cylinder { o, x, y: z.cross(x), z, r }
    }

    #[test]
    fn slanted_cut_is_an_ellipse_running_with_the_points() {
        let cyl = cylinder(V3::ZERO, V3::Z, 2.0);
        let n = V3::new(0.0, 0.6, 1.0).normalize();
        let plane = Surface::Plane { o: V3::ZERO, x: V3::X, y: n.cross(V3::X) };
        // points along the ellipse, clockwise seen from +z, over half a turn
        let pts: Vec<V3> = (0..=16).map(|i| {
            let a = -(i as f64) / 16.0 * PI;
            let (x, y) = (2.0 * a.cos(), 2.0 * a.sin());
            V3::new(x, y, -(n.y * y) / n.z)
        }).collect();
        let g = edge_curve(&plane, &cyl, &pts, false, 1e-7).expect("curve");
        assert_eq!(g.kind(), "ellipse");
        assert!((g.at(0.0) - pts[0]).length() < 1e-9);
        assert!((g.at(1.0) - pts[16]).length() < 1e-9);
        assert!((g.at(0.5) - pts[8]).length() < 1e-9);
    }

    #[test]
    fn closed_circle_on_a_sphere() {
        let s = Surface::Sphere { o: V3::ZERO, x: V3::X, y: V3::Y, z: V3::Z, r: 5.0 };
        let p = Surface::Plane { o: V3::new(0.0, 0.0, 3.0), x: V3::X, y: V3::Y };
        let mut pts: Vec<V3> = (0..12).map(|i| {
            let a = i as f64 / 12.0 * TAU;
            V3::new(4.0 * a.cos(), 4.0 * a.sin(), 3.0)
        }).collect();
        pts.push(pts[0]);
        let g = edge_curve(&s, &p, &pts, true, 1e-7).expect("circle");
        let EdgeGeom::Circle { r, t0, t1, .. } = g else { panic!("{g:?}") };
        assert!((r - 4.0).abs() < 1e-12 && ((t1 - t0) - TAU).abs() < 1e-12);
    }

    #[test]
    fn crossing_cylinders_give_a_spline_on_both() {
        let a = cylinder(V3::ZERO, V3::Z, 2.0);
        let b = cylinder(V3::ZERO, V3::X, 1.0);
        let (fa, fb) = (Field::of(&a), Field::of(&b));
        // the mesh's points: 16 around the saddle loop
        let mut pts: Vec<V3> = (0..16).map(|i| {
            let t = i as f64 / 16.0 * TAU;
            let (y, z) = (t.cos(), t.sin());
            V3::new((4.0 - y * y).sqrt(), y, z)
        }).collect();
        pts.push(pts[0]);
        let tol = 1e-7;
        let g = edge_curve(&a, &b, &pts, true, tol).expect("spline");
        let EdgeGeom::Spline { curve, err } = &g else { panic!("{g:?}") };
        assert!(*err <= tol);
        for i in 0..=200 {
            let p = curve.eval(i as f64 / 200.0);
            assert!(fa.value(p).abs() <= 2.0 * tol && fb.value(p).abs() <= 2.0 * tol, "{i}: {} {}", fa.value(p), fb.value(p));
        }
        // far tighter than a spline through the 16 mesh points alone
        let coarse = NurbsCurve::interpolate(&pts, 3).unwrap();
        let worst = (0..=200).map(|i| fa.value(coarse.eval(i as f64 / 200.0)).abs().max(fb.value(coarse.eval(i as f64 / 200.0)).abs())).fold(0.0, f64::max);
        assert!(worst > 100.0 * tol, "{worst}");
    }

    #[test]
    fn points_off_the_surfaces_are_refused() {
        let a = cylinder(V3::ZERO, V3::Z, 2.0);
        let p = Surface::Plane { o: V3::ZERO, x: V3::X, y: V3::Y };
        assert!(edge_curve(&a, &p, &[V3::new(2.0, 0.0, 0.0), V3::new(0.0, 2.1, 0.0)], false, 1e-7).is_none());
    }

    #[test]
    fn ellipse_length_matches_ramanujan() {
        let g = EdgeGeom::Ellipse { c: V3::ZERO, x: V3::X, y: V3::Y, a: 3.0, b: 1.0, t0: 0.4, t1: 0.4 + TAU };
        let h: f64 = (2.0f64 / 4.0).powi(2);
        let ramanujan = PI * 4.0 * (1.0 + 3.0 * h / (10.0 + (4.0 - 3.0 * h).sqrt()));
        assert!((g.length() - ramanujan).abs() < 1e-4 * ramanujan, "{} vs {ramanujan}", g.length());
        let c = EdgeGeom::Circle { c: V3::ZERO, x: V3::X, y: V3::Y, r: 2.0, t0: 0.0, t1: PI };
        assert!((c.length() - 2.0 * PI).abs() < 1e-12);
    }

    #[test]
    fn generator_line_of_a_cylinder() {
        let a = cylinder(V3::ZERO, V3::Z, 2.0);
        let p = Surface::Plane { o: V3::new(1.0, 0.0, 0.0), x: V3::Y, y: V3::Z };
        let y = 3f64.sqrt();
        let g = edge_curve(&a, &p, &[V3::new(1.0, y, -1.0), V3::new(1.0, y, 0.0), V3::new(1.0, y, 4.0)], false, 1e-9).expect("line");
        assert_eq!(g.kind(), "line");
    }
}
