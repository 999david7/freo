//! 2D-Konstruktion in 3D: AutoCAD's solid modelling commands on SolidWork's kernel —
//! extrude, revolve, sweep, loft, presspull, booleans, slice, edge fillets and chamfers,
//! interference, flatshot, and solids surviving a DXF round trip.

use freo::draft::doc::{EntityKind, Handle};
use freo::draft::engine::cmd::solid3d::{is_solid, mass_props, triangles};
use freo::draft::{self, Session};
use serde_json::{Value, json};
use std::f64::consts::PI;

fn session() -> Session {
    draft::install_io();
    draft::new_session()
}

fn h(r: &Value) -> String {
    r["handle"].as_str().or_else(|| r["handles"][0].as_str()).expect("a handle").to_string()
}

fn handle(t: &str) -> Handle {
    Handle::parse_hex(t).unwrap()
}

fn volume(s: &Session, t: &str) -> f64 {
    match &s.doc().unwrap().entity(handle(t)).expect("entity").kind {
        EntityKind::PolyfaceMesh(m) => mass_props(&triangles(m)).volume,
        k => panic!("not a solid: {k:?}"),
    }
}

fn solids(s: &Session) -> usize {
    s.doc().unwrap().model.iter().filter(|e| is_solid(e)).count()
}

fn near(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * b.abs().max(1.0)
}

fn exec(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"))
}

#[test]
fn extrude_revolve_sweep_loft() {
    let mut s = session();
    let c = h(&exec(&mut s, "circle", json!({"center": [0, 0], "radius": 5})));
    let r = exec(&mut s, "extrude", json!({"handles": [c], "height": 10}));
    let e = h(&r);
    assert!(near(volume(&s, &e), PI * 25.0 * 10.0, 0.01), "{}", volume(&s, &e));
    // the profile is gone (DELOBJ), the solid is there
    assert!(s.doc().unwrap().entity(handle(&c)).is_none());
    // a downward extrusion is a proper solid too
    let c2 = h(&exec(&mut s, "circle", json!({"center": [30, 0], "radius": 2})));
    let d = h(&exec(&mut s, "extrude", json!({"handles": [c2], "height": -4, "keep": true})));
    assert!(near(volume(&s, &d), PI * 4.0 * 4.0, 0.01));
    assert!(s.doc().unwrap().entity(handle(&c2)).is_some());

    // a rectangle 2..4 × 0..3 turned about the Y axis: a ring
    let rect = h(&exec(&mut s, "rectang", json!({"p1": [2, 0], "p2": [4, 3]})));
    let ring = h(&exec(&mut s, "revolve", json!({"handles": [rect], "start": "y", "angle": 360})));
    assert!(near(volume(&s, &ring), PI * (16.0 - 4.0) * 3.0, 0.02), "{}", volume(&s, &ring));

    // a circle swept along a line of length 20
    let prof = h(&exec(&mut s, "circle", json!({"center": [100, 0], "radius": 1})));
    let path = h(&exec(&mut s, "line", json!({"points": [[0, 50], [20, 50]]})));
    let sw = h(&exec(&mut s, "sweep", json!({"handles": [prof], "path": path})));
    assert!(near(volume(&s, &sw), PI * 20.0, 0.02), "{}", volume(&s, &sw));

    // loft from a square to a square of the same size 10 above: a box
    let a = h(&exec(&mut s, "rectang", json!({"p1": [200, 0], "p2": [210, 10]})));
    let b = h(&exec(&mut s, "rectang", json!({"p1": [200, 0], "p2": [210, 10]})));
    exec(&mut s, "3dmove", json!({"handles": [b], "delta": [0, 0, 10]}));
    let lo = h(&exec(&mut s, "loft", json!({"handles": [a, b]})));
    assert!(near(volume(&s, &lo), 1000.0, 0.03), "{}", volume(&s, &lo));
}

#[test]
fn booleans_slice_and_interference() {
    let mut s = session();
    let a = h(&exec(&mut s, "box", json!({"corner": [0, 0, 0], "other": [10, 10, 10]})));
    let b = h(&exec(&mut s, "box", json!({"corner": [5, 5, 5], "other": [15, 15, 15]})));
    let r = exec(&mut s, "interfere", json!({"handles": [a, b]}));
    assert!(near(r["volume"].as_f64().unwrap(), 125.0, 1e-6));
    exec(&mut s, "union", json!({"handles": [a, b]}));
    assert_eq!(solids(&s), 1);
    assert!(near(volume(&s, &a), 2000.0 - 125.0, 1e-6));
    // undo brings both back
    s.undo().unwrap();
    assert_eq!(solids(&s), 2);

    let cyl = h(&exec(&mut s, "cylinder", json!({"center": [5, 5, -1], "radius": 2, "height": 12})));
    exec(&mut s, "subtract", json!({"from": [a], "remove": [cyl]}));
    assert!(s.doc().unwrap().entity(handle(&cyl)).is_none());
    let hole = PI * 4.0 * 10.0;
    assert!(near(volume(&s, &a), 1000.0 - hole, 0.01), "{}", volume(&s, &a));

    exec(&mut s, "intersect", json!({"handles": [a, b]}));
    assert!(volume(&s, &a) > 0.0 && volume(&s, &a) < 125.0);

    let c = h(&exec(&mut s, "box", json!({"corner": [50, 0, 0], "other": [60, 10, 10]})));
    let r = exec(&mut s, "slice", json!({"handles": [c], "plane": "yz", "origin": [54, 0, 0], "side": "both"}));
    let parts: Vec<String> = r["handles"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
    assert_eq!(parts.len(), 2);
    let vs: Vec<f64> = parts.iter().map(|p| volume(&s, p)).collect();
    assert!(near(vs[0] + vs[1], 1000.0, 1e-6));
    assert!(vs.iter().any(|v| near(*v, 600.0, 1e-6)), "{vs:?}");
    // keep one side only
    let d = h(&exec(&mut s, "box", json!({"corner": [80, 0, 0], "other": [90, 10, 10]})));
    exec(&mut s, "slice", json!({"handles": [d], "plane": "xy", "origin": [0, 0, 3], "side": [85, 5, 0]}));
    assert!(near(volume(&s, &d), 300.0, 1e-6));
}

#[test]
fn fillet_and_chamfer_edges() {
    let mut s = session();
    let b = h(&exec(&mut s, "box", json!({"corner": [0, 0, 0], "other": [20, 10, 10]})));
    // the top front edge along X (y = 0, z = 10)
    exec(&mut s, "filletedge", json!({"handle": b, "radius": 2, "edges": [[10, 0, 10]]}));
    let lost = (1.0 - PI / 4.0) * 4.0 * 20.0;
    assert!(near(volume(&s, &b), 2000.0 - lost, 0.01), "{}", volume(&s, &b));
    let c = h(&exec(&mut s, "box", json!({"corner": [40, 0, 0], "other": [60, 10, 10]})));
    // picked in plan view: the top back edge seen from above (y = 10)
    exec(&mut s, "chamferedge", json!({"handle": c, "distance": 1, "edges": [[50, 10]]}));
    assert!(near(volume(&s, &c), 2000.0 - 0.5 * 20.0, 0.01), "{}", volume(&s, &c));
}

#[test]
fn presspull_joins_and_cuts() {
    let mut s = session();
    let b = h(&exec(&mut s, "box", json!({"corner": [0, 0, 0], "other": [10, 10, 5]})));
    // a circle on the top face pulled up joins the box
    let c = h(&exec(&mut s, "circle", json!({"center": [5, 5], "radius": 2})));
    exec(&mut s, "3dmove", json!({"handles": [c], "delta": [0, 0, 5]}));
    exec(&mut s, "presspull", json!({"handles": [c], "height": 3}));
    assert_eq!(solids(&s), 1);
    assert!(near(volume(&s, &b), 500.0 + PI * 4.0 * 3.0, 0.01), "{}", volume(&s, &b));
    // pushed down it cuts a pocket
    let c2 = h(&exec(&mut s, "circle", json!({"center": [2, 2], "radius": 1})));
    exec(&mut s, "3dmove", json!({"handles": [c2], "delta": [0, 0, 5]}));
    exec(&mut s, "presspull", json!({"handles": [c2], "height": -2}));
    assert!(near(volume(&s, &b), 500.0 + PI * 4.0 * 3.0 - PI * 2.0, 0.01), "{}", volume(&s, &b));
}

#[test]
fn flatshot_draws_visible_and_hidden_lines() {
    let mut s = session();
    exec(&mut s, "box", json!({"corner": [0, 0, 0], "other": [10, 10, 10]}));
    let r = exec(&mut s, "flatshot", json!({"view": "seiso", "at": [50, 0]}));
    assert!(r["visible"].as_u64().unwrap() > 0);
    assert!(r["hidden"].as_u64().unwrap() > 0);
    assert!(s.doc().unwrap().layer("Verdeckt").is_some());
    let r = exec(&mut s, "flatshot", json!({"view": "top", "at": [100, 0], "hidden": false}));
    assert_eq!(r["hidden"], 0);
}

#[test]
fn solids_survive_dxf() {
    let dir = std::env::temp_dir().join(format!("solidwork-d3-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("koerper.dxf");
    let mut s = session();
    let a = h(&exec(&mut s, "sphere", json!({"center": [0, 0, 0], "radius": 4})));
    let v = volume(&s, &a);
    draft::save_file(&mut s, &p).unwrap();
    let mut t = draft::new_session();
    draft::open_file(&mut t, &p).unwrap();
    let back: Vec<_> = t.doc().unwrap().model.iter().filter(|e| is_solid(e)).map(|e| e.handle.hex()).collect();
    assert_eq!(back.len(), 1);
    assert!(near(volume(&t, &back[0]), v, 1e-6));
    // and it still takes part in booleans after reading
    let bx = h(&exec(&mut t, "box", json!({"corner": [0, 0, 0], "other": [10, 10, 10]})));
    exec(&mut t, "subtract", json!({"from": [bx], "remove": [back[0].clone()]}));
    assert!(near(volume(&t, &bx), 1000.0 - v / 8.0, 0.02), "{}", volume(&t, &bx));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fillet_after_a_bore() {
    let mut s = session();
    let b = h(&exec(&mut s, "box", json!({"corner": [240, 0, 0], "other": [320, 60, 0], "height": 40})));
    let c = h(&exec(&mut s, "cylinder", json!({"center": [280, 30, 0], "radius": 15, "height": 40})));
    exec(&mut s, "subtract", json!({"from": [b], "remove": [c]}));
    let v0 = volume(&s, &b);
    exec(&mut s, "filletedge", json!({"handle": b, "radius": 8, "edges": [[320, 0, 20]]}));
    let v1 = volume(&s, &b);
    let cut = (8.0f64 * 8.0 - std::f64::consts::PI * 16.0) * 40.0;
    assert!((v0 - v1 - cut).abs() < cut * 0.1, "{v0} {v1} {cut}");
}
