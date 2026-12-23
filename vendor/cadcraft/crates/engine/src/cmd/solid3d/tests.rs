use cadcraft_doc::{EntityKind, Handle};
use cadcraft_geom::Vec3;
use serde_json::{Value, json};

use super::*;
use crate::Session;

fn h(r: &Value) -> Handle {
    Handle::parse_hex(r["handle"].as_str().or_else(|| r["handles"][0].as_str()).unwrap()).unwrap()
}

fn mesh(s: &Session, h: Handle) -> PolyfaceMesh {
    match &s.doc().unwrap().entity(h).unwrap().kind {
        EntityKind::PolyfaceMesh(m) => m.clone(),
        k => panic!("not a mesh: {k:?}"),
    }
}

fn volume(s: &Session, h: Handle) -> f64 {
    mass_props(&triangles(&mesh(s, h))).volume
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * b.abs().max(1.0)
}

#[test]
fn primitives_are_closed_solids_with_their_volume() {
    let mut s = Session::new();
    let b = h(&s.execute("box", &json!({"corner": [0, 0, 0], "other": [10, 20, 0], "height": 5})).unwrap());
    assert!(is_solid(s.doc().unwrap().entity(b).unwrap()));
    assert!(close(volume(&s, b), 1000.0, 1e-9));
    // a box's 12 edges are drawn, the diagonals of its quads are not there at all
    assert_eq!(visible_edges(&mesh(&s, b)).len(), 12);

    let c = h(&s.execute("cylinder", &json!({"center": [0, 0, 0], "radius": 5, "height": 10})).unwrap());
    let exact = std::f64::consts::PI * 25.0 * 10.0;
    assert!(close(volume(&s, c), exact, 0.01));
    let sp = h(&s.execute("sphere", &json!({"center": [0, 0, 0], "radius": 3})).unwrap());
    assert!(close(volume(&s, sp), 4.0 / 3.0 * std::f64::consts::PI * 27.0, 0.02));
    let t = h(&s.execute("torus", &json!({"center": [0, 0, 0], "radius": 10, "tube": 2})).unwrap());
    assert!(close(volume(&s, t), 2.0 * std::f64::consts::PI.powi(2) * 10.0 * 4.0, 0.02));
    let cone = h(&s.execute("cone", &json!({"center": [0, 0, 0], "radius": 3, "height": 9})).unwrap());
    assert!(close(volume(&s, cone), std::f64::consts::PI * 9.0 * 9.0 / 3.0, 0.02));
    let w = h(&s.execute("wedge", &json!({"corner": [0, 0, 0], "other": [10, 4, 0], "height": 6})).unwrap());
    assert!(close(volume(&s, w), 120.0, 1e-9));
    let py = h(&s.execute("pyramid", &json!({"center": [0, 0, 0], "radius": 2f64.sqrt() * 5.0, "height": 6})).unwrap());
    assert!(close(volume(&s, py), 10.0 * 10.0 * 6.0 / 3.0, 1e-6));
    // a negative height builds downwards, still outward-facing
    let down = h(&s.execute("cylinder", &json!({"center": [0, 0, 0], "radius": 1, "height": -4})).unwrap());
    assert!(volume(&s, down) > 0.0);
    assert!(s.execute("torus", &json!({"center": [0, 0, 0], "radius": 2, "tube": 3})).is_err());
    s.undo().unwrap();
    assert!(s.doc().unwrap().entity(down).is_none());
}

#[test]
fn polyface_round_trip_keeps_the_faces() {
    let m = prims::box_mesh(Vec3::ZERO, 1.0, 2.0, 3.0);
    let pm = to_polyface(&m);
    let polys = polys_of(&pm);
    let tags: std::collections::HashSet<u32> = polys.iter().map(|p| p.tag).collect();
    assert_eq!(tags.len(), 6);
    let c = prims::frustum(Vec3::ZERO, 1.0, 1.0, 1.0, prims::SEG, 0.0, true);
    let polys = polys_of(&to_polyface(&c));
    let tags: std::collections::HashSet<u32> = polys.iter().map(|p| p.tag).collect();
    // two caps and four side sectors
    assert_eq!(tags.len(), 6);
}

#[test]
fn command_line_box_and_cylinder() {
    let mut s = Session::new();
    s.cmdline("box").unwrap();
    s.cmdline("0,0,0").unwrap();
    s.cmdline("10,10").unwrap();
    s.cmdline("3").unwrap();
    assert!(s.running.is_none());
    let b = s.selection()[0];
    assert!(close(volume(&s, b), 300.0, 1e-9));
    // radius by a point, height by a number
    s.cmdline("cylinder").unwrap();
    s.cmdline("0,0,5").unwrap();
    s.cmdline("4,0,5").unwrap();
    s.cmdline("2").unwrap();
    let c = s.selection()[0];
    let m = mesh(&s, c);
    let lo = m.vertices.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
    assert!(close(lo, 5.0, 1e-9));
    assert!(close(volume(&s, c), std::f64::consts::PI * 32.0, 0.01));
    // pyramid with a sides option first
    s.cmdline("pyramid").unwrap();
    s.cmdline("s").unwrap();
    s.cmdline("6").unwrap();
    s.cmdline("0,0,0").unwrap();
    s.cmdline("5").unwrap();
    s.cmdline("5").unwrap();
    assert!(s.running.is_none());
    let p = s.selection()[0];
    // six base corners and the apex
    assert_eq!(mesh(&s, p).vertices.len(), 7);
}

#[test]
fn transforms_move_solids_in_3d() {
    let mut s = Session::new();
    let b = h(&s.execute("box", &json!({"corner": [0, 0, 0], "other": [2, 2, 0], "height": 2})).unwrap());
    let c = h(&s.execute("circle", &json!({"center": [10, 0], "radius": 1})).unwrap());
    s.execute("3dmove", &json!({"handles": [b.hex(), c.hex()], "delta": [1, 0, 5]})).unwrap();
    let m = mesh(&s, b);
    assert!(close(m.vertices.iter().map(|p| p.z).fold(f64::INFINITY, f64::min), 5.0, 1e-9));
    match &s.doc().unwrap().entity(c).unwrap().kind {
        EntityKind::Circle(ci) => {
            assert!(close(ci.center.x, 11.0, 1e-9));
            assert!(close(ci.center.z, 5.0, 1e-9));
        }
        k => panic!("{k:?}"),
    }
    // a tilt about X turns the solid; the circle can't tilt and stays
    let r = s.execute("3drotate", &json!({"handles": [b.hex(), c.hex()], "base": [1, 0, 5], "axis": "x", "angle": 90})).unwrap();
    assert_eq!(r["skipped"], 1);
    let m = mesh(&s, b);
    let ys: Vec<f64> = m.vertices.iter().map(|p| p.y).collect();
    // (y, z - 5) turns to (-(z - 5), y): the box now spans y -2..0
    assert!(ys.iter().any(|y| close(*y, -2.0, 1e-9)) && ys.iter().all(|y| *y > -2.0 - 1e-9 && *y < 1e-9));
    assert!(close(volume(&s, b), 8.0, 1e-9));
    // a mirror keeps the solid outward-facing
    let r = s.execute("mirror3d", &json!({"handles": [b.hex()], "plane": "xy", "origin": [0, 0, 0]})).unwrap();
    let copy = h(&r);
    assert!(close(volume(&s, copy), 8.0, 1e-9));
    s.execute("3dscale", &json!({"handles": [copy.hex()], "base": [0, 0, 0], "factor": 2})).unwrap();
    assert!(close(volume(&s, copy), 64.0, 1e-9));
    let r = s.execute("3darray", &json!({"handles": [b.hex()], "type": "rectangular", "rows": 2, "columns": 3, "levels": 2, "row_dist": 5, "col_dist": 5, "level_dist": 5})).unwrap();
    assert_eq!(r["handles"].as_array().unwrap().len(), 11);
    let r = s.execute("3darray", &json!({"handles": [b.hex()], "type": "polar", "count": 4, "center": [0, 0, 0], "axis_to": [0, 0, 1]})).unwrap();
    assert_eq!(r["handles"].as_array().unwrap().len(), 3);
}

#[test]
fn massprop_section_xedges_stl_and_convtosolid() {
    let mut s = Session::new();
    let b = h(&s.execute("box", &json!({"corner": [0, 0, 0], "other": [10, 4, 0], "height": 2})).unwrap());
    let r = s.execute("massprop", &json!({"handles": [b.hex()]})).unwrap();
    assert!(close(r["volume"].as_f64().unwrap(), 80.0, 1e-9));
    assert!(close(r["centroid"][0].as_f64().unwrap(), 5.0, 1e-9));
    assert!(close(r["area"].as_f64().unwrap(), 2.0 * (40.0 + 20.0 + 8.0), 1e-9));
    // Izz of a box about its centroid: m (a² + b²) / 12
    assert!(close(r["inertia"][2][2].as_f64().unwrap(), 80.0 * (100.0 + 16.0) / 12.0, 1e-6));
    assert!(r["message"].as_str().unwrap().contains("Volume"));

    let r = s.execute("section", &json!({"handles": [b.hex()], "plane": "xy", "origin": [0, 0, 1]})).unwrap();
    let lp = h(&r);
    match &s.doc().unwrap().entity(lp).unwrap().kind {
        EntityKind::Polyline3d(p) => {
            assert!(p.closed);
            assert!(p.points.iter().all(|q| close(q.z, 1.0, 1e-9)));
        }
        k => panic!("{k:?}"),
    }
    let r = s.execute("xedges", &json!({"handles": [b.hex()]})).unwrap();
    assert_eq!(r["handles"].as_array().unwrap().len(), 12);

    let r = s.execute("stlout", &json!({"handles": [b.hex()]})).unwrap();
    assert_eq!(r["triangles"], 12);
    assert!(r["text"].as_str().unwrap().starts_with("solid "));

    // a plain closed mesh becomes a solid; an open one doesn't
    let m = to_polyface(&prims::box_mesh(Vec3::new(20.0, 0.0, 0.0), 1.0, 1.0, 1.0));
    let plain = s.add_entity(EntityKind::PolyfaceMesh(m.clone())).unwrap();
    s.execute("convtosolid", &json!({"handles": [plain.hex()]})).unwrap();
    assert!(is_solid(s.doc().unwrap().entity(plain).unwrap()));
    let mut open = m;
    open.faces.pop();
    let o = s.add_entity(EntityKind::PolyfaceMesh(open)).unwrap();
    assert!(s.execute("convtosolid", &json!({"handles": [o.hex()]})).is_err());
}

#[test]
fn kernel_commands_say_when_there_is_no_kernel() {
    // the engine's own tests run without SolidWork's kernel
    if KERNEL.get().is_some() {
        return;
    }
    let mut s = Session::new();
    let c = s.execute("circle", &json!({"center": [0, 0], "radius": 5})).unwrap();
    let e = s.execute("extrude", &json!({"handles": [c["handle"].clone()], "height": 3})).unwrap_err();
    assert!(e.to_string().contains("no solid kernel"));
    let a = h(&s.execute("box", &json!({"corner": [0, 0, 0], "other": [1, 1, 1]})).unwrap());
    let b = h(&s.execute("box", &json!({"corner": [0, 0, 0], "other": [2, 2, 2]})).unwrap());
    assert!(s.execute("union", &json!({"handles": [a.hex(), b.hex()]})).is_err());
}

#[test]
fn profiles_from_curves() {
    let mut s = Session::new();
    let r = s.execute("rectang", &json!({"p1": [0, 0], "p2": [10, 5]})).unwrap();
    let rh = Handle::parse_hex(r["handle"].as_str().or_else(|| r["handles"][0].as_str()).unwrap()).unwrap();
    let pr = profile::profiles_of(s.doc().unwrap(), rh).unwrap();
    assert_eq!(pr.len(), 1);
    assert_eq!(pr[0].outer.pts.len(), 4);
    // counterclockwise outer loop
    let a: f64 = (0..4).map(|i| pr[0].outer.pts[i].x * pr[0].outer.pts[(i + 1) % 4].y - pr[0].outer.pts[(i + 1) % 4].x * pr[0].outer.pts[i].y).sum();
    assert!(a > 0.0);
    // four different sides
    let ids: std::collections::HashSet<i64> = pr[0].outer.ent.iter().copied().collect();
    assert_eq!(ids.len(), 4);
    let l = s.execute("line", &json!({"points": [[0, 0], [5, 5]]})).unwrap();
    let lh = Handle::parse_hex(l["handle"].as_str().or_else(|| l["handles"][0].as_str()).unwrap()).unwrap();
    assert!(profile::profiles_of(s.doc().unwrap(), lh).is_none());
    assert!(profile::path_of(s.doc().unwrap(), lh).is_some());
}
