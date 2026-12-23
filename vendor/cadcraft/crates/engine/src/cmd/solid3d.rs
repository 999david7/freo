//! AutoCAD's 3D modelling: 3D solids and the commands that make, combine, edit, query and
//! convert them.
//!
//! A 3D solid is a polyface mesh carrying the `CADCRAFT_3DSOLID` xdata: closed, its faces
//! wound outward, and the edges inside one face (between the triangles of a curved or a split
//! face) flagged invisible, so that plan views, DXF files and other programs show the solid's
//! edges. Reading a solid back, faces joined by invisible edges become one face again.
//!
//! The engine makes the primitives (BOX, CYLINDER, CONE, SPHERE, TORUS, WEDGE, PYRAMID) itself
//! and does all measuring, transforming and converting. Booleans, solids from profiles, edge
//! fillets and hidden-line views come from a solid modelling kernel the app installs with
//! [`set_kernel`] (SolidWork installs its own); without it those commands say so.

mod edit;
mod prims;
mod profile;
mod xform;

#[cfg(test)]
mod tests;

pub(crate) use edit::{fold_hook, massprop_hook, subtract_hook};
pub use edit::stl_text;
pub use xform::{mirror, rotation, scaling, translate};

use std::collections::HashMap;
use std::sync::OnceLock;

use cadcraft_doc::{Common, Drawing, Entity, EntityKind, Handle, PolyfaceMesh, RawTag};
use cadcraft_geom::{Vec2, Vec3};
use serde_json::{Value, json};

use super::{CommandSpec, bad};
use crate::{EngineError, Result, Session};

/// The xdata application that marks a polyface mesh as a 3D solid.
pub const SOLID_APP: &str = "CADCRAFT_3DSOLID";

/// A planar polygon of a solid's boundary, wound counterclockwise seen from outside. Polygons
/// of one face (a plane, or one curved surface) share a tag.
#[derive(Clone, Debug, PartialEq)]
pub struct Poly3 {
    pub pts: Vec<Vec3>,
    pub tag: u32,
}

/// A closed triangle-and-polygon mesh: shared vertices, convex faces wound outward and the
/// edges to draw (the solid's edges: between different faces).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh3 {
    pub verts: Vec<Vec3>,
    pub faces: Vec<Vec<u32>>,
    pub edges: Vec<(u32, u32)>,
}

/// A closed loop of a profile in the profile's plane. `ent[i]` names the source curve of the
/// segment from `pts[i]` to the next point: segments of one arc or circle share it, so they
/// become one curved face.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Loop2 {
    pub pts: Vec<Vec2>,
    pub ent: Vec<i64>,
}

/// A planar region: an outer loop and its holes, in the plane through `origin` spanned by the
/// unit vectors `x` and `y` (the normal is `x × y`).
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub origin: Vec3,
    pub x: Vec3,
    pub y: Vec3,
    pub outer: Loop2,
    pub holes: Vec<Loop2>,
}

impl Profile {
    pub fn normal(&self) -> Vec3 {
        self.x.cross(self.y).normalized()
    }
    pub fn to_world(&self, p: Vec2) -> Vec3 {
        self.origin + self.x * p.x + self.y * p.y
    }
    pub fn to_local(&self, p: Vec3) -> Vec2 {
        let d = p - self.origin;
        Vec2::new(d.dot(self.x), d.dot(self.y))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoolOp {
    Union,
    Subtract,
    Intersect,
}

/// An edge picked for a fillet or chamfer: a point on or near it, with `has_z` false when it
/// was picked in plan view (then the nearest edge seen from above is meant).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgePick {
    pub at: Vec3,
    pub has_z: bool,
}

/// The solid modelling the engine leaves to the app (installed once with [`set_kernel`]).
/// Every function returns the finished, welded mesh of one solid, or a message saying why not.
pub struct Kernel3d {
    /// Combine two solids.
    pub boolean: fn(BoolOp, &[Poly3], &[Poly3]) -> std::result::Result<Mesh3, String>,
    /// Extrude a region `height` along its normal (negative: the other way), its sides leaning
    /// inward by `taper` radians.
    pub extrude: fn(&Profile, f64, f64) -> std::result::Result<Mesh3, String>,
    /// Revolve a region about the axis through `p` along `d` (both in the region's plane, in its
    /// coordinates) from angle 0 to the angle given (radians).
    pub revolve: fn(&Profile, Vec2, Vec2, f64) -> std::result::Result<Mesh3, String>,
    /// Sweep a region along a path (its plane is moved to the path's start, perpendicular to it).
    pub sweep: fn(&Profile, &[Vec3], bool) -> std::result::Result<Mesh3, String>,
    /// Loft through cross sections (their outer loops), in order.
    pub loft: fn(&[Profile]) -> std::result::Result<Mesh3, String>,
    /// Round (or chamfer) the picked edges of a solid with radius (distance) `r`.
    pub blend: fn(&[Poly3], &[EdgePick], f64, bool) -> std::result::Result<Mesh3, String>,
    /// Hidden-line view of solids: the visible and the hidden edges projected on the plane
    /// looking along `view` (from the eye towards the model) with `up` pointing up.
    pub hidden_lines: fn(&[Poly3], Vec3, Vec3) -> (Vec<Vec<Vec2>>, Vec<Vec<Vec2>>),
}

static KERNEL: OnceLock<Kernel3d> = OnceLock::new();

/// Install the solid modelling kernel (once; later calls are ignored).
pub fn set_kernel(k: Kernel3d) {
    let _ = KERNEL.set(k);
}

/// The installed kernel, or an error naming the command that needs it.
pub(crate) fn kernel(cmd: &str) -> Result<&'static Kernel3d> {
    KERNEL.get().ok_or_else(|| EngineError::Other(format!("{}: 3D solid modelling is not available here (no solid kernel is installed)", cmd.to_ascii_uppercase())))
}

pub fn specs() -> Vec<CommandSpec> {
    let mut v = Vec::new();
    v.extend(prims::specs());
    v.extend(profile::specs());
    v.extend(edit::specs());
    v.extend(xform::specs());
    v
}

// ---------------- solids in the drawing ----------------

/// Whether `e` is a 3D solid.
pub fn is_solid(e: &Entity) -> bool {
    matches!(e.kind, EntityKind::PolyfaceMesh(_)) && cadcraft_doc::xdata_of(&e.common.xdata, SOLID_APP).is_some()
}

/// The 3D solids among `hs`.
pub(crate) fn solids_in(d: &Drawing, hs: &[Handle]) -> Vec<Handle> {
    hs.iter().copied().filter(|h| d.entity(*h).is_some_and(|e| is_solid(e))).collect()
}

/// A solid's mesh entity, or an error.
pub(crate) fn solid_mesh<'a>(cmd: &str, d: &'a Drawing, h: Handle) -> Result<&'a PolyfaceMesh> {
    match d.entity(h) {
        Some(e) if is_solid(e) => match &e.kind {
            EntityKind::PolyfaceMesh(m) => Ok(m),
            _ => Err(bad(cmd, format!("{} is not a 3D solid", h.hex()))),
        },
        _ => Err(bad(cmd, format!("{} is not a 3D solid", h.hex()))),
    }
}

fn solid_xdata() -> Vec<RawTag> {
    vec![RawTag { code: 1000, value: "3DSOLID".into() }]
}

/// Add a solid to the current space (current layer and properties, or those of `like`).
pub(crate) fn add_solid(s: &mut Session, m: &Mesh3, like: Option<&Common>) -> Result<Handle> {
    let pm = to_polyface(m);
    if pm.faces.is_empty() {
        return Err(EngineError::Other("the solid has no faces".into()));
    }
    let h = s.add_entity(EntityKind::PolyfaceMesh(pm))?;
    let like = like.cloned();
    s.doc_mut()?.modify_entity(h, |e| {
        if let Some(c) = &like {
            e.common.layer = c.layer.clone();
            e.common.color = c.color;
            e.common.linetype = c.linetype.clone();
            e.common.lineweight = c.lineweight;
            e.common.transparency = c.transparency;
        }
        cadcraft_doc::set_xdata_app(&mut e.common.xdata, SOLID_APP, Some(&solid_xdata()));
    })?;
    Ok(h)
}

/// Replace a solid's shape, keeping its handle and properties.
pub(crate) fn set_solid(s: &mut Session, h: Handle, m: &Mesh3) -> Result<()> {
    let pm = to_polyface(m);
    if pm.faces.is_empty() {
        return Err(EngineError::Other("the result is empty".into()));
    }
    s.doc_mut()?.modify_entity(h, |e| e.kind = EntityKind::PolyfaceMesh(pm))?;
    Ok(())
}

/// Mark an entity as a 3D solid (CONVTOSOLID).
pub(crate) fn mark_solid(s: &mut Session, h: Handle) -> Result<()> {
    s.doc_mut()?.modify_entity(h, |e| cadcraft_doc::set_xdata_app(&mut e.common.xdata, SOLID_APP, Some(&solid_xdata())))?;
    Ok(())
}

// ---------------- mesh conversions ----------------

/// A mesh as a polyface mesh: faces of up to four vertices (larger ones fanned into
/// triangles), with the edges inside faces invisible.
pub fn to_polyface(m: &Mesh3) -> PolyfaceMesh {
    let visible: std::collections::HashSet<(u32, u32)> = m.edges.iter().map(|&(a, b)| (a.min(b), a.max(b))).collect();
    let vis = |a: u32, b: u32| visible.contains(&(a.min(b), a.max(b)));
    let mut faces: Vec<[i32; 4]> = Vec::new();
    let mut push = |c: &[u32]| {
        let mut f = [0i32; 4];
        for (k, &v) in c.iter().enumerate() {
            let next = c[(k + 1) % c.len()];
            let ix = i32::try_from(v + 1).unwrap_or(i32::MAX);
            f[k] = if vis(v, next) { ix } else { -ix };
        }
        faces.push(f);
    };
    for f in &m.faces {
        match f.len() {
            0..=2 => {}
            3 | 4 => push(f),
            n => {
                for k in 1..n - 1 {
                    push(&[f[0], f[k], f[k + 1]]);
                }
            }
        }
    }
    PolyfaceMesh { vertices: m.verts.clone(), faces }
}

/// A polyface mesh's faces as polygons, grouped into faces again: faces sharing an invisible
/// edge get one tag.
pub fn polys_of(m: &PolyfaceMesh) -> Vec<Poly3> {
    let recs: Vec<(Vec<usize>, Vec<bool>)> = m
        .faces
        .iter()
        .filter_map(|f| {
            let mut ix = Vec::new();
            let mut hidden = Vec::new();
            for &i in f.iter().take_while(|&&i| i != 0) {
                let n = usize::try_from(i.unsigned_abs()).ok()?.checked_sub(1)?;
                if n >= m.vertices.len() {
                    return None;
                }
                ix.push(n);
                hidden.push(i < 0);
            }
            (ix.len() >= 3).then_some((ix, hidden))
        })
        .collect();
    let mut parent: Vec<usize> = (0..recs.len()).collect();
    fn find(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    let mut by_edge: HashMap<(usize, usize), Vec<(usize, bool)>> = HashMap::new();
    for (fi, (ix, hidden)) in recs.iter().enumerate() {
        for k in 0..ix.len() {
            let (a, b) = (ix[k], ix[(k + 1) % ix.len()]);
            by_edge.entry((a.min(b), a.max(b))).or_default().push((fi, hidden[k]));
        }
    }
    for list in by_edge.values() {
        if list.iter().any(|x| x.1) {
            for w in list.windows(2) {
                let (a, b) = (find(&mut parent, w[0].0), find(&mut parent, w[1].0));
                parent[a] = b;
            }
        }
    }
    let mut tags: HashMap<usize, u32> = HashMap::new();
    let mut out = Vec::with_capacity(recs.len());
    for (fi, (ix, _)) in recs.iter().enumerate() {
        let root = find(&mut parent, fi);
        let next = u32::try_from(tags.len()).unwrap_or(u32::MAX);
        let tag = *tags.entry(root).or_insert(next);
        out.push(Poly3 { pts: ix.iter().map(|&i| m.vertices[i]).collect(), tag });
    }
    out
}

/// Weld polygons that meet exactly (the engine's own solids): shared vertices, and the edges
/// between different tags (or open ones) drawn.
pub fn weld(polys: &[Poly3]) -> Mesh3 {
    let mut m = Mesh3::default();
    let size = polys.iter().flat_map(|p| p.pts.iter()).fold(0.0f64, |a, p| a.max(p.x.abs()).max(p.y.abs()).max(p.z.abs()));
    let q = (size * 1e-9).max(1e-12);
    let key = |p: Vec3| ((p.x / q).round() as i64, (p.y / q).round() as i64, (p.z / q).round() as i64);
    let mut index: HashMap<(i64, i64, i64), u32> = HashMap::new();
    let mut tags: Vec<u32> = Vec::new();
    for p in polys {
        let mut f: Vec<u32> = Vec::new();
        for &v in &p.pts {
            let k = key(v);
            let i = *index.entry(k).or_insert_with(|| {
                m.verts.push(v);
                u32::try_from(m.verts.len() - 1).unwrap_or(u32::MAX)
            });
            if f.last() != Some(&i) {
                f.push(i);
            }
        }
        while f.len() > 1 && f.first() == f.last() {
            f.pop();
        }
        if f.len() >= 3 {
            m.faces.push(f);
            tags.push(p.tag);
        }
    }
    let mut by_edge: HashMap<(u32, u32), Vec<u32>> = HashMap::new();
    for (fi, f) in m.faces.iter().enumerate() {
        for k in 0..f.len() {
            let (a, b) = (f[k], f[(k + 1) % f.len()]);
            by_edge.entry((a.min(b), a.max(b))).or_default().push(tags[fi]);
        }
    }
    let mut edges: Vec<(u32, u32)> = by_edge.into_iter().filter(|(_, t)| t.len() != 2 || t[0] != t[1]).map(|(e, _)| e).collect();
    edges.sort_unstable();
    m.edges = edges;
    m
}

/// A polyface mesh as triangles (fans of its faces).
pub fn triangles(m: &PolyfaceMesh) -> Vec<[Vec3; 3]> {
    let mut out = Vec::new();
    for f in &m.faces {
        let ix: Vec<usize> = f.iter().take_while(|&&i| i != 0).filter_map(|&i| usize::try_from(i.unsigned_abs()).ok()?.checked_sub(1)).collect();
        if ix.len() < 3 || ix.iter().any(|&i| i >= m.vertices.len()) {
            continue;
        }
        for k in 1..ix.len() - 1 {
            out.push([m.vertices[ix[0]], m.vertices[ix[k]], m.vertices[ix[k + 1]]]);
        }
    }
    out
}

/// A polyface mesh's visible edges (each once).
pub fn visible_edges(m: &PolyfaceMesh) -> Vec<(Vec3, Vec3)> {
    let mut seen: std::collections::HashSet<(usize, usize)> = std::collections::HashSet::new();
    let mut out = Vec::new();
    for f in &m.faces {
        let ix: Vec<i32> = f.iter().copied().take_while(|&i| i != 0).collect();
        for k in 0..ix.len() {
            if ix[k] < 0 {
                continue;
            }
            let (Some(a), Some(b)) = (usize::try_from(ix[k].unsigned_abs()).ok().and_then(|n| n.checked_sub(1)), usize::try_from(ix[(k + 1) % ix.len()].unsigned_abs()).ok().and_then(|n| n.checked_sub(1))) else {
                continue;
            };
            if a >= m.vertices.len() || b >= m.vertices.len() || !seen.insert((a.min(b), a.max(b))) {
                continue;
            }
            out.push((m.vertices[a], m.vertices[b]));
        }
    }
    out
}

// ---------------- parameters ----------------

/// A 3D point parameter: `[x, y]`, `[x, y, z]`, `{x, y, z?}` or text `x,y,z`.
pub(crate) fn p3(p: &Value, key: &str) -> Option<Vec3> {
    point3_value(p.get(key)?)
}

pub(crate) fn point3_value(v: &Value) -> Option<Vec3> {
    let r = if let Some(a) = v.as_array() {
        Vec3::new(a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2).and_then(Value::as_f64).unwrap_or(0.0))
    } else if let Some(t) = v.as_str() {
        let n: Vec<f64> = t.split(',').map(|x| x.trim().replace(',', ".").parse::<f64>().ok()).collect::<Option<Vec<f64>>>()?;
        if n.len() < 2 {
            return None;
        }
        Vec3::new(n[0], n[1], n.get(2).copied().unwrap_or(0.0))
    } else {
        Vec3::new(v.get("x")?.as_f64()?, v.get("y")?.as_f64()?, v.get("z").and_then(Value::as_f64).unwrap_or(0.0))
    };
    r.is_finite().then_some(r)
}

pub(crate) fn num(p: &Value, key: &str) -> Option<f64> {
    p.get(key).and_then(Value::as_f64).filter(|v| v.is_finite())
}

pub(crate) fn text<'a>(p: &'a Value, key: &str) -> Option<&'a str> {
    p.get(key).and_then(Value::as_str)
}

pub(crate) fn flag(p: &Value, key: &str, default: bool) -> bool {
    match p.get(key) {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(t)) => matches!(t.to_ascii_lowercase().as_str(), "y" | "yes" | "true" | "1" | "ja" | "j"),
        Some(Value::Number(n)) => n.as_f64().is_some_and(|v| v != 0.0),
        _ => default,
    }
}

/// A handle parameter.
pub(crate) fn handle_param(p: &Value, key: &str) -> Option<Handle> {
    super::curves::handle_value(p.get(key)?)
}

/// The 3D solids a command works on (`handles`, else the selection); none is an error.
pub(crate) fn target_solids(cmd: &str, s: &Session, p: &Value) -> Result<Vec<Handle>> {
    let hs = solids_in(s.doc()?, &super::targets(s, p)?);
    if hs.is_empty() {
        return Err(bad(cmd, "select 3D solids first (or pass `handles`)"));
    }
    Ok(hs)
}

pub(crate) fn hexes(hs: &[Handle]) -> Vec<String> {
    hs.iter().map(|h| h.hex()).collect()
}

/// The result of a command that made solids: their handles, selected.
pub(crate) fn made(s: &mut Session, hs: Vec<Handle>, what: &str) -> Value {
    s.set_selection(hs.clone());
    let n = hs.len();
    json!({ "handles": hexes(&hs), "message": format!("{n} {what}{} created.", if n == 1 { "" } else { "s" }) })
}

// ---------------- geometry ----------------

/// Mass properties of a closed mesh (uniform density 1): volume, centroid and the inertia
/// tensor about the centroid.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MassProps {
    pub volume: f64,
    pub area: f64,
    pub centroid: Vec3,
    /// products of inertia about the centroid: [[Ixx, Ixy, Ixz], ...] (inertia tensor)
    pub inertia: [[f64; 3]; 3],
    pub min: Vec3,
    pub max: Vec3,
}

pub fn mass_props(tris: &[[Vec3; 3]]) -> MassProps {
    // Integrals over the tetrahedra from the origin to each triangle (Tonon / Eberly).
    let (mut v, mut area) = (0.0, 0.0);
    let mut c = Vec3::ZERO;
    let (mut xx, mut yy, mut zz, mut xy, mut yz, mut zx) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    let mut lo = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut hi = Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for t in tris {
        let [a, b, cc] = *t;
        for q in t {
            lo = Vec3::new(lo.x.min(q.x), lo.y.min(q.y), lo.z.min(q.z));
            hi = Vec3::new(hi.x.max(q.x), hi.y.max(q.y), hi.z.max(q.z));
        }
        area += (b - a).cross(cc - a).len() / 2.0;
        let d = a.dot(b.cross(cc)) / 6.0;
        v += d;
        c = c + (a + b + cc) * (d / 4.0);
        let f = |i: fn(Vec3) -> f64, j: fn(Vec3) -> f64| {
            let (ai, bi, ci, aj, bj, cj) = (i(a), i(b), i(cc), j(a), j(b), j(cc));
            d / 20.0 * (2.0 * (ai * aj + bi * bj + ci * cj) + ai * bj + aj * bi + ai * cj + aj * ci + bi * cj + bj * ci)
        };
        let (x, y, z): (fn(Vec3) -> f64, fn(Vec3) -> f64, fn(Vec3) -> f64) = (|p| p.x, |p| p.y, |p| p.z);
        xx += f(x, x);
        yy += f(y, y);
        zz += f(z, z);
        xy += f(x, y);
        yz += f(y, z);
        zx += f(z, x);
    }
    let centroid = if v.abs() > 1e-300 { c * (1.0 / v) } else { Vec3::ZERO };
    // second moments about the centroid
    let (g, m) = (centroid, v);
    let sxx = xx - m * g.x * g.x;
    let syy = yy - m * g.y * g.y;
    let szz = zz - m * g.z * g.z;
    let sxy = xy - m * g.x * g.y;
    let syz = yz - m * g.y * g.z;
    let szx = zx - m * g.z * g.x;
    let inertia = [[syy + szz, -sxy, -szx], [-sxy, sxx + szz, -syz], [-szx, -syz, sxx + syy]];
    MassProps { volume: v, area, centroid, inertia, min: lo, max: hi }
}

/// Eigenvalues of a symmetric 3×3 matrix (Jacobi), ascending, with their unit vectors.
pub fn sym_eigen(mut a: [[f64; 3]; 3]) -> ([f64; 3], [Vec3; 3]) {
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..50 {
        let (mut p, mut q, mut big) = (0, 1, 0.0);
        for i in 0..3 {
            for j in i + 1..3 {
                if a[i][j].abs() > big {
                    big = a[i][j].abs();
                    p = i;
                    q = j;
                }
            }
        }
        if big < 1e-15 * (a[0][0].abs() + a[1][1].abs() + a[2][2].abs()).max(1e-300) {
            break;
        }
        let th = 0.5 * (2.0 * a[p][q]).atan2(a[q][q] - a[p][p]);
        let (c, s) = (th.cos(), th.sin());
        for k in 0..3 {
            let (akp, akq) = (a[k][p], a[k][q]);
            a[k][p] = c * akp - s * akq;
            a[k][q] = s * akp + c * akq;
        }
        for k in 0..3 {
            let (apk, aqk) = (a[p][k], a[q][k]);
            a[p][k] = c * apk - s * aqk;
            a[q][k] = s * apk + c * aqk;
        }
        for row in &mut v {
            let (vp, vq) = (row[p], row[q]);
            row[p] = c * vp - s * vq;
            row[q] = s * vp + c * vq;
        }
    }
    let mut idx = [0usize, 1, 2];
    idx.sort_by(|&i, &j| a[i][i].total_cmp(&a[j][j]));
    let vals = idx.map(|i| a[i][i]);
    let vecs = idx.map(|i| Vec3::new(v[0][i], v[1][i], v[2][i]).normalized());
    (vals, vecs)
}

/// Unit vectors `x`, `y` completing `n` to a right-handed frame (AutoCAD's arbitrary axis
/// algorithm, so a plane facing +Z gets the world axes).
pub fn frame_for(n: Vec3) -> (Vec3, Vec3) {
    let n = n.normalized();
    let ax = if n.x.abs() < 1.0 / 64.0 && n.y.abs() < 1.0 / 64.0 { Vec3::new(0.0, 1.0, 0.0).cross(n) } else { Vec3::Z.cross(n) }.normalized();
    (ax, n.cross(ax).normalized())
}
