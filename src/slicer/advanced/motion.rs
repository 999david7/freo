//! Motion post-processing that the G-code writer applies (H01 arc fitting, H03 dynamic
//! acceleration, H05 adaptive pressure advance, H07 collision-aware travel, H09 compression).
//!
//! The writer asks `effective` which of them apply: the machine gates are checked again here,
//! because the writer gets the user's settings, not the pipeline's gated copy.

use super::machine::{gate, Feature};
use crate::slicer::config::Settings;
use crate::slicer::plan::{Layer, Role};

/// What the writer does.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Motion {
    pub arcs: Option<f64>,
    pub pa: Vec<[f64; 2]>,
    pub compress: bool,
    pub dynamic_cooling: bool,
    /// extra lift over material higher than both ends of a travel (H07)
    pub safe_clearance: Option<f64>,
}

pub fn effective(s: &Settings) -> Motion {
    let a = &s.process.adv;
    let ok = |f: Feature| gate(&s.printer, f).allowed();
    let mut pa: Vec<[f64; 2]> = a.pa_points.iter().cloned().filter(|p| p[0].is_finite() && p[1].is_finite() && p[0] >= 0.0 && p[1] >= 0.0).collect();
    pa.sort_by(|x, y| x[0].partial_cmp(&y[0]).unwrap());
    Motion {
        arcs: (a.arc_fitting && ok(Feature::ArcFitting)).then_some(a.arc_tolerance.clamp(0.001, 0.2)),
        pa: if a.adaptive_pa && ok(Feature::AdaptivePa) && pa.len() >= 2 { pa } else { vec![] },
        compress: a.compress,
        dynamic_cooling: a.dynamic_cooling,
        safe_clearance: (a.safe_travel_clearance > 0.0).then_some(a.safe_travel_clearance),
    }
}

/// Pressure advance at a volumetric flow (mm³/s), linear between the calibrated points and
/// constant outside them (no extrapolation).
pub fn pa_at(points: &[[f64; 2]], flow: f64) -> f64 {
    let n = points.len();
    if n == 0 {
        return 0.0;
    }
    if flow <= points[0][0] {
        return points[0][1];
    }
    for k in 1..n {
        if flow <= points[k][0] {
            let (a, b) = (points[k - 1], points[k]);
            let t = (flow - a[0]) / (b[0] - a[0]).max(1e-12);
            return a[1] + (b[1] - a[1]) * t;
        }
    }
    points[n - 1][1]
}

/// H03: acceleration per path from its geometry. Paths of many short segments (curves,
/// small features) get less, long straight infill and support lines get more, never above
/// the machine limit and never above the configured value for outer walls and top surfaces
/// (their surface quality was tuned there). A heuristic, not a vibration model.
pub fn dynamic_accel(layers: &mut [Layer], s: &Settings) {
    let pmax = s.printer.max_accel;
    for l in layers.iter_mut() {
        for p in l.paths.iter_mut() {
            let n = p.pts.len().max(2) - 1;
            let mean = p.len() / n as f64;
            let k = (mean / 5.0).clamp(0.5, 1.5);
            let a = p.accel * k;
            p.accel = match p.role {
                Role::OuterWall | Role::TopSurface | Role::Ironing | Role::OverhangWall => a.min(p.accel),
                _ => a,
            }
            .clamp(100.0, pmax.max(100.0));
        }
    }
}

/// One arc found in a polyline: points `from..=to` lie on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arc {
    pub from: usize,
    pub to: usize,
    pub center: [f64; 2],
    pub ccw: bool,
}

fn circle(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> Option<([f64; 2], f64)> {
    let d = 2.0 * (a[0] * (b[1] - c[1]) + b[0] * (c[1] - a[1]) + c[0] * (a[1] - b[1]));
    if d.abs() < 1e-12 {
        return None;
    }
    let (a2, b2, c2) = (a[0] * a[0] + a[1] * a[1], b[0] * b[0] + b[1] * b[1], c[0] * c[0] + c[1] * c[1]);
    let x = (a2 * (b[1] - c[1]) + b2 * (c[1] - a[1]) + c2 * (a[1] - b[1])) / d;
    let y = (a2 * (c[0] - b[0]) + b2 * (a[0] - c[0]) + c2 * (b[0] - a[0])) / d;
    let r = ((a[0] - x).powi(2) + (a[1] - y).powi(2)).sqrt();
    Some(([x, y], r))
}

fn fits(pts: &[[f64; 2]], i: usize, j: usize, tol: f64) -> Option<Arc> {
    let m = (i + j) / 2;
    let (c, r) = circle(pts[i], pts[m], pts[j])?;
    if !(0.5..=500.0).contains(&r) {
        return None;
    }
    let cross = |p: [f64; 2], q: [f64; 2]| (p[0] - c[0]) * (q[1] - c[1]) - (p[1] - c[1]) * (q[0] - c[0]);
    let ccw = cross(pts[i], pts[i + 1]) > 0.0;
    let mut sweep = 0.0;
    for k in i..=j {
        let d = ((pts[k][0] - c[0]).powi(2) + (pts[k][1] - c[1]).powi(2)).sqrt();
        if (d - r).abs() > tol {
            return None;
        }
        if k > i {
            let (p, q) = (pts[k - 1], pts[k]);
            if (cross(p, q) > 0.0) != ccw {
                return None;
            }
            // the chord's sagitta must stay within the tolerance too
            let l = ((q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2)).sqrt();
            if r - (r * r - (l * 0.5).powi(2)).max(0.0).sqrt() > tol {
                return None;
            }
            sweep += (l / (2.0 * r)).clamp(-1.0, 1.0).asin() * 2.0;
        }
    }
    // full circles and more are ambiguous as one G2/G3
    (sweep < std::f64::consts::PI * 1.9).then_some(Arc { from: i, to: j, center: c, ccw })
}

/// Greedy arc fitting of a polyline: arcs of at least 4 points within `tol` of the original
/// points and chords. Returns the arcs in order (gaps between them stay lines).
pub fn fit_arcs(pts: &[[f64; 2]], tol: f64) -> Vec<Arc> {
    let n = pts.len();
    let mut out = vec![];
    let mut i = 0;
    while i + 3 < n {
        let mut best: Option<Arc> = None;
        let mut j = i + 3;
        while j < n {
            match fits(pts, i, j, tol) {
                Some(a) => {
                    best = Some(a);
                    j += 1;
                }
                None => break,
            }
        }
        match best {
            Some(a) => {
                out.push(a);
                i = a.to;
            }
            None => i += 1,
        }
    }
    out
}

/// Whether `b` lies on the segment a–c within `tol` (H09 merge of collinear moves).
pub fn collinear(a: [f64; 3], b: [f64; 3], c: [f64; 3], tol: f64) -> bool {
    let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let l2 = ac[0] * ac[0] + ac[1] * ac[1] + ac[2] * ac[2];
    if l2 < 1e-18 {
        return false;
    }
    let t = (ab[0] * ac[0] + ab[1] * ac[1] + ab[2] * ac[2]) / l2;
    if !(0.0..=1.0).contains(&t) {
        return false;
    }
    let d = [ab[0] - ac[0] * t, ab[1] - ac[1] * t, ab[2] - ac[2] * t];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() <= tol
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arcs_on_a_circle_and_none_on_a_square() {
        let circle: Vec<[f64; 2]> = (0..=40).map(|i| { let t = std::f64::consts::PI * i as f64 / 40.0; [10.0 * t.cos(), 10.0 * t.sin()] }).collect();
        let a = fit_arcs(&circle, 0.01);
        assert_eq!(a.len(), 1);
        assert_eq!((a[0].from, a[0].to), (0, 40));
        assert!(a[0].ccw && a[0].center[0].abs() < 1e-6 && a[0].center[1].abs() < 1e-6);
        let sq = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0], [0.0, 0.0]];
        assert!(fit_arcs(&sq, 0.01).is_empty());
        // a polygon too coarse for the tolerance is left as lines
        let coarse: Vec<[f64; 2]> = (0..=6).map(|i| { let t = std::f64::consts::PI * i as f64 / 6.0; [10.0 * t.cos(), 10.0 * t.sin()] }).collect();
        assert!(fit_arcs(&coarse, 0.01).is_empty());
    }

    #[test]
    fn pa_table() {
        let t = [[2.0, 0.04], [12.0, 0.03]];
        assert_eq!(pa_at(&t, 1.0), 0.04);
        assert!((pa_at(&t, 7.0) - 0.035).abs() < 1e-12);
        assert_eq!(pa_at(&t, 20.0), 0.03);
    }

    #[test]
    fn collinear_points() {
        assert!(collinear([0.0, 0.0, 0.2], [5.0, 0.001, 0.2], [10.0, 0.0, 0.2], 0.005));
        assert!(!collinear([0.0, 0.0, 0.2], [5.0, 0.1, 0.2], [10.0, 0.0, 0.2], 0.005));
    }
}
