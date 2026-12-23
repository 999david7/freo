//! Editing, converting and querying solids: UNION, SUBTRACT and INTERSECT on solids (through the
//! region commands' hooks), SLICE, FILLETEDGE, CHAMFEREDGE, INTERFERE, SECTION, XEDGES,
//! FLATSHOT, CONVTOSOLID, MASSPROP on solids (hook) and STLOUT.

use std::collections::HashMap;

use cadcraft_doc::{EntityKind, Handle, LwPolyline, Polyline3d, PolyfaceMesh};
use cadcraft_geom::{PolyVertex, Vec2, Vec3};
use serde_json::{Value, json};

use super::super::express::{Q, SelectAsk, ask, ask_if};
use super::super::{CommandSpec, bad};
use super::profile::{boxes_touch, mesh_box};
use super::{
    BoolOp, EdgePick, Poly3, add_solid, flag, frame_for, handle_param, hexes, is_solid, kernel, mass_props, num, p3, point3_value, polys_of, set_solid, solid_mesh, solids_in, sym_eigen,
    target_solids, text, triangles, visible_edges, weld,
};
use crate::{EngineError, Result, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("slice", "Slice", run_slice)
            .menu(&["Modify", "3D Operations", "Slice"])
            .alias(&["sl"])
            .params("{handles?: solids, plane: [x,y,z] (with second: a plane parallel to Z) | \"xy\" | \"yz\" | \"zx\" | \"3points\", second?, origin?, p1?, p2?, p3?, side?: [x,y,z] | \"both\"}")
            .interactive(|_| SelectAsk::boxed_msg("SLICE", run_slice, true, "Select objects to slice", SLICE_ASKS)),
        CommandSpec::new("section", "Section", run_section)
            .menu(&["Draw", "Modeling", "Section"])
            .alias(&["sec"])
            .params("{handles?: solids, plane, second?, origin?, p1?, p2?, p3? (as SLICE)} → closed 3D polylines where the plane cuts the solids")
            .interactive(|_| SelectAsk::boxed_msg("SECTION", run_section, true, "Select objects", SECTION_ASKS)),
        CommandSpec::new("filletedge", "Fillet Edges", run_filletedge)
            .menu(&["Modify", "Solid Editing", "Fillet Edges"])
            .params("{handle: solid, radius, edges: [[x,y,z], ...] points on the edges}")
            .interactive(|_| SelectAsk::boxed("FILLETEDGE", run_filletedge, false, FILLET_ASKS)),
        CommandSpec::new("chamferedge", "Chamfer Edges", run_chamferedge)
            .menu(&["Modify", "Solid Editing", "Chamfer Edges"])
            .params("{handle: solid, distance, edges: [[x,y,z], ...]}")
            .interactive(|_| SelectAsk::boxed("CHAMFEREDGE", run_chamferedge, false, CHAMFER_ASKS)),
        CommandSpec::new("interfere", "Interference Checking", run_interfere)
            .menu(&["Modify", "3D Operations", "Interference Checking"])
            .alias(&["inf"])
            .params("{handles?: solids, create?: bool — make the overlapping volumes as solids}")
            .interactive(|_| SelectAsk::boxed_msg("INTERFERE", run_interfere, true, "Select first set of objects", INTERFERE_ASKS)),
        CommandSpec::new("xedges", "Extract Edges", run_xedges)
            .menu(&["Modify", "3D Operations", "Extract Edges"])
            .params("{handles?: solids or meshes} → lines and 3D polylines along their edges")
            .interactive(|_| SelectAsk::boxed("XEDGES", run_xedges, true, &[])),
        CommandSpec::new("flatshot", "Flatshot", run_flatshot)
            .menu(&["Draw", "Modeling", "Flatshot"])
            .params("{handles?: solids (all), view?: top|bottom|front|back|left|right|seiso|swiso|neiso|nwiso | [x,y,z] towards the viewer, at?: [x,y], hidden?: bool (true)}")
            .interactive(|_| SelectAsk::boxed("FLATSHOT", run_flatshot, false, FLATSHOT_ASKS)),
        CommandSpec::new("convtosolid", "Convert to Solid", run_convtosolid)
            .menu(&["Modify", "3D Operations", "Convert to Solid"])
            .params("{handles?: closed polyface meshes}")
            .interactive(|_| SelectAsk::boxed("CONVTOSOLID", run_convtosolid, true, &[])),
        CommandSpec::new("stlout", "STL Export...", run_stlout)
            .menu(&["File", "Export", "STL..."])
            .alias(&["export_stl"])
            .params("{handles?: solids, path: .stl file} → also `text` (ASCII STL)")
            .noundo()
            .interactive(|_| SelectAsk::boxed("STLOUT", run_stlout, true, STL_ASKS)),
    ]
}

const PLANE_KWS: &[&str] = &["XY", "YZ", "ZX", "3points"];

const SLICE_ASKS: &[super::super::express::Ask] = &[
    ask("plane", "Specify start point of slicing plane", Q::P3Kw(PLANE_KWS), "3points"),
    ask_if("plane=", "second", "Specify second point on plane", Q::P3, ""),
    ask_if("plane=xy", "origin", "Specify a point on the XY-plane", Q::P3, "0,0,0"),
    ask_if("plane=yz", "origin", "Specify a point on the YZ-plane", Q::P3, "0,0,0"),
    ask_if("plane=zx", "origin", "Specify a point on the ZX-plane", Q::P3, "0,0,0"),
    ask_if("plane=3points", "p1", "Specify first point on plane", Q::P3, ""),
    ask_if("plane=3points", "p2", "Specify second point on plane", Q::P3, ""),
    ask_if("plane=3points", "p3", "Specify third point on plane", Q::P3, ""),
    ask("side", "Specify a point on desired side", Q::P3Kw(&["Both"]), "Both"),
];
const SECTION_ASKS: &[super::super::express::Ask] = &[
    ask("plane", "Specify first point on Section plane", Q::P3Kw(PLANE_KWS), "3points"),
    ask_if("plane=", "second", "Specify second point on plane", Q::P3, ""),
    ask_if("plane=xy", "origin", "Specify a point on the XY-plane", Q::P3, "0,0,0"),
    ask_if("plane=yz", "origin", "Specify a point on the YZ-plane", Q::P3, "0,0,0"),
    ask_if("plane=zx", "origin", "Specify a point on the ZX-plane", Q::P3, "0,0,0"),
    ask_if("plane=3points", "p1", "Specify first point on plane", Q::P3, ""),
    ask_if("plane=3points", "p2", "Specify second point on plane", Q::P3, ""),
    ask_if("plane=3points", "p3", "Specify third point on plane", Q::P3, ""),
];
const FILLET_ASKS: &[super::super::express::Ask] = &[
    ask("handle", "Select a 3D solid", Q::Pick, ""),
    ask("radius", "Enter fillet radius", Q::Num, "1"),
    ask("edges", "Select an edge (Enter to finish)", Q::Multi3, ""),
];
const CHAMFER_ASKS: &[super::super::express::Ask] = &[
    ask("handle", "Select a 3D solid", Q::Pick, ""),
    ask("distance", "Specify distance", Q::Num, "1"),
    ask("edges", "Select an edge (Enter to finish)", Q::Multi3, ""),
];
const INTERFERE_ASKS: &[super::super::express::Ask] = &[ask("create", "Create interference objects?", Q::Kw(&["Yes", "No"]), "No")];
const FLATSHOT_ASKS: &[super::super::express::Ask] = &[
    ask("view", "View direction", Q::Kw(&["Top", "Front", "Right", "Left", "Back", "Bottom", "SEiso", "SWiso", "NEiso", "NWiso"]), "SEiso"),
    ask("at", "Specify insertion point", Q::Point, ""),
];
const STL_ASKS: &[super::super::express::Ask] = &[ask("path", "Enter STL file name", Q::Text, "")];

// ---------------- boolean hooks (UNION, SUBTRACT, INTERSECT, MASSPROP) ----------------

fn polys(s: &Session, h: Handle) -> Result<Vec<Poly3>> {
    Ok(polys_of(solid_mesh("solid", s.doc()?, h)?))
}

fn op_name(op: BoolOp) -> &'static str {
    match op {
        BoolOp::Union => "UNION",
        BoolOp::Subtract => "SUBTRACT",
        BoolOp::Intersect => "INTERSECT",
    }
}

/// UNION / INTERSECT on the solids among `hs`: `None` when there are none (the region
/// commands go on with regions).
pub(crate) fn fold_hook(s: &mut Session, hs: &[Handle], op: BoolOp) -> Result<Option<Value>> {
    let sol = solids_in(s.doc()?, hs);
    if sol.is_empty() {
        return Ok(None);
    }
    if sol.len() < 2 {
        return Err(EngineError::Other(format!("{}: select at least two 3D solids", op_name(op))));
    }
    let k = kernel(op_name(op))?;
    let mut acc = polys(s, sol[0])?;
    let mut mesh = None;
    for &h in &sol[1..] {
        let b = polys(s, h)?;
        let m = (k.boolean)(op, &acc, &b).map_err(|e| EngineError::Other(format!("{}: {e}", op_name(op))))?;
        acc = polys_of(&super::to_polyface(&m));
        mesh = Some(m);
    }
    let Some(m) = mesh else { return Ok(None) };
    if m.faces.is_empty() {
        crate::cmd::modify::erase_kept(s, &sol)?;
        return Ok(Some(json!({ "handles": [], "message": "The solids do not overlap: the result is empty and was deleted." })));
    }
    set_solid(s, sol[0], &m)?;
    crate::cmd::modify::erase_kept(s, &sol[1..])?;
    s.set_selection(vec![sol[0]]);
    Ok(Some(json!({ "handles": [sol[0].hex()], "message": format!("{} solids combined.", sol.len()) })))
}

/// SUBTRACT with solids among `from`: `None` when there are none.
pub(crate) fn subtract_hook(s: &mut Session, from: &[Handle], remove: &[Handle]) -> Result<Option<Value>> {
    let (a, b) = (solids_in(s.doc()?, from), solids_in(s.doc()?, remove));
    if a.is_empty() {
        return Ok(None);
    }
    let b: Vec<Handle> = b.into_iter().filter(|h| !a.contains(h)).collect();
    if b.is_empty() {
        return Err(EngineError::Other("SUBTRACT: select 3D solids to subtract".into()));
    }
    let k = kernel("subtract")?;
    let tools: Vec<Vec<Poly3>> = b.iter().map(|h| polys(s, *h)).collect::<Result<_>>()?;
    let mut kept = Vec::new();
    for &h in &a {
        let mut acc = polys(s, h)?;
        let mut last = None;
        for t in &tools {
            let m = (k.boolean)(BoolOp::Subtract, &acc, t).map_err(|e| EngineError::Other(format!("SUBTRACT: {e}")))?;
            acc = polys_of(&super::to_polyface(&m));
            last = Some(m);
        }
        match last {
            Some(m) if !m.faces.is_empty() => {
                set_solid(s, h, &m)?;
                kept.push(h);
            }
            _ => {
                crate::cmd::modify::erase_kept(s, &[h])?;
            }
        }
    }
    crate::cmd::modify::erase_kept(s, &b)?;
    s.set_selection(kept.clone());
    Ok(Some(json!({ "handles": hexes(&kept), "message": format!("{} solid(s) subtracted from {}.", b.len(), a.len()) })))
}

/// MASSPROP on the solids among `hs`: `None` when there are none.
pub(crate) fn massprop_hook(s: &mut Session, hs: &[Handle]) -> Result<Option<Value>> {
    let sol = solids_in(s.doc()?, hs);
    if sol.is_empty() {
        return Ok(None);
    }
    let d = s.doc()?;
    let mut tris = Vec::new();
    for &h in &sol {
        tris.extend(triangles(solid_mesh("massprop", d, h)?));
    }
    let mp = mass_props(&tris);
    let (vals, vecs) = sym_eigen(mp.inertia);
    let f = |v: f64| format!("{v:.4}");
    let pt = |p: Vec3| format!("X: {}  Y: {}  Z: {}", f(p.x), f(p.y), f(p.z));
    let i = mp.inertia;
    let gyr: Vec<f64> = vals.iter().map(|v| if mp.volume > 0.0 { (v / mp.volume).max(0.0).sqrt() } else { 0.0 }).collect();
    let msg = format!(
        "----------------   SOLIDS   ----------------\nMass:                    {}\nVolume:                  {}\nSurface area:            {}\nBounding box:            {}\n                     to  {}\nCentroid:                {}\nMoments of inertia (about the centroid):\n                         X: {}  Y: {}  Z: {}\nProducts of inertia:     XY: {}  YZ: {}  ZX: {}\nRadii of gyration:       {}  {}  {}\nPrincipal moments and X-Y-Z directions about centroid:\n                         I: {} along [{} {} {}]\n                         J: {} along [{} {} {}]\n                         K: {} along [{} {} {}]",
        f(mp.volume),
        f(mp.volume),
        f(mp.area),
        pt(mp.min),
        pt(mp.max),
        pt(mp.centroid),
        f(i[0][0]),
        f(i[1][1]),
        f(i[2][2]),
        f(-i[0][1]),
        f(-i[1][2]),
        f(-i[0][2]),
        f(gyr[0]),
        f(gyr[1]),
        f(gyr[2]),
        f(vals[0]),
        f(vecs[0].x),
        f(vecs[0].y),
        f(vecs[0].z),
        f(vals[1]),
        f(vecs[1].x),
        f(vecs[1].y),
        f(vecs[1].z),
        f(vals[2]),
        f(vecs[2].x),
        f(vecs[2].y),
        f(vecs[2].z),
    );
    let v3 = |p: Vec3| json!([p.x, p.y, p.z]);
    Ok(Some(json!({
        "solids": sol.len(),
        "volume": mp.volume,
        "area": mp.area,
        "centroid": v3(mp.centroid),
        "min": v3(mp.min),
        "max": v3(mp.max),
        "inertia": i,
        "principal": vals,
        "message": msg,
    })))
}

// ---------------- planes ----------------

/// The plane of SLICE / SECTION: a point on it and its unit normal.
fn plane_of(cmd: &str, p: &Value) -> Result<(Vec3, Vec3)> {
    let need = |k: &str| p3(p, k).ok_or_else(|| bad(cmd, format!("`{k}` (a point) is required")));
    let three = |a: Vec3, b: Vec3, c: Vec3| -> Result<(Vec3, Vec3)> {
        let n = (b - a).cross(c - a);
        if n.len() < 1e-12 {
            return Err(bad(cmd, "the plane's points must not lie on one line"));
        }
        Ok((a, n.normalized()))
    };
    match p.get("plane") {
        Some(Value::String(t)) => match t.to_ascii_lowercase().as_str() {
            "xy" => Ok((p3(p, "origin").unwrap_or(Vec3::ZERO), Vec3::Z)),
            "yz" => Ok((p3(p, "origin").unwrap_or(Vec3::ZERO), Vec3::new(1.0, 0.0, 0.0))),
            "zx" => Ok((p3(p, "origin").unwrap_or(Vec3::ZERO), Vec3::new(0.0, 1.0, 0.0))),
            "3points" => three(need("p1")?, need("p2")?, need("p3")?),
            _ => {
                let a = point3_value(&Value::String(t.clone())).ok_or_else(|| bad(cmd, "`plane` must be a point, xy, yz, zx or 3points"))?;
                let b = need("second")?;
                three(a, b, a + Vec3::Z)
            }
        },
        Some(v) => {
            let a = point3_value(v).ok_or_else(|| bad(cmd, "`plane` must be a point, xy, yz, zx or 3points"))?;
            let b = need("second")?;
            three(a, b, a + Vec3::Z)
        }
        None => match p.get("normal").and_then(point3_value) {
            Some(n) if n.len() > 1e-12 => Ok((p3(p, "origin").unwrap_or(Vec3::ZERO), n.normalized())),
            _ => Err(bad(cmd, "`plane` is required")),
        },
    }
}

/// A box covering everything within `size` of `o` on the positive side of the plane.
fn half_space(o: Vec3, n: Vec3, size: f64) -> Vec<Poly3> {
    let (x, y) = frame_for(n);
    let c = |i: f64, j: f64, k: f64| o + x * (size * i) + y * (size * j) + n * (size * k);
    let q = |a, b, cc, d, tag| Poly3 { pts: vec![a, b, cc, d], tag };
    // wound outward (x, y, n right-handed)
    vec![
        q(c(-1., -1., 0.), c(-1., 1., 0.), c(1., 1., 0.), c(1., -1., 0.), 0),
        q(c(-1., -1., 1.), c(1., -1., 1.), c(1., 1., 1.), c(-1., 1., 1.), 1),
        q(c(-1., -1., 0.), c(1., -1., 0.), c(1., -1., 1.), c(-1., -1., 1.), 2),
        q(c(1., -1., 0.), c(1., 1., 0.), c(1., 1., 1.), c(1., -1., 1.), 3),
        q(c(1., 1., 0.), c(-1., 1., 0.), c(-1., 1., 1.), c(1., 1., 1.), 4),
        q(c(-1., 1., 0.), c(-1., -1., 0.), c(-1., -1., 1.), c(-1., 1., 1.), 5),
    ]
}

fn extent(ps: &[Poly3], o: Vec3) -> f64 {
    ps.iter().flat_map(|p| p.pts.iter()).fold(1.0f64, |a, q| a.max((*q - o).len())) * 4.0
}

fn run_slice(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = target_solids("slice", s, p)?;
    let (o, n) = plane_of("slice", p)?;
    let keep = match p.get("side") {
        Some(Value::String(t)) if t.eq_ignore_ascii_case("both") => 0,
        Some(v) => match point3_value(v) {
            Some(q) if (q - o).dot(n) >= 0.0 => 1,
            Some(_) => -1,
            None => 0,
        },
        None => 0,
    };
    let k = kernel("slice")?;
    let mut out = Vec::new();
    for h in hs {
        let a = polys(s, h)?;
        let size = extent(&a, o);
        let like = s.doc()?.entity(h).map(|e| e.common.clone());
        let pos = (k.boolean)(BoolOp::Intersect, &a, &half_space(o, n, size)).map_err(|e| EngineError::Other(format!("SLICE: {e}")))?;
        let neg = (k.boolean)(BoolOp::Intersect, &a, &half_space(o, -n, size)).map_err(|e| EngineError::Other(format!("SLICE: {e}")))?;
        let (first, second) = match keep {
            1 => (Some(pos), None),
            -1 => (Some(neg), None),
            _ => (Some(pos), Some(neg)),
        };
        let first = first.filter(|m| !m.faces.is_empty());
        let second = second.filter(|m| !m.faces.is_empty());
        match (first, second) {
            (Some(a), b) => {
                set_solid(s, h, &a)?;
                out.push(h);
                if let Some(b) = b {
                    out.push(add_solid(s, &b, like.as_ref())?);
                }
            }
            (None, Some(b)) => {
                set_solid(s, h, &b)?;
                out.push(h);
            }
            (None, None) => {
                crate::cmd::modify::erase_kept(s, &[h])?;
            }
        }
    }
    s.set_selection(out.clone());
    Ok(json!({ "handles": hexes(&out), "message": format!("{} solid(s) after slicing.", out.len()) }))
}

// ---------------- SECTION ----------------

/// The closed loops where the plane cuts the triangles.
pub(crate) fn cut_loops(tris: &[[Vec3; 3]], o: Vec3, n: Vec3) -> Vec<Vec<Vec3>> {
    let size = tris.iter().flat_map(|t| t.iter()).fold(1.0f64, |a, q| a.max((*q - o).len()));
    let eps = size * 1e-9;
    let mut segs: Vec<(Vec3, Vec3)> = Vec::new();
    for t in tris {
        let d: Vec<f64> = t.iter().map(|q| (*q - o).dot(n)).collect();
        let mut pts = Vec::new();
        for i in 0..3 {
            let j = (i + 1) % 3;
            let (a, b) = (d[i], d[j]);
            if (a > eps && b < -eps) || (a < -eps && b > eps) {
                pts.push(t[i] + (t[j] - t[i]) * (a / (a - b)));
            } else if a.abs() <= eps && b.abs() > eps {
                pts.push(t[i]);
            }
        }
        if pts.len() == 2 && (pts[0] - pts[1]).len() > eps {
            segs.push((pts[0], pts[1]));
        }
    }
    chain(segs, eps.max(1e-9) * 10.0)
}

/// Join segments end to end into chains (closed ones repeat no point).
fn chain(mut segs: Vec<(Vec3, Vec3)>, tol: f64) -> Vec<Vec<Vec3>> {
    let q = tol.max(1e-12);
    let key = |p: Vec3| ((p.x / q).round() as i64, (p.y / q).round() as i64, (p.z / q).round() as i64);
    let mut out = Vec::new();
    let mut at: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();
    for (i, s) in segs.iter().enumerate() {
        at.entry(key(s.0)).or_default().push(i);
        at.entry(key(s.1)).or_default().push(i);
    }
    let mut used = vec![false; segs.len()];
    for start in 0..segs.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let mut line = vec![segs[start].0, segs[start].1];
        // extend forward, then backward
        for dir in 0..2 {
            loop {
                let end = if dir == 0 { *line.last().unwrap_or(&Vec3::ZERO) } else { line[0] };
                let next = at.get(&key(end)).and_then(|l| l.iter().copied().find(|&i| !used[i]));
                let Some(i) = next else { break };
                used[i] = true;
                let s = segs[i];
                let other = if key(s.0) == key(end) { s.1 } else { s.0 };
                if dir == 0 {
                    line.push(other);
                } else {
                    line.insert(0, other);
                }
            }
        }
        if line.len() > 2 && key(line[0]) == key(*line.last().unwrap_or(&line[0])) {
            line.pop();
        }
        out.push(line);
    }
    segs.clear();
    out
}

fn run_section(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = target_solids("section", s, p)?;
    let (o, n) = plane_of("section", p)?;
    let mut made_hs = Vec::new();
    for h in hs {
        let (tris, like) = {
            let d = s.doc()?;
            (triangles(solid_mesh("section", d, h)?), d.entity(h).map(|e| e.common.clone()))
        };
        for lp in cut_loops(&tris, o, n) {
            if lp.len() < 3 {
                continue;
            }
            let nh = s.add_entity(EntityKind::Polyline3d(Polyline3d { points: lp, closed: true }))?;
            if let Some(c) = &like {
                let layer = c.layer.clone();
                s.doc_mut()?.modify_entity(nh, |e| e.common.layer = layer)?;
            }
            made_hs.push(nh);
        }
    }
    if made_hs.is_empty() {
        return Err(EngineError::Other("SECTION: the plane does not cut the selected solids".into()));
    }
    s.set_selection(made_hs.clone());
    Ok(json!({ "handles": hexes(&made_hs), "message": format!("{} section loop(s) created.", made_hs.len()) }))
}

// ---------------- FILLETEDGE / CHAMFEREDGE ----------------

fn blend(s: &mut Session, p: &Value, cmd: &str, size_key: &str, chamfer: bool) -> Result<Value> {
    let h = handle_param(p, "handle").or_else(|| solids_in(s.doc().ok()?, &s.selection()).first().copied()).ok_or_else(|| bad(cmd, "`handle` (a 3D solid) is required"))?;
    let r = num(p, size_key).ok_or_else(|| bad(cmd, format!("`{size_key}` is required")))?;
    if r <= 0.0 {
        return Err(bad(cmd, format!("`{size_key}` must be positive")));
    }
    let picks: Vec<EdgePick> = p.get("edges").and_then(Value::as_array).map(|a| a.iter().filter_map(point3_value).map(|at| EdgePick { at, has_z: true }).collect()).unwrap_or_default();
    if picks.is_empty() {
        return Err(bad(cmd, "select at least one edge (`edges`: points on them)"));
    }
    let k = kernel(cmd)?;
    let a = polys(s, h)?;
    let m = (k.blend)(&a, &picks, r, chamfer).map_err(|e| EngineError::Other(format!("{}: {e}", cmd.to_ascii_uppercase())))?;
    set_solid(s, h, &m)?;
    s.set_selection(vec![h]);
    Ok(json!({ "handles": [h.hex()], "message": format!("{} edge(s) {}.", picks.len(), if chamfer { "chamfered" } else { "filleted" }) }))
}

fn run_filletedge(s: &mut Session, p: &Value) -> Result<Value> {
    blend(s, p, "filletedge", "radius", false)
}

fn run_chamferedge(s: &mut Session, p: &Value) -> Result<Value> {
    blend(s, p, "chamferedge", "distance", true)
}

// ---------------- INTERFERE ----------------

fn run_interfere(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = target_solids("interfere", s, p)?;
    if hs.len() < 2 {
        return Err(bad("interfere", "select at least two 3D solids"));
    }
    let k = kernel("interfere")?;
    let create = flag(p, "create", false);
    let all: Vec<(Handle, Vec<Poly3>)> = hs.iter().map(|h| Ok((*h, polys(s, *h)?))).collect::<Result<_>>()?;
    let boxes: Vec<(Vec3, Vec3)> = all.iter().map(|(_, ps)| mesh_box(&weld(ps))).collect();
    let mut pairs = Vec::new();
    let mut made_hs = Vec::new();
    let mut total = 0.0;
    for i in 0..all.len() {
        for j in i + 1..all.len() {
            if !boxes_touch(boxes[i], boxes[j], 0.0) {
                continue;
            }
            let Ok(m) = (k.boolean)(BoolOp::Intersect, &all[i].1, &all[j].1) else { continue };
            let v = mass_props(&triangles(&super::to_polyface(&m))).volume;
            let tiny = 1e-9 * (boxes[i].1 - boxes[i].0).len().powi(3).max(1e-12);
            if m.faces.is_empty() || v <= tiny {
                continue;
            }
            total += v;
            pairs.push(json!({ "a": all[i].0.hex(), "b": all[j].0.hex(), "volume": v }));
            if create {
                let h = add_solid(s, &m, None)?;
                s.doc_mut()?.modify_entity(h, |e| e.common.color = cadcraft_color::Color::Index(1))?;
                made_hs.push(h);
            }
        }
    }
    let msg = if pairs.is_empty() {
        "No interference found.".to_string()
    } else {
        format!("{} interfering pair(s), total volume {total:.4}.{}", pairs.len(), if create { format!(" {} interference solid(s) created.", made_hs.len()) } else { String::new() })
    };
    if !made_hs.is_empty() {
        s.set_selection(made_hs.clone());
    }
    Ok(json!({ "pairs": pairs, "volume": total, "handles": hexes(&made_hs), "message": msg }))
}

// ---------------- XEDGES ----------------

fn run_xedges(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = super::super::targets(s, p)?;
    let items: Vec<(Vec<(Vec3, Vec3)>, String)> = {
        let d = s.doc()?;
        hs.iter()
            .filter_map(|h| {
                let e = d.entity(*h)?;
                let edges = match &e.kind {
                    EntityKind::PolyfaceMesh(m) => visible_edges(m),
                    EntityKind::Face3d(f) => f.visible_edges(),
                    _ => return None,
                };
                Some((edges, e.common.layer.clone()))
            })
            .collect()
    };
    if items.is_empty() {
        return Err(bad("xedges", "select 3D solids, meshes or 3D faces"));
    }
    let mut made_hs = Vec::new();
    for (edges, layer) in items {
        for line in chain_corners(edges) {
            let kind = if line.len() == 2 {
                EntityKind::Line(cadcraft_doc::Line { a: line[0], b: line[1] })
            } else if line.iter().all(|q| (q.z - line[0].z).abs() < 1e-9) {
                let closed = line.len() > 2 && (line[0] - *line.last().unwrap_or(&line[0])).len() < 1e-9;
                let mut pts = line.clone();
                if closed {
                    pts.pop();
                }
                EntityKind::LwPolyline(LwPolyline { vertices: pts.iter().map(|q| PolyVertex::new(q.xy())).collect(), closed, const_width: 0.0, elevation: line[0].z, plinegen: false })
            } else {
                EntityKind::Polyline3d(Polyline3d { points: line, closed: false })
            };
            let h = s.add_entity(kind)?;
            let l = layer.clone();
            s.doc_mut()?.modify_entity(h, |e| e.common.layer = l)?;
            made_hs.push(h);
        }
    }
    s.set_selection(made_hs.clone());
    Ok(json!({ "handles": hexes(&made_hs), "message": format!("{} edge object(s) extracted.", made_hs.len()) }))
}

/// Chain edges through vertices where exactly two meet and the edges turn little (curves);
/// a closed chain repeats its first point at the end.
fn chain_corners(edges: Vec<(Vec3, Vec3)>) -> Vec<Vec<Vec3>> {
    let size = edges.iter().fold(1.0f64, |a, (p, q)| a.max(p.x.abs()).max(p.y.abs()).max(p.z.abs()).max(q.x.abs()).max(q.y.abs()).max(q.z.abs()));
    let qn = size * 1e-9;
    let key = |p: Vec3| ((p.x / qn).round() as i64, (p.y / qn).round() as i64, (p.z / qn).round() as i64);
    let mut at: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();
    for (i, e) in edges.iter().enumerate() {
        at.entry(key(e.0)).or_default().push(i);
        at.entry(key(e.1)).or_default().push(i);
    }
    // a vertex continues a chain when two edges meet there at under 40°
    let smooth = |v: Vec3, i: usize, j: usize| {
        let d = |k: usize| {
            let (a, b) = edges[k];
            if key(a) == key(v) { (b - a).normalized() } else { (a - b).normalized() }
        };
        d(i).dot(d(j)) < -(40f64.to_radians().cos())
    };
    let pass = |v: Vec3, from: usize| -> Option<usize> {
        let l = at.get(&key(v))?;
        if l.len() != 2 {
            return None;
        }
        let other = if l[0] == from { l[1] } else { l[0] };
        smooth(v, from, other).then_some(other)
    };
    let mut used = vec![false; edges.len()];
    let mut out = Vec::new();
    for start in 0..edges.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let mut line = vec![edges[start].0, edges[start].1];
        let mut cur = start;
        while let Some(n) = pass(*line.last().unwrap_or(&line[0]), cur).filter(|n| !used[*n]) {
            used[n] = true;
            let (a, b) = edges[n];
            let end = *line.last().unwrap_or(&a);
            line.push(if key(a) == key(end) { b } else { a });
            cur = n;
        }
        cur = start;
        while let Some(n) = pass(line[0], cur).filter(|n| !used[*n]) {
            used[n] = true;
            let (a, b) = edges[n];
            line.insert(0, if key(a) == key(line[0]) { b } else { a });
            cur = n;
        }
        out.push(line);
    }
    out
}

// ---------------- FLATSHOT ----------------

/// A named view direction (towards the viewer) and the up direction on screen.
pub(crate) fn view_dir(v: &Value) -> Option<(Vec3, Vec3)> {
    let up_z = Vec3::Z;
    let r = match v {
        Value::String(t) => match t.to_ascii_lowercase().as_str() {
            "top" => (Vec3::Z, Vec3::new(0.0, 1.0, 0.0)),
            "bottom" => (-Vec3::Z, Vec3::new(0.0, 1.0, 0.0)),
            "front" => (Vec3::new(0.0, -1.0, 0.0), up_z),
            "back" => (Vec3::new(0.0, 1.0, 0.0), up_z),
            "left" => (Vec3::new(-1.0, 0.0, 0.0), up_z),
            "right" => (Vec3::new(1.0, 0.0, 0.0), up_z),
            "seiso" => (Vec3::new(1.0, -1.0, 1.0), up_z),
            "swiso" => (Vec3::new(-1.0, -1.0, 1.0), up_z),
            "neiso" => (Vec3::new(1.0, 1.0, 1.0), up_z),
            "nwiso" => (Vec3::new(-1.0, 1.0, 1.0), up_z),
            _ => return None,
        },
        other => {
            let d = point3_value(other)?;
            if d.len() < 1e-12 {
                return None;
            }
            let up = if d.normalized().z.abs() > 0.999 { Vec3::new(0.0, 1.0, 0.0) } else { up_z };
            (d, up)
        }
    };
    Some((r.0.normalized(), r.1))
}

fn run_flatshot(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = {
        let d = s.doc()?;
        let given = super::super::targets(s, p)?;
        let mut hs = solids_in(d, &given);
        if hs.is_empty() {
            let space = s.space();
            hs = d.space(&space).map(|st| st.iter().filter(|e| is_solid(e) && d.is_visible(e)).map(|e| e.handle).collect()).unwrap_or_default();
        }
        hs
    };
    if hs.is_empty() {
        return Err(bad("flatshot", "there are no 3D solids"));
    }
    let (dir, up) = view_dir(p.get("view").unwrap_or(&Value::String("seiso".into()))).ok_or_else(|| bad("flatshot", "`view` must be a named view or a direction [x,y,z]"))?;
    let k = kernel("flatshot")?;
    let mut all = Vec::new();
    for (i, h) in hs.iter().enumerate() {
        let mut ps = polys(s, *h)?;
        // separate solids never merge their faces
        for q in &mut ps {
            q.tag += (i as u32) << 20;
        }
        all.extend(ps);
    }
    let (vis, hid) = (k.hidden_lines)(&all, -dir, up);
    if vis.is_empty() && hid.is_empty() {
        return Err(EngineError::Other("FLATSHOT: nothing to draw".into()));
    }
    let (mut lo, mut hi) = (Vec2::new(f64::INFINITY, f64::INFINITY), Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY));
    for q in vis.iter().chain(hid.iter()).flatten() {
        lo = Vec2::new(lo.x.min(q.x), lo.y.min(q.y));
        hi = Vec2::new(hi.x.max(q.x), hi.y.max(q.y));
    }
    let at = match super::super::point_param(p, "at") {
        Some(a) => a,
        None => {
            let ext = s.doc()?.extents(&s.space());
            if ext.is_empty() { Vec2::ZERO } else { Vec2::new(ext.max.x + (hi.x - lo.x) * 0.25, ext.min.y) }
        }
    };
    let off = at - lo;
    let hidden = flag(p, "hidden", true);
    if hidden && !hid.is_empty() {
        let d = s.doc_mut()?;
        if d.ensure_layer("Verdeckt") {
            let has_hidden = d.linetype("HIDDEN").is_some();
            if let Some(l) = d.layers.iter_mut().find(|l| l.name == "Verdeckt") {
                l.color = cadcraft_color::Color::Index(8);
                if has_hidden {
                    l.linetype = "HIDDEN".into();
                }
            }
        }
    }
    let mut made_hs = Vec::new();
    let lists: Vec<(&Vec<Vec<Vec2>>, bool)> = if hidden { vec![(&vis, false), (&hid, true)] } else { vec![(&vis, false)] };
    for (list, is_hidden) in lists {
        for line in list {
            if line.len() < 2 {
                continue;
            }
            let closed = line.len() > 2 && line[0].dist(*line.last().unwrap_or(&line[0])) < 1e-9;
            let mut pts: Vec<Vec2> = line.iter().map(|q| *q + off).collect();
            if closed {
                pts.pop();
            }
            let kind = EntityKind::LwPolyline(LwPolyline { vertices: pts.iter().map(|q| PolyVertex::new(*q)).collect(), closed, const_width: 0.0, elevation: 0.0, plinegen: false });
            let h = s.add_entity(kind)?;
            if is_hidden {
                s.doc_mut()?.modify_entity(h, |e| e.common.layer = "Verdeckt".into())?;
            }
            made_hs.push(h);
        }
    }
    s.set_selection(made_hs.clone());
    Ok(json!({ "handles": hexes(&made_hs), "visible": vis.len(), "hidden": if hidden { hid.len() } else { 0 }, "message": format!("Flatshot: {} visible and {} hidden line(s).", vis.len(), if hidden { hid.len() } else { 0 }) }))
}

// ---------------- CONVTOSOLID ----------------

/// Whether a mesh is closed: every edge is shared by exactly two faces.
fn closed_mesh(m: &PolyfaceMesh) -> bool {
    let mut count: HashMap<(usize, usize), u32> = HashMap::new();
    for f in &m.faces {
        let ix: Vec<usize> = f.iter().take_while(|&&i| i != 0).filter_map(|&i| usize::try_from(i.unsigned_abs()).ok()?.checked_sub(1)).collect();
        if ix.len() < 3 {
            continue;
        }
        for k in 0..ix.len() {
            let (a, b) = (ix[k], ix[(k + 1) % ix.len()]);
            if a != b {
                *count.entry((a.min(b), a.max(b))).or_default() += 1;
            }
        }
    }
    !count.is_empty() && count.values().all(|&c| c == 2)
}

fn run_convtosolid(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = super::super::targets(s, p)?;
    let mut done = Vec::new();
    let mut open = 0;
    for h in hs {
        let Some(e) = s.doc()?.entity(h).cloned() else { continue };
        let EntityKind::PolyfaceMesh(m) = &e.kind else { continue };
        if is_solid(&e) {
            continue;
        }
        if !closed_mesh(m) {
            open += 1;
            continue;
        }
        // faces wound inward: turn them out
        if mass_props(&triangles(m)).volume < 0.0 {
            let mut m2 = m.clone();
            for f in &mut m2.faces {
                let n = f.iter().take_while(|&&i| i != 0).count();
                f[..n].reverse();
                // the edge flags belong to the edge starting at each corner: shift them along
                let signs: Vec<bool> = f[..n].iter().map(|&i| i < 0).collect();
                for k in 0..n {
                    let hidden = signs[(k + 1) % n];
                    f[k] = if hidden { -f[k].abs() } else { f[k].abs() };
                }
            }
            s.doc_mut()?.modify_entity(h, |e| e.kind = EntityKind::PolyfaceMesh(m2))?;
        }
        super::mark_solid(s, h)?;
        done.push(h);
    }
    if done.is_empty() {
        return Err(bad("convtosolid", if open > 0 { "the selected meshes are not closed (watertight)" } else { "select closed polyface meshes" }));
    }
    s.set_selection(done.clone());
    let mut msg = format!("{} mesh(es) converted to solids.", done.len());
    if open > 0 {
        msg.push_str(&format!(" {open} open mesh(es) skipped."));
    }
    Ok(json!({ "handles": hexes(&done), "message": msg }))
}

// ---------------- STLOUT ----------------

/// ASCII STL of triangles.
pub fn stl_text(name: &str, tris: &[[Vec3; 3]]) -> String {
    let mut out = format!("solid {name}\n");
    for t in tris {
        let n = (t[1] - t[0]).cross(t[2] - t[0]).normalized();
        out.push_str(&format!("  facet normal {:e} {:e} {:e}\n    outer loop\n", n.x, n.y, n.z));
        for v in t {
            out.push_str(&format!("      vertex {:e} {:e} {:e}\n", v.x, v.y, v.z));
        }
        out.push_str("    endloop\n  endfacet\n");
    }
    out.push_str(&format!("endsolid {name}\n"));
    out
}

fn run_stlout(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = target_solids("stlout", s, p)?;
    let d = s.doc()?;
    let mut tris = Vec::new();
    for h in &hs {
        tris.extend(triangles(solid_mesh("stlout", d, *h)?));
    }
    let body = stl_text("cadcraft", &tris);
    let mut r = json!({ "triangles": tris.len(), "solids": hs.len() });
    match text(p, "path").map(str::trim).filter(|t| !t.is_empty()) {
        Some(path) => {
            super::super::express::write_text("stlout", path, &body)?;
            r["path"] = json!(path);
            r["message"] = json!(format!("{} triangles of {} solid(s) written to {path}.", tris.len(), hs.len()));
        }
        None => {
            r["text"] = json!(body);
            r["message"] = json!(format!("{} triangles.", tris.len()));
        }
    }
    Ok(r)
}
