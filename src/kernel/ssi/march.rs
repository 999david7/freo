//! Tracing the curve two surfaces share, where it has no closed form.
//!
//! Predictor–corrector marching: from a point on both surfaces, step along the curve's tangent
//! t = ∇F₁ × ∇F₂, then pull the predicted point back onto both surfaces within the plane normal
//! to t (Newton on F₁ = F₂ = 0, t·(x − q) = 0). The step follows the curve's curvature, which
//! comes from the two Hessians, so the chords between consecutive points stay within the chord
//! tolerance; a step that jumps too far or turns too sharply is halved and tried again.
//!
//! A trace stops at a target point (the next vertex of an edge), when it closes on its start,
//! when it leaves a bounding box, at a singular point (where the surfaces touch, so t vanishes)
//! or after a point budget.

use super::field::Field;
use crate::kernel::math::*;
use glam::DMat3;

/// Marching settings.
#[derive(Clone, Copy, Debug)]
pub struct MarchOpts {
    /// how far a chord between consecutive points may stray from the curve
    pub chord: f64,
    /// how close a point must lie to both surfaces
    pub tol: f64,
    /// the longest step
    pub max_step: f64,
    /// the shortest step before the trace gives up
    pub min_step: f64,
    /// the largest turn of the tangent in one step (radians)
    pub max_turn: f64,
    /// the most points one trace makes
    pub max_points: usize,
    /// the trace stops when it leaves this box
    pub bounds: Option<BBox>,
}

impl MarchOpts {
    /// Settings for a curve of about `size` across: chords within 1e-5 of the size, points on
    /// the surfaces within 1e-10 of it.
    pub fn for_size(size: f64) -> MarchOpts {
        let s = size.max(1e-9);
        MarchOpts { chord: 1e-5 * s, tol: 1e-10 * (1.0 + s), max_step: 0.1 * s, min_step: 1e-9 * s, max_turn: 0.2, max_points: 20_000, bounds: None }
    }
}

/// Why a trace stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarchEnd {
    /// it reached the target point (the last point is the target)
    Target,
    /// it came back to its start (the last point repeats the first)
    Closed,
    /// it left the bounding box (the last point is the first one outside)
    LeftBounds,
    /// the stop condition held (the last point is the first one where it does)
    Stopped,
    /// the surfaces touch here, or the corrector failed even with the shortest step
    Singular,
    /// it used up its point budget
    Limit,
}

/// A traced curve.
#[derive(Clone, Debug)]
pub struct Trace {
    pub pts: Vec<V3>,
    pub end: MarchEnd,
}

/// The unit tangent of the intersection curve at p (None where the surfaces touch).
pub fn tangent(f1: &Field, f2: &Field, p: V3) -> Option<V3> {
    let (_, g1) = f1.eval(p);
    let (_, g2) = f2.eval(p);
    let t = g1.cross(g2);
    let l = t.length();
    let scale = g1.length() * g2.length();
    (l > 1e-7 * scale && l.is_finite()).then(|| t / l)
}

/// The sine of the angle between the surfaces at p (0 where they touch).
pub fn transversality(f1: &Field, f2: &Field, p: V3) -> f64 {
    let (_, g1) = f1.eval(p);
    let (_, g2) = f2.eval(p);
    let d = g1.length() * g2.length();
    if d <= 0.0 {
        0.0
    } else {
        g1.cross(g2).length() / d
    }
}

/// The curvature of the intersection curve at p in the tangent direction t: the curvature
/// vector κ lies in the normal plane, in the span of the gradients, with ∇Fᵢ·κ = −tᵀ∇²Fᵢ t.
pub fn curvature(f1: &Field, f2: &Field, p: V3, t: V3) -> f64 {
    let e1 = f1.eval2(p);
    let e2 = f2.eval2(p);
    let q1 = t.dot(e1.h * t);
    let q2 = t.dot(e2.h * t);
    let (a11, a12, a22) = (e1.g.dot(e1.g), e1.g.dot(e2.g), e2.g.dot(e2.g));
    let det = a11 * a22 - a12 * a12;
    if det.abs() <= 1e-14 * a11 * a22 {
        return f64::INFINITY;
    }
    let a = (-q1 * a22 + q2 * a12) / det;
    let b = (-q2 * a11 + q1 * a12) / det;
    (e1.g * a + e2.g * b).length()
}

/// The point nearest p on all the surfaces at once (Gauss–Newton with minimum-norm steps):
/// the corner where an intersection curve meets a third surface. None when they do not meet
/// near p.
pub fn refine_all(fs: &[&Field], p: V3, tol: f64) -> Option<V3> {
    let m = fs.len();
    if m == 0 || m > 3 {
        return None;
    }
    let mut x = p;
    for _ in 0..40 {
        let ev: Vec<(f64, V3)> = fs.iter().map(|f| f.eval(x)).collect();
        if ev.iter().all(|(v, _)| v.abs() <= tol) {
            return Some(x);
        }
        // (J Jᵀ + λI) y = F, dx = −Jᵀ y
        let mut a = [[0.0f64; 3]; 3];
        for i in 0..m {
            for j in 0..m {
                a[i][j] = ev[i].1.dot(ev[j].1);
            }
            a[i][i] += 1e-12;
        }
        let flat: Vec<f64> = (0..m).flat_map(|i| (0..m).map(move |j| (i, j))).map(|(i, j)| a[i][j]).collect();
        let rhs: Vec<f64> = ev.iter().map(|e| e.0).collect();
        let y = solve_dense(&flat, &rhs, m)?;
        let mut dx = V3::ZERO;
        for i in 0..m {
            dx -= ev[i].1 * y[i];
        }
        if !dx.is_finite() {
            return None;
        }
        x += dx;
    }
    fs.iter().all(|f| f.value(x).abs() <= tol).then_some(x)
}

/// The point nearest p on both surfaces (Gauss–Newton with minimum-norm steps). None when they
/// do not meet near p.
pub fn refine(f1: &Field, f2: &Field, p: V3, tol: f64) -> Option<V3> {
    let mut x = p;
    for _ in 0..40 {
        let (v1, g1) = f1.eval(x);
        let (v2, g2) = f2.eval(x);
        if v1.abs() <= tol && v2.abs() <= tol {
            return Some(x);
        }
        // (J Jᵀ) y = F, dx = −Jᵀ y, J = [g1; g2]
        let (a11, a12, a22) = (g1.dot(g1) + 1e-14, g1.dot(g2), g2.dot(g2) + 1e-14);
        let det = a11 * a22 - a12 * a12;
        let dx = if det.abs() > 1e-12 * a11 * a22 {
            let y1 = (v1 * a22 - v2 * a12) / det;
            let y2 = (v2 * a11 - v1 * a12) / det;
            -(g1 * y1 + g2 * y2)
        } else {
            // nearly tangent surfaces: step along the common normal by the mean residual
            let n = safe_norm(g1 + g2 * a12.signum(), g1);
            -n * (0.5 * (v1 + v2 * a12.signum()))
        };
        if !dx.is_finite() {
            return None;
        }
        x += dx;
    }
    (f1.value(x).abs() <= tol && f2.value(x).abs() <= tol).then_some(x)
}

/// The predicted point q pulled back onto both surfaces in the plane through q normal to t.
fn correct(f1: &Field, f2: &Field, q: V3, t: V3, tol: f64) -> Option<V3> {
    let mut x = q;
    for _ in 0..16 {
        let (v1, g1) = f1.eval(x);
        let (v2, g2) = f2.eval(x);
        let v3 = t.dot(x - q);
        if v1.abs() <= tol && v2.abs() <= tol && v3.abs() <= tol {
            return Some(x);
        }
        let j = DMat3::from_cols(g1, g2, t).transpose();
        if j.determinant().abs() < 1e-14 {
            return None;
        }
        let dx = j.inverse() * V3::new(v1, v2, v3);
        if !dx.is_finite() {
            return None;
        }
        x -= dx;
    }
    (f1.value(x).abs() <= tol && f2.value(x).abs() <= tol).then_some(x)
}

/// The step length for curvature κ: a chord of length h strays h²κ/8 from the arc.
fn step_for(kappa: f64, o: &MarchOpts) -> f64 {
    let h = if kappa.is_finite() && kappa > 1e-300 { (8.0 * o.chord / kappa).sqrt() } else { o.max_step };
    // also keep the turn per step under max_turn
    let h = if kappa.is_finite() && kappa > 1e-300 { h.min(o.max_turn / kappa) } else { h };
    h.clamp(o.min_step, o.max_step)
}

/// Traces the intersection curve from `start` (pulled onto both surfaces first) in the
/// direction of `dir` (the curve's tangent there, or roughly where to go), until it reaches
/// `target`, closes on itself, leaves the bounds, meets a singular point or runs out of points.
pub fn trace(f1: &Field, f2: &Field, start: V3, dir: V3, target: Option<V3>, o: &MarchOpts) -> Trace {
    trace_until(f1, f2, start, dir, target, None, o)
}

/// `trace` that also stops at the first point where `stop` holds (leaving a trimmed face).
pub fn trace_until(f1: &Field, f2: &Field, start: V3, dir: V3, target: Option<V3>, stop: Option<&dyn Fn(V3) -> bool>, o: &MarchOpts) -> Trace {
    let Some(x0) = refine(f1, f2, start, o.tol) else {
        return Trace { pts: vec![], end: MarchEnd::Singular };
    };
    let mut pts = vec![x0];
    let orient = |t: V3, d: V3| if t.dot(d) < 0.0 { -t } else { t };
    let mut t = match tangent(f1, f2, x0) {
        Some(t) => orient(t, dir),
        None => safe_norm(dir, V3::X),
    };
    let target = target.map(|p| refine(f1, f2, p, o.tol).unwrap_or(p));
    let mut x = x0;
    let mut travelled = 0.0;
    loop {
        if pts.len() >= o.max_points {
            return Trace { pts, end: MarchEnd::Limit };
        }
        let kappa = curvature(f1, f2, x, t);
        let mut h = step_for(kappa, o);
        if let Some(tg) = target {
            let d = tg - x;
            let dl = d.length();
            // within one step and ahead: the arc to it bends at most by the turn limit
            if dl <= o.tol.max(1e-15) || (dl <= h * 1.05 && d.dot(t) > 0.7 * dl) {
                if dl > o.tol {
                    pts.push(tg);
                } else {
                    *pts.last_mut().unwrap() = tg;
                }
                return Trace { pts, end: MarchEnd::Target };
            }
        }
        if pts.len() > 3 {
            let d = x0 - x;
            let dl = d.length();
            if dl <= h * 1.05 && d.dot(t) > 0.7 * dl && travelled > 2.0 * dl {
                pts.push(x0);
                return Trace { pts, end: MarchEnd::Closed };
            }
        }
        // predictor–corrector with step halving
        let next = loop {
            let q = x + t * h;
            if let Some(y) = correct(f1, f2, q, t, o.tol) {
                let jump = (y - x).length();
                if jump <= 1.5 * h && jump >= 0.25 * h {
                    if let Some(ty) = tangent(f1, f2, y) {
                        let ty = orient(ty, t);
                        if ty.dot(t) >= o.max_turn.cos() * 0.999 {
                            break Some((y, ty));
                        }
                    }
                }
            }
            h *= 0.5;
            if h < o.min_step {
                break None;
            }
        };
        let Some((y, ty)) = next else {
            return Trace { pts, end: MarchEnd::Singular };
        };
        travelled += (y - x).length();
        pts.push(y);
        if let Some(b) = &o.bounds {
            if y.cmplt(b.min - V3::splat(o.tol)).any() || y.cmpgt(b.max + V3::splat(o.tol)).any() {
                return Trace { pts, end: MarchEnd::LeftBounds };
            }
        }
        if stop.is_some_and(|f| f(y)) {
            return Trace { pts, end: MarchEnd::Stopped };
        }
        x = y;
        t = ty;
    }
}

/// Traces the curve through `anchors` (points on it, in order, close enough that the curve
/// runs from each to the next without another branch in between): one trace per gap, joined.
/// `closed`: the last anchor repeats the first. None when a gap cannot be traced.
pub fn trace_through(f1: &Field, f2: &Field, anchors: &[V3], o: &MarchOpts) -> Option<Vec<V3>> {
    if anchors.len() < 2 {
        return None;
    }
    let mut out: Vec<V3> = vec![];
    for w in anchors.windows(2) {
        let (a, b) = (w[0], w[1]);
        let gap = (b - a).length();
        if gap <= o.tol {
            continue;
        }
        // a step limit tied to the gap keeps the trace from overshooting to another branch
        let mut oo = *o;
        oo.max_step = o.max_step.min(gap);
        oo.max_points = o.max_points.min(64 + (gap / o.min_step.max(1e-300)).min(1e7) as usize);
        let tr = trace(f1, f2, a, b - a, Some(b), &oo);
        if tr.end != MarchEnd::Target {
            return None;
        }
        // the traced arc may not wander far from the chord between the anchors
        let lim = gap * 0.75 + o.chord;
        if tr.pts.iter().any(|p| (*p - a).length() > lim + gap && (*p - b).length() > lim + gap) {
            return None;
        }
        if out.is_empty() {
            out.extend(tr.pts);
        } else {
            out.extend(tr.pts.into_iter().skip(1));
        }
    }
    (out.len() >= 2).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cyl(o: V3, z: V3, r: f64) -> Field {
        Field::Cylinder { o, z: z.normalize(), r }
    }

    #[test]
    fn curvature_of_a_circle_section() {
        // a plane cutting a sphere of radius 5 at height 3: a circle of radius 4
        let s = Field::Sphere { o: V3::ZERO, r: 5.0 };
        let p = Field::Plane { n: V3::Z, w: 3.0 };
        let x = V3::new(4.0, 0.0, 3.0);
        let t = tangent(&s, &p, x).unwrap();
        assert!((curvature(&s, &p, x, t) - 0.25).abs() < 1e-12);
    }

    #[test]
    fn two_crossing_cylinders_close_their_loop() {
        // radius 1 through radius 2: two closed saddle loops
        let a = cyl(V3::ZERO, V3::Z, 2.0);
        let b = cyl(V3::ZERO, V3::X, 1.0);
        let start = V3::new(2f64.sqrt() * 0.0 + 3f64.sqrt(), 1.0, 0.0); // y = 1, z = 0 on b; x² + y² = 4 on a
        let o = MarchOpts::for_size(4.0);
        let tr = trace(&a, &b, start, V3::Z, None, &o);
        assert_eq!(tr.end, MarchEnd::Closed, "{} points", tr.pts.len());
        for p in &tr.pts {
            assert!(a.value(*p).abs() < 1e-9 && b.value(*p).abs() < 1e-9);
        }
        // the loop lies on one side (x > 0) and goes round the small cylinder once
        assert!(tr.pts.iter().all(|p| p.x > 0.0));
        let mut turn = 0.0;
        for w in tr.pts.windows(2) {
            let (u, v) = (V2::new(w[0].y, w[0].z), V2::new(w[1].y, w[1].z));
            turn += cross2(u, v).atan2(u.dot(v));
        }
        assert!((turn.abs() - std::f64::consts::TAU).abs() < 1e-6, "{turn}");
        // chords within the tolerance: midpoints stay near both surfaces
        for w in tr.pts.windows(2) {
            let m = (w[0] + w[1]) * 0.5;
            assert!(a.value(m).abs() < 2.0 * o.chord && b.value(m).abs() < 2.0 * o.chord);
        }
    }

    #[test]
    fn trace_stops_at_its_target() {
        let a = cyl(V3::ZERO, V3::Z, 2.0);
        let b = cyl(V3::ZERO, V3::X, 1.0);
        let p0 = refine(&a, &b, V3::new(1.8, 0.0, 1.0), 1e-12).unwrap();
        let p1 = refine(&a, &b, V3::new(1.8, 1.0, 0.0), 1e-12).unwrap();
        let tr = trace(&a, &b, p0, p1 - p0, Some(p1), &MarchOpts::for_size(4.0));
        assert_eq!(tr.end, MarchEnd::Target);
        assert!((tr.pts.last().unwrap().distance(p1)) < 1e-12);
        assert!(tr.pts.len() > 5);
    }

    #[test]
    fn trace_leaves_its_bounds() {
        let p = Field::Plane { n: V3::new(1.0, 1.0, 0.0).normalize(), w: 0.0 };
        let q = Field::Plane { n: V3::Z, w: 0.0 };
        let mut o = MarchOpts::for_size(1.0);
        o.bounds = Some(BBox { min: V3::splat(-1.0), max: V3::splat(1.0) });
        let tr = trace(&p, &q, V3::ZERO, V3::X, None, &o);
        assert_eq!(tr.end, MarchEnd::LeftBounds);
        assert!(tr.pts.len() <= 20, "a straight line takes long steps: {}", tr.pts.len());
    }

    #[test]
    fn touching_surfaces_are_singular() {
        // two spheres touching at one point: no curve to follow
        let a = Field::Sphere { o: V3::ZERO, r: 1.0 };
        let b = Field::Sphere { o: V3::new(2.0, 0.0, 0.0), r: 1.0 };
        assert!(tangent(&a, &b, V3::X).is_none());
        assert!(transversality(&a, &b, V3::X) < 1e-12);
    }

    #[test]
    fn trace_through_anchors_follows_the_branch() {
        let a = cyl(V3::ZERO, V3::Z, 2.0);
        let b = cyl(V3::new(0.0, 0.0, 0.5), V3::new(1.0, 0.0, 0.3), 1.2);
        // anchors from a coarse closed trace
        let mut o = MarchOpts::for_size(4.0);
        let start = refine(&a, &b, V3::new(2.0, 0.0, 1.5), 1e-12).unwrap();
        let full = trace(&a, &b, start, tangent(&a, &b, start).unwrap(), None, &o);
        assert_eq!(full.end, MarchEnd::Closed);
        let anchors: Vec<V3> = full.pts.iter().step_by(7).copied().chain(std::iter::once(start)).collect();
        o.chord = 1e-7;
        let fine = trace_through(&a, &b, &anchors, &o).expect("traced");
        assert!(fine.len() > full.pts.len());
        for p in &fine {
            assert!(a.value(*p).abs() < 1e-9 && b.value(*p).abs() < 1e-9);
        }
    }
}
