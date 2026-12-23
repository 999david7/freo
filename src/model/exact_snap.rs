//! Exact geometry through booleans.
//!
//! The solid modeller cuts polygon meshes, so a vertex a boolean creates lies where a facet
//! *chord* of one surface crosses a facet of another: on neither true surface. Two crossing
//! holes then meet along a zig-zag of chord points instead of their real intersection curve,
//! and a slanted cut through a cylinder leaves points inside the cylinder.
//!
//! The builders remember the exact surface of every face they make (planes, cylinders, cones,
//! spheres, tori). After regeneration every vertex is moved onto *all* the surfaces it belongs
//! to at once: the nearest point on the intersection curve of two curved faces, on the curve
//! where a plane cuts a curved face, or the corner where three meet. Each vertex is shared by
//! all its polygons (the mesh is welded and its T-junctions closed first), so nothing cracks.
//! Shading normals of curved faces are then taken from the surfaces themselves.

use crate::kernel::brep::Surface;
use crate::kernel::csg::{signed_volume, CPlane, CPolygon, CVertex};
use crate::kernel::math::*;
use crate::kernel::topology::{Topology, BODY_SHIFT};
use crate::model::step_export::{surface_distance, surface_tol};
use std::collections::HashMap;

/// A surface as an implicit function g(x) = 0 with g ≈ signed distance near the surface.
#[derive(Clone, Copy, Debug)]
pub enum Implicit {
    Plane { n: V3, w: f64 },
    Cylinder { o: V3, z: V3, r: f64 },
    Cone { o: V3, z: V3, r0: f64, k: f64 },
    Sphere { o: V3, r: f64 },
    Torus { o: V3, z: V3, major: f64, minor: f64 },
}

impl Implicit {
    pub fn of(s: &Surface) -> Option<Implicit> {
        let unit = |z: &V3| safe_norm(*z, V3::Z);
        Some(match s {
            Surface::Cylinder { o, z, r, .. } => Implicit::Cylinder { o: *o, z: unit(z), r: *r },
            Surface::Cone { o, z, r0, k, .. } => Implicit::Cone { o: *o, z: unit(z), r0: *r0, k: *k },
            Surface::Sphere { o, r, .. } => Implicit::Sphere { o: *o, r: *r },
            Surface::Torus { o, z, major, minor, .. } => Implicit::Torus { o: *o, z: unit(z), major: *major, minor: *minor },
            _ => return None,
        })
    }

    /// The value and gradient (unit length away from degenerate spots).
    pub fn eval(&self, p: V3) -> (f64, V3) {
        // radial unit vector about an axis, with a fallback on the axis itself
        let radial = |o: V3, z: V3| {
            let d = p - o;
            let h = d.dot(z);
            let a = d - z * h;
            let rho = a.length();
            let ra = if rho > 1e-300 { a / rho } else { z.any_orthonormal_vector() };
            (rho, h, ra)
        };
        match *self {
            Implicit::Plane { n, w } => (n.dot(p) - w, n),
            Implicit::Cylinder { o, z, r } => {
                let (rho, _, ra) = radial(o, z);
                (rho - r, ra)
            }
            Implicit::Cone { o, z, r0, k } => {
                let (rho, h, ra) = radial(o, z);
                let s = (1.0 + k * k).sqrt();
                (((rho - r0) - k * h) / s, (ra - z * k) / s)
            }
            Implicit::Sphere { o, r } => {
                let d = p - o;
                let l = d.length();
                (l - r, if l > 1e-300 { d / l } else { V3::Z })
            }
            Implicit::Torus { o, z, major, minor } => {
                let (rho, h, ra) = radial(o, z);
                let c = V2::new(rho - major, h);
                let l = c.length();
                let g = if l > 1e-300 { ra * (c.x / l) + z * (c.y / l) } else { ra };
                (l - minor, g)
            }
        }
    }
}

/// The point nearest `p` on all of `cs` at once (Gauss–Newton with minimum-norm steps). None
/// when they do not meet near `p`.
pub fn project_onto(p: V3, cs: &[Implicit], tol: f64) -> Option<V3> {
    let mut x = p;
    for _ in 0..30 {
        let ev: Vec<(f64, V3)> = cs.iter().map(|c| c.eval(x)).collect();
        if ev.iter().all(|(g, _)| g.abs() <= tol) {
            return Some(x);
        }
        let m = ev.len();
        // (J Jᵀ + λ) y = g, dx = −Jᵀ y
        let mut a = vec![0.0f64; m * m];
        for i in 0..m {
            for j in 0..m {
                a[i * m + j] = ev[i].1.dot(ev[j].1);
            }
            a[i * m + i] += 1e-12;
        }
        let b: Vec<f64> = ev.iter().map(|e| e.0).collect();
        let y = solve_small(&mut a, b, m)?;
        let mut dx = V3::ZERO;
        for i in 0..m {
            dx -= ev[i].1 * y[i];
        }
        if !dx.is_finite() {
            return None;
        }
        x += dx;
    }
    cs.iter().all(|c| c.eval(x).0.abs() <= tol).then_some(x)
}

/// Gaussian elimination with partial pivoting for a few unknowns.
fn solve_small(a: &mut [f64], mut b: Vec<f64>, n: usize) -> Option<Vec<f64>> {
    for c in 0..n {
        let piv = (c..n).max_by(|&i, &j| a[i * n + c].abs().partial_cmp(&a[j * n + c].abs()).unwrap())?;
        if a[piv * n + c].abs() < 1e-14 {
            return None;
        }
        if piv != c {
            for k in 0..n {
                a.swap(c * n + k, piv * n + k);
            }
            b.swap(c, piv);
        }
        for r in c + 1..n {
            let f = a[r * n + c] / a[c * n + c];
            for k in c..n {
                a[r * n + k] -= f * a[c * n + k];
            }
            b[r] -= f * b[c];
        }
    }
    let mut x = vec![0.0; n];
    for r in (0..n).rev() {
        let s: f64 = (r + 1..n).map(|k| a[r * n + k] * x[k]).sum();
        x[r] = (b[r] - s) / a[r * n + r];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

fn dbg() -> bool {
    std::env::var("SW_SNAP_DEBUG").is_ok()
}

/// What the snap did.
#[derive(Clone, Copy, Debug, Default)]
pub struct SnapStats {
    pub moved: usize,
    pub max_move: f64,
}

/// The polygons with every vertex on the exact surfaces it belongs to; None when nothing is
/// curved and exact, or the result would not be a sound solid (then the facets stay as they are).
pub fn snap(polys: &[CPolygon], exact: &HashMap<u32, Surface>) -> Option<(Vec<CPolygon>, SnapStats)> {
    snap_topo(polys, exact).0
}

/// `snap`, also handing back the topology of the unchanged polygons when it built one and
/// nothing had to move (so the caller need not build it again).
pub fn snap_topo(polys: &[CPolygon], exact: &HashMap<u32, Surface>) -> (Option<(Vec<CPolygon>, SnapStats)>, Option<Topology>) {
    let mut kept: Option<Topology> = None;
    let r = snap_inner(polys, exact, &mut kept);
    (r, kept)
}

fn snap_inner(polys: &[CPolygon], exact: &HashMap<u32, Surface>, kept: &mut Option<Topology>) -> Option<(Vec<CPolygon>, SnapStats)> {
    if std::env::var("SW_NO_SNAP").is_ok() || polys.is_empty() || exact.is_empty() {
        return None;
    }
    let mask = (1u32 << BODY_SHIFT) - 1;
    let curved_surface = |tag: u32| exact.get(&(tag & mask)).filter(|s| Implicit::of(s).is_some());
    if !polys.iter().any(|p| curved_surface(p.tag).is_some()) {
        return None;
    }
    let t = Topology::new(polys);
    let scale = t.bbox.diagonal().max(1.0);
    let pos = &t.positions;
    // tags whose every vertex lies within the tessellation's chord error of the surface
    let mut ok: HashMap<u32, bool> = HashMap::new();
    for (i, p) in t.polys.iter().enumerate() {
        let tag = t.tags[i];
        let Some(s) = curved_surface(tag) else { continue };
        let tol = surface_tol(s, scale);
        let on = p.iter().all(|&v| surface_distance(s, pos[v]).is_some_and(|d| d <= tol));
        *ok.entry(tag).or_insert(true) &= on;
    }
    let curved_of = |i: usize| -> Option<(&Surface, Implicit)> {
        let tag = t.tags[i];
        if ok.get(&tag) != Some(&true) {
            return None;
        }
        let s = curved_surface(tag)?;
        Some((s, Implicit::of(s)?))
    };
    let curved: Vec<Option<(&Surface, Implicit)>> = (0..t.polys.len()).map(curved_of).collect();
    if curved.iter().all(|c| c.is_none()) {
        if dbg() {
            eprintln!("snap: no verified curved faces {ok:?}");
        }
        return None;
    }
    let mut incident: Vec<Vec<usize>> = vec![vec![]; pos.len()];
    for (i, p) in t.polys.iter().enumerate() {
        for &v in p {
            if incident[v].last() != Some(&i) {
                incident[v].push(i);
            }
        }
    }
    // neighbours along the boundaries of curved faces (edges between two different faces of
    // which one is curved): a vertex on a straight run of such a boundary is a split of a chord
    let mut sides: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for (i, poly) in t.polys.iter().enumerate() {
        let m = poly.len();
        for k in 0..m {
            let (a, b) = (poly[k], poly[(k + 1) % m]);
            sides.entry((a.min(b), a.max(b))).or_default().push(i);
        }
    }
    let mut seam_nb: Vec<Vec<usize>> = vec![vec![]; pos.len()];
    for (&(a, b), ps) in &sides {
        let tags: Vec<u32> = ps.iter().map(|&i| t.tags[i]).collect();
        let seam = tags.iter().any(|x| *x != tags[0]) && ps.iter().any(|&i| curved[i].is_some());
        if seam {
            if !seam_nb[a].contains(&b) {
                seam_nb[a].push(b);
            }
            if !seam_nb[b].contains(&a) {
                seam_nb[b].push(a);
            }
        }
    }
    let eps = 1e-10 * scale;
    let mut new_pos = pos.clone();
    let mut stats = SnapStats::default();
    for v in 0..pos.len() {
        let mut cs: Vec<Implicit> = vec![];
        let mut seen_tags: Vec<u32> = vec![];
        let mut limit = 0.0f64;
        let mut planes: Vec<CPlane> = vec![];
        for &i in &incident[v] {
            match &curved[i] {
                Some((s, imp)) => {
                    let tag = t.tags[i] & mask;
                    if !seen_tags.contains(&tag) {
                        seen_tags.push(tag);
                        cs.push(*imp);
                        limit = limit.max(3.0 * surface_tol(s, scale));
                    }
                }
                None => {
                    let pl = t.planes[i];
                    if !planes.iter().any(|q| q.n.dot(pl.n) > 1.0 - 1e-9 && (q.w - pl.w).abs() <= 1e-7 * scale) {
                        planes.push(pl);
                    }
                }
            }
        }
        if cs.is_empty() {
            continue;
        }
        // planes through the vertex hold it in place along them (a vertex on three planes stays)
        cs.extend(planes.iter().map(|p| Implicit::Plane { n: p.n, w: p.w }));
        if planes.len() >= 3 {
            continue;
        }
        let p = pos[v];
        if cs.iter().all(|c| c.eval(p).0.abs() <= eps) {
            continue;
        }
        // a point on a straight run of a curved face's boundary is a split of a chord (the mesh
        // repair or a boolean cut the chord there), not a crossing of true surfaces: it stays on
        // the chord, or the outline would bulge at single points
        let straight_seam = seam_nb[v].len() == 2 && {
            let (a, b) = (pos[seam_nb[v][0]], pos[seam_nb[v][1]]);
            let ab = b - a;
            let l2 = ab.length_squared();
            l2 > 1e-24 && {
                let along = (p - a).dot(ab) / l2;
                along > 0.0 && along < 1.0 && ((p - a) - ab * along).length() <= 1e-9 * scale
            }
        };
        if straight_seam {
            if dbg() {
                eprintln!("snap: skip straight seam, off {:?}", cs.iter().map(|c| c.eval(p).0).collect::<Vec<_>>());
            }
            continue;
        }
        // where surfaces meet tangentially (a round running into a wall) their intersection is
        // ill-defined: the builder put the vertex on the seam already, leave it there
        let grads: Vec<V3> = cs.iter().map(|c| c.eval(p).1).collect();
        if (0..grads.len()).any(|a| (a + 1..grads.len()).any(|b| grads[a].dot(grads[b]).abs() > 5f64.to_radians().cos())) {
            continue;
        }
        let Some(q) = project_onto(p, &cs, eps) else {
            if dbg() {
                eprintln!("snap: no solve at {p:?} ({} surfaces, {} planes)", cs.len() - planes.len(), planes.len());
            }
            continue;
        };
        let d = (q - p).length();
        if dbg() && d > limit {
            eprintln!("snap: move {d} > {limit} at {p:?}");
        }
        if d <= limit {
            if dbg() {
                eprintln!("snap: moved {p:?} by {d} ({} surfaces, {} planes)", cs.len() - planes.len(), planes.len());
            }
            new_pos[v] = q;
            stats.moved += 1;
            stats.max_move = stats.max_move.max(d);
        }
    }
    if stats.moved == 0 {
        *kept = Some(t);
        return None;
    }
    // polygons on the moved vertices; curved facets that bent are split into triangles
    let mut out: Vec<CPolygon> = Vec::with_capacity(t.polys.len());
    for (i, p) in t.polys.iter().enumerate() {
        let tag = t.tags[i];
        let facet_n = t.planes[i].n;
        let pts: Vec<V3> = p.iter().map(|&v| new_pos[v]).collect();
        let normal_at = |k: usize, q: V3| -> V3 {
            match &curved[i] {
                Some((_, imp)) => {
                    let g = imp.eval(q).1;
                    if g.dot(facet_n) >= 0.0 {
                        g
                    } else {
                        -g
                    }
                }
                None => t.vnormals[i].get(k).copied().unwrap_or(facet_n),
            }
        };
        let verts: Vec<CVertex> = pts.iter().enumerate().map(|(k, q)| CVertex { p: *q, n: normal_at(k, *q) }).collect();
        let plane = CPlane::newell(&pts);
        let flat = plane.is_some_and(|pl| pts.iter().all(|q| (pl.n.dot(*q) - pl.w).abs() <= 1e-9 * scale));
        // a flat outline that the snap dented (the true arc lies beyond the chord) is no longer
        // convex: it is triangulated below, since fans assume convex polygons
        let convex_now = pts.len() == 3 || {
            let (e1, e2) = facet_n.any_orthonormal_pair();
            crate::kernel::polygon2d::is_convex(&pts.iter().map(|q| V2::new(q.dot(e1), q.dot(e2))).collect::<Vec<_>>())
        };
        // a convex facet bent only a little by a moved corner stays one polygon (its Newell plane
        // is good to a fraction of its size); splitting it would change the mesh for nothing
        let diam = pts.iter().map(|a| pts.iter().map(|b| (*a - *b).length()).fold(0.0, f64::max)).fold(0.0, f64::max);
        let bent_little = plane.is_some_and(|pl| pts.iter().all(|q| (pl.n.dot(*q) - pl.w).abs() <= 1e-2 * diam));
        if ((flat || bent_little) && convex_now) || pts.len() == 3 {
            let Some(pl) = plane else {
            if dbg() {
                eprintln!("snap: degenerate polygon");
            }
            return None;
        };
            if pl.n.dot(facet_n) <= 0.0 {
                if dbg() {
                    eprintln!("snap: facet turned over");
                }
                return None;
            }
            out.push(CPolygon { v: verts, plane: pl, tag });
        } else {
            // a fan around the centre, itself put on the surface: no sliver triangles where
            // T-junction points sit on an edge
            let c0 = pts.iter().fold(V3::ZERO, |a, b| a + *b) / pts.len() as f64;
            let c = match &curved[i] {
                Some((_, imp)) => project_onto(c0, &[*imp], eps).filter(|c| (*c - c0).length() <= 0.5 * pts.iter().map(|q| (*q - c0).length()).fold(0.0, f64::max)).unwrap_or(c0),
                None => c0,
            };
            let cv = CVertex { p: c, n: normal_at(usize::MAX, c) };
            let poly_area = t.poly_area(i);
            let m = verts.len();
            // the facet before the snap, flattened into its own plane
            let (e1, e2) = facet_n.any_orthonormal_pair();
            let flat2: Vec<V2> = p.iter().map(|&v| V2::new(pos[v].dot(e1), pos[v].dot(e2))).collect();
            // on a curved face: the snapped polygon in the surface's own (u, v), where it is
            // the true outline of the patch
            let uv_tris: Option<Vec<[usize; 3]>> = curved[i].and_then(|(s, _)| {
                let r = s.radius().unwrap_or(1.0).max(1e-9);
                let pr: Vec<_> = pts.iter().map(|q| s.project(*q)).collect();
                if pr.iter().any(|q| q.u_free) {
                    return None;
                }
                let u0 = pr[0].uv.x;
                let un = |a: f64| a + ((u0 - a) / std::f64::consts::TAU).round() * std::f64::consts::TAU;
                let uv: Vec<V2> = pr.iter().map(|q| V2::new(if s.periodic_u() { un(q.uv.x) } else { q.uv.x } * r, q.uv.y)).collect();
                if !crate::kernel::polygon2d::is_simple(&uv) {
                    if dbg() {
                        eprintln!("snap: uv outline not simple");
                    }
                    return None;
                }
                let tr = crate::kernel::triangulate::triangulate(&uv, &[]);
                if dbg() && tr.len() + 2 != uv.len() {
                    eprintln!("snap: uv triangulation {} for {}", tr.len(), uv.len());
                }
                (!tr.is_empty()).then_some(tr)
            });
            let planar_dent = curved[i].is_none() && flat;
            let new_tris = uv_tris.clone().or_else(|| {
                planar_dent.then(|| {
                    let flat_new: Vec<V2> = pts.iter().map(|q| V2::new(q.dot(e1), q.dot(e2))).collect();
                    crate::kernel::triangulate::triangulate(&flat_new, &[])
                })
                .filter(|t| !t.is_empty())
            });
            let tris: Vec<[usize; 3]> = if let Some(tr) = new_tris.clone() {
                tr
            } else if crate::kernel::polygon2d::is_convex(&flat2) {
                (0..m).map(|k| [usize::MAX, k, (k + 1) % m]).collect()
            } else {
                crate::kernel::triangulate::triangulate(&flat2, &[])
            };
            for [i0, mut i1, mut i2] in tris {
                // the triangulator's winding is its own: match the facet's
                let orig = |k: usize| if k == usize::MAX { c0 } else if new_tris.is_some() { pts[k] } else { pos[p[k]] };
                if (orig(i1) - orig(i0)).cross(orig(i2) - orig(i0)).dot(facet_n) < 0.0 {
                    std::mem::swap(&mut i1, &mut i2);
                }
                let at = |k: usize| if k == usize::MAX { cv } else { verts[k] };
                let (a, b) = (at(i1), at(i2));
                if (a.p - b.p).length() <= 1e-12 * scale {
                    continue;
                }
                let tri = vec![at(i0), a, b];
                if let Some(t3) = CPolygon::new(tri, tag) {
                    // a sliver may turn over where its corner moved more than its size: harmless
                    // (it stays closed and has no area to speak of); a real triangle may not
                    let area = (t3.v[1].p - t3.v[0].p).cross(t3.v[2].p - t3.v[0].p).length() * 0.5;
                    if t3.plane.n.dot(facet_n) <= 0.0 && area > (1e-3 * poly_area).max(1e-9 * scale * scale) {
                        if dbg() {
                            eprintln!("snap: triangle turned over (area {area} of {poly_area})");
                        }
                        return None;
                    }
                    out.push(t3);
                }
            }
        }
    }
    // a sound result: the volume moves only by the chord slivers
    let (v0, v1) = (signed_volume(polys), signed_volume(&out));
    if !v1.is_finite() || (v1 - v0).abs() > 5e-3 * v0.abs().max(1e-12) {
        if dbg() {
            eprintln!("snap: volume {v0} → {v1}");
        }
        return None;
    }
    if dbg() {
        eprintln!("snap: {stats:?}");
    }
    Some((out, stats))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_cylinders_meet_on_their_curve() {
        let a = Implicit::Cylinder { o: V3::ZERO, z: V3::Z, r: 5.0 };
        let b = Implicit::Cylinder { o: V3::ZERO, z: V3::X, r: 5.0 };
        let q = project_onto(V3::new(3.1, 3.9, 3.7), &[a, b], 1e-12).unwrap();
        assert!(a.eval(q).0.abs() < 1e-12 && b.eval(q).0.abs() < 1e-12);
    }

    #[test]
    fn cone_and_torus_distances() {
        let c = Implicit::Cone { o: V3::ZERO, z: V3::Z, r0: 2.0, k: 1.0 };
        // (rho, h) = (4, 2) lies on the cone
        assert!(c.eval(V3::new(4.0, 0.0, 2.0)).0.abs() < 1e-12);
        let t = Implicit::Torus { o: V3::ZERO, z: V3::Z, major: 10.0, minor: 2.0 };
        assert!((t.eval(V3::new(13.0, 0.0, 0.0)).0 - 1.0).abs() < 1e-12);
    }
}
