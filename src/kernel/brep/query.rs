//! Measurements of exact bodies: face and body areas, volume, centroid and inertia tensor
//! integrated on the true surfaces (not the tessellation), bounding boxes, rigid motions,
//! containment, distance and consistency checks.
//!
//! Surface integrals use Green's theorem in each face's parameter plane: for a face with
//! domain D and integrand g(u, v),
//!
//! ```text
//!     ∬_D g du dv = ∮_∂D G dv,     G(u, v) = ∫_{u_ref}^{u} g(s, v) ds
//! ```
//!
//! so only the boundary — the face's exact edges mapped through their pcurves — and Gauss
//! rules along lines of constant v are needed. The loops of a face are stored counter-clockwise
//! in (u, v) when the face's normal agrees with Su × Sv, which makes the signed result the
//! integral against the outward normal directly. Volume integrals follow from the divergence
//! theorem with polynomial fields.

use super::geom::*;
use super::tess::tessellate;
use super::topo::*;
use crate::kernel::bvh::TriangleTree;
use crate::kernel::math::*;
use crate::kernel::mesh::MassProps;
use crate::kernel::quadrature::GaussRule;

/// Gauss order along edges and along iso-lines.
const EDGE_ORDER: usize = 10;
const LINE_ORDER: usize = 12;
/// Largest stretch of u one inner Gauss rule covers.
const LINE_PIECE: f64 = 0.4;

/// The settings edges are split by before integration: short enough that every piece is
/// smooth and nearly polynomial.
fn integration_opt() -> TessOptions {
    TessOptions { max_angle: TAU / 48.0, min_arc: 4, ..TessOptions::default() }
}

use std::f64::consts::TAU;

/// Unwraps the periodic parameters of uv towards `near`.
fn unwrap_uv(s: &Surface, uv: V2, near: V2) -> V2 {
    V2::new(if s.periodic_u() { unwrap_near(uv.x, near.x) } else { uv.x }, if s.periodic_v() { unwrap_near(uv.y, near.y) } else { uv.y })
}

/// Points on the boundary of a face as Gauss nodes: (uv, dv/dt · weight) for every node of every
/// coedge of every loop, in loop order.
fn boundary_nodes(b: &Body, f: usize) -> Vec<(V2, f64)> {
    let face = &b.faces[f];
    let s = &face.surface;
    let rule = GaussRule::cached(EDGE_ORDER);
    let opt = integration_opt();
    let mut out = vec![];
    for &l in &face.loops {
        for &c in &b.loops[l].coedges {
            let ce = &b.coedges[c];
            let e = &b.edges[ce.edge];
            let params = b.coedge_params(c, &opt);
            let mut prev = match ce.pcurve {
                Pcurve::Project { near } => near,
                _ => face.hint,
            };
            for w in params.windows(2) {
                let (ta, tb) = (w[0], w[1]);
                for (t, wt) in rule.mapped(ta, tb) {
                    let (uv, dv) = match &ce.pcurve {
                        Pcurve::Line { a, b: d } => (*a + *d * t, d.y),
                        Pcurve::Ellipse { c, ex, ey } => (*c + *ex * t.cos() + *ey * t.sin(), -ex.y * t.sin() + ey.y * t.cos()),
                        Pcurve::Project { .. } => {
                            let p = e.curve.eval(t);
                            let pr = s.project_near(p, prev);
                            let mut uv = unwrap_uv(s, pr.uv, prev);
                            if pr.u_free {
                                uv.x = prev.x;
                            }
                            prev = uv;
                            // dC/dt = Su u' + Sv v': solve for v' in the least-squares sense
                            let (su, sv) = s.derivs(uv.x, uv.y);
                            let d = e.curve.deriv(t);
                            let (ee, ff, gg) = (su.dot(su), su.dot(sv), sv.dot(sv));
                            let det = ee * gg - ff * ff;
                            let dv = if det > 1e-10 * (ee * gg).max(1e-300) { (ee * sv.dot(d) - ff * su.dot(d)) / det } else { sv.dot(d) / gg.max(1e-300) };
                            (uv, dv)
                        }
                    };
                    out.push((uv, dv * wt));
                }
            }
        }
    }
    out
}

/// Breaks of the inner integral between u_ref and u: polyline corners of extrusions and
/// knots of spline surfaces, so every piece is smooth.
fn u_breaks(s: &Surface, a: f64, b: f64) -> Vec<f64> {
    let (lo, hi) = (a.min(b), a.max(b));
    let mut cuts = vec![];
    match s {
        Surface::Extruded { .. } => {
            let mut k = lo.floor() + 1.0;
            while k < hi {
                cuts.push(k);
                k += 1.0;
            }
        }
        Surface::Nurbs(n) => {
            for (x, y) in n.basis_u().spans() {
                for k in [x, y] {
                    if k > lo && k < hi {
                        cuts.push(k);
                    }
                }
            }
        }
        _ => {}
    }
    let mut pts = vec![lo];
    for c in cuts {
        if c > *pts.last().unwrap() + 1e-14 {
            pts.push(c);
        }
    }
    pts.push(hi);
    // and no piece longer than LINE_PIECE
    let mut out = vec![pts[0]];
    for w in pts.windows(2) {
        let n = ((w[1] - w[0]) / LINE_PIECE).ceil().max(1.0) as usize;
        for k in 1..=n {
            out.push(w[0] + (w[1] - w[0]) * k as f64 / n as f64);
        }
    }
    if a > b {
        out.reverse();
    }
    out
}

/// ∬ over the face of g(point, Su × Sv) du dv, signed by the face's loop orientation (so it is
/// the integral against the outward normal for fields, and ± the plain integral otherwise).
pub fn face_integral<const K: usize>(b: &Body, f: usize, g: &impl Fn(V3, V3) -> [f64; K]) -> [f64; K] {
    let s = &b.faces[f].surface;
    let u_ref = b.faces[f].hint.x;
    let rule = GaussRule::cached(LINE_ORDER);
    let mut acc = [0.0; K];
    for (uv, wdv) in boundary_nodes(b, f) {
        if wdv == 0.0 {
            continue;
        }
        // G(u, v) = ∫ g(s, v) ds from u_ref to u
        let br = u_breaks(s, u_ref, uv.x);
        let mut inner = [0.0; K];
        for w in br.windows(2) {
            for (su, ws) in rule.mapped(w[0], w[1]) {
                let p = s.eval(su, uv.y);
                let (a, c) = s.derivs(su, uv.y);
                let val = g(p, a.cross(c));
                for k in 0..K {
                    inner[k] += ws * val[k];
                }
            }
        }
        for k in 0..K {
            acc[k] += inner[k] * wdv;
        }
    }
    acc
}

/// The area of one face.
pub fn face_area(b: &Body, f: usize) -> f64 {
    let sg = if b.faces[f].sense { 1.0 } else { -1.0 };
    face_integral(b, f, &|_, n: V3| [n.length()])[0] * sg
}

/// The total surface area.
pub fn area(b: &Body) -> f64 {
    (0..b.faces.len()).map(|f| face_area(b, f)).sum()
}

/// The enclosed volume (positive for a correctly oriented body).
pub fn volume(b: &Body) -> f64 {
    let r = reference_point(b);
    let faces: Vec<usize> = (0..b.faces.len()).collect();
    crate::kernel::par_map(&faces, |&f| face_integral(b, f, &|p: V3, n: V3| [(p - r).dot(n) / 3.0])[0]).into_iter().sum()
}

/// A point near the body (the vertices' box centre): moments are taken about it for accuracy.
fn reference_point(b: &Body) -> V3 {
    let mut bb = BBox::default();
    for v in &b.vertices {
        bb.add(v.p);
    }
    if b.vertices.is_empty() {
        V3::ZERO
    } else {
        (bb.min + bb.max) * 0.5
    }
}

/// Volume, area, centroid and inertia tensor (about the centroid, unit density), all
/// integrated on the exact surfaces.
pub fn mass_properties(b: &Body) -> MassProps {
    let r = reference_point(b);
    // ∫ 1, x, y, z, x², y², z², xy, yz, zx over the volume (coordinates relative to r)
    let field = |p: V3, n: V3| -> [f64; 10] {
        let q = p - r;
        let (x, y, z) = (q.x, q.y, q.z);
        [
            q.dot(n) / 3.0,
            x * x / 2.0 * n.x,
            y * y / 2.0 * n.y,
            z * z / 2.0 * n.z,
            x * x * x / 3.0 * n.x,
            y * y * y / 3.0 * n.y,
            z * z * z / 3.0 * n.z,
            x * x * y / 2.0 * n.x,
            y * y * z / 2.0 * n.y,
            z * z * x / 2.0 * n.z,
        ]
    };
    let mut m = [0.0; 10];
    for f in 0..b.faces.len() {
        let v = face_integral(b, f, &field);
        for k in 0..10 {
            m[k] += v[k];
        }
    }
    let vol = m[0];
    let area = area(b);
    if vol.abs() < 1e-300 {
        return MassProps { volume: 0.0, area, centroid: r, inertia: [[0.0; 3]; 3] };
    }
    let d = V3::new(m[1], m[2], m[3]) / vol;
    let (sxx, syy, szz, sxy, syz, szx) = (m[4], m[5], m[6], m[7], m[8], m[9]);
    // about r, then shifted to the centroid (parallel axis theorem)
    let io = [[syy + szz, -sxy, -szx], [-sxy, sxx + szz, -syz], [-szx, -syz, sxx + syy]];
    let dd = [d.x, d.y, d.z];
    let d2 = d.length_squared();
    let mut ic = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            let shift = vol * (if i == j { d2 } else { 0.0 } - dd[i] * dd[j]);
            ic[i][j] = io[i][j] - shift;
        }
    }
    MassProps { volume: vol, area, centroid: r + d, inertia: ic }
}

/// The area of every face, by face index.
pub fn face_areas(b: &Body) -> Vec<f64> {
    (0..b.faces.len()).map(|f| face_area(b, f)).collect()
}

/// Length of every edge.
pub fn edge_lengths(b: &Body) -> Vec<f64> {
    b.edges.iter().map(|e| e.curve.length(e.t0, e.t1)).collect()
}

/// The box around the body: edges sampled finely plus a grid on every face (faces bulge past
/// their edges, as a sphere does past its equator-less halves).
pub fn bbox(b: &Body) -> BBox {
    let opt = TessOptions { max_angle: TAU / 360.0, ..TessOptions::default() };
    let mut bb = BBox::default();
    for v in &b.vertices {
        bb.add(v.p);
    }
    for e in &b.edges {
        for t in e.curve.samples(e.t0, e.t1, &opt) {
            bb.add(e.curve.eval(t));
        }
    }
    for p in tessellate(b, &opt) {
        for v in p.v {
            bb.add(v.p);
        }
    }
    bb
}

/// The body moved rigidly: p ↦ rot·p + t (rot must be a rotation).
pub fn transformed(b: &Body, rot: glam::DMat3, t: V3) -> Option<Body> {
    if (rot.determinant() - 1.0).abs() > 1e-9 || (rot.transpose() * rot - glam::DMat3::IDENTITY).to_cols_array().iter().any(|x| x.abs() > 1e-9) {
        return None;
    }
    let pt = |p: V3| rot * p + t;
    let vc = |v: V3| rot * v;
    let mut out = b.clone();
    for v in &mut out.vertices {
        v.p = pt(v.p);
    }
    for e in &mut out.edges {
        e.curve = e.curve.mapped(&pt, &vc);
    }
    for f in &mut out.faces {
        f.surface = map_surface(&f.surface, &pt, &vc);
    }
    Some(out)
}

/// The body reflected by an orthogonal map with determinant −1 (a mirror): surfaces and curves
/// keep their parameters, so pcurves stay; each face's sense is set again from its mapped
/// outward normal, and every loop is reversed (a loop running counter-clockwise seen from
/// outside runs clockwise once mirrored).
pub fn mirrored(b: &Body, rot: glam::DMat3, t: V3) -> Option<Body> {
    if (rot.determinant() + 1.0).abs() > 1e-9 || (rot.transpose() * rot - glam::DMat3::IDENTITY).to_cols_array().iter().any(|x| x.abs() > 1e-9) {
        return None;
    }
    let pt = |p: V3| rot * p + t;
    let vc = |v: V3| rot * v;
    let mut out = b.clone();
    for v in &mut out.vertices {
        v.p = pt(v.p);
    }
    for e in &mut out.edges {
        e.curve = e.curve.mapped(&pt, &vc);
    }
    for fi in 0..out.faces.len() {
        let old = &b.faces[fi];
        let mut surface = map_surface(&old.surface, &pt, &vc);
        // surfaces of revolution keep a right-handed frame (x × y = z, which the intersection
        // code relies on): y turns over and u runs the other way, in the pcurves too
        let left = match &mut surface {
            Surface::Cylinder { x, y, z, .. } | Surface::Cone { x, y, z, .. } | Surface::Sphere { x, y, z, .. } | Surface::Torus { x, y, z, .. } | Surface::Revolved { x, y, z, .. } => {
                let l = x.cross(*y).dot(*z) < 0.0;
                if l {
                    *y = -*y;
                }
                l
            }
            _ => false,
        };
        let mut hint = old.hint;
        if left {
            hint.x = -hint.x;
            for &l in &old.loops {
                for &c in &b.loops[l].coedges {
                    out.coedges[c].pcurve = match out.coedges[c].pcurve.clone() {
                        Pcurve::Line { a, b } => Pcurve::Line { a: V2::new(-a.x, a.y), b: V2::new(-b.x, b.y) },
                        Pcurve::Ellipse { c, ex, ey } => Pcurve::Ellipse { c: V2::new(-c.x, c.y), ex: V2::new(-ex.x, ex.y), ey: V2::new(-ey.x, ey.y) },
                        Pcurve::Project { near } => Pcurve::Project { near: V2::new(-near.x, near.y) },
                    };
                }
            }
        }
        let outward = old.surface.normal(old.hint.x, old.hint.y) * if old.sense { 1.0 } else { -1.0 };
        let f = &mut out.faces[fi];
        f.sense = surface.normal(hint.x, hint.y).dot(rot * outward) > 0.0;
        f.surface = surface;
        f.hint = hint;
    }
    for l in &mut out.loops {
        l.coedges.reverse();
    }
    for c in &mut out.coedges {
        c.fwd = !c.fwd;
    }
    Some(out)
}

/// A surface moved by a rigid motion, keeping its parameters.
pub fn map_surface(s: &Surface, pt: &dyn Fn(V3) -> V3, vc: &dyn Fn(V3) -> V3) -> Surface {
    match s {
        Surface::Plane { o, x, y } => Surface::Plane { o: pt(*o), x: vc(*x), y: vc(*y) },
        Surface::Cylinder { o, x, y, z, r } => Surface::Cylinder { o: pt(*o), x: vc(*x), y: vc(*y), z: vc(*z), r: *r },
        Surface::Cone { o, x, y, z, r0, k } => Surface::Cone { o: pt(*o), x: vc(*x), y: vc(*y), z: vc(*z), r0: *r0, k: *k },
        Surface::Sphere { o, x, y, z, r } => Surface::Sphere { o: pt(*o), x: vc(*x), y: vc(*y), z: vc(*z), r: *r },
        Surface::Torus { o, x, y, z, major, minor } => Surface::Torus { o: pt(*o), x: vc(*x), y: vc(*y), z: vc(*z), major: *major, minor: *minor },
        Surface::Revolved { o, x, y, z, prof } => Surface::Revolved { o: pt(*o), x: vc(*x), y: vc(*y), z: vc(*z), prof: prof.clone() },
        Surface::Extruded { base, d } => Surface::Extruded { base: base.iter().map(|p| pt(*p)).collect(), d: vc(*d) },
        Surface::Nurbs(n) => {
            let rows = n.rows().into_iter().map(|r| r.into_iter().map(|(p, w)| (pt(p), w)).collect()).collect();
            Surface::Nurbs(crate::kernel::spline::NurbsSurface::new(n.basis_u().clone(), n.basis_v().clone(), rows).unwrap_or_else(|| n.clone()))
        }
    }
}

/// A search structure over the body's tessellation, for containment and distance queries.
pub struct BodyTree {
    tree: TriangleTree,
}

impl BodyTree {
    /// Builds it with a chord tolerance relative to the body's size.
    pub fn new(b: &Body, rel_tol: f64) -> BodyTree {
        let mut bb = BBox::default();
        for v in &b.vertices {
            bb.add(v.p);
        }
        let opt = TessOptions::with_chord((bb.diagonal() * rel_tol).max(1e-9), TAU / 64.0);
        BodyTree { tree: TriangleTree::from_polygons(&tessellate(b, &opt)) }
    }

    /// Whether p is inside the solid.
    pub fn contains(&self, p: V3) -> bool {
        self.tree.contains(p)
    }

    /// Distance from p to the boundary (of the tessellation).
    pub fn distance(&self, p: V3) -> f64 {
        self.tree.closest(p).map(|q| q.2).unwrap_or(f64::INFINITY)
    }

    /// The tessellation's point nearest p.
    pub fn closest(&self, p: V3) -> Option<V3> {
        self.tree.closest(p).map(|q| q.0)
    }

    pub fn tree(&self) -> &TriangleTree {
        &self.tree
    }
}

/// The point of the body's surface nearest p: the tessellation's nearest point, then projected
/// onto the exact surface of the face nearest to it.
pub fn closest_point(b: &Body, p: V3) -> Option<(V3, usize)> {
    let tree = BodyTree::new(b, 1e-3);
    let q = tree.closest(p)?;
    let mut best: Option<(V3, usize, f64)> = None;
    for (fi, face) in b.faces.iter().enumerate() {
        let d = face.surface.distance(q);
        if d > 1e-2 * (1.0 + q.length()) {
            continue;
        }
        let uv = face.surface.project(p).uv;
        let on = face.surface.eval(uv.x, uv.y);
        // the projection must stay near the tessellated point (inside this face, roughly)
        let cand = if (on - q).length() <= (q - p).length().max(1e-6) * 0.5 + 1e-3 * (1.0 + q.length()) { on } else { q };
        let dist = (cand - p).length();
        if best.map(|bb| dist < bb.2).unwrap_or(true) {
            best = Some((cand, fi, dist));
        }
    }
    best.map(|(c, f, _)| (c, f))
}

/// The largest distance between an edge and the surfaces of the faces using it, sampled: a
/// check that geometry and topology agree (0 for exact bodies up to rounding).
pub fn edge_surface_gap(b: &Body) -> f64 {
    let opt = TessOptions::default();
    let mut gap: f64 = 0.0;
    for f in &b.faces {
        for &l in &f.loops {
            for &c in &b.loops[l].coedges {
                let e = &b.edges[b.coedges[c].edge];
                for t in e.curve.samples(e.t0, e.t1, &opt) {
                    gap = gap.max(f.surface.distance(e.curve.eval(t)));
                }
            }
        }
    }
    gap
}

/// Summary statistics of a body.
#[derive(Clone, Debug, Default)]
pub struct BodyStats {
    pub faces: usize,
    pub edges: usize,
    pub vertices: usize,
    pub loops: usize,
    pub euler: i64,
    /// faces by surface type name
    pub surfaces: Vec<(&'static str, usize)>,
}

pub fn stats(b: &Body) -> BodyStats {
    let mut surfaces: Vec<(&'static str, usize)> = vec![];
    for f in &b.faces {
        let n = f.surface.name();
        match surfaces.iter_mut().find(|s| s.0 == n) {
            Some(s) => s.1 += 1,
            None => surfaces.push((n, 1)),
        }
    }
    BodyStats { faces: b.faces.len(), edges: b.edges.len(), vertices: b.vertices.len(), loops: b.loops.len(), euler: b.euler(), surfaces }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kernel::brep::primitives::{self, volume as vol};
    use crate::kernel::builders::TagAllocator;
    use std::f64::consts::PI;

    fn rel(a: f64, b: f64) -> f64 {
        (a - b).abs() / b.abs().max(1e-300)
    }

    fn tilted() -> Frame {
        let z = V3::new(0.3, -0.4, 1.0).normalize();
        let x = safe_norm(V3::X - z * z.x, V3::Y);
        Frame { origin: V3::new(5.0, -2.0, 1.0), x, y: z.cross(x) }
    }

    #[test]
    fn exact_volumes_and_areas_of_primitives() {
        let mut t = TagAllocator::default();
        let f = tilted();
        let cases: Vec<(&str, Body, f64, f64)> = vec![
            ("block", primitives::block(V3::ZERO, V3::new(2.0, 3.0, 4.0), &mut t, 1).unwrap(), 24.0, 52.0),
            ("cylinder", primitives::cylinder(&f, 2.0, 5.0, &mut t, 1).unwrap(), vol::cylinder(2.0, 5.0), 2.0 * PI * 2.0 * 5.0 + 2.0 * PI * 4.0),
            ("sphere", primitives::sphere(V3::new(1.0, 2.0, 3.0), 2.5, &mut t, 1).unwrap(), vol::sphere(2.5), 4.0 * PI * 6.25),
            ("torus", primitives::torus(&f, 5.0, 1.5, &mut t, 1).unwrap(), vol::torus(5.0, 1.5), 4.0 * PI * PI * 5.0 * 1.5),
            ("cone", primitives::cone(&f, 3.0, 1.0, 4.0, &mut t, 1).unwrap(), vol::cone(3.0, 1.0, 4.0), PI * (9.0 + 1.0) + PI * 4.0 * (4.0f64 * 4.0 + 4.0).sqrt()),
            ("tube", primitives::tube(&f, 3.0, 2.0, 4.0, &mut t, 1).unwrap(), vol::cylinder(3.0, 4.0) - vol::cylinder(2.0, 4.0), 2.0 * PI * 5.0 * 4.0 + 2.0 * PI * 5.0),
            ("rounded", primitives::rounded_plate(&f, 10.0, 6.0, 1.5, 2.0, &mut t, 1).unwrap(), vol::rounded_plate(10.0, 6.0, 1.5, 2.0), 0.0),
            ("capsule", primitives::capsule(&f, 1.0, 3.0, &mut t, 1).unwrap(), vol::capsule(1.0, 3.0), 2.0 * PI * 3.0 + 4.0 * PI),
        ];
        for (name, b, v, a) in cases {
            let m = mass_properties(&b);
            assert!(rel(m.volume, v) < 1e-9, "{name}: volume {} vs {v}", m.volume);
            if a > 0.0 {
                assert!(rel(m.area, a) < 1e-9, "{name}: area {} vs {a}", m.area);
            }
            assert!(rel(volume(&b), v) < 1e-9, "{name}");
            assert!(edge_surface_gap(&b) < 1e-9, "{name}: edges off their faces");
        }
    }

    #[test]
    fn centroids_and_inertia_match_textbook_values() {
        let mut t = TagAllocator::default();
        // solid cylinder on the world XY plane: Izz = m r²/2, Ixx = m(3r² + h²)/12
        let (r, h) = (2.0, 6.0);
        let c = primitives::cylinder(&Frame::WORLD, r, h, &mut t, 1).unwrap();
        let m = mass_properties(&c);
        let v = vol::cylinder(r, h);
        assert!((m.centroid - V3::new(0.0, 0.0, h / 2.0)).length() < 1e-9);
        assert!(rel(m.inertia[2][2], v * r * r / 2.0) < 1e-9);
        assert!(rel(m.inertia[0][0], v * (3.0 * r * r + h * h) / 12.0) < 1e-9);
        assert!(m.inertia[0][1].abs() < 1e-9 && m.inertia[1][2].abs() < 1e-9);
        // sphere: 2/5 m r² about any axis
        let s = primitives::sphere(V3::new(3.0, -1.0, 2.0), 1.5, &mut t, 1).unwrap();
        let m = mass_properties(&s);
        let v = vol::sphere(1.5);
        assert!((m.centroid - V3::new(3.0, -1.0, 2.0)).length() < 1e-9);
        for i in 0..3 {
            assert!(rel(m.inertia[i][i], 0.4 * v * 2.25) < 1e-9);
        }
        // box: I = m(b² + c²)/12
        let bx = primitives::block(V3::new(1.0, 1.0, 1.0), V3::new(3.0, 4.0, 5.0), &mut t, 1).unwrap();
        let m = mass_properties(&bx);
        assert!((m.centroid - V3::new(2.0, 2.5, 3.0)).length() < 1e-12);
        assert!(rel(m.inertia[0][0], 24.0 * (9.0 + 16.0) / 12.0) < 1e-12);
        // a hemisphere's centroid sits 3r/8 above its base
        let hs = primitives::sphere_segment(&Frame::WORLD, 2.0, 0.0, 2.0, &mut t, 1).unwrap();
        let m = mass_properties(&hs);
        assert!(rel(m.volume, vol::sphere(2.0) / 2.0) < 1e-9);
        assert!((m.centroid.z - 0.75).abs() < 1e-9 && m.centroid.x.abs() < 1e-9);
    }

    #[test]
    fn mass_properties_agree_with_the_tessellation() {
        let mut t = TagAllocator::default();
        let b = primitives::torus(&tilted(), 4.0, 1.0, &mut t, 1).unwrap();
        let exact = mass_properties(&b);
        let opt = TessOptions::with_chord(1e-4, TAU / 64.0);
        let mesh = crate::kernel::mesh::TriMesh::from_polygons(&tessellate(&b, &opt), 1e-9);
        let approx = mesh.mass_props();
        assert!(rel(approx.volume, exact.volume) < 1e-3);
        assert!((approx.centroid - exact.centroid).length() < 1e-3);
        for i in 0..3 {
            for j in 0..3 {
                assert!((approx.inertia[i][j] - exact.inertia[i][j]).abs() < 2e-3 * exact.inertia[i][i].abs());
            }
        }
    }

    #[test]
    fn rigid_motions_keep_measurements() {
        let mut t = TagAllocator::default();
        let b = primitives::cone(&Frame::WORLD, 2.0, 0.5, 3.0, &mut t, 1).unwrap();
        let rot = glam::DMat3::from_axis_angle(V3::new(1.0, 2.0, 0.5).normalize(), 0.8);
        let moved = transformed(&b, rot, V3::new(4.0, -1.0, 2.0)).unwrap();
        moved.validate().unwrap();
        let (a, m) = (mass_properties(&b), mass_properties(&moved));
        assert!(rel(a.volume, m.volume) < 1e-12 && rel(a.area, m.area) < 1e-12);
        assert!((rot * a.centroid + V3::new(4.0, -1.0, 2.0) - m.centroid).length() < 1e-9);
        assert!(edge_surface_gap(&moved) < 1e-9);
        // reflections are refused (they would turn the body inside out)
        assert!(transformed(&b, glam::DMat3::from_diagonal(V3::new(-1.0, 1.0, 1.0)), V3::ZERO).is_none());
    }

    #[test]
    fn containment_distance_and_boxes() {
        let mut t = TagAllocator::default();
        let b = primitives::sphere(V3::ZERO, 2.0, &mut t, 1).unwrap();
        let tree = BodyTree::new(&b, 1e-4);
        assert!(tree.contains(V3::new(0.5, 0.3, -0.2)));
        assert!(!tree.contains(V3::new(2.1, 0.0, 0.0)));
        assert!((tree.distance(V3::new(5.0, 0.0, 0.0)) - 3.0).abs() < 1e-3);
        let (q, _) = closest_point(&b, V3::new(3.0, 4.0, 0.0)).unwrap();
        assert!((q - V3::new(1.2, 1.6, 0.0)).length() < 1e-6, "{q:?}");
        let bb = bbox(&b);
        assert!((bb.max - V3::splat(2.0)).length() < 1e-3 && (bb.min + V3::splat(2.0)).length() < 1e-3);
        let st = stats(&b);
        assert_eq!(st.euler, 2);
        assert_eq!(st.surfaces.len(), 1);
    }

    #[test]
    fn face_areas_sum_and_edges_measure() {
        let mut t = TagAllocator::default();
        let b = primitives::cylinder(&Frame::WORLD, 1.0, 2.0, &mut t, 1).unwrap();
        let fa = face_areas(&b);
        assert!(rel(fa.iter().sum::<f64>(), 2.0 * PI * 2.0 + 2.0 * PI) < 1e-10);
        assert!(fa.iter().all(|a| *a > 0.0));
        let el: f64 = edge_lengths(&b).iter().sum();
        // two circles of 2π and the two seam lines of length 2
        assert!(rel(el, 4.0 * PI + 4.0) < 1e-10, "{el}");
    }
}
