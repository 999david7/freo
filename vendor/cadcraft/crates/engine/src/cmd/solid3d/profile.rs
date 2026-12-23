//! Solids from profiles: EXTRUDE, REVOLVE, SWEEP, LOFT and PRESSPULL. Closed curves (circles,
//! ellipses, closed polylines and splines, closed planar 3D polylines) and regions are the
//! profiles; like AutoCAD with DELOBJ on, the profiles are erased unless `keep` is set.

use std::f64::consts::TAU;

use cadcraft_doc::{Drawing, EntityKind, Handle, Prim};
use cadcraft_geom::{Vec2, Vec3};
use serde_json::Value;

use super::super::express::{Q, SelectAsk, ask, ask_if};
use super::super::{CommandSpec, bad, targets};
use super::{BoolOp, Loop2, Mesh3, Profile, add_solid, flag, frame_for, handle_param, kernel, made, num, p3, polys_of, set_solid, solids_in, text};
use crate::{EngineError, Result, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("extrude", "Extrude", run_extrude)
            .menu(&["Draw", "Modeling", "Extrude"])
            .alias(&["ext"])
            .params("{handles?: closed curves or regions, height, taper?: degrees, path?: handle (then a sweep), keep?: bool}")
            .interactive(|_| SelectAsk::boxed_msg("EXTRUDE", run_extrude, true, "Select objects to extrude", EXTRUDE_ASKS)),
        CommandSpec::new("presspull", "Presspull", run_presspull)
            .menu(&["Draw", "Modeling", "Presspull"])
            .params("{handles?: closed curves or regions, height} — joins the extrusion to the solids it touches (negative: cuts it from them)")
            .interactive(|_| SelectAsk::boxed_msg("PRESSPULL", run_presspull, true, "Select bounded areas (closed curves)", PRESSPULL_ASKS)),
        CommandSpec::new("revolve", "Revolve", run_revolve)
            .menu(&["Draw", "Modeling", "Revolve"])
            .alias(&["rev"])
            .params("{handles?, start: [x,y,z] | \"x\" | \"y\" | \"z\" | \"object\", end?: [x,y,z], axis_obj?: handle of a line, angle?: degrees (360), keep?}")
            .interactive(|_| SelectAsk::boxed_msg("REVOLVE", run_revolve, true, "Select objects to revolve", REVOLVE_ASKS)),
        CommandSpec::new("sweep", "Sweep", run_sweep)
            .menu(&["Draw", "Modeling", "Sweep"])
            .params("{handles?: profiles, path: handle of the path curve, keep?}")
            .interactive(|_| SelectAsk::boxed_msg("SWEEP", run_sweep, true, "Select objects to sweep", SWEEP_ASKS)),
        CommandSpec::new("loft", "Loft", run_loft)
            .menu(&["Draw", "Modeling", "Loft"])
            .params("{handles: cross sections in lofting order (2 or more), keep?}")
            .interactive(|_| SelectAsk::boxed_msg("LOFT", run_loft, true, "Select cross sections in lofting order", &[])),
    ]
}

const EXTRUDE_ASKS: &[super::super::express::Ask] = &[
    ask("height", "Specify height of extrusion", Q::NumKw(&["Path", "Taper angle"]), ""),
    ask_if("height=taper angle", "taper", "Specify angle of taper for extrusion", Q::Num, "0"),
    ask_if("height=taper angle", "height", "Specify height of extrusion", Q::Num, ""),
    ask_if("height=path", "path", "Select extrusion path", Q::Pick, ""),
];
const PRESSPULL_ASKS: &[super::super::express::Ask] = &[ask("height", "Specify extrusion height", Q::Num, "")];
const REVOLVE_ASKS: &[super::super::express::Ask] = &[
    ask("start", "Specify axis start point", Q::P3Kw(&["Object", "X", "Y", "Z"]), "Object"),
    ask_if("start=object", "axis_obj", "Select an object", Q::Pick, ""),
    ask_if("start=", "end", "Specify axis endpoint", Q::P3, ""),
    ask("angle", "Specify angle of revolution", Q::Num, "360"),
];
const SWEEP_ASKS: &[super::super::express::Ask] = &[ask("path", "Select sweep path", Q::Pick, "")];

// ---------------- curves to profiles and paths ----------------

/// A chord tolerance for curves of this size.
fn tol_for(size: f64) -> f64 {
    (size * 2e-3).max(1e-6)
}

/// Points of a full circle, split into four sectors (each its own face when extruded).
fn circle_loop(c: Vec2, r: f64) -> Loop2 {
    let n = super::prims::SEG;
    let pts = (0..n).map(|i| Vec2::polar(c, r, TAU * i as f64 / n as f64)).collect();
    let ent = (0..n).map(|i| (4 * i / n) as i64).collect();
    Loop2 { pts, ent }
}

/// Close a point run into a loop (dropping a repeated end point), one source per segment.
fn closed_loop(mut pts: Vec<Vec2>, ent: Vec<i64>) -> Option<Loop2> {
    let mut ent = ent;
    if pts.len() > 1 && pts[0].dist(*pts.last()?) < 1e-9 * (1.0 + pts[0].x.abs() + pts[0].y.abs()) {
        pts.pop();
        ent.truncate(pts.len());
    }
    let mut out = Loop2::default();
    for (i, p) in pts.iter().enumerate() {
        if out.pts.last().is_some_and(|q: &Vec2| q.dist(*p) < 1e-12) {
            continue;
        }
        out.pts.push(*p);
        out.ent.push(ent.get(i).copied().unwrap_or(0));
    }
    (out.pts.len() >= 3).then_some(out)
}

/// The points of a run of segments, each segment's own id (arcs: one id over their points).
fn segments_loop(segs: &[cadcraft_geom::Segment], tol: f64) -> Option<Loop2> {
    let mut pts = Vec::new();
    let mut ent = Vec::new();
    for (i, sg) in segs.iter().enumerate() {
        let mut q = Vec::new();
        sg.tessellate(tol, &mut q);
        // every point but the segment's last starts a piece of this segment
        for p in q.iter().take(q.len().saturating_sub(1)) {
            pts.push(*p);
            ent.push(i as i64);
        }
    }
    closed_loop(pts, ent)
}

fn area2(pts: &[Vec2]) -> f64 {
    let n = pts.len();
    (0..n).map(|i| pts[i].x * pts[(i + 1) % n].y - pts[(i + 1) % n].x * pts[i].y).sum::<f64>() / 2.0
}

/// Make the loop run counterclockwise (`ccw`) or clockwise.
fn wind(mut l: Loop2, ccw: bool) -> Loop2 {
    if (area2(&l.pts) > 0.0) != ccw {
        l.pts.reverse();
        // segment i ran from pts[i]; reversed, the segment from the new pts[i] is the old one
        // ending there
        let n = l.ent.len();
        let old = l.ent.clone();
        for (i, e) in l.ent.iter_mut().enumerate() {
            *e = old[(2 * n - 2 - i) % n];
        }
    }
    l
}

fn xy_profile(z: f64, outer: Loop2, holes: Vec<Loop2>) -> Profile {
    Profile { origin: Vec3::new(0.0, 0.0, z), x: Vec3::new(1.0, 0.0, 0.0), y: Vec3::new(0.0, 1.0, 0.0), outer: wind(outer, true), holes: holes.into_iter().map(|h| wind(h, false)).collect() }
}

/// The profiles of an entity: one for a closed curve, one per outer loop of a region (with the
/// islands inside it). `None` for objects that aren't closed planar curves.
pub(crate) fn profiles_of(d: &Drawing, h: Handle) -> Option<Vec<Profile>> {
    let e = d.entity(h)?;
    let size = cadcraft_doc::entity_bounds(d, e, 0);
    let tol = tol_for(if size.is_empty() { 1.0 } else { size.width().max(size.height()) });
    match &e.kind {
        EntityKind::Circle(c) => Some(vec![xy_profile(c.center.z, circle_loop(c.center.xy(), c.radius), vec![])]),
        EntityKind::Ellipse(el) => {
            if (el.end - el.start - TAU).abs() > 1e-6 && (el.end - el.start).abs() > 1e-6 {
                return None;
            }
            let mut pts = Vec::new();
            if let Some(Prim::Ellipse(g)) = e.kind.prims().first() {
                let full = cadcraft_geom::Ellipse { start: 0.0, end: TAU, ..*g };
                full.tessellate(tol, &mut pts);
            }
            let n = pts.len();
            let ent = (0..n).map(|i| (4 * i / n.max(1)) as i64).collect();
            Some(vec![xy_profile(el.center.z, closed_loop(pts, ent)?, vec![])])
        }
        EntityKind::LwPolyline(pl) => {
            let poly = cadcraft_geom::Polyline { vertices: pl.vertices.clone(), closed: true };
            let closes = pl.closed || pl.vertices.first().zip(pl.vertices.last()).is_some_and(|(a, b)| a.p.dist(b.p) < 1e-9);
            if !closes {
                return None;
            }
            Some(vec![xy_profile(pl.elevation, segments_loop(&poly.segments(), tol)?, vec![])])
        }
        EntityKind::Spline(sp) => {
            let pts = sp.tessellate(tol);
            let closes = sp.closed || pts.first().zip(pts.last()).is_some_and(|(a, b)| a.dist(*b) < 1e-9);
            if !closes {
                return None;
            }
            let n = pts.len();
            Some(vec![xy_profile(0.0, closed_loop(pts, (0..n).map(|_| 0).collect())?, vec![])])
        }
        EntityKind::Polyline3d(pl) => {
            if pl.points.len() < 3 {
                return None;
            }
            let closes = pl.closed || pl.points.first().zip(pl.points.last()).is_some_and(|(a, b)| (*a - *b).len() < 1e-9);
            if !closes {
                return None;
            }
            planar_profile(&pl.points)
        }
        EntityKind::Region(r) => {
            let loops: Vec<(bool, Loop2)> = r.loops.iter().filter_map(|l| Some((l.outer, segments_loop(&cadcraft_geom::Polyline { vertices: l.vertices.clone(), closed: true }.segments(), tol)?))).collect();
            let inside = |p: Vec2, l: &Loop2| {
                let n = l.pts.len();
                let mut c = false;
                for i in 0..n {
                    let (a, b) = (l.pts[i], l.pts[(i + 1) % n]);
                    if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
                        c = !c;
                    }
                }
                c
            };
            let outers: Vec<&Loop2> = loops.iter().filter(|l| l.0).map(|l| &l.1).collect();
            let out: Vec<Profile> = outers
                .iter()
                .map(|o| {
                    let holes = loops.iter().filter(|l| !l.0 && inside(l.1.pts[0], o)).map(|l| l.1.clone()).collect();
                    xy_profile(0.0, (*o).clone(), holes)
                })
                .collect();
            (!out.is_empty()).then_some(out)
        }
        _ => None,
    }
}

/// A closed planar 3D point loop as a profile in its own plane.
fn planar_profile(pts: &[Vec3]) -> Option<Vec<Profile>> {
    let n = pts.len();
    let mut nrm = Vec3::ZERO;
    for i in 0..n {
        nrm = nrm + pts[i].cross(pts[(i + 1) % n]);
    }
    if nrm.len() < 1e-12 {
        return None;
    }
    let nrm = nrm.normalized();
    let flat = pts.iter().all(|p| (*p - pts[0]).dot(nrm).abs() < 1e-6 * (1.0 + (*p - pts[0]).len()));
    if !flat {
        return None;
    }
    let (x, y) = frame_for(nrm);
    let o = pts[0];
    let loc: Vec<Vec2> = pts.iter().map(|p| Vec2::new((*p - o).dot(x), (*p - o).dot(y))).collect();
    let ent = (0..n as i64).collect();
    Some(vec![Profile { origin: o, x, y, outer: wind(closed_loop(loc, ent)?, true), holes: vec![] }])
}

/// The points of a path curve, in order (closed paths repeat no point).
pub(crate) fn path_of(d: &Drawing, h: Handle) -> Option<(Vec<Vec3>, bool)> {
    let e = d.entity(h)?;
    let size = cadcraft_doc::entity_bounds(d, e, 0);
    let tol = tol_for(if size.is_empty() { 1.0 } else { size.width().max(size.height()) });
    let flat = |pts: Vec<Vec2>, z: f64| pts.into_iter().map(|p| p.to3(z)).collect::<Vec<Vec3>>();
    let (mut pts, closed) = match &e.kind {
        EntityKind::Line(l) => (vec![l.a, l.b], false),
        EntityKind::Polyline3d(p) => (p.points.clone(), p.closed),
        EntityKind::Arc(a) => {
            let mut q = Vec::new();
            cadcraft_geom::Arc::new(a.center.xy(), a.radius, a.start, a.end).tessellate(tol, &mut q);
            (flat(q, a.center.z), false)
        }
        EntityKind::Circle(c) => (flat(circle_loop(c.center.xy(), c.radius).pts, c.center.z), true),
        EntityKind::LwPolyline(pl) => {
            let poly = cadcraft_geom::Polyline { vertices: pl.vertices.clone(), closed: pl.closed };
            let mut q: Vec<Vec2> = Vec::new();
            for sg in poly.segments() {
                let mut r = Vec::new();
                sg.tessellate(tol, &mut r);
                if q.last().is_some_and(|l: &Vec2| r.first().is_some_and(|f| f.dist(*l) < 1e-12)) {
                    r.remove(0);
                }
                q.extend(r);
            }
            if pl.closed && q.len() > 1 && q[0].dist(*q.last()?) < 1e-9 {
                q.pop();
            }
            (flat(q, pl.elevation), pl.closed)
        }
        EntityKind::Spline(sp) => (flat(sp.tessellate(tol), 0.0), sp.closed),
        EntityKind::Helix(hx) => {
            let n = ((hx.turns.abs() * 48.0).ceil() as usize).clamp(8, 20_000);
            let dir = if hx.ccw { 1.0 } else { -1.0 };
            let q = (0..=n)
                .map(|i| {
                    let t = i as f64 / n as f64;
                    let a = hx.start_angle + dir * TAU * hx.turns * t;
                    let r = hx.base_radius + (hx.top_radius - hx.base_radius) * t;
                    Vec3::new(hx.center.x + r * a.cos(), hx.center.y + r * a.sin(), hx.center.z + hx.height * t)
                })
                .collect();
            (q, false)
        }
        _ => return None,
    };
    pts.dedup_by(|a, b| (*a - *b).len() < 1e-12);
    (pts.len() >= 2).then_some((pts, closed))
}

// ---------------- commands ----------------

/// The profiles among the targets with their handles; objects that aren't closed curves are
/// reported, and none at all is an error.
fn target_profiles(cmd: &str, s: &mut Session, p: &Value) -> Result<Vec<(Handle, Vec<Profile>)>> {
    let hs = targets(s, p)?;
    let d = s.doc()?;
    let mut out = Vec::new();
    let mut skipped = 0;
    for h in hs {
        match profiles_of(d, h) {
            Some(pr) => out.push((h, pr)),
            None => skipped += 1,
        }
    }
    if skipped > 0 {
        s.echo(format!("{skipped} object(s) skipped: not a closed planar curve or region."));
    }
    if out.is_empty() {
        return Err(bad(cmd, "select closed curves (circles, closed polylines, ellipses, splines) or regions"));
    }
    Ok(out)
}

/// Add one solid per profile, in the profile object's layer and colour, and erase the profile
/// objects unless `keep`.
fn build(s: &mut Session, p: &Value, items: Vec<(Handle, Vec<Profile>)>, what: &str, make: impl Fn(&Profile) -> std::result::Result<Mesh3, String>) -> Result<Value> {
    let mut made_hs = Vec::new();
    let mut used = Vec::new();
    let mut errors = Vec::new();
    for (h, profiles) in items {
        let like = s.doc()?.entity(h).map(|e| e.common.clone());
        let mut ok = false;
        for pr in &profiles {
            match make(pr) {
                Ok(m) => {
                    made_hs.push(add_solid(s, &m, like.as_ref())?);
                    ok = true;
                }
                Err(e) => errors.push(e),
            }
        }
        if ok {
            used.push(h);
        }
    }
    if made_hs.is_empty() {
        return Err(EngineError::Other(format!("{}: {}", what.to_ascii_uppercase(), errors.first().cloned().unwrap_or_else(|| "nothing was made".into()))));
    }
    if !flag(p, "keep", false) {
        crate::cmd::modify::erase_kept(s, &used)?;
    }
    let mut r = made(s, made_hs, "solid");
    if !errors.is_empty() {
        r["failed"] = Value::from(errors);
    }
    Ok(r)
}

fn run_extrude(s: &mut Session, p: &Value) -> Result<Value> {
    if let Some(path) = handle_param(p, "path") {
        return sweep_along(s, p, path, "extrude");
    }
    let h = num(p, "height").ok_or_else(|| bad("extrude", "`height` (a number) is required"))?;
    if h.abs() < 1e-12 {
        return Err(bad("extrude", "`height` must not be zero"));
    }
    let taper = num(p, "taper").unwrap_or(0.0).to_radians();
    if taper.abs() >= std::f64::consts::FRAC_PI_2 {
        return Err(bad("extrude", "the taper angle must be between -90 and 90 degrees"));
    }
    let k = kernel("extrude")?;
    let items = target_profiles("extrude", s, p)?;
    build(s, p, items, "extrude", |pr| (k.extrude)(pr, h, taper))
}

fn run_revolve(s: &mut Session, p: &Value) -> Result<Value> {
    let (a, b) = match p.get("start") {
        Some(Value::String(t)) => match t.to_ascii_lowercase().as_str() {
            "x" => (Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)),
            "y" => (Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0)),
            "z" => (Vec3::ZERO, Vec3::Z),
            "object" => {
                let h = handle_param(p, "axis_obj").ok_or_else(|| bad("revolve", "`axis_obj` (a line) is required"))?;
                let (pts, _) = path_of(s.doc()?, h).ok_or_else(|| bad("revolve", "the axis object must be a line or polyline"))?;
                (pts[0], *pts.last().unwrap_or(&pts[0]))
            }
            _ => (p3(p, "start").ok_or_else(|| bad("revolve", "`start` must be a point, x, y, z or object"))?, Vec3::ZERO),
        },
        _ => (p3(p, "start").ok_or_else(|| bad("revolve", "`start` (a point) is required"))?, Vec3::ZERO),
    };
    let b = if matches!(p.get("start"), Some(Value::String(t)) if ["x", "y", "z", "object"].contains(&t.to_ascii_lowercase().as_str())) {
        if text(p, "start").is_some_and(|t| t.eq_ignore_ascii_case("object")) { b } else { a + b }
    } else {
        p3(p, "end").ok_or_else(|| bad("revolve", "`end` (the axis endpoint) is required"))?
    };
    if (b - a).len() < 1e-12 {
        return Err(bad("revolve", "the axis points must differ"));
    }
    let ang = num(p, "angle").unwrap_or(360.0).clamp(-360.0, 360.0).to_radians();
    if ang.abs() < 1e-9 {
        return Err(bad("revolve", "the angle must not be zero"));
    }
    let k = kernel("revolve")?;
    let items = target_profiles("revolve", s, p)?;
    build(s, p, items, "revolve", |pr| {
        let (pa, pb) = (pr.to_local(a), pr.to_local(b));
        let d = pb - pa;
        if d.len() < 1e-9 {
            return Err("the axis is perpendicular to the profile".into());
        }
        (k.revolve)(pr, pa, d.normalized(), ang)
    })
}

/// A profile moved to the start of a path, perpendicular to it, centred on it.
fn at_path_start(pr: &Profile, path: &[Vec3]) -> Profile {
    let t = (path[1] - path[0]).normalized();
    let (x, y) = frame_for(t);
    let n = pr.outer.pts.len().max(1) as f64;
    let c = pr.outer.pts.iter().fold(Vec2::ZERO, |a, &q| a + q) * (1.0 / n);
    Profile { origin: path[0] - x * c.x - y * c.y, x, y, outer: pr.outer.clone(), holes: pr.holes.clone() }
}

fn sweep_along(s: &mut Session, p: &Value, path: Handle, cmd: &str) -> Result<Value> {
    let (pts, closed) = path_of(s.doc()?, path).ok_or_else(|| bad(cmd, "the path must be a line, arc, circle, polyline, 3D polyline, spline or helix"))?;
    let k = kernel(cmd)?;
    let mut items = target_profiles(cmd, s, p)?;
    items.retain(|(h, _)| *h != path);
    if items.is_empty() {
        return Err(bad(cmd, "select profiles other than the path"));
    }
    build(s, p, items, cmd, |pr| (k.sweep)(&at_path_start(pr, &pts), &pts, closed))
}

fn run_sweep(s: &mut Session, p: &Value) -> Result<Value> {
    let path = handle_param(p, "path").ok_or_else(|| bad("sweep", "`path` (a handle) is required"))?;
    sweep_along(s, p, path, "sweep")
}

fn run_loft(s: &mut Session, p: &Value) -> Result<Value> {
    let k = kernel("loft")?;
    let items = target_profiles("loft", s, p)?;
    if items.len() < 2 {
        return Err(bad("loft", "select at least two cross sections"));
    }
    let secs: Vec<Profile> = items.iter().filter_map(|(_, pr)| pr.first().cloned()).collect();
    let m = (k.loft)(&secs).map_err(|e| EngineError::Other(format!("LOFT: {e}")))?;
    let like = s.doc()?.entity(items[0].0).map(|e| e.common.clone());
    let h = add_solid(s, &m, like.as_ref())?;
    if !flag(p, "keep", false) {
        let used: Vec<Handle> = items.iter().map(|x| x.0).collect();
        crate::cmd::modify::erase_kept(s, &used)?;
    }
    Ok(made(s, vec![h], "solid"))
}

/// The bounding box of a mesh.
pub(crate) fn mesh_box(m: &Mesh3) -> (Vec3, Vec3) {
    m.verts.iter().fold((Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY), Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY)), |(lo, hi), p| {
        (Vec3::new(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z)), Vec3::new(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z)))
    })
}

pub(crate) fn boxes_touch(a: (Vec3, Vec3), b: (Vec3, Vec3), tol: f64) -> bool {
    a.0.x <= b.1.x + tol && b.0.x <= a.1.x + tol && a.0.y <= b.1.y + tol && b.0.y <= a.1.y + tol && a.0.z <= b.1.z + tol && b.0.z <= a.1.z + tol
}

fn run_presspull(s: &mut Session, p: &Value) -> Result<Value> {
    let h = num(p, "height").ok_or_else(|| bad("presspull", "`height` (a number) is required"))?;
    if h.abs() < 1e-12 {
        return Err(bad("presspull", "`height` must not be zero"));
    }
    let k = kernel("presspull")?;
    let items = target_profiles("presspull", s, p)?;
    let solids: Vec<Handle> = {
        let d = s.doc()?;
        let space = s.space();
        solids_in(d, &d.space(&space).map(|st| st.iter().map(|e| e.handle).collect::<Vec<_>>()).unwrap_or_default())
    };
    let mut touched = Vec::new();
    let mut made_hs = Vec::new();
    let mut used = Vec::new();
    for (src, profiles) in items {
        for pr in &profiles {
            let tool = (k.extrude)(pr, h, 0.0).map_err(|e| EngineError::Other(format!("PRESSPULL: {e}")))?;
            let tb = mesh_box(&tool);
            let tol = 1e-6 * (1.0 + (tb.1 - tb.0).len());
            let tool_polys = polys_of(&super::to_polyface(&tool));
            let mut joined = false;
            for &sh in &solids {
                let m = super::solid_mesh("presspull", s.doc()?, sh)?.clone();
                let sm = super::weld(&polys_of(&m));
                if !boxes_touch(mesh_box(&sm), tb, tol) {
                    continue;
                }
                let op = if h > 0.0 { BoolOp::Union } else { BoolOp::Subtract };
                match (k.boolean)(op, &polys_of(&m), &tool_polys) {
                    Ok(r) if !r.faces.is_empty() => {
                        set_solid(s, sh, &r)?;
                        touched.push(sh);
                        joined = true;
                        if op == BoolOp::Union {
                            break;
                        }
                    }
                    _ => {}
                }
            }
            if !joined {
                let like = s.doc()?.entity(src).map(|e| e.common.clone());
                made_hs.push(add_solid(s, &tool, like.as_ref())?);
            }
        }
        used.push(src);
    }
    if !flag(p, "keep", false) {
        crate::cmd::modify::erase_kept(s, &used)?;
    }
    let mut all = touched.clone();
    all.extend(made_hs.iter().copied());
    s.set_selection(all.clone());
    Ok(serde_json::json!({
        "handles": super::hexes(&all),
        "message": format!("{} solid(s) changed, {} created.", touched.len(), made_hs.len()),
    }))
}
