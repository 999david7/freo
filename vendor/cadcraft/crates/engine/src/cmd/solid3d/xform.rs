//! 3D transforms: 3DMOVE, 3DROTATE, ROTATE3D, 3DSCALE, MIRROR3D and 3DARRAY.
//!
//! Solids, meshes, 3D faces, 3D polylines, lines and points move freely in 3D. Other objects
//! lie in a plane parallel to XY: they follow every transform that keeps that plane level
//! (moves, rotations about Z, mirrors in vertical planes, uniform scales) and are left where
//! they are, with a note, by one that would tilt them.

use std::f64::consts::TAU;

use cadcraft_doc::{Entity, EntityKind, Handle};
use cadcraft_geom::{Mat3, Mat4, Vec3};
use serde_json::{Value, json};

use super::super::express::{Q, SelectAsk, ask, ask_if};
use super::super::{CommandSpec, bad, targets};
use super::{flag, hexes, num, p3, point3_value, text};
use crate::{Result, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("3dmove", "3D Move", run_3dmove)
            .menu(&["Modify", "3D Operations", "3D Move"])
            .alias(&["3m"])
            .params("{handles?, base: [x,y,z], to: [x,y,z]} | {handles?, delta: [dx,dy,dz]}")
            .interactive(|_| SelectAsk::boxed("3DMOVE", run_3dmove, true, MOVE_ASKS)),
        CommandSpec::new("3drotate", "3D Rotate", run_3drotate)
            .menu(&["Modify", "3D Operations", "3D Rotate"])
            .alias(&["3r"])
            .params("{handles?, base: [x,y,z], axis: x|y|z, angle: degrees}")
            .interactive(|_| SelectAsk::boxed("3DROTATE", run_3drotate, true, ROTATE_ASKS)),
        CommandSpec::new("rotate3d", "Rotate 3D", run_rotate3d)
            .menu(&["Modify", "3D Operations", "Rotate 3D"])
            .params("{handles?, p1: [x,y,z] | xaxis|yaxis|zaxis, p2?: [x,y,z] (second axis point, or the point the X/Y/Z axis runs through), angle: degrees}")
            .interactive(|_| SelectAsk::boxed("ROTATE3D", run_rotate3d, true, ROTATE3D_ASKS)),
        CommandSpec::new("3dscale", "3D Scale", run_3dscale)
            .menu(&["Modify", "3D Operations", "3D Scale"])
            .params("{handles?, base: [x,y,z], factor}")
            .interactive(|_| SelectAsk::boxed("3DSCALE", run_3dscale, true, SCALE_ASKS)),
        CommandSpec::new("mirror3d", "Mirror 3D", run_mirror3d)
            .menu(&["Modify", "3D Operations", "Mirror 3D"])
            .params("{handles?, plane: [x,y,z] (first of three points) | xy|yz|zx, p2?, p3?, origin?: point on an xy/yz/zx plane, erase?: bool}")
            .interactive(|_| SelectAsk::boxed("MIRROR3D", run_mirror3d, true, MIRROR_ASKS)),
        CommandSpec::new("3darray", "3D Array", run_3darray)
            .menu(&["Modify", "3D Operations", "3D Array"])
            .alias(&["3a"])
            .params("{handles?, type: rectangular|polar; rows, columns, levels, row_dist, col_dist, level_dist | count, angle (360), rotate (true), center: [x,y,z], axis_to: [x,y,z]}")
            .interactive(|_| SelectAsk::boxed("3DARRAY", run_3darray, true, ARRAY_ASKS)),
    ]
}

const MOVE_ASKS: &[super::super::express::Ask] = &[ask("base", "Specify base point", Q::P3, ""), ask("to", "Specify second point", Q::P3, "")];
const ROTATE_ASKS: &[super::super::express::Ask] = &[
    ask("base", "Specify base point", Q::P3, ""),
    ask("axis", "Pick a rotation axis", Q::Kw(&["X", "Y", "Z"]), "Z"),
    ask("angle", "Specify angle start point or type an angle", Q::Num, ""),
];
const ROTATE3D_ASKS: &[super::super::express::Ask] = &[
    ask("p1", "Specify first point on axis", Q::P3Kw(&["Xaxis", "Yaxis", "Zaxis"]), "Zaxis"),
    ask_if("p1=", "p2", "Specify second point on axis", Q::P3, ""),
    ask_if("p1!=", "p2", "Specify a point on the axis", Q::P3, "0,0,0"),
    ask("angle", "Specify rotation angle", Q::Num, ""),
];
const SCALE_ASKS: &[super::super::express::Ask] = &[ask("base", "Specify base point", Q::P3, ""), ask("factor", "Specify scale factor", Q::Num, "")];
const MIRROR_ASKS: &[super::super::express::Ask] = &[
    ask("plane", "Specify first point of mirror plane (3 points)", Q::P3Kw(&["XY", "YZ", "ZX"]), "ZX"),
    ask_if("plane=", "p2", "Specify second point on mirror plane", Q::P3, ""),
    ask_if("plane=", "p3", "Specify third point on mirror plane", Q::P3, ""),
    ask_if("plane!=", "origin", "Specify point on plane", Q::P3, "0,0,0"),
    ask("erase", "Delete source objects?", Q::Kw(&["Yes", "No"]), "No"),
];
const ARRAY_ASKS: &[super::super::express::Ask] = &[
    ask("type", "Enter the type of array", Q::Kw(&["Rectangular", "Polar"]), "Rectangular"),
    ask_if("type=rectangular", "rows", "Enter the number of rows (---)", Q::Num, "1"),
    ask_if("type=rectangular", "columns", "Enter the number of columns (|||)", Q::Num, "1"),
    ask_if("type=rectangular", "levels", "Enter the number of levels (...)", Q::Num, "1"),
    ask_if("type=rectangular", "row_dist", "Specify the distance between rows (---)", Q::Num, "0"),
    ask_if("type=rectangular", "col_dist", "Specify the distance between columns (|||)", Q::Num, "0"),
    ask_if("type=rectangular", "level_dist", "Specify the distance between levels (...)", Q::Num, "0"),
    ask_if("type=polar", "count", "Enter the number of items in the array", Q::Num, ""),
    ask_if("type=polar", "angle", "Specify the angle to fill (+=ccw, -=cw)", Q::Num, "360"),
    ask_if("type=polar", "rotate", "Rotate arrayed objects?", Q::Kw(&["Yes", "No"]), "Yes"),
    ask_if("type=polar", "center", "Specify center point of array", Q::P3, ""),
    ask_if("type=polar", "axis_to", "Specify second point on axis of rotation", Q::P3, ""),
];

// ---------------- matrices ----------------

pub fn translate(d: Vec3) -> Mat4 {
    Mat4 { m: [[1.0, 0.0, 0.0, d.x], [0.0, 1.0, 0.0, d.y], [0.0, 0.0, 1.0, d.z], [0.0, 0.0, 0.0, 1.0]] }
}

/// Rotation by `a` radians about the axis through `p` along `u` (right-handed).
pub fn rotation(p: Vec3, u: Vec3, a: f64) -> Mat4 {
    let u = u.normalized();
    let (c, s) = (a.cos(), a.sin());
    let t = 1.0 - c;
    let r = [
        [t * u.x * u.x + c, t * u.x * u.y - s * u.z, t * u.x * u.z + s * u.y],
        [t * u.x * u.y + s * u.z, t * u.y * u.y + c, t * u.y * u.z - s * u.x],
        [t * u.x * u.z - s * u.y, t * u.y * u.z + s * u.x, t * u.z * u.z + c],
    ];
    let lin = Mat4 { m: [[r[0][0], r[0][1], r[0][2], 0.0], [r[1][0], r[1][1], r[1][2], 0.0], [r[2][0], r[2][1], r[2][2], 0.0], [0.0, 0.0, 0.0, 1.0]] };
    translate(p).mul(&lin).mul(&translate(-p))
}

pub fn scaling(p: Vec3, f: f64) -> Mat4 {
    let s = Mat4 { m: [[f, 0.0, 0.0, 0.0], [0.0, f, 0.0, 0.0], [0.0, 0.0, f, 0.0], [0.0, 0.0, 0.0, 1.0]] };
    translate(p).mul(&s).mul(&translate(-p))
}

/// Mirror in the plane through `o` with normal `n`.
pub fn mirror(o: Vec3, n: Vec3) -> Mat4 {
    let n = n.normalized();
    let r = |i: usize, j: usize| {
        let (a, b) = ([n.x, n.y, n.z][i], [n.x, n.y, n.z][j]);
        if i == j { 1.0 - 2.0 * a * b } else { -2.0 * a * b }
    };
    let lin = Mat4 { m: [[r(0, 0), r(0, 1), r(0, 2), 0.0], [r(1, 0), r(1, 1), r(1, 2), 0.0], [r(2, 0), r(2, 1), r(2, 2), 0.0], [0.0, 0.0, 0.0, 1.0]] };
    translate(o).mul(&lin).mul(&translate(-o))
}

/// The XY part of a transform that keeps planes parallel to XY level, with its Z shift and
/// Z scale; `None` for one that tilts them.
fn level(m: &Mat4) -> Option<(Mat3, f64, f64)> {
    let a = &m.m;
    let tol = 1e-9;
    if a[0][2].abs() > tol || a[1][2].abs() > tol || a[2][0].abs() > tol || a[2][1].abs() > tol {
        return None;
    }
    Some((Mat3 { a: a[0][0], b: a[1][0], c: a[0][1], d: a[1][1], e: a[0][3], f: a[1][3] }, a[2][3], a[2][2]))
}

/// Whether an object takes any 3D transform exactly.
fn free_3d(k: &EntityKind) -> bool {
    matches!(k, EntityKind::PolyfaceMesh(_) | EntityKind::Face3d(_) | EntityKind::Polyline3d(_) | EntityKind::Line(_) | EntityKind::Point(_))
}

/// Apply a 3D transform to the points of an object that takes it exactly.
fn apply_free(k: &mut EntityKind, m: &Mat4) {
    let mirrored = det3(m) < 0.0;
    match k {
        EntityKind::PolyfaceMesh(pm) => {
            pm.vertices.iter_mut().for_each(|p| *p = m.apply(*p));
            if mirrored {
                // keep the faces wound outward (and each edge flag with its edge)
                for f in &mut pm.faces {
                    let n = f.iter().take_while(|&&i| i != 0).count();
                    f[..n].reverse();
                    let signs: Vec<bool> = f[..n].iter().map(|&i| i < 0).collect();
                    for k in 0..n {
                        f[k] = if signs[(k + 1) % n] { -f[k].abs() } else { f[k].abs() };
                    }
                }
            }
        }
        EntityKind::Face3d(f) => f.corners.iter_mut().for_each(|p| *p = m.apply(*p)),
        EntityKind::Polyline3d(pl) => pl.points.iter_mut().for_each(|p| *p = m.apply(*p)),
        EntityKind::Line(l) => {
            l.a = m.apply(l.a);
            l.b = m.apply(l.b);
        }
        EntityKind::Point(pt) => pt.p = m.apply(pt.p),
        _ => {}
    }
}

fn det3(m: &Mat4) -> f64 {
    let a = &m.m;
    a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1]) - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0]) + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0])
}

/// Shift a planar object's heights by `dz` (after scaling them about 0 by `fz`).
fn shift_z(e: &mut Entity, dz: f64, fz: f64) {
    if fz != 1.0 {
        e.kind.scale_heights(0.0, fz);
    }
    if dz != 0.0 {
        // scale_heights about base b by f moves z to b + (z - b) f: doubling about 0 and halving
        // about 2 dz moves every height by dz
        e.kind.scale_heights(0.0, 2.0);
        e.kind.scale_heights(2.0 * dz, 0.5);
    }
}

/// Transform objects (or copies of them) in 3D. Returns the objects moved (or made) and how many
/// were left because the transform would tilt them out of their plane.
pub(crate) fn transform3(s: &mut Session, hs: &[Handle], m: &Mat4, copy: bool) -> Result<(Vec<Handle>, usize)> {
    let lev = level(m);
    let mut out = Vec::new();
    let mut skipped = 0;
    for &h in hs {
        let Some(e) = s.doc()?.entity(h).map(|e| (**e).clone()) else { continue };
        if let Some(l) = s.doc()?.layer(&e.common.layer)
            && l.locked
        {
            continue;
        }
        if free_3d(&e.kind) {
            let mut k = e.kind.clone();
            apply_free(&mut k, m);
            if copy {
                let space = s.doc()?.space_of(h).unwrap_or_else(|| s.space());
                let nh = s.doc_mut()?.add(&space, e.common.clone(), k)?;
                out.push(nh);
            } else {
                s.doc_mut()?.modify_entity(h, |x| x.kind = k)?;
                out.push(h);
            }
            continue;
        }
        let Some((m2, dz, fz)) = lev else {
            skipped += 1;
            continue;
        };
        let moved = crate::cmd::modify::transform_entities(s, &[h], &m2, copy)?;
        for nh in &moved {
            s.doc_mut()?.modify_entity(*nh, |x| shift_z(x, dz, fz))?;
        }
        out.extend(moved);
    }
    Ok((out, skipped))
}

fn finish(s: &mut Session, hs: Vec<Handle>, skipped: usize, verb: &str) -> Value {
    s.set_selection(hs.clone());
    let mut msg = format!("{} object(s) {verb}.", hs.len());
    if skipped > 0 {
        msg.push_str(&format!(" {skipped} planar object(s) left in place: this transform would tilt them out of their plane."));
    }
    json!({ "handles": hexes(&hs), "skipped": skipped, "message": msg })
}

fn objects(cmd: &str, s: &Session, p: &Value) -> Result<Vec<Handle>> {
    let hs = targets(s, p)?;
    if hs.is_empty() {
        return Err(bad(cmd, "select objects first (or pass `handles`)"));
    }
    Ok(hs)
}

fn need_p(cmd: &str, p: &Value, k: &str) -> Result<Vec3> {
    p3(p, k).ok_or_else(|| bad(cmd, format!("`{k}` (a point [x,y,z]) is required")))
}

fn need_n(cmd: &str, p: &Value, k: &str) -> Result<f64> {
    num(p, k).ok_or_else(|| bad(cmd, format!("`{k}` (a number) is required")))
}

fn run_3dmove(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = objects("3dmove", s, p)?;
    let d = match p.get("delta").and_then(point3_value) {
        Some(d) => d,
        None => need_p("3dmove", p, "to")? - need_p("3dmove", p, "base")?,
    };
    let (out, skipped) = transform3(s, &hs, &translate(d), false)?;
    Ok(finish(s, out, skipped, "moved"))
}

fn axis_of(t: &str) -> Option<Vec3> {
    match t.to_ascii_lowercase().trim_end_matches("axis") {
        "x" => Some(Vec3::new(1.0, 0.0, 0.0)),
        "y" => Some(Vec3::new(0.0, 1.0, 0.0)),
        "z" => Some(Vec3::Z),
        _ => None,
    }
}

fn run_3drotate(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = objects("3drotate", s, p)?;
    let base = need_p("3drotate", p, "base")?;
    let u = text(p, "axis").map_or(Some(Vec3::Z), axis_of).ok_or_else(|| bad("3drotate", "`axis` must be x, y or z"))?;
    let a = need_n("3drotate", p, "angle")?.to_radians();
    let (out, skipped) = transform3(s, &hs, &rotation(base, u, a), false)?;
    Ok(finish(s, out, skipped, "rotated"))
}

fn run_rotate3d(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = objects("rotate3d", s, p)?;
    let (o, u) = match text(p, "p1").and_then(axis_of) {
        Some(u) => (p3(p, "p2").unwrap_or(Vec3::ZERO), u),
        None => {
            let a = need_p("rotate3d", p, "p1")?;
            let b = need_p("rotate3d", p, "p2")?;
            if (b - a).len() < 1e-12 {
                return Err(bad("rotate3d", "the axis points must differ"));
            }
            (a, b - a)
        }
    };
    let ang = need_n("rotate3d", p, "angle")?.to_radians();
    let (out, skipped) = transform3(s, &hs, &rotation(o, u, ang), false)?;
    Ok(finish(s, out, skipped, "rotated"))
}

fn run_3dscale(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = objects("3dscale", s, p)?;
    let base = need_p("3dscale", p, "base")?;
    let f = need_n("3dscale", p, "factor")?;
    if f <= 0.0 {
        return Err(bad("3dscale", "`factor` must be positive"));
    }
    let (out, skipped) = transform3(s, &hs, &scaling(base, f), false)?;
    Ok(finish(s, out, skipped, "scaled"))
}

fn run_mirror3d(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = objects("mirror3d", s, p)?;
    let (o, n) = match p.get("plane") {
        Some(Value::String(t)) if ["xy", "yz", "zx"].contains(&t.to_ascii_lowercase().as_str()) => {
            let n = match t.to_ascii_lowercase().as_str() {
                "xy" => Vec3::Z,
                "yz" => Vec3::new(1.0, 0.0, 0.0),
                _ => Vec3::new(0.0, 1.0, 0.0),
            };
            (p3(p, "origin").unwrap_or(Vec3::ZERO), n)
        }
        _ => {
            let a = need_p("mirror3d", p, "plane")?;
            let b = need_p("mirror3d", p, "p2")?;
            let c = need_p("mirror3d", p, "p3")?;
            let n = (b - a).cross(c - a);
            if n.len() < 1e-12 {
                return Err(bad("mirror3d", "the three points must not lie on one line"));
            }
            (a, n)
        }
    };
    let erase = flag(p, "erase", false);
    let (out, skipped) = transform3(s, &hs, &mirror(o, n), !erase)?;
    Ok(finish(s, out, skipped, if erase { "mirrored" } else { "mirrored (copies)" }))
}

fn run_3darray(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = objects("3darray", s, p)?;
    let polar = text(p, "type").is_some_and(|t| t.to_ascii_lowercase().starts_with('p'));
    let mut made = Vec::new();
    let mut skipped = 0;
    if polar {
        let n = need_n("3darray", p, "count")?.round();
        if !(2.0..=10_000.0).contains(&n) {
            return Err(bad("3darray", "`count` must be 2 to 10000"));
        }
        let n = n as usize;
        let fill = num(p, "angle").unwrap_or(360.0).to_radians();
        let c = need_p("3darray", p, "center")?;
        let to = p3(p, "axis_to").unwrap_or(c + Vec3::Z);
        if (to - c).len() < 1e-12 {
            return Err(bad("3darray", "the axis points must differ"));
        }
        let full = (fill.abs() - TAU).abs() < 1e-9;
        let step = if full { fill / n as f64 } else { fill / (n - 1) as f64 };
        let rotate = flag(p, "rotate", true);
        for i in 1..n {
            let a = step * i as f64;
            let m = if rotate {
                rotation(c, to - c, a)
            } else {
                // move each copy along the circle without turning it: by its centre's offset
                let ctr = centre(s, &hs)?;
                translate(rotation(c, to - c, a).apply(ctr) - ctr)
            };
            let (o, sk) = transform3(s, &hs, &m, true)?;
            made.extend(o);
            skipped = skipped.max(sk);
        }
    } else {
        let cnt = |k: &str| num(p, k).unwrap_or(1.0).round().clamp(1.0, 10_000.0) as usize;
        let (rows, cols, levels) = (cnt("rows"), cnt("columns"), cnt("levels"));
        if rows * cols * levels > 100_000 {
            return Err(bad("3darray", "too many copies (at most 100000)"));
        }
        let (dr, dc, dl) = (num(p, "row_dist").unwrap_or(0.0), num(p, "col_dist").unwrap_or(0.0), num(p, "level_dist").unwrap_or(0.0));
        for l in 0..levels {
            for r in 0..rows {
                for c in 0..cols {
                    if l == 0 && r == 0 && c == 0 {
                        continue;
                    }
                    let d = Vec3::new(dc * c as f64, dr * r as f64, dl * l as f64);
                    let (o, sk) = transform3(s, &hs, &translate(d), true)?;
                    made.extend(o);
                    skipped = skipped.max(sk);
                }
            }
        }
    }
    Ok(finish(s, made, skipped, "created"))
}

/// The centre of the objects' bounds (at Z 0 for planar ones, the mean Z of 3D ones).
fn centre(s: &Session, hs: &[Handle]) -> Result<Vec3> {
    let d = s.doc()?;
    let mut b = cadcraft_geom::Bounds2::EMPTY;
    for h in hs {
        if let Some(e) = d.entity(*h) {
            b = b.union(&cadcraft_doc::entity_bounds(d, e, 0));
        }
    }
    let c = if b.is_empty() { cadcraft_geom::Vec2::ZERO } else { (b.min + b.max) * 0.5 };
    Ok(c.to3(0.0))
}
