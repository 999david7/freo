//! The faces of a regenerated part as trimmed exact faces (`kernel::ssi::TrimmedFace`), for
//! face–face intersection: each topological face on its exact surface (the builders' surface
//! when the face's points lie on it, else its plane), its triangles from the welded mesh, and
//! the surfaces of its neighbours across each boundary edge.
//!
//! Faces that are curved but have no exact surface (sweeps, blends, spline sides, imported
//! meshes) are left out, and so are their planar facets: their curves cannot be traced exactly.

use crate::kernel::brep::Surface;
use crate::kernel::math::*;
use crate::kernel::ssi::{GCurve, Moments, TrimmedFace};
use crate::kernel::topology::BODY_SHIFT;
use crate::model::regen::RegenResult;
use crate::model::step_export::{surface_distance, surface_tol};
use std::collections::HashMap;

/// The exact surface of each topological face (in part coordinates), or None.
pub fn face_surfaces(r: &RegenResult) -> Vec<Option<Surface>> {
    let t = &r.topo;
    let scale = t.bbox.diagonal().max(1.0);
    let mask = (1u32 << BODY_SHIFT) - 1;
    // faces per tag: a tag without an exact surface that spans several planar faces is a
    // curved sketch entity tessellated into facets, not a plane
    let mut faces_of_tag: HashMap<u32, usize> = HashMap::new();
    for f in &t.faces {
        if let Some(&p0) = f.polys.first() {
            *faces_of_tag.entry(t.tags[p0]).or_insert(0) += 1;
        }
    }
    t.faces
        .iter()
        .map(|f| {
            let p0 = *f.polys.first()?;
            let tag = t.tags[p0];
            if let Some(s) = r.exact_surfaces.get(&(tag & mask)) {
                let tol = surface_tol(s, scale);
                let on = f.polys.iter().all(|&pi| t.polys[pi].iter().all(|&v| surface_distance(s, t.positions[v]).is_some_and(|d| d <= tol)));
                if on {
                    return Some(s.clone());
                }
            }
            if f.planar && faces_of_tag.get(&tag) == Some(&1) {
                let n = safe_norm(f.normal, V3::Z);
                let x = n.any_orthonormal_vector();
                return Some(Surface::Plane { o: n * f.offset, x, y: n.cross(x) });
            }
            None
        })
        .collect()
}

/// A part moved into place, with what is cheap to know about every face (its exact surface and
/// box); the trimmed faces are built on demand, only for the faces a query needs.
pub struct PlacedPart<'a> {
    r: &'a RegenResult,
    world: Vec<V3>,
    surfaces: Vec<Option<Surface>>,
    boxes: Vec<BBox>,
    dir_edge: HashMap<(usize, usize), usize>,
    scale: f64,
}

impl<'a> PlacedPart<'a> {
    /// The part `r` moved by the rigid placement `x`.
    pub fn new(r: &'a RegenResult, x: &Xform) -> PlacedPart<'a> {
        let t = &r.topo;
        let scale = t.bbox.diagonal().max(1.0);
        let surfaces: Vec<Option<Surface>> = face_surfaces(r).into_iter().map(|s| s.and_then(|s| s.transformed(x))).collect();
        let world: Vec<V3> = t.positions.iter().map(|p| x.point(*p)).collect();
        let boxes = t
            .faces
            .iter()
            .map(|f| {
                let mut b = BBox::default();
                for &pi in &f.polys {
                    for &v in &t.polys[pi] {
                        b.add(world[v]);
                    }
                }
                b
            })
            .collect();
        let mut dir_edge: HashMap<(usize, usize), usize> = HashMap::new();
        for (pi, p) in t.polys.iter().enumerate() {
            for k in 0..p.len() {
                let (a, b) = (p[k], p[(k + 1) % p.len()]);
                if a != b {
                    dir_edge.insert((a, b), pi);
                }
            }
        }
        PlacedPart { r, world, surfaces, boxes, dir_edge, scale }
    }

    pub fn face_count(&self) -> usize {
        self.surfaces.len()
    }

    /// The exact surface of face `fi` in world coordinates.
    pub fn surface(&self, fi: usize) -> Option<&Surface> {
        self.surfaces.get(fi)?.as_ref()
    }

    /// The box of face `fi` in world coordinates.
    pub fn bbox(&self, fi: usize) -> BBox {
        self.boxes[fi]
    }

    /// Face `fi` as a trimmed face (None without an exact surface).
    pub fn face(&self, fi: usize) -> Option<TrimmedFace> {
        let t = &self.r.topo;
        let f = t.faces.get(fi)?;
        let surface = self.surfaces[fi].clone()?;
        let (world, scale) = (&self.world, self.scale);
        let mut local: HashMap<usize, u32> = HashMap::new();
        let mut verts: Vec<V3> = vec![];
        let mut tris: Vec<[u32; 3]> = vec![];
        // boundary edges of the face (in world coordinates) with the neighbour's surface
        let mut rim: Vec<(V3, V3, Option<Surface>)> = vec![];
        let mut id = |v: usize, verts: &mut Vec<V3>| -> u32 {
            *local.entry(v).or_insert_with(|| {
                verts.push(world[v]);
                (verts.len() - 1) as u32
            })
        };
        for &pi in &f.polys {
            let p = &t.polys[pi];
            let n = p.len();
            if n < 3 {
                continue;
            }
            for k in 0..n {
                let (a, b) = (p[k], p[(k + 1) % n]);
                let other = self.dir_edge.get(&(b, a)).map(|&q| t.poly_face[q]);
                if other != Some(fi) {
                    rim.push((world[a], world[b], other.and_then(|g| self.surfaces[g].clone())));
                }
            }
            // a fan from the polygon's centre keeps every polygon edge (T-junction points on a
            // straight side included), so the triangles' boundary is exactly the face's
            let c = p.iter().fold(V3::ZERO, |acc, &v| acc + world[v]) / n as f64;
            verts.push(c);
            let ci = (verts.len() - 1) as u32;
            for k in 0..n {
                let (a, b) = (p[k], p[(k + 1) % n]);
                if (world[a] - c).cross(world[b] - c).length() <= 1e-14 * scale * scale {
                    continue;
                }
                tris.push([ci, id(a, &mut verts), id(b, &mut verts)]);
            }
        }
        // the neighbour across a boundary piece of the triangles: the mesh boundary edge it is
        // (found by its end points), or else the one that lies along it
        let tol = 1e-9 * scale;
        let bits = |p: V3| (p.x.to_bits(), p.y.to_bits(), p.z.to_bits());
        let by_ends: HashMap<_, &Option<Surface>> = rim.iter().flat_map(|(p, q, s)| [((bits(*p), bits(*q)), s), ((bits(*q), bits(*p)), s)]).collect();
        let neighbor = |a: V3, b: V3| -> Option<Surface> {
            if let Some(s) = by_ends.get(&(bits(a), bits(b))) {
                return (*s).clone();
            }
            let m = (a + b) * 0.5;
            rim.iter()
                .find(|(p, q, _)| closest_on_segment(m, *p, *q).0.distance(m) <= tol || closest_on_segment((*p + *q) * 0.5, a, b).0.distance((*p + *q) * 0.5) <= tol)
                .and_then(|(_, _, s)| s.clone())
        };
        TrimmedFace::new(surface, verts, tris, &neighbor)
    }
}

/// The part's faces as trimmed faces, moved by `x` (a rigid placement).
pub fn trimmed_faces(r: &RegenResult, x: &Xform) -> Vec<TrimmedFace> {
    let p = PlacedPart::new(r, x);
    (0..p.face_count()).filter_map(|fi| p.face(fi)).collect()
}

/// The curves where the faces of two placed parts cross: only face pairs whose boxes meet and
/// whose surfaces can cross (not parallel planes or the same surface) are built and intersected.
pub fn crossing_curves(a: &PlacedPart, b: &PlacedPart, tol: f64) -> Vec<crate::kernel::ssi::FaceCurve> {
    use crate::kernel::ssi::{analytic, face_face, Analytic, Field};
    let mut pairs: Vec<(usize, usize)> = vec![];
    let fields_b: Vec<Option<Field>> = (0..b.face_count()).map(|j| b.surface(j).map(Field::of)).collect();
    for i in 0..a.face_count() {
        let Some(sa) = a.surface(i) else { continue };
        let fa = Field::of(sa);
        let ba = a.bbox(i);
        for (j, fb) in fields_b.iter().enumerate() {
            let Some(fb) = fb else { continue };
            if !ba.intersects(&b.bbox(j), 1e-6 * (a.scale + b.scale)) {
                continue;
            }
            if matches!(analytic(&fa, fb), Analytic::Empty | Analytic::Coincident) {
                continue;
            }
            pairs.push((i, j));
        }
    }
    // build each face once (in parallel when there are many), then intersect the pairs
    let mut need_a: Vec<usize> = pairs.iter().map(|p| p.0).collect();
    let mut need_b: Vec<usize> = pairs.iter().map(|p| p.1).collect();
    need_a.sort_unstable();
    need_a.dedup();
    need_b.sort_unstable();
    need_b.dedup();
    let built_a: HashMap<usize, TrimmedFace> = need_a.iter().copied().zip(crate::kernel::par_map(&need_a, |&i| a.face(i))).filter_map(|(i, f)| Some((i, f?))).collect();
    let built_b: HashMap<usize, TrimmedFace> = need_b.iter().copied().zip(crate::kernel::par_map(&need_b, |&j| b.face(j))).filter_map(|(j, f)| Some((j, f?))).collect();
    crate::kernel::par_map(&pairs, |&(i, j)| match (built_a.get(&i), built_b.get(&j)) {
        (Some(fa), Some(fb)) => face_face(fa, fb, tol),
        _ => vec![],
    })
    .into_iter()
    .flatten()
    .collect()
}

/// A plane section of a part: the region where the plane n·x = w cuts the solid, bounded by
/// the curves the plane cuts from the faces.
#[derive(Clone, Debug)]
pub struct PlaneSection {
    /// boundary curves, each with the material on its left seen against n
    pub curves: Vec<GCurve>,
    pub loops: usize,
    /// the plane frame the moments are measured in: origin and in-plane axes
    pub o: V3,
    pub e1: V3,
    pub e2: V3,
    pub moments: Moments,
    /// every boundary curve has its exact geometry (else some are polylines of the mesh)
    pub exact: bool,
}

impl PlaneSection {
    pub fn area(&self) -> f64 {
        self.moments.a
    }

    pub fn perimeter(&self) -> f64 {
        self.moments.len
    }

    pub fn centroid(&self) -> V3 {
        let c = self.moments.centroid();
        self.o + self.e1 * c.x + self.e2 * c.y
    }
}

/// The section of the part by the plane n·x = w, from the exact surfaces of its faces (faces
/// without one contribute the polylines their mesh polygons cut). None when the plane misses
/// the part, lies on one of its faces, or the curves found do not close into loops.
pub fn plane_section(r: &RegenResult, n: V3, w: f64) -> Option<PlaneSection> {
    use crate::kernel::ssi::{analytic, build_graph, curve_moments, face_face, Analytic, Field};
    let n = n.try_normalize()?;
    let t = &r.topo;
    if t.bbox.is_empty() {
        return None;
    }
    let pp = PlacedPart::new(r, &Xform::translation(V3::ZERO));
    let scale = pp.scale;
    let eps = 1e-9 * scale;
    let c = t.bbox.center();
    let o = c - n * (n.dot(c) - w);
    let e1 = n.any_orthonormal_vector();
    let e2 = n.cross(e1);
    let plane = Surface::Plane { o, x: e1, y: e2 };
    let pf = Field::of(&plane);
    let h = 2.0 * scale;
    let corners = vec![o - e1 * h - e2 * h, o + e1 * h - e2 * h, o + e1 * h + e2 * h, o - e1 * h + e2 * h];
    let cut_face = TrimmedFace::new(plane, corners, vec![[0, 1, 2], [0, 2, 3]], &|_, _| None)?;
    let tol = 1e-6 * (1.0 + scale);
    let side = |p: V3| n.dot(p) - w;
    let mut curves: Vec<GCurve> = vec![];
    let mut join = 1e-7 * scale;
    let mut exact = true;
    for (fi, f) in t.faces.iter().enumerate() {
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for &pi in &f.polys {
            for &v in &t.polys[pi] {
                let d = side(t.positions[v]);
                lo = lo.min(d);
                hi = hi.max(d);
            }
        }
        if hi < -eps || lo > eps {
            continue;
        }
        if hi <= eps && lo >= -eps {
            return None; // the plane runs along the face
        }
        let exact_face = pp.surface(fi).filter(|s| !matches!(analytic(&Field::of(s), &pf), Analytic::Coincident)).and_then(|_| pp.face(fi));
        if let Some(face) = exact_face {
            join = join.max(4.0 * face.slack);
            for fc in face_face(&face, &cut_face, tol) {
                if fc.pts.len() < 2 {
                    continue;
                }
                exact &= fc.geom.is_some();
                let mut g = GCurve { closed: fc.closed, pts: fc.pts, geom: fc.geom, span: (0.0, 1.0), on: None };
                // material on the left: the tangent runs along n × (outward normal)
                let m = g.mid();
                let nf = face.outward_at(m)?;
                if g.mid_tangent().dot(n.cross(nf)) < 0.0 {
                    g = g.reversed();
                }
                curves.push(g);
            }
            continue;
        }
        // no exact surface: the segments the plane cuts from the face's mesh polygons
        exact = false;
        for &pi in &f.polys {
            let p = &t.polys[pi];
            let k = p.len();
            let pn = (0..k).fold(V3::ZERO, |acc, i| acc + t.positions[p[i]].cross(t.positions[p[(i + 1) % k]]));
            let mut pts: Vec<V3> = vec![];
            for i in 0..k {
                let (a, b) = (t.positions[p[i]], t.positions[p[(i + 1) % k]]);
                let (da, db) = (side(a), side(b));
                if (da > 0.0) != (db > 0.0) {
                    // the same point from either polygon of the edge: interpolate from its lower end
                    let (a, b, da, db) = if (a.x, a.y, a.z) < (b.x, b.y, b.z) { (a, b, da, db) } else { (b, a, db, da) };
                    pts.push(a + (b - a) * (da / (da - db)));
                }
            }
            if pts.len() != 2 {
                continue;
            }
            let (mut s0, mut s1) = (pts[0], pts[1]);
            if (s1 - s0).dot(n.cross(pn)) < 0.0 {
                std::mem::swap(&mut s0, &mut s1);
            }
            if s0.distance(s1) > 0.0 {
                curves.push(GCurve::polyline(vec![s0, s1], None));
            }
        }
    }
    if curves.is_empty() {
        return None;
    }
    let g = build_graph(curves, join);
    let loops = g.loops()?.len();
    let mut moments = Moments::default();
    for (a, b, c) in &g.edges {
        moments += curve_moments(c, o, e1, e2);
        // close the small gaps between a curve's ends and the vertices they were joined at, so
        // the boundary Green's theorem runs round is closed
        for (p, q) in [(g.verts[*a], c.first()), (c.last(), g.verts[*b])] {
            if p != q {
                moments += curve_moments(&GCurve::polyline(vec![p, q], None), o, e1, e2);
            }
        }
    }
    if moments.a <= 1e-12 * scale * scale {
        return None;
    }
    Some(PlaneSection { curves: g.edges.into_iter().map(|e| e.2).collect(), loops, o, e1, e2, moments, exact })
}

