//! Cubic B-splines through traced intersection points, with as few control points as the
//! tolerance allows.
//!
//! The traced points lie exactly on the curve. The fit interpolates an evenly spread subset of
//! them, measures how far the spline strays from the true curve between its interpolation
//! points, and doubles the subset until it is within tolerance (or uses every point).
//!
//! The parameter of each point is its arc length along the whole trace (normalised to [0, 1]).
//! Unlike chord or centripetal parameters of the subset alone, that stays smooth along the curve
//! however unevenly the subset is spaced; a parameter that jumps unevenly from point to point
//! makes an interpolating spline wobble between them by far more than the tolerance.

use crate::kernel::linalg::Matrix;
use crate::kernel::math::*;
use crate::kernel::spline::{KnotVector, NurbsCurve};

/// A fitted curve and the largest distance from the true curve found between its points.
#[derive(Clone, Debug)]
pub struct Fitted {
    pub curve: NurbsCurve,
    pub err: f64,
}

/// The indices of `m` points spread evenly over `0 … n−1` (first and last included).
fn spread(n: usize, m: usize) -> Vec<usize> {
    let m = m.clamp(2, n);
    let mut v: Vec<usize> = (0..m).map(|i| ((i as f64) * (n - 1) as f64 / (m - 1) as f64).round() as usize).collect();
    v.dedup();
    v
}

/// Cumulative polyline length at each point, normalised to [0, 1] (None for a polyline of
/// zero length or with repeated points).
pub fn arc_params(pts: &[V3]) -> Option<Vec<f64>> {
    let mut s = Vec::with_capacity(pts.len());
    let mut acc = 0.0;
    s.push(0.0);
    for w in pts.windows(2) {
        let d = (w[1] - w[0]).length();
        if d <= 0.0 {
            return None;
        }
        acc += d;
        s.push(acc);
    }
    if acc <= 0.0 {
        return None;
    }
    for x in &mut s {
        *x /= acc;
    }
    *s.last_mut()? = 1.0;
    Some(s)
}

/// The B-spline of degree `p` through `pts` at the parameters `params` (strictly increasing,
/// from 0 to 1), on the averaged knot vector.
pub fn interpolate_at(pts: &[V3], params: &[f64], p: usize) -> Option<NurbsCurve> {
    let n = pts.len();
    if n < 2 || params.len() != n || params.windows(2).any(|w| w[1] <= w[0]) {
        return None;
    }
    let p = p.min(n - 1).max(1);
    let kv = KnotVector::averaged(p, params)?;
    let mut a = Matrix::zeros(n, n);
    for (r, &t) in params.iter().enumerate() {
        let span = kv.find_span(t);
        for (j, v) in kv.basis(span, t).iter().enumerate() {
            a[(r, span - p + j)] = *v;
        }
    }
    let lu = a.lu()?;
    let mut ctrl = vec![V3::ZERO; n];
    for c in 0..3 {
        let rhs: Vec<f64> = pts.iter().map(|q| q[c]).collect();
        let x = lu.solve(&rhs);
        for i in 0..n {
            ctrl[i][c] = x[i];
        }
    }
    if ctrl.iter().any(|q| !q.is_finite()) {
        return None;
    }
    NurbsCurve::bspline(kv, &ctrl)
}

/// The largest `dist` between the interpolation points of `curve` (3 samples per span).
fn deviation(curve: &NurbsCurve, params: &[f64], dist: &dyn Fn(V3) -> f64) -> f64 {
    let mut err: f64 = 0.0;
    for w in params.windows(2) {
        for s in [0.25, 0.5, 0.75] {
            let t = w[0] + (w[1] - w[0]) * s;
            err = err.max(dist(curve.eval(t)));
        }
    }
    err
}

/// Fits a cubic B-spline through `pts` (in order; a closed curve repeats its first point at the
/// end) whose distance `dist` from the true curve stays within `tol`. Returns the best fit
/// found and its error; None for fewer than two points or repeated points.
pub fn fit_cubic(pts: &[V3], dist: &dyn Fn(V3) -> f64, tol: f64) -> Option<Fitted> {
    let n = pts.len();
    if n < 2 {
        return None;
    }
    let all = arc_params(pts)?;
    let mut m = n.min(5);
    let mut best: Option<Fitted> = None;
    loop {
        let idx = spread(n, m);
        let sub: Vec<V3> = idx.iter().map(|&i| pts[i]).collect();
        let params: Vec<f64> = idx.iter().map(|&i| all[i]).collect();
        if let Some(curve) = interpolate_at(&sub, &params, 3) {
            let err = deviation(&curve, &params, dist);
            if best.as_ref().is_none_or(|b| err < b.err) {
                best = Some(Fitted { curve, err });
            }
            if err <= tol {
                return best;
            }
        }
        if m >= n {
            return best;
        }
        m = (2 * m - 1).min(n);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quarter(n: usize, r: f64, jitter: f64) -> Vec<V3> {
        (0..n)
            .map(|i| {
                let j = if i % 2 == 1 && i + 1 < n { jitter } else { 0.0 };
                let a = (i as f64 + j) / (n - 1) as f64 * std::f64::consts::FRAC_PI_2;
                V3::new(a.cos(), a.sin(), 0.0) * r
            })
            .collect()
    }

    #[test]
    fn a_quarter_circle_needs_few_points() {
        let r = 3.0;
        let pts = quarter(401, r, 0.0);
        let dist = |p: V3| ((p.truncate().length() - r).powi(2) + p.z * p.z).sqrt();
        let f = fit_cubic(&pts, &dist, 1e-7).expect("fit");
        assert!(f.err <= 1e-7, "{}", f.err);
        assert!(f.curve.count() <= 65, "{} control points", f.curve.count());
        assert!((f.curve.eval(0.0) - pts[0]).length() < 1e-12);
        assert!((f.curve.eval(1.0) - pts[400]).length() < 1e-12);
    }

    #[test]
    fn uneven_spacing_does_not_make_the_spline_wobble() {
        // every other point shifted by 4 % of the spacing: centripetal parameters of the points
        // alone stray 1.5e-4 from the circle here; arc-length parameters stay far closer
        let r = 3.0;
        let pts = quarter(33, r, 0.04);
        let c = interpolate_at(&pts, &arc_params(&pts).unwrap(), 3).unwrap();
        let worst = (0..=2000).map(|k| (c.eval(k as f64 / 2000.0).truncate().length() - r).abs()).fold(0.0, f64::max);
        assert!(worst < 2e-6, "{worst}");
        let centripetal = NurbsCurve::interpolate(&pts, 3).unwrap();
        let worst_c = (0..=2000).map(|k| (centripetal.eval(k as f64 / 2000.0).truncate().length() - r).abs()).fold(0.0, f64::max);
        assert!(worst_c > 10.0 * worst, "{worst_c} vs {worst}");
    }

    #[test]
    fn spread_keeps_ends() {
        assert_eq!(spread(10, 4), vec![0, 3, 6, 9]);
        assert_eq!(spread(3, 10), vec![0, 1, 2]);
    }

    #[test]
    fn repeated_points_are_refused() {
        assert!(arc_params(&[V3::ZERO, V3::ZERO, V3::X]).is_none());
        assert!(interpolate_at(&[V3::ZERO, V3::X], &[0.0, 0.0], 3).is_none());
    }
}
