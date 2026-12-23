//! Curve graphs: curves on faces split where they cross, joined at shared end points into
//! vertices and edges, walked into loops, and integrated (area and moments of the region a
//! set of planar loops bounds).
//!
//! A curve here is a traced polyline with its exact geometry over a parameter span, on two
//! surfaces (`on`). Two curves that share a surface cross where their pcurves on that surface
//! cross; the crossing point is put exactly on all three surfaces. A curve that ends on
//! another (a T-junction) splits that one at its end.

use super::edge::EdgeGeom;
use super::field::Field;
use super::march::refine_all;
use super::pcurve::{crossings, pcurve, Pcurve};
use crate::kernel::brep::Surface;
use crate::kernel::math::*;
use std::collections::HashMap;

/// A curve of the graph: points in order (a closed curve repeats its first point at the end),
/// its exact geometry from parameter `span.0` at the first point to `span.1` at the last, and
/// the indices of the two surfaces it lies on.
#[derive(Clone, Debug)]
pub struct GCurve {
    pub pts: Vec<V3>,
    pub geom: Option<EdgeGeom>,
    pub span: (f64, f64),
    pub on: Option<[usize; 2]>,
    pub closed: bool,
}

impl GCurve {
    /// A curve without exact geometry (a polyline).
    pub fn polyline(pts: Vec<V3>, on: Option<[usize; 2]>) -> GCurve {
        let closed = pts.len() > 2 && pts.first() == pts.last();
        GCurve { pts, geom: None, span: (0.0, 1.0), on, closed }
    }

    pub fn first(&self) -> V3 {
        self.pts[0]
    }

    pub fn last(&self) -> V3 {
        *self.pts.last().expect("curve points")
    }

    /// The same curve run the other way.
    pub fn reversed(mut self) -> GCurve {
        self.pts.reverse();
        self.span = (self.span.1, self.span.0);
        self
    }

    /// The point at fraction s ∈ [0, 1] of the curve (on the exact geometry when there is one).
    pub fn at(&self, s: f64) -> V3 {
        match &self.geom {
            Some(g) => g.at(self.span.0 + (self.span.1 - self.span.0) * s),
            None => polyline_at(&self.pts, s),
        }
    }

    /// The tangent direction (not unit) at the middle of the curve.
    pub fn mid_tangent(&self) -> V3 {
        match &self.geom {
            Some(g) => g.deriv(0.5 * (self.span.0 + self.span.1)) * (self.span.1 - self.span.0),
            None => {
                let n = self.pts.len();
                let i = (n / 2).min(n - 1).max(1);
                self.pts[i] - self.pts[i - 1]
            }
        }
    }

    /// A point in the middle of the curve.
    pub fn mid(&self) -> V3 {
        self.at(0.5)
    }

    fn other(&self, s: usize) -> Option<usize> {
        let on = self.on?;
        if on[0] == s {
            Some(on[1])
        } else if on[1] == s {
            Some(on[0])
        } else {
            None
        }
    }
}

fn polyline_at(pts: &[V3], s: f64) -> V3 {
    let total: f64 = pts.windows(2).map(|w| (w[1] - w[0]).length()).sum();
    if pts.len() < 2 || total <= 0.0 {
        return pts[0];
    }
    let mut want = s.clamp(0.0, 1.0) * total;
    for w in pts.windows(2) {
        let l = (w[1] - w[0]).length();
        if want <= l {
            return w[0] + (w[1] - w[0]) * (want / l.max(1e-300));
        }
        want -= l;
    }
    *pts.last().unwrap()
}

/// Arc length position of segment i at fraction t, as a fraction of the whole polyline.
fn polyline_frac(pts: &[V3], i: usize, t: f64) -> f64 {
    let lens: Vec<f64> = pts.windows(2).map(|w| (w[1] - w[0]).length()).collect();
    let total: f64 = lens.iter().sum();
    if total <= 0.0 {
        return 0.0;
    }
    (lens[..i].iter().sum::<f64>() + lens[i] * t) / total
}

/// A place to split a curve: segment i at fraction t, at the exact point p.
#[derive(Clone, Copy, Debug)]
struct Cut {
    i: usize,
    t: f64,
    p: V3,
}

/// Splits the curves where they cross or end on each other. `surfs` are the surfaces the
/// curves' `on` indices refer to; `tol` is how close a curve end must come to another curve
/// to split it there.
pub fn split_at_crossings(curves: Vec<GCurve>, surfs: &[Surface], tol: f64) -> Vec<GCurve> {
    let fields: Vec<Field> = surfs.iter().map(Field::of).collect();
    let mut cuts: Vec<Vec<Cut>> = vec![vec![]; curves.len()];
    let mut pcs: HashMap<(usize, usize), Pcurve> = HashMap::new();
    let mut pc = |c: usize, s: usize, curves: &[GCurve]| -> Pcurve { pcs.entry((c, s)).or_insert_with(|| pcurve(&surfs[s], &curves[c].pts)).clone() };
    // the polylines are chords of curved pieces: pad each box by the chords' sag (a tenth of
    // the longest segment is well above it for the sampling the kernel uses)
    let bbox = |c: &GCurve| {
        let mut b = BBox::default();
        for p in &c.pts {
            b.add(*p);
        }
        if c.geom.as_ref().is_some_and(|g| !matches!(g, crate::kernel::ssi::EdgeGeom::Line { .. })) {
            let pad = 0.1 * c.pts.windows(2).map(|w| w[0].distance(w[1])).fold(0.0, f64::max);
            b.min -= V3::splat(pad);
            b.max += V3::splat(pad);
        }
        b
    };
    let boxes: Vec<BBox> = curves.iter().map(bbox).collect();
    for i in 0..curves.len() {
        for j in i + 1..curves.len() {
            let (Some(oi), Some(oj)) = (curves[i].on, curves[j].on) else { continue };
            if !boxes[i].intersects(&boxes[j], tol) {
                continue;
            }
            for &s in oi.iter().filter(|s| oj.contains(s)) {
                let (Some(gi), Some(gj)) = (curves[i].other(s), curves[j].other(s)) else { continue };
                if gi == gj {
                    continue;
                }
                let (a, b) = (pc(i, s, &curves), pc(j, s, &curves));
                for x in crossings(&a, &b) {
                    let (ci, cj) = (&curves[i], &curves[j]);
                    let guess = (ci.pts[x.ia] + (ci.pts[x.ia + 1] - ci.pts[x.ia]) * x.ta + cj.pts[x.ib] + (cj.pts[x.ib + 1] - cj.pts[x.ib]) * x.tb) * 0.5;
                    let seg = (ci.pts[x.ia + 1] - ci.pts[x.ia]).length().max((cj.pts[x.ib + 1] - cj.pts[x.ib]).length());
                    let p = refine_all(&[&fields[s], &fields[gi], &fields[gj]], guess, 1e-13 * (1.0 + guess.length())).filter(|p| (*p - guess).length() <= 2.0 * seg + tol).unwrap_or(guess);
                    cuts[i].push(Cut { i: x.ia, t: x.ta, p });
                    cuts[j].push(Cut { i: x.ib, t: x.tb, p });
                }
            }
        }
    }
    // T-junctions: an end of one curve on the inside of another
    for j in 0..curves.len() {
        if curves[j].closed {
            continue;
        }
        for e in [curves[j].first(), curves[j].last()] {
            for i in 0..curves.len() {
                if i == j || !boxes[i].intersects(&boxes[j], tol) {
                    continue;
                }
                let c = &curves[i];
                if !c.closed && (e.distance(c.first()) <= tol || e.distance(c.last()) <= tol) {
                    continue;
                }
                if cuts[i].iter().any(|k| k.p.distance(e) <= tol) {
                    continue;
                }
                let mut best: Option<(f64, usize, f64)> = None;
                for k in 0..c.pts.len() - 1 {
                    let (q, t) = closest_on_segment_t(e, c.pts[k], c.pts[k + 1]);
                    let d = q.distance(e);
                    if best.is_none_or(|b| d < b.0) {
                        best = Some((d, k, t));
                    }
                }
                if let Some((d, k, t)) = best {
                    // on a curved piece the polyline is a chord: measure on the exact curve
                    let exact = match &c.geom {
                        Some(g) if d > tol && !matches!(g, crate::kernel::ssi::EdgeGeom::Line { .. }) => {
                            let f = polyline_frac(&c.pts, k, t);
                            let s = g.param_near(e, c.span.0 + (c.span.1 - c.span.0) * f);
                            let inside = (s - c.span.0) * (s - c.span.1) <= 1e-12;
                            inside && g.at(s).distance(e) <= tol
                        }
                        _ => false,
                    };
                    if d <= tol || exact {
                        cuts[i].push(Cut { i: k, t, p: e });
                    }
                }
            }
        }
    }
    let mut out = vec![];
    for (c, mut cs) in curves.into_iter().zip(cuts) {
        if cs.is_empty() {
            out.push(c);
            continue;
        }
        cs.sort_by(|a, b| (a.i as f64 + a.t).total_cmp(&(b.i as f64 + b.t)));
        // the same point found twice (at a polyline vertex, or at both ends of a closed curve)
        let mut uniq: Vec<Cut> = vec![];
        for k in cs {
            if !uniq.iter().any(|u| u.p.distance(k.p) <= tol * 1e-3) {
                uniq.push(k);
            }
        }
        // a cut at the curve's own end (where another curve starts) is no cut
        let cs: Vec<Cut> = uniq.into_iter().filter(|k| c.closed || (k.p.distance(c.first()) > tol && k.p.distance(c.last()) > tol)).collect();
        if cs.is_empty() {
            out.push(c);
            continue;
        }
        out.extend(split_one(&c, &cs));
    }
    out
}

/// The curve cut at the given points (those within `tol` of it and not at its ends).
pub fn split_at_points(c: &GCurve, at: &[V3], tol: f64) -> Vec<GCurve> {
    let mut cs: Vec<Cut> = vec![];
    for &p in at {
        let best = c
            .pts
            .windows(2)
            .enumerate()
            .map(|(i, w)| {
                let (q, t) = closest_on_segment_t(p, w[0], w[1]);
                (i, t, q.distance(p))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2));
        // the polyline is a chord of the exact curve: allow for its sag
        if let Some((i, t, d)) = best {
            let sag = c.pts.get(i + 1).map_or(0.0, |b| b.distance(c.pts[i])) * 0.05;
            if d <= tol + sag && (c.closed || (p.distance(c.first()) > tol && p.distance(c.last()) > tol)) {
                cs.push(Cut { i, t, p });
            }
        }
    }
    cs.sort_by(|a, b| (a.i as f64 + a.t).total_cmp(&(b.i as f64 + b.t)));
    cs.dedup_by(|a, b| a.p.distance(b.p) <= tol);
    if cs.is_empty() {
        return vec![c.clone()];
    }
    split_one(c, &cs)
}

fn closest_on_segment_t(p: V3, a: V3, b: V3) -> (V3, f64) {
    let d = b - a;
    let l2 = d.length_squared();
    let t = if l2 > 0.0 { ((p - a).dot(d) / l2).clamp(0.0, 1.0) } else { 0.0 };
    (a + d * t, t)
}

/// The curve cut at `cuts` (sorted along it) into pieces.
fn split_one(c: &GCurve, cuts: &[Cut]) -> Vec<GCurve> {
    let param = |k: &Cut| -> f64 {
        let f = polyline_frac(&c.pts, k.i, k.t);
        let s = c.span.0 + (c.span.1 - c.span.0) * f;
        match &c.geom {
            Some(g) => g.param_near(k.p, s),
            None => s,
        }
    };
    let piece = |from: (usize, f64, V3, f64), to: (usize, f64, V3, f64)| -> GCurve {
        // from = (segment, t, point, parameter); the polyline's points strictly between the two
        // cuts, going round a closed curve (whose last point repeats the first) when need be
        let n1 = c.pts.len() - 1;
        let fp = from.0 as f64 + from.1;
        let mut tp = to.0 as f64 + to.1;
        if c.closed && tp <= fp {
            tp += n1 as f64;
        }
        let mut pts = vec![from.2];
        let mut k = fp.floor() as usize + 1;
        while (k as f64) < tp {
            pts.push(c.pts[if c.closed { k % n1 } else { k.min(n1) }]);
            k += 1;
        }
        pts.push(to.2);
        pts.dedup_by(|a, b| a.distance(*b) <= 1e-15);
        if pts.len() < 2 {
            pts = vec![from.2, to.2];
        }
        GCurve { pts, geom: c.geom.clone(), span: (from.3, to.3), on: c.on, closed: false }
    };
    let ks: Vec<(usize, f64, V3, f64)> = cuts.iter().map(|k| (k.i, k.t, k.p, param(k))).collect();
    let mut out = vec![];
    if c.closed {
        let period = c.span.1 - c.span.0;
        for w in 0..ks.len() {
            let a = ks[w];
            let mut b = ks[(w + 1) % ks.len()];
            if w + 1 == ks.len() {
                b.3 += period;
            }
            out.push(piece(a, b));
        }
    } else {
        let start = (0, 0.0, c.first(), c.span.0);
        let end = (c.pts.len() - 2, 1.0, c.last(), c.span.1);
        let mut prev = start;
        for k in &ks {
            if k.2.distance(prev.2) > 0.0 {
                out.push(piece(prev, *k));
            }
            prev = *k;
        }
        if end.2.distance(prev.2) > 0.0 {
            out.push(piece(prev, end));
        }
    }
    out
}

/// Curves joined at their ends: each edge runs from vertex `a` to vertex `b`.
#[derive(Clone, Debug)]
pub struct CurveGraph {
    pub verts: Vec<V3>,
    pub edges: Vec<(usize, usize, GCurve)>,
}

/// Joins the curves' ends that lie within `tol` of each other into vertices.
pub fn build(curves: Vec<GCurve>, tol: f64) -> CurveGraph {
    let mut verts: Vec<V3> = vec![];
    let cell = tol.max(1e-300) * 4.0;
    let mut grid: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();
    let key = |p: V3| ((p.x / cell).floor() as i64, (p.y / cell).floor() as i64, (p.z / cell).floor() as i64);
    let mut vertex = |p: V3, verts: &mut Vec<V3>| -> usize {
        let (x, y, z) = key(p);
        let mut best: Option<(f64, usize)> = None;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    for &v in grid.get(&(x + dx, y + dy, z + dz)).into_iter().flatten() {
                        let d = verts[v].distance(p);
                        if d <= tol && best.is_none_or(|b| d < b.0) {
                            best = Some((d, v));
                        }
                    }
                }
            }
        }
        if let Some((_, v)) = best {
            return v;
        }
        verts.push(p);
        grid.entry((x, y, z)).or_default().push(verts.len() - 1);
        verts.len() - 1
    };
    let mut edges = vec![];
    for c in curves {
        let a = vertex(c.first(), &mut verts);
        let b = if c.closed { a } else { vertex(c.last(), &mut verts) };
        edges.push((a, b, c));
    }
    CurveGraph { verts, edges }
}

impl CurveGraph {
    /// The edges as directed loops (edge indices in order), when every vertex has exactly one
    /// edge going in and one going out; None otherwise (the curves do not close up).
    pub fn loops(&self) -> Option<Vec<Vec<usize>>> {
        let n = self.verts.len();
        let mut out_of: Vec<Option<usize>> = vec![None; n];
        let mut ins = vec![0usize; n];
        for (k, (a, b, _)) in self.edges.iter().enumerate() {
            if out_of[*a].is_some() {
                return None;
            }
            out_of[*a] = Some(k);
            ins[*b] += 1;
        }
        if (0..n).any(|v| ins[v] != 1 || out_of[v].is_none()) {
            return None;
        }
        let mut used = vec![false; self.edges.len()];
        let mut loops = vec![];
        for start in 0..self.edges.len() {
            if used[start] {
                continue;
            }
            let mut lp = vec![];
            let mut k = start;
            while !used[k] {
                used[k] = true;
                lp.push(k);
                k = out_of[self.edges[k].1]?;
            }
            if k != start {
                return None;
            }
            loops.push(lp);
        }
        Some(loops)
    }
}

/// Area and moments of a planar region, in the plane coordinates (x, y) about the frame's
/// origin: `a` = ∫dA, `sx` = ∫x dA, `sy` = ∫y dA, `xx` = ∫x² dA, `yy` = ∫y² dA, `xy` = ∫xy dA;
/// `len` is the length of the boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Moments {
    pub a: f64,
    pub sx: f64,
    pub sy: f64,
    pub xx: f64,
    pub yy: f64,
    pub xy: f64,
    pub len: f64,
}

impl std::ops::AddAssign for Moments {
    fn add_assign(&mut self, o: Moments) {
        self.a += o.a;
        self.sx += o.sx;
        self.sy += o.sy;
        self.xx += o.xx;
        self.yy += o.yy;
        self.xy += o.xy;
        self.len += o.len;
    }
}

impl Moments {
    /// The centroid (x, y).
    pub fn centroid(&self) -> V2 {
        if self.a.abs() <= 1e-300 {
            return V2::ZERO;
        }
        V2::new(self.sx / self.a, self.sy / self.a)
    }

    /// The second moments about the centroid: (∫x² dA, ∫y² dA, ∫xy dA) with x, y measured
    /// from the centroid.
    pub fn central(&self) -> (f64, f64, f64) {
        let c = self.centroid();
        (self.xx - self.a * c.x * c.x, self.yy - self.a * c.y * c.y, self.xy - self.a * c.x * c.y)
    }
}

const GL5: ([f64; 5], [f64; 5]) = (
    [-0.906_179_845_938_664, -0.538_469_310_105_683, 0.0, 0.538_469_310_105_683, 0.906_179_845_938_664],
    [0.236_926_885_056_189_1, 0.478_628_670_499_366_5, 0.568_888_888_888_888_9, 0.478_628_670_499_366_5, 0.236_926_885_056_189_1],
);

/// The contribution of a boundary curve to the moments of the region on its left, seen against
/// the plane's normal e1 × e2 (Green's theorem: the curves of a closed boundary add up).
pub fn curve_moments(c: &GCurve, o: V3, e1: V3, e2: V3) -> Moments {
    let mut m = Moments::default();
    let mut add = |p: V3, d: V3, w: f64| {
        let (x, y) = ((p - o).dot(e1), (p - o).dot(e2));
        let (dx, dy) = (d.dot(e1), d.dot(e2));
        m.a += w * 0.5 * (x * dy - y * dx);
        m.sx += w * 0.5 * x * x * dy;
        m.sy -= w * 0.5 * y * y * dx;
        m.xx += w * x * x * x * dy / 3.0;
        m.yy -= w * y * y * y * dx / 3.0;
        m.xy += w * 0.5 * x * x * y * dy;
        m.len += w * d.length();
    };
    match &c.geom {
        Some(g) => {
            let pieces = match g {
                EdgeGeom::Line { .. } => 1,
                EdgeGeom::Circle { .. } | EdgeGeom::Ellipse { .. } => 32,
                EdgeGeom::Spline { .. } => 256,
            };
            let (s0, s1) = c.span;
            let h = (s1 - s0) / pieces as f64;
            for k in 0..pieces {
                let mid = s0 + h * (k as f64 + 0.5);
                for q in 0..5 {
                    let s = mid + 0.5 * h * GL5.0[q];
                    add(g.at(s), g.deriv(s) * h.signum(), GL5.1[q] * 0.5 * h.abs());
                }
            }
        }
        None => {
            for w in c.pts.windows(2) {
                let d = w[1] - w[0];
                for q in 0..5 {
                    let t = 0.5 + 0.5 * GL5.0[q];
                    add(w[0] + d * t, d, GL5.1[q] * 0.5);
                }
            }
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::{PI, TAU};

    fn circle(c: V3, r: f64, ccw: bool) -> GCurve {
        let g = EdgeGeom::Circle { c, x: V3::X, y: V3::Y, r, t0: 0.0, t1: TAU };
        let pts: Vec<V3> = (0..=64).map(|k| g.at(k as f64 / 64.0)).collect();
        let c = GCurve { pts, geom: Some(g), span: (0.0, 1.0), on: None, closed: true };
        if ccw { c } else { c.reversed() }
    }

    #[test]
    fn a_disc_has_the_exact_area_and_moments() {
        let m = curve_moments(&circle(V3::new(3.0, -2.0, 0.0), 5.0, true), V3::ZERO, V3::X, V3::Y);
        assert!((m.a - 25.0 * PI).abs() < 1e-11, "{}", m.a);
        let c = m.centroid();
        assert!((c - V2::new(3.0, -2.0)).length() < 1e-12);
        let (ix, iy, ixy) = m.central();
        let want = PI * 625.0 / 4.0;
        assert!((ix - want).abs() < 1e-9 && (iy - want).abs() < 1e-9 && ixy.abs() < 1e-9, "{ix} {iy} {ixy}");
        assert!((m.len - TAU * 5.0).abs() < 1e-11);
    }

    #[test]
    fn a_ring_is_the_outer_disc_less_the_hole() {
        let mut m = curve_moments(&circle(V3::ZERO, 5.0, true), V3::ZERO, V3::X, V3::Y);
        m += curve_moments(&circle(V3::ZERO, 3.0, false), V3::ZERO, V3::X, V3::Y);
        assert!((m.a - 16.0 * PI).abs() < 1e-11);
        assert!((m.central().0 - PI * (625.0 - 81.0) / 4.0).abs() < 1e-9);
    }

    #[test]
    fn a_half_ellipse_closed_by_a_line() {
        let g = EdgeGeom::Ellipse { c: V3::ZERO, x: V3::X, y: V3::Y, a: 4.0, b: 2.0, t0: 0.0, t1: PI };
        let arc = GCurve { pts: (0..=32).map(|k| g.at(k as f64 / 32.0)).collect(), geom: Some(g), span: (0.0, 1.0), on: None, closed: false };
        let line = GCurve::polyline(vec![V3::new(-4.0, 0.0, 0.0), V3::new(4.0, 0.0, 0.0)], None);
        let gr = build(vec![arc.clone(), line.clone()], 1e-9);
        let loops = gr.loops().expect("closes");
        assert_eq!(loops, vec![vec![0, 1]]);
        let mut m = curve_moments(&arc, V3::ZERO, V3::X, V3::Y);
        m += curve_moments(&line, V3::ZERO, V3::X, V3::Y);
        assert!((m.a - 4.0 * PI).abs() < 1e-11);
        assert!((m.centroid().y - 4.0 * 2.0 / (3.0 * PI)).abs() < 1e-12);
    }

    #[test]
    fn open_ends_do_not_make_a_loop() {
        let a = GCurve::polyline(vec![V3::ZERO, V3::X], None);
        let b = GCurve::polyline(vec![V3::X, V3::Y], None);
        assert!(build(vec![a, b], 1e-9).loops().is_none());
    }

    /// Two planes cut a cylinder face; their curves cross on it twice and are split there,
    /// at points lying on all three surfaces.
    #[test]
    fn crossing_curves_on_a_cylinder_are_split_on_all_three_surfaces() {
        let cyl = Surface::Cylinder { o: V3::ZERO, x: V3::X, y: V3::Y, z: V3::Z, r: 2.0 };
        let p1 = Surface::Plane { o: V3::ZERO, x: V3::X, y: V3::Y };
        // a plane through the x axis tilted 30°
        let (y1, z1) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
        let p2 = Surface::Plane { o: V3::ZERO, x: V3::X, y: V3::new(0.0, y1, z1) };
        let c1 = circle(V3::ZERO, 2.0, true);
        let c1 = GCurve { on: Some([0, 1]), ..c1 };
        let g2 = EdgeGeom::Ellipse { c: V3::ZERO, x: V3::X, y: V3::new(0.0, y1, z1), a: 2.0, b: 2.0 / y1, t0: 0.5, t1: 0.5 + TAU };
        let c2 = GCurve { pts: (0..=96).map(|k| g2.at(k as f64 / 96.0)).collect(), geom: Some(g2), span: (0.0, 1.0), on: Some([0, 2]), closed: true };
        let surfs = vec![cyl.clone(), p1.clone(), p2.clone()];
        let parts = split_at_crossings(vec![c1, c2], &surfs, 1e-7);
        assert_eq!(parts.len(), 4, "two pieces each");
        let fs: Vec<Field> = surfs.iter().map(Field::of).collect();
        for c in &parts {
            for e in [c.first(), c.last()] {
                assert!((e.y.abs() - 0.0).abs() < 1e-12 && (e.x.abs() - 2.0).abs() < 1e-12, "split at (±2, 0, 0): {e:?}");
                for f in &fs {
                    assert!(f.value(e).abs() < 1e-12);
                }
            }
            // the exact geometry over the piece's span starts and ends at its points
            assert!(c.at(0.0).distance(c.first()) < 1e-9 && c.at(1.0).distance(c.last()) < 1e-9, "{:?} {:?} {:?}", c.span, c.at(0.0), c.first());
        }
        let total: f64 = parts.iter().map(|c| curve_moments(c, V3::ZERO, V3::X, V3::Y).len).sum();
        let ell = EdgeGeom::Ellipse { c: V3::ZERO, x: V3::X, y: V3::Y, a: 2.0, b: 2.0 / y1, t0: 0.0, t1: TAU }.length();
        assert!((total - (TAU * 2.0 + ell)).abs() < 1e-9, "the pieces add up to both curves");
        let g = build(parts, 1e-9);
        assert_eq!(g.verts.len(), 2);
        assert!(g.loops().is_none(), "four edges meet at each vertex: not simple loops");
    }

    #[test]
    fn a_curve_ending_on_another_splits_it() {
        let a = GCurve::polyline(vec![V3::new(-1.0, 0.0, 0.0), V3::new(1.0, 0.0, 0.0)], Some([0, 1]));
        let b = GCurve::polyline(vec![V3::new(0.25, 0.0, 0.0), V3::new(0.25, 1.0, 0.0)], Some([0, 2]));
        let surfs = vec![
            Surface::Plane { o: V3::ZERO, x: V3::X, y: V3::Y },
            Surface::Plane { o: V3::ZERO, x: V3::X, y: V3::Z },
            Surface::Plane { o: V3::new(0.25, 0.0, 0.0), x: V3::Y, y: V3::Z },
        ];
        let parts = split_at_crossings(vec![a, b], &surfs, 1e-9);
        assert_eq!(parts.len(), 3);
        assert!(parts.iter().any(|c| c.first() == V3::new(-1.0, 0.0, 0.0) && c.last() == V3::new(0.25, 0.0, 0.0)));
    }
}
