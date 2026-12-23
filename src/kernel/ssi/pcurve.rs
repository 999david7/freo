//! Pcurves: a curve on a face in the (u, v) of the face's surface.
//!
//! Each point is projected onto the surface. Angles that wrap (u of a surface of revolution,
//! v of a torus) are unwrapped so the pcurve runs on without jumping at the seam, and at a pole
//! or apex, where u is undetermined, u is taken from the nearest point where it is known. Two
//! pcurves on the same surface cross where their curves cross on the face, which is how curves
//! are split at each other (`graph::split_at_crossings`).

use crate::kernel::brep::Surface;
use crate::kernel::math::*;
use std::f64::consts::TAU;

/// A curve in a surface's (u, v), with the period of each parameter that wraps.
#[derive(Clone, Debug)]
pub struct Pcurve {
    pub uv: Vec<V2>,
    pub period: (Option<f64>, Option<f64>),
}

/// Where two pcurves cross: segment `ia` of the first at fraction `ta`, segment `ib` of the
/// second at `tb`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UvCross {
    pub ia: usize,
    pub ta: f64,
    pub ib: usize,
    pub tb: f64,
}

fn unwrap(x: f64, prev: f64, period: f64) -> f64 {
    x + period * ((prev - x) / period).round()
}

/// The pcurve of the points `pts` (lying on `s`).
pub fn pcurve(s: &Surface, pts: &[V3]) -> Pcurve {
    let period = (s.periodic_u().then_some(TAU), s.periodic_v().then_some(TAU));
    let proj: Vec<_> = pts.iter().map(|p| s.project(*p)).collect();
    let mut uv: Vec<V2> = proj.iter().map(|p| p.uv).collect();
    let n = uv.len();
    let known: Vec<usize> = (0..n).filter(|&i| !proj[i].u_free).collect();
    if !known.is_empty() && known.len() < n {
        for i in 0..n {
            if proj[i].u_free {
                let j = *known.iter().min_by_key(|&&j| j.abs_diff(i)).expect("known");
                uv[i].x = uv[j].x;
            }
        }
    }
    for i in 1..n {
        if let Some(p) = period.0 {
            uv[i].x = unwrap(uv[i].x, uv[i - 1].x, p);
        }
        if let Some(p) = period.1 {
            uv[i].y = unwrap(uv[i].y, uv[i - 1].y, p);
        }
    }
    Pcurve { uv, period }
}

impl Pcurve {
    /// The (u, v) box: (min, max).
    pub fn bounds(&self) -> (V2, V2) {
        let mut lo = V2::splat(f64::INFINITY);
        let mut hi = V2::splat(f64::NEG_INFINITY);
        for p in &self.uv {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
        (lo, hi)
    }

    /// The point at fraction t of segment i.
    pub fn at(&self, i: usize, t: f64) -> V2 {
        self.uv[i] + (self.uv[i + 1] - self.uv[i]) * t
    }

    fn shifted(&self, d: V2) -> Pcurve {
        Pcurve { uv: self.uv.iter().map(|p| *p + d).collect(), period: self.period }
    }
}

/// The shifts by whole periods that bring `b`'s box onto `a`'s.
fn shifts(a: &Pcurve, b: &Pcurve) -> Vec<V2> {
    let ((alo, ahi), (blo, bhi)) = (a.bounds(), b.bounds());
    let range = |p: Option<f64>, alo: f64, ahi: f64, blo: f64, bhi: f64| -> Vec<f64> {
        match p {
            None => vec![0.0],
            Some(p) => {
                let k0 = ((alo - bhi) / p).floor() as i64;
                let k1 = ((ahi - blo) / p).ceil() as i64;
                (k0..=k1).map(|k| k as f64 * p).collect()
            }
        }
    };
    let mut out = vec![];
    for du in range(a.period.0, alo.x, ahi.x, blo.x, bhi.x) {
        for dv in range(a.period.1, alo.y, ahi.y, blo.y, bhi.y) {
            out.push(V2::new(du, dv));
        }
    }
    out
}

/// Where the segments of two pcurves on the same surface cross (each crossing once, with the
/// fractions in [0, 1); parallel overlapping segments are not crossings).
pub fn crossings(a: &Pcurve, b: &Pcurve) -> Vec<UvCross> {
    let mut out = vec![];
    if a.uv.len() < 2 || b.uv.len() < 2 {
        return out;
    }
    for d in shifts(a, b) {
        let b = b.shifted(d);
        for ia in 0..a.uv.len() - 1 {
            let (p, q) = (a.uv[ia], a.uv[ia + 1]);
            let (plo, phi) = (p.min(q), p.max(q));
            for ib in 0..b.uv.len() - 1 {
                let (r, s) = (b.uv[ib], b.uv[ib + 1]);
                if r.min(s).cmpgt(phi).any() || r.max(s).cmplt(plo).any() {
                    continue;
                }
                let (e, f) = (q - p, s - r);
                let den = e.perp_dot(f);
                if den.abs() <= 1e-300 || den.abs() <= 1e-14 * e.length() * f.length() {
                    continue;
                }
                let w = r - p;
                let ta = w.perp_dot(f) / den;
                let tb = w.perp_dot(e) / den;
                let last_a = ia + 2 == a.uv.len();
                let last_b = ib + 2 == b.uv.len();
                let ok = |t: f64, last: bool| t >= 0.0 && (t < 1.0 || (last && t <= 1.0));
                if ok(ta, last_a) && ok(tb, last_b) {
                    out.push(UvCross { ia, ta, ib, tb });
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cyl() -> Surface {
        Surface::Cylinder { o: V3::ZERO, x: V3::X, y: V3::Y, z: V3::Z, r: 2.0 }
    }

    #[test]
    fn a_circle_round_a_cylinder_runs_through_the_seam_without_jumping() {
        let pts: Vec<V3> = (0..=64).map(|k| {
            let t = 2.0 + TAU * k as f64 / 64.0;
            V3::new(2.0 * t.cos(), 2.0 * t.sin(), 1.0)
        }).collect();
        let pc = pcurve(&cyl(), &pts);
        for w in pc.uv.windows(2) {
            assert!((w[1].x - w[0].x - TAU / 64.0).abs() < 1e-12, "{:?}", w);
            assert!((w[1].y - 1.0).abs() < 1e-12);
        }
        assert!((pc.uv[64].x - pc.uv[0].x - TAU).abs() < 1e-12);
    }

    #[test]
    fn at_a_pole_u_comes_from_the_neighbours() {
        let s = Surface::Sphere { o: V3::ZERO, x: V3::X, y: V3::Y, z: V3::Z, r: 1.0 };
        // a meridian at u = 0.7 over the north pole and down at u = 0.7 + π
        let pts: Vec<V3> = (0..=20).map(|k| {
            let lat = (k as f64 / 20.0) * std::f64::consts::PI;
            let (u, v) = if lat <= std::f64::consts::FRAC_PI_2 { (0.7, lat) } else { (0.7 + std::f64::consts::PI, std::f64::consts::PI - lat) };
            s.eval(u, v)
        }).collect();
        let pc = pcurve(&s, &pts);
        assert!(pc.uv.iter().all(|p| p.x.is_finite() && p.y.is_finite()));
        let top = pts.iter().position(|p| (p.z - 1.0).abs() < 1e-12).expect("passes the pole");
        assert!((pc.uv[top].x - pc.uv[top - 1].x).abs() < 1e-9 || (pc.uv[top].x - pc.uv[top + 1].x).abs() < 1e-9);
    }

    #[test]
    fn crossings_are_found_across_the_seam() {
        // a helix-like line on the cylinder against a circle, both drawn over the seam
        let s = cyl();
        let circle: Vec<V3> = (0..=40).map(|k| s.eval(3.0 + TAU * k as f64 / 40.0, 0.5)).collect();
        let line: Vec<V3> = (0..=10).map(|k| s.eval(-0.2 + 0.04 * k as f64, -1.0 + 0.3 * k as f64)).collect();
        let (a, b) = (pcurve(&s, &circle), pcurve(&s, &line));
        let x = crossings(&a, &b);
        assert_eq!(x.len(), 1, "{x:?}");
        let pb = b.at(x[0].ib, x[0].tb);
        assert!((pb.y - 0.5).abs() < 1e-12);
        let pa = a.at(x[0].ia, x[0].ta);
        assert!(((pa.x - pb.x) / TAU - ((pa.x - pb.x) / TAU).round()).abs() < 1e-9);
    }

    #[test]
    fn parallel_and_apart_curves_do_not_cross() {
        let s = Surface::Plane { o: V3::ZERO, x: V3::X, y: V3::Y };
        let a = pcurve(&s, &[V3::new(0.0, 0.0, 0.0), V3::new(1.0, 0.0, 0.0)]);
        let b = pcurve(&s, &[V3::new(0.0, 1.0, 0.0), V3::new(1.0, 1.0, 0.0)]);
        let c = pcurve(&s, &[V3::new(0.5, 0.5, 0.0), V3::new(2.0, 0.5, 0.0)]);
        assert!(crossings(&a, &b).is_empty());
        assert!(crossings(&a, &c).is_empty());
    }
}
