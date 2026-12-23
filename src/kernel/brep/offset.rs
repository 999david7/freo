//! Bodies whose faces move onto other surfaces while the topology stays: offsets, shells and
//! drafted faces, computed on the exact geometry.
//!
//! `with_surfaces` gives every face of a body a new surface and works out what follows:
//!
//! 1. Each vertex goes to the point its faces' new surfaces share. Where fewer than three of
//!    them are independent (a seam, a tangent edge, a pole), the missing conditions come from
//!    the *normal strip* of the edges there, the surface the old normals along the edge sweep:
//!    a point moved along the normal stays on it.
//! 2. Each edge becomes the curve its two new surfaces share between the new vertices: a line
//!    or circle where the old one stays a line or circle, otherwise the exact or traced
//!    intersection (`ssi::edge_curve`).
//! 3. Each face is rebuilt on its new surface, and the result is checked: every edge on both of
//!    its surfaces, no edge or loop turned round (a face that would have vanished), no two faces
//!    crossing.
//!
//! Faces that vanish or split are not handled; those cases are an error that names the place,
//! never a wrong body.

use super::boolean::{boolean, BoolOp};
use super::geom::{unwrap_near, Curve, Surface, TessOptions};
use super::tess::face_polygons;
use super::topo::Body;
use crate::kernel::bvh::TriangleTree;
use crate::kernel::math::*;
use crate::kernel::ssi::{edge_curve, refine_all, EdgeGeom, Field};
use std::collections::HashMap;
use std::fmt;

/// Why the faces of a body cannot be moved.
#[derive(Clone, Debug, PartialEq)]
pub enum MoveError {
    /// the face's surface has no exact offset (sampled and free-form types)
    Surface(&'static str),
    /// a face, edge or radius shrinks to nothing or turns inside out here
    Vanishes(V3),
    /// the faces around this corner do not meet in one point any more
    Corner(V3),
    /// two faces along this edge do not meet any more (tangent faces moved apart)
    Edge(V3),
    /// faces that were apart cross each other here
    Crossing(V3),
    /// the rebuilt body is not a closed solid
    Invalid(String),
}

impl fmt::Display for MoveError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let at = |p: &V3| format!("({:.3}, {:.3}, {:.3})", p.x, p.y, p.z);
        match self {
            MoveError::Surface(name) => write!(f, "{name}: kein exakter Versatz für diese Flächenart"),
            MoveError::Vanishes(p) => write!(f, "bei {} verschwindet eine Fläche oder Kante; kleinere Dicke oder kleineren Winkel wählen", at(p)),
            MoveError::Corner(p) => write!(f, "an der Ecke {} treffen sich die Flächen nicht mehr in einem Punkt", at(p)),
            MoveError::Edge(p) => write!(f, "an der Kante bei {} treffen sich die Flächen nicht mehr", at(p)),
            MoveError::Crossing(p) => write!(f, "bei {} durchdringen sich Flächen; kleinere Dicke oder kleineren Winkel wählen", at(p)),
            MoveError::Invalid(e) => write!(f, "der Körper lässt sich nicht schließen: {e}"),
        }
    }
}

/// The sine below which two directions count as parallel.
const PARALLEL: f64 = 1e-6;

/// The outward direction of face f at its inner point, and that point.
fn face_point(b: &Body, f: usize) -> (V3, V3) {
    let face = &b.faces[f];
    let n = face.surface.normal(face.hint.x, face.hint.y);
    (face.surface.eval(face.hint.x, face.hint.y), if face.sense { n } else { -n })
}

/// The surface swept by the normals of `s` along an edge: the plane through a straight edge, the
/// plane, cylinder or cone about the axis of a circular one. None for other curves.
fn normal_strip(s: &Surface, c: &Curve, t: f64) -> Option<Surface> {
    let p = c.eval(t);
    let uv = s.project(p).uv;
    let n = s.normal(uv.x, uv.y);
    match c {
        Curve::Line { d, .. } => {
            let y = n - *d * n.dot(*d);
            (y.length() > 0.5).then(|| Surface::Plane { o: p, x: *d, y: y.normalize() })
        }
        Curve::Circle { c, x, y, r } => {
            let z = x.cross(*y);
            let (along, out) = (n.dot(z), n.dot((p - *c) / *r));
            Some(if along.abs() < PARALLEL {
                Surface::Plane { o: *c, x: *x, y: *y }
            } else if out.abs() < PARALLEL {
                Surface::Cylinder { o: *c, x: *x, y: *y, z, r: *r }
            } else {
                Surface::Cone { o: *c, x: *x, y: *y, z, r0: *r, k: out / along }
            })
        }
        _ => None,
    }
}

/// A body whose faces are being moved: the old body, the new surfaces and what is derived from
/// them.
struct Mover<'a> {
    b: &'a Body,
    surfs: &'a [Surface],
    old: Vec<Field>,
    new: Vec<Field>,
    /// the two faces of every edge
    sides: Vec<[usize; 2]>,
    /// the normal strip of every edge whose faces are tangent there or the same surface
    strips: Vec<Option<Surface>>,
    tol: f64,
}

impl<'a> Mover<'a> {
    fn new(b: &'a Body, surfs: &'a [Surface]) -> Result<Mover<'a>, MoveError> {
        let mut uses: Vec<Vec<usize>> = vec![vec![]; b.edges.len()];
        for (fi, f) in b.faces.iter().enumerate() {
            for &c in f.loops.iter().flat_map(|&l| &b.loops[l].coedges) {
                uses[b.coedges[c].edge].push(fi);
            }
        }
        let sides: Vec<[usize; 2]> = uses.iter().map(|u| <[usize; 2]>::try_from(u.as_slice())).collect::<Result<_, _>>().map_err(|_| MoveError::Invalid("eine Kante hat nicht genau zwei Flächen".into()))?;
        let old: Vec<Field> = b.faces.iter().map(|f| Field::of(&f.surface)).collect();
        let new: Vec<Field> = surfs.iter().map(Field::of).collect();
        let mut size = BBox::default();
        b.vertices.iter().for_each(|v| size.add(v.p));
        let mut m = Mover { b, surfs, old, new, sides, strips: vec![], tol: 1e-9 * (1.0 + size.diagonal()) };
        m.strips = (0..b.edges.len()).map(|e| m.strip(e)).collect();
        Ok(m)
    }

    fn strip(&self, e: usize) -> Option<Surface> {
        let ed = &self.b.edges[e];
        let [f, g] = self.sides[e];
        let smooth = f == g
            || [0.21, 0.5, 0.83].iter().all(|s| {
                let p = ed.curve.eval(ed.t0 + (ed.t1 - ed.t0) * s);
                self.old[f].eval(p).1.cross(self.old[g].eval(p).1).length() < PARALLEL
            });
        if !smooth {
            return None;
        }
        normal_strip(&self.b.faces[f].surface, &ed.curve, 0.5 * (ed.t0 + ed.t1))
    }

    /// The point near p on all three fields, to rounding where that is reached and to a hundredth
    /// of the tolerance otherwise.
    fn meet(&self, fields: &[&Field], p: V3) -> Option<V3> {
        refine_all(fields, p, 1e-14 * (1.0 + p.length())).or_else(|| refine_all(fields, p, 0.01 * self.tol))
    }

    /// Whether face f keeps its surface.
    fn stays(&self, f: usize) -> bool {
        self.surfs[f] == self.b.faces[f].surface
    }

    /// The new place of a vertex between `faces` with the edges `edges`.
    fn vertex(&self, p: V3, faces: &[usize], edges: &[usize]) -> Result<V3, MoveError> {
        if faces.iter().all(|&f| self.stays(f)) {
            return Ok(p);
        }
        // the tip of a cone stays its tip
        let tip = faces.iter().find_map(|&f| match (&self.b.faces[f].surface, &self.surfs[f]) {
            (s @ Surface::Cone { .. }, Surface::Cone { o, z, r0, k, .. }) if s.project(p).u_free && k.abs() > PARALLEL => Some(*o - *z * (*r0 / *k)),
            _ => None,
        });
        let q = match tip {
            Some(q) => q,
            None => {
                let strips: Vec<Field> = edges.iter().filter_map(|&e| self.strips[e].as_ref()).map(Field::of).collect();
                let mut fields: Vec<&Field> = faces.iter().map(|&f| &self.new[f]).collect();
                fields.extend(strips.iter());
                let n: Vec<V3> = fields.iter().map(|f| f.eval(p).1).collect();
                // the first face, the condition most across it, and the one most across both;
                // the faces come first, so they win over the strips when equally good
                let best = |score: &dyn Fn(usize) -> f64| (0..n.len()).fold((0, 0.0), |b, i| if score(i) > b.1 * (1.0 + 1e-9) { (i, score(i)) } else { b });
                let (j, across) = best(&|i| n[0].cross(n[i]).length());
                let fill: Vec<Field>;
                let mut three = vec![fields[0]];
                let through = |v: V3| Field::Plane { n: v, w: v.dot(p) };
                if across < PARALLEL {
                    // one condition only: along the normal
                    let u = n[0].any_orthonormal_vector();
                    fill = vec![through(u), through(n[0].cross(u))];
                    three.extend(fill.iter());
                } else {
                    three.push(fields[j]);
                    let axis = n[0].cross(n[j]).normalize();
                    let (k, out) = best(&|i| axis.dot(n[i]).abs());
                    if out < PARALLEL {
                        fill = vec![through(axis)];
                        three.extend(fill.iter());
                    } else {
                        three.push(fields[k]);
                    }
                }
                self.meet(&three, p).ok_or(MoveError::Corner(p))?
            }
        };
        if faces.iter().any(|&f| self.new[f].value(q).abs() > self.tol) {
            return Err(MoveError::Corner(p));
        }
        Ok(q)
    }

    /// The new curve of edge e between its new end points.
    fn edge(&self, e: usize, a: V3, z: V3) -> Result<(Curve, f64, f64), MoveError> {
        let ed = &self.b.edges[e];
        let [f, g] = self.sides[e];
        let (pa, pz) = (self.b.vertices[ed.v0].p, self.b.vertices[ed.v1].p);
        let mid = ed.curve.eval(0.5 * (ed.t0 + ed.t1));
        if self.stays(f) && self.stays(g) && a == pa && z == pz {
            return Ok((ed.curve.clone(), ed.t0, ed.t1));
        }
        let on_both = |p: V3| self.new[f].value(p).abs() <= self.tol && self.new[g].value(p).abs() <= self.tol;
        let strip = self.strips[e].as_ref().map(Field::of);
        // the conditions that pin a point of the edge down, next to a plane across the edge
        let second = strip.as_ref().unwrap_or(&self.new[g]);
        match &ed.curve {
            Curve::Line { d, .. } => {
                let l = (z - a).length();
                let forward = d.dot(z - a) * (ed.t1 - ed.t0).signum();
                if l > self.tol && [0.2, 0.5, 0.8].iter().all(|s| on_both(a + (z - a) * *s)) {
                    if forward <= 0.0 {
                        return Err(MoveError::Vanishes(mid));
                    }
                    return Ok((Curve::Line { p: a, d: (z - a) / l }, 0.0, l));
                }
                if l <= self.tol {
                    return Err(MoveError::Vanishes(mid));
                }
            }
            Curve::Circle { c, x, y, r } => {
                // each point moves in its meridian plane; a circle stays one when all move alike
                let ax = x.cross(*y);
                let mut moved: Option<(f64, f64)> = None;
                let same = (0..5).all(|k| {
                    let t = ed.t0 + (ed.t1 - ed.t0) * (k as f64 + 0.5) / 5.0;
                    let out = *x * t.cos() + *y * t.sin();
                    let across = ax.cross(out);
                    let plane = Field::Plane { n: across, w: across.dot(*c) };
                    let Some(q) = self.meet(&[&self.new[f], second, &plane], *c + out * *r) else { return false };
                    let (h, rho) = ((q - *c).dot(ax), (q - *c).dot(out));
                    let m = *moved.get_or_insert((h, rho));
                    on_both(q) && (m.0 - h).abs() <= self.tol && (m.1 - rho).abs() <= self.tol
                });
                if let (true, Some((h, rho))) = (same, moved) {
                    if rho <= self.tol {
                        return Err(MoveError::Vanishes(mid));
                    }
                    let o = *c + ax * h;
                    let angle = |p: V3, near: f64| unwrap_near((p - o).dot(*y).atan2((p - o).dot(*x)), near);
                    let t0 = angle(a, ed.t0);
                    let t1 = if ed.v0 == ed.v1 { t0 + (ed.t1 - ed.t0) } else { angle(z, ed.t1) };
                    if (t1 - t0) * (ed.t1 - ed.t0) <= 0.0 || (t1 - t0).abs() * rho <= self.tol {
                        return Err(MoveError::Vanishes(mid));
                    }
                    return Ok((Curve::Circle { c: o, x: *x, y: *y, r: rho }, t0, t1));
                }
            }
            _ => {}
        }
        if strip.is_some() {
            return Err(MoveError::Edge(mid));
        }
        self.traced(e, a, z)
    }

    /// The new curve of an edge that changes its kind or has no closed form: the old samples
    /// put onto both new surfaces, and the exact curve through them.
    fn traced(&self, e: usize, a: V3, z: V3) -> Result<(Curve, f64, f64), MoveError> {
        let ed = &self.b.edges[e];
        let [f, g] = self.sides[e];
        let closed = ed.v0 == ed.v1;
        let ts = ed.curve.samples(ed.t0, ed.t1, &TessOptions { max_angle: std::f64::consts::TAU / 48.0, ..TessOptions::default() });
        // a straight edge has no inner samples of its own
        let ts: Vec<f64> = if ts.len() < 9 { (0..=8).map(|k| ed.t0 + (ed.t1 - ed.t0) * k as f64 / 8.0).collect() } else { ts };
        let way = (ed.t1 - ed.t0).signum();
        let mut inner: Vec<(V3, V3)> = vec![];
        for &t in &ts[1..ts.len() - 1] {
            let (p, d) = (ed.curve.eval(t), safe_norm(ed.curve.deriv(t) * way, V3::X));
            let across = Field::Plane { n: d, w: d.dot(p) };
            let q = self.meet(&[&self.new[f], &self.new[g], &across], p).ok_or(MoveError::Edge(p))?;
            inner.push((q, d));
        }
        if !closed {
            // samples the moved ends have passed are not on the edge any more
            let from = inner.iter().position(|(q, d)| (*q - a).dot(*d) > self.tol).unwrap_or(inner.len());
            let to = inner.iter().rposition(|(q, d)| (z - *q).dot(*d) > self.tol).map_or(0, |k| k + 1);
            if from >= to {
                return Err(MoveError::Vanishes(ed.curve.eval(0.5 * (ed.t0 + ed.t1))));
            }
            inner = inner[from..to].to_vec();
        }
        let mut pts = vec![a];
        pts.extend(inner.iter().map(|q| q.0));
        pts.push(z);
        let geom = edge_curve(&self.surfs[f], &self.surfs[g], &pts, closed, 10.0 * self.tol).ok_or(MoveError::Edge(pts[pts.len() / 2]))?;
        Ok(match geom {
            EdgeGeom::Line { a, b } => (Curve::Line { p: a, d: safe_norm(b - a, V3::X) }, 0.0, (b - a).length()),
            EdgeGeom::Circle { c, x, y, r, t0, t1 } => (Curve::Circle { c, x, y, r }, t0, t1),
            EdgeGeom::Ellipse { c, x, y, a, b, t0, t1 } => (Curve::Ellipse { c, x, y, a, b }, t0, t1),
            EdgeGeom::Spline { curve, .. } => {
                let (t0, t1) = curve.domain();
                (Curve::Nurbs(curve), t0, t1)
            }
        })
    }
}

/// The body with face i on the surface `surfs[i]`, everything between them worked out again.
/// Faces, loops, edges and vertices keep their order and the faces their tags.
pub fn with_surfaces(b: &Body, surfs: &[Surface]) -> Result<Body, MoveError> {
    if surfs.len() != b.faces.len() {
        return Err(MoveError::Invalid(format!("{} Flächen, {} neue Trägerflächen", b.faces.len(), surfs.len())));
    }
    let m = Mover::new(b, surfs)?;
    let mut at: Vec<(Vec<usize>, Vec<usize>)> = vec![(vec![], vec![]); b.vertices.len()];
    for (e, ed) in b.edges.iter().enumerate() {
        for v in [ed.v0, ed.v1] {
            for f in m.sides[e] {
                if !at[v].0.contains(&f) {
                    at[v].0.push(f);
                }
            }
            at[v].1.push(e);
        }
    }
    let mut out = Body::default();
    for (v, (faces, edges)) in b.vertices.iter().zip(&at) {
        let p = if faces.is_empty() { v.p } else { m.vertex(v.p, faces, edges)? };
        out.add_vertex(p);
    }
    for (e, ed) in b.edges.iter().enumerate() {
        let (curve, t0, t1) = m.edge(e, out.vertices[ed.v0].p, out.vertices[ed.v1].p)?;
        out.add_edge(curve, t0, t1, ed.v0, ed.v1);
    }
    for (fi, f) in b.faces.iter().enumerate() {
        let (p, n) = face_point(b, fi);
        let loops: Vec<Vec<(usize, bool)>> = f.loops.iter().map(|&l| b.loops[l].coedges.iter().map(|&c| (b.coedges[c].edge, b.coedges[c].fwd)).collect()).collect();
        let first: Vec<(usize, bool)> = loops.iter().filter_map(|l| l.first().copied()).collect();
        let uv = surfs[fi].project(p).uv;
        let g = out.add_face(surfs[fi].clone(), surfs[fi].eval(uv.x, uv.y), n, f.tag, loops);
        // `add_face` turns a loop that runs the wrong way round: here that means the face has
        // shrunk through itself
        for (&l, want) in out.faces[g].loops.iter().zip(first) {
            let c = &out.coedges[out.loops[l].coedges[0]];
            if (c.edge, c.fwd) != want {
                return Err(MoveError::Vanishes(p));
            }
        }
    }
    out.validate().map_err(MoveError::Invalid)?;
    match crossing(&out, m.tol) {
        Some(p) => Err(MoveError::Crossing(p)),
        None => Ok(out),
    }
}

/// A point where two faces of a body cross away from their shared edges, if any.
fn crossing(b: &Body, tol: f64) -> Option<V3> {
    let opt = TessOptions { max_angle: std::f64::consts::TAU / 48.0, ..TessOptions::default() };
    let mut tris: Vec<[V3; 3]> = vec![];
    let mut face: Vec<usize> = vec![];
    for f in 0..b.faces.len() {
        for p in face_polygons(b, f, &opt) {
            for k in 1..p.v.len().saturating_sub(1) {
                tris.push([p.v[0].p, p.v[k].p, p.v[k + 1].p]);
                face.push(f);
            }
        }
    }
    let tree = TriangleTree::new(tris.clone());
    // triangles that share a corner are neighbours, not crossing
    let touch = |i: usize, j: usize| tris[i].iter().any(|p| tris[j].iter().any(|q| p.distance(*q) <= tol));
    let hit = tree.self_intersections().into_iter().find(|&(i, j)| face[i] != face[j] && !touch(i, j))?;
    Some((tris[hit.0][0] + tris[hit.0][1] + tris[hit.0][2]) / 3.0)
}

/// The body with each face moved outwards by its distance (negative: inwards).
pub fn offset_faces(b: &Body, dist: &[f64]) -> Result<Body, MoveError> {
    if dist.len() != b.faces.len() {
        return Err(MoveError::Invalid(format!("{} Flächen, {} Abstände", b.faces.len(), dist.len())));
    }
    let mut surfs = Vec::with_capacity(b.faces.len());
    for (fi, (f, &d)) in b.faces.iter().zip(dist).enumerate() {
        if d == 0.0 {
            surfs.push(f.surface.clone());
            continue;
        }
        let exact = !matches!(f.surface, Surface::Revolved { .. } | Surface::Extruded { .. } | Surface::Nurbs(_));
        let s = f.surface.offset(if f.sense { d } else { -d });
        surfs.push(s.ok_or_else(|| if exact { MoveError::Vanishes(face_point(b, fi).0) } else { MoveError::Surface(f.surface.name()) })?);
    }
    with_surfaces(b, &surfs)
}

/// The body with some planar faces on other planes, given as outward normal and offset
/// (n·p = w): drafted faces.
pub fn tilt_faces(b: &Body, planes: &HashMap<usize, (V3, f64)>) -> Result<Body, MoveError> {
    let surfs: Vec<Surface> = b
        .faces
        .iter()
        .enumerate()
        .map(|(fi, f)| match planes.get(&fi) {
            Some(&(n, w)) => {
                let n = safe_norm(n, V3::Z);
                let along = if f.sense { n } else { -n };
                let x = along.any_orthonormal_vector();
                let p = face_point(b, fi).0;
                Surface::Plane { o: p - n * (n.dot(p) - w), x, y: along.cross(x) }
            }
            None => f.surface.clone(),
        })
        .collect();
    with_surfaces(b, &surfs)
}

/// A shelled body and the body cut out of it.
pub struct Shelled {
    pub body: Body,
    pub tool: Body,
}

/// Hollows a body out: face i keeps a wall of thickness `wall[i]`, a face without one is opened.
/// The wall lies inside the body, or outside it when `outward` (the body is then the cavity).
/// `retag` gives the tag of an offset face from the tag of the face it came from.
pub fn shell(b: &Body, wall: &[Option<f64>], outward: bool, retag: &mut dyn FnMut(u32) -> u32) -> Result<Shelled, MoveError> {
    let thickest = wall.iter().flatten().copied().fold(0.0, f64::max);
    if wall.iter().flatten().any(|t| !(*t > 0.0)) || thickest <= 0.0 {
        return Err(MoveError::Invalid("jede Wand braucht eine positive Dicke".into()));
    }
    // how far the tool reaches out through an opened face
    let open = 2.0 * thickest;
    let mut renamed = |mut o: Body| {
        for f in &mut o.faces {
            f.tag = retag(f.tag);
        }
        o
    };
    let (solid, tool) = if outward {
        let outer = offset_faces(b, &wall.iter().map(|t| t.unwrap_or(0.0)).collect::<Vec<_>>())?;
        (renamed(outer), offset_faces(b, &wall.iter().map(|t| if t.is_some() { 0.0 } else { open }).collect::<Vec<_>>())?)
    } else {
        (b.clone(), renamed(offset_faces(b, &wall.iter().map(|t| t.map_or(open, |t| -t)).collect::<Vec<_>>())?))
    };
    let body = boolean(&solid, &tool, BoolOp::Subtract).map_err(MoveError::Invalid)?;
    Ok(Shelled { body, tool })
}

#[cfg(test)]
mod tests {
    use super::super::primitives as prim;
    use super::super::query::volume;
    use super::*;
    use crate::kernel::builders::TagAllocator;
    use std::f64::consts::PI;

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() <= 1e-7 * b.abs().max(1.0), "{a} vs {b}");
    }

    fn same(t: u32) -> u32 {
        t
    }

    /// Edges on both of their surfaces, and the volume.
    fn check(b: &Body, vol: f64) {
        b.validate().unwrap();
        assert!(super::super::query::edge_surface_gap(b) < 1e-7);
        close(volume(b), vol);
    }

    fn facing(b: &Body, n: V3) -> usize {
        let score = |f: usize| {
            let (p, out) = face_point(b, f);
            (out.dot(n) > 0.999).then(|| p.dot(n))
        };
        (0..b.faces.len()).filter(|&f| b.faces[f].surface.is_planar() && score(f).is_some()).max_by(|&i, &j| score(i).unwrap().total_cmp(&score(j).unwrap())).unwrap()
    }

    fn walls(b: &Body, t: f64, open: &[V3]) -> Vec<Option<f64>> {
        let open: Vec<usize> = open.iter().map(|n| facing(b, *n)).collect();
        (0..b.faces.len()).map(|f| (!open.contains(&f)).then_some(t)).collect()
    }

    #[test]
    fn primitives_offset_to_the_same_primitive() {
        let t = &mut TagAllocator::default();
        let w = Frame::WORLD;
        for d in [1.5, -1.5] {
            let all = |b: &Body| vec![d; b.faces.len()];
            let b = prim::block(V3::ZERO, V3::new(20.0, 30.0, 40.0), t, 1).unwrap();
            check(&offset_faces(&b, &all(&b)).unwrap(), (20.0 + 2.0 * d) * (30.0 + 2.0 * d) * (40.0 + 2.0 * d));
            let b = prim::cylinder(&w, 6.0, 25.0, t, 1).unwrap();
            check(&offset_faces(&b, &all(&b)).unwrap(), prim::volume::cylinder(6.0 + d, 25.0 + 2.0 * d));
            // the bore shrinks when the wall grows
            let b = prim::tube(&w, 10.0, 5.0, 25.0, t, 1).unwrap();
            check(&offset_faces(&b, &all(&b)).unwrap(), PI * ((10.0 + d).powi(2) - (5.0 - d).powi(2)) * (25.0 + 2.0 * d));
            let b = prim::sphere(V3::new(1.0, 2.0, 3.0), 9.0, t, 1).unwrap();
            check(&offset_faces(&b, &all(&b)).unwrap(), prim::volume::sphere(9.0 + d));
            let b = prim::torus(&w, 20.0, 5.0, t, 1).unwrap();
            check(&offset_faces(&b, &all(&b)).unwrap(), prim::volume::torus(20.0, 5.0 + d));
        }
    }

    #[test]
    fn tangent_faces_stay_tangent() {
        let t = &mut TagAllocator::default();
        let b = prim::capsule(&Frame::WORLD, 5.0, 12.0, t, 1).unwrap();
        check(&offset_faces(&b, &vec![-2.0; b.faces.len()]).unwrap(), prim::volume::capsule(3.0, 12.0));
        let b = prim::rounded_plate(&Frame::WORLD, 60.0, 40.0, 8.0, 10.0, t, 1).unwrap();
        check(&offset_faces(&b, &vec![-2.0; b.faces.len()]).unwrap(), prim::volume::rounded_plate(56.0, 36.0, 6.0, 6.0));
        // one of two tangent faces moved further: they part
        let mut d = vec![-2.0; b.faces.len()];
        d[(0..b.faces.len()).find(|&f| !b.faces[f].surface.is_planar()).unwrap()] = -3.0;
        assert!(matches!(offset_faces(&b, &d), Err(MoveError::Corner(_) | MoveError::Edge(_))));
    }

    #[test]
    fn a_cone_offsets_square_to_its_side() {
        // a full cone, r = 6, h = 8: slant 10; inside offset by 1 a similar cone about the
        // incentre remains: the inscribed circle of the section has radius 3
        let t = &mut TagAllocator::default();
        let b = prim::cone(&Frame::WORLD, 6.0, 0.0, 8.0, t, 1).unwrap();
        let s: f64 = 2.0 / 3.0;
        check(&offset_faces(&b, &vec![-1.0; b.faces.len()]).unwrap(), prim::volume::cone(6.0, 0.0, 8.0) * s.powi(3));
        let b = prim::cone(&Frame::WORLD, 10.0, 4.0, 8.0, t, 1).unwrap();
        // sides 3-4-5: the radius grows by d·5/4 and, per unit of height, by 3/4
        let d = 0.8;
        let r = |z: f64| 10.0 - 0.75 * z + 1.25 * d;
        check(&offset_faces(&b, &vec![d; b.faces.len()]).unwrap(), prim::volume::cone(r(-d), r(8.0 + d), 8.0 + 2.0 * d));
    }

    #[test]
    fn shells_have_the_wall_volume() {
        let t = &mut TagAllocator::default();
        let b = prim::block(V3::ZERO, V3::new(40.0, 30.0, 20.0), t, 1).unwrap();
        let s = shell(&b, &walls(&b, 2.0, &[V3::Z]), false, &mut same).unwrap();
        check(&s.body, 24000.0 - 36.0 * 26.0 * 18.0);
        // open at two sides
        let s = shell(&b, &walls(&b, 2.0, &[V3::Z, V3::X]), false, &mut same).unwrap();
        check(&s.body, 24000.0 - 38.0 * 26.0 * 18.0);
        // closed all round: a cavity
        let s = shell(&b, &walls(&b, 2.0, &[]), false, &mut same).unwrap();
        check(&s.body, 24000.0 - 36.0 * 26.0 * 16.0);
        // the wall outside
        let s = shell(&b, &walls(&b, 2.0, &[V3::Z]), true, &mut same).unwrap();
        check(&s.body, 44.0 * 34.0 * 22.0 - 24000.0);
        let b = prim::rounded_plate(&Frame::WORLD, 60.0, 40.0, 8.0, 20.0, t, 1).unwrap();
        let s = shell(&b, &walls(&b, 3.0, &[V3::Z]), false, &mut same).unwrap();
        check(&s.body, prim::volume::rounded_plate(60.0, 40.0, 8.0, 20.0) - prim::volume::rounded_plate(54.0, 34.0, 5.0, 17.0));
    }

    #[test]
    fn a_crossed_bore_is_followed_by_its_curve() {
        // a block with a slanted-free cross bore through a boss: the saddle edge moves too
        let t = &mut TagAllocator::default();
        let up = prim::cylinder(&Frame::WORLD, 12.0, 40.0, t, 1).unwrap();
        let side = Frame { origin: V3::new(0.0, 0.0, 20.0), x: V3::Y, y: V3::Z };
        let bar = prim::cylinder(&side, 6.0, 30.0, t, 2).unwrap();
        let b = boolean(&up, &bar, BoolOp::Union).unwrap();
        let o = offset_faces(&b, &vec![-1.0; b.faces.len()]).unwrap();
        o.validate().unwrap();
        assert!(super::super::query::edge_surface_gap(&o) < 1e-6);
        // the same body built directly from the smaller cylinders
        let up = prim::cylinder(&Frame { origin: V3::Z, ..Frame::WORLD }, 11.0, 38.0, t, 1).unwrap();
        let bar = prim::cylinder(&side, 5.0, 29.0, t, 2).unwrap();
        let direct = boolean(&up, &bar, BoolOp::Union).unwrap();
        assert!((volume(&o) - volume(&direct)).abs() < 1e-3 * volume(&direct), "{} vs {}", volume(&o), volume(&direct));
    }

    #[test]
    fn what_cannot_be_moved_is_refused() {
        let t = &mut TagAllocator::default();
        let b = prim::block(V3::ZERO, V3::new(40.0, 30.0, 6.0), t, 1).unwrap();
        // walls thicker than half the plate
        assert!(matches!(offset_faces(&b, &vec![-3.5; b.faces.len()]), Err(MoveError::Vanishes(_))));
        let c = prim::cylinder(&Frame::WORLD, 3.0, 25.0, t, 1).unwrap();
        assert!(matches!(offset_faces(&c, &vec![-3.5; c.faces.len()]), Err(MoveError::Vanishes(_))));
        // a bore 2 mm from the side: its 1.5 mm wall runs into the side's
        let bore = prim::cylinder(&Frame { origin: V3::new(7.0, 15.0, -1.0), ..Frame::WORLD }, 5.0, 8.0, t, 2).unwrap();
        let plate = boolean(&b, &bore, BoolOp::Subtract).unwrap();
        assert!(matches!(offset_faces(&plate, &vec![-1.5; plate.faces.len()]), Err(MoveError::Crossing(_))));
        assert!(offset_faces(&plate, &vec![-0.9; plate.faces.len()]).is_ok());
        assert!(shell(&b, &walls(&b, 0.0, &[]), false, &mut same).is_err());
    }

    #[test]
    fn tilted_sides_make_a_frustum_and_cut_bores_in_ellipses() {
        let t = &mut TagAllocator::default();
        let (a, h) = (30.0, 20.0);
        let b = prim::block(V3::ZERO, V3::new(a, a, h), t, 1).unwrap();
        let ang: f64 = 5.0_f64.to_radians();
        let tilt = |b: &Body, dirs: &[V3]| -> HashMap<usize, (V3, f64)> {
            dirs.iter()
                .map(|d| {
                    let f = facing(b, *d);
                    // hinged on the bottom plane, leaning inwards going up
                    let n = *d * ang.cos() + V3::Z * ang.sin();
                    let foot = if d.dot(V3::ONE) > 0.0 { *d * a } else { V3::ZERO };
                    (f, (n, n.dot(foot)))
                })
                .collect()
        };
        let all = [V3::X, -V3::X, V3::Y, -V3::Y];
        let d = tilt_faces(&b, &tilt(&b, &all)).unwrap();
        let top = a - 2.0 * h * ang.tan();
        check(&d, h / 3.0 * (a * a + a * top + top * top));
        // a bore through the +X side: its rim turns from a circle into an ellipse
        let bore = prim::cylinder(&Frame { origin: V3::new(15.0, 15.0, 10.0), x: V3::Y, y: V3::Z }, 4.0, 20.0, t, 2).unwrap();
        let b = boolean(&b, &bore, BoolOp::Subtract).unwrap();
        let d = tilt_faces(&b, &tilt(&b, &[V3::X])).unwrap();
        assert!(d.edges.iter().any(|e| matches!(e.curve, Curve::Ellipse { .. })));
        // the bore's depth at its axis: the slanted end averages out over the circle
        let depth = 15.0 - 10.0 * ang.tan();
        check(&d, a * h * (a + a - h * ang.tan()) / 2.0 - PI * 16.0 * depth);
    }
}
