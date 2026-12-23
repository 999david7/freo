//! Muster: einzelne Instanzen auslassen (Richtungs-, Achsen- und Tabellenmuster), Instanzliste
//! für den Dialog, Ausgangs-KE nicht auslassbar, Speichern, alte Dateien, MCP.

use freo::kernel::math::V3;
use freo::model::features::*;
use freo::model::regen;
use freo::sketch::sketch::Sketch;
use glam::DVec2 as V2;

fn feat(id: u64, kind: FeatureKind) -> Feature {
    Feature { id, name: format!("F{id}"), suppressed: false, hidden: false, kind }
}

fn volume(r: &regen::RegenResult) -> f64 {
    r.polys.iter().map(|p| {
        let v: Vec<V3> = p.v.iter().map(|x| x.p).collect();
        (1..v.len() - 1).map(|k| v[0].dot(v[k].cross(v[k + 1]))).sum::<f64>() / 6.0
    }).sum()
}

/// Plate 100 × 100 × 5 (z 0…5) with a 4 × 4 × 5 post at (−40, −40) on top.
fn plate_with_post() -> ModelData {
    let mut m = ModelData::new_part("P");
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(PlaneRef::Datum(FRONT_ID));
    e.sketch = Sketch::rect(100.0, 100.0, 0.0, 0.0);
    e.depth = Dim::v(5.0);
    m.features.push(feat(10, FeatureKind::Extrude(e)));
    let mut d = DatumPlaneDef::builtin(PlaneKind::Offset);
    d.reference = Some(PlaneRef::Datum(FRONT_ID));
    d.offset = Dim::v(5.0);
    m.features.push(feat(11, FeatureKind::DatumPlane(d)));
    let FeatureKind::Extrude(mut p) = FeatureKind::new_extrude() else { unreachable!() };
    p.plane = Some(PlaneRef::Datum(11));
    p.sketch = Sketch::rect(4.0, 4.0, -40.0, -40.0);
    p.depth = Dim::v(5.0);
    m.features.push(feat(12, FeatureKind::Extrude(p)));
    m
}

fn pattern(m: &mut ModelData, f: impl FnOnce(&mut PatternDef)) {
    let FeatureKind::Pattern(mut p) = FeatureKind::new_pattern() else { unreachable!() };
    p.features = vec![12];
    f(&mut p);
    m.features.push(feat(20, FeatureKind::Pattern(p)));
}

const PLATE: f64 = 50000.0;
const POST: f64 = 80.0;

#[test]
fn leave_out_instances_of_a_grid() {
    let mut m = plate_with_post();
    pattern(&mut m, |p| {
        p.kind = PatternKind::Direction;
        p.dir1 = AxisRef::WorldX;
        p.count1 = Dim::v(4.0);
        p.spacing1 = Dim::v(20.0);
        p.use_dir2 = true;
        p.dir2 = AxisRef::WorldY;
        p.count2 = Dim::v(3.0);
        p.spacing2 = Dim::v(20.0);
        p.excluded = vec![[2, 1], [4, 3]];
    });
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!((volume(&r) - (PLATE + POST * 10.0)).abs() < 1e-6, "12 − 2 posts: {}", volume(&r));
    // the left-out places are empty: no post at x = −20, y = −40 (instance [2, 1])
    let top_at = |x: f64, y: f64| r.polys.iter().any(|p| p.v.iter().all(|v| (v.p.z - 10.0).abs() < 1e-9) && p.v.iter().any(|v| (v.p.x - x).abs() <= 2.0 + 1e-9 && (v.p.y - y).abs() <= 2.0 + 1e-9));
    assert!(!top_at(-20.0, -40.0) && !top_at(20.0, 0.0), "[2,1] and [4,3] left out");
    assert!(top_at(0.0, -40.0) && top_at(-40.0, 0.0));
    let list = &r.pattern_instances[&20];
    assert_eq!(list.len(), 11);
    assert!(list.contains(&([2, 1], false)) && list.contains(&([3, 2], true)));

    // a larger count keeps the same instances out
    if let FeatureKind::Pattern(p) = &mut m.features.last_mut().unwrap().kind {
        p.count1 = Dim::v(5.0);
    }
    let r = regen::run(&m);
    assert!((volume(&r) - (PLATE + POST * 13.0)).abs() < 1e-6, "{}", volume(&r));
    // indices beyond the count are ignored when it shrinks
    if let FeatureKind::Pattern(p) = &mut m.features.last_mut().unwrap().kind {
        p.count1 = Dim::v(2.0);
    }
    let r = regen::run(&m);
    assert!(r.errors.is_empty());
    assert!((volume(&r) - (PLATE + POST * 5.0)).abs() < 1e-6, "{}", volume(&r));
}

#[test]
fn leave_out_around_an_axis_and_in_a_table() {
    let mut m = plate_with_post();
    pattern(&mut m, |p| {
        p.kind = PatternKind::Axis;
        p.axis = AxisRef::WorldZ;
        p.axis_count = Dim::v(4.0);
        p.axis_angle = Dim::v(90.0);
        p.excluded = vec![[3, 1]];
    });
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!((volume(&r) - (PLATE + POST * 3.0)).abs() < 1e-6, "{}", volume(&r));
    // instance 3 is the one turned 180°: no post at (40, 40)
    assert!(!r.polys.iter().any(|p| p.v.iter().all(|v| v.p.x > 37.0 && v.p.y > 37.0 && v.p.z > 5.0 + 1e-9)));

    let mut t = plate_with_post();
    pattern(&mut t, |p| {
        p.kind = PatternKind::Table;
        p.table = vec![[10.0, 0.0, 0.0], [20.0, 0.0, 0.0], [30.0, 0.0, 0.0]];
        p.excluded = vec![[2, 1], [4, 1]];
    });
    let r = regen::run(&t);
    assert!((volume(&r) - (PLATE + POST * 2.0)).abs() < 1e-6, "{}", volume(&r));
}

#[test]
fn the_leader_stays() {
    let mut m = plate_with_post();
    pattern(&mut m, |p| {
        p.kind = PatternKind::Direction;
        p.dir1 = AxisRef::WorldX;
        p.count1 = Dim::v(3.0);
        p.spacing1 = Dim::v(20.0);
        p.excluded = vec![[1, 1]];
    });
    assert!(regen::run(&m).errors.get(&20).is_some_and(|e| e.contains("Ausgangs-KE")));
}

#[test]
fn exclusions_save_and_old_files_load() {
    let FeatureKind::Pattern(p) = FeatureKind::new_pattern() else { unreachable!() };
    let v = serde_json::to_value(&p).unwrap();
    assert!(v.get("excluded").is_none());
    assert_eq!(serde_json::from_value::<PatternDef>(v).unwrap(), p);
    let mut m = plate_with_post();
    pattern(&mut m, |p| {
        p.kind = PatternKind::Direction;
        p.dir1 = AxisRef::WorldX;
        p.count1 = Dim::v(3.0);
        p.spacing1 = Dim::v(20.0);
        p.excluded = vec![[2, 1]];
    });
    let back: ModelData = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
    assert_eq!(back, m);
    assert!((volume(&regen::run(&back)) - (PLATE + POST * 2.0)).abs() < 1e-6);
    let _ = V2::ZERO;
}

#[test]
fn mcp_pattern_with_exclusions() {
    let mut s = freo::mcp::Session::new();
    let call = |s: &mut freo::mcp::Session, n: &str, a: serde_json::Value| s.call(n, a.as_object().unwrap()).map(|_| ()).map_err(|e| format!("{n}: {e}"));
    call(&mut s, "new_part", serde_json::json!({ "name": "P" })).unwrap();
    call(&mut s, "add_extrude", serde_json::json!({ "plane": "FRONT", "shapes": [{ "type": "rect", "width": 100, "height": 100 }], "depth": 5 })).unwrap();
    call(&mut s, "add_hole", serde_json::json!({ "plane": "+Z", "x": -40, "y": -40, "diameter": 4, "depth": 5 })).unwrap();
    let hole = s.data().features.last().unwrap().name.clone();
    call(&mut s, "add_pattern", serde_json::json!({ "features": [hole], "kind": "direction", "direction": "X", "count": 5, "spacing": 20, "exclude": [[3, 1], 5] })).unwrap();
    let r = s.result();
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(r.pattern_instances.values().next().unwrap().iter().filter(|x| !x.1).count(), 2);
}
