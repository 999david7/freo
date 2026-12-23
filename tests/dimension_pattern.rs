//! Bemaßungsmuster: jede Instanz ist das Ausgangs-KE mit hochgezählten Maßen (Lage und Größe),
//! neu regeneriert; Auslassen, Fehler bei unbekanntem Maß, Speichern, MCP.

use freo::kernel::math::V3;
use freo::model::features::*;
use freo::model::regen;
use freo::sketch::sketch::Sketch;

fn feat(id: u64, kind: FeatureKind) -> Feature {
    Feature { id, name: format!("F{id}"), suppressed: false, hidden: false, kind }
}

fn volume(r: &regen::RegenResult) -> f64 {
    r.polys.iter().map(|p| {
        let v: Vec<V3> = p.v.iter().map(|x| x.p).collect();
        (1..v.len() - 1).map(|k| v[0].dot(v[k].cross(v[k + 1]))).sum::<f64>() / 6.0
    }).sum()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-8 * b.abs()
}

/// Plate 100 × 100 × 10 (z 0…10); a 4 × 4 pocket 2 deep at (−40, 0) cut from the top.
fn plate_with_pocket() -> ModelData {
    let mut m = ModelData::new_part("P");
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(PlaneRef::Datum(FRONT_ID));
    e.sketch = Sketch::rect(100.0, 100.0, 0.0, 0.0);
    e.depth = Dim::v(10.0);
    m.features.push(feat(10, FeatureKind::Extrude(e)));
    let mut d = DatumPlaneDef::builtin(PlaneKind::Offset);
    d.reference = Some(PlaneRef::Datum(FRONT_ID));
    d.offset = Dim::v(10.0);
    m.features.push(feat(11, FeatureKind::DatumPlane(d)));
    let FeatureKind::Extrude(mut c) = FeatureKind::new_extrude() else { unreachable!() };
    c.plane = Some(PlaneRef::Datum(11));
    c.sketch = Sketch::rect(4.0, 4.0, -40.0, 0.0);
    c.depth = Dim::v(2.0);
    c.remove = true;
    c.flip = true;
    m.features.push(feat(12, FeatureKind::Extrude(c)));
    m
}

fn dim_pattern(count: f64, incs: &[(&str, f64)]) -> FeatureKind {
    let FeatureKind::Pattern(mut p) = FeatureKind::new_pattern() else { unreachable!() };
    p.kind = PatternKind::Dimension;
    p.features = vec![12];
    p.count1 = Dim::v(count);
    p.dim_incs = incs.iter().map(|(path, inc)| DimIncrement { path: path.to_string(), inc: Dim::v(*inc) }).collect();
    FeatureKind::Pattern(p)
}

/// The four x coordinates of the pocket's rectangle move together.
/// (point 0 of a sketch is its origin)
const MOVE_X: [&str; 4] = ["sketch.points.1.p.0", "sketch.points.2.p.0", "sketch.points.3.p.0", "sketch.points.4.p.0"];

fn incs(dx: f64, ddepth: f64) -> Vec<(&'static str, f64)> {
    let mut v: Vec<(&str, f64)> = MOVE_X.iter().map(|p| (*p, dx)).collect();
    v.push(("depth", ddepth));
    v
}

#[test]
fn instances_move_and_grow_deeper() {
    let mut m = plate_with_pocket();
    m.features.push(feat(20, dim_pattern(4.0, &incs(20.0, 1.0))));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    // pockets 2, 3, 4, 5 deep, each 16 mm²
    assert!(close(volume(&r), 100000.0 - 16.0 * (2.0 + 3.0 + 4.0 + 5.0)), "{}", volume(&r));
    // the last pocket's floor at z = 5, x around 20
    let floor = r.polys.iter().filter(|p| p.v.iter().all(|v| (v.p.z - 5.0).abs() < 1e-9 && (v.p.x - 20.0).abs() <= 2.0 + 1e-9)).count();
    assert!(floor > 0, "deepest pocket at x = 20");
    // the leader's depth changes: every instance follows (3, 4, 5, 6)
    if let FeatureKind::Extrude(c) = &mut m.features.iter_mut().find(|f| f.id == 12).unwrap().kind {
        c.depth = Dim::v(3.0);
    }
    assert!(close(volume(&regen::run(&m)), 100000.0 - 16.0 * 18.0));
    // a driven increment from a parameter
    m.parameters.push(Parameter::new("STEP", "0.5"));
    if let FeatureKind::Pattern(p) = &mut m.features.iter_mut().find(|f| f.id == 20).unwrap().kind {
        p.dim_incs.last_mut().unwrap().inc = Dim("STEP".into());
    }
    assert!(close(volume(&regen::run(&m)), 100000.0 - 16.0 * (3.0 + 3.5 + 4.0 + 4.5)));
}

#[test]
fn leave_out_and_errors() {
    let mut m = plate_with_pocket();
    let FeatureKind::Pattern(mut p) = dim_pattern(4.0, &incs(20.0, 1.0)) else { unreachable!() };
    p.excluded = vec![[3, 1]];
    m.features.push(feat(20, FeatureKind::Pattern(p)));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(close(volume(&r), 100000.0 - 16.0 * (2.0 + 3.0 + 5.0)), "{}", volume(&r));
    assert_eq!(r.pattern_instances[&20].len(), 3);

    let mut bad = plate_with_pocket();
    bad.features.push(feat(20, dim_pattern(3.0, &[("nonsense", 1.0)])));
    assert!(regen::run(&bad).errors.get(&20).is_some_and(|e| e.contains("nonsense")));
    let mut none = plate_with_pocket();
    none.features.push(feat(20, dim_pattern(3.0, &[])));
    assert!(regen::run(&none).errors.get(&20).is_some_and(|e| e.contains("Maß")));
    // an instance that cannot be built names itself (depth 2 − 3 < 0 at instance 2)
    let mut neg = plate_with_pocket();
    neg.features.push(feat(20, dim_pattern(3.0, &[("depth", -3.0)])));
    assert!(regen::run(&neg).errors.get(&20).is_some_and(|e| e.contains("Instanz 2")), "{:?}", regen::run(&neg).errors);
    // the leader suppressed
    let mut sup = plate_with_pocket();
    sup.features.push(feat(20, dim_pattern(3.0, &incs(20.0, 0.0))));
    sup.features.iter_mut().find(|f| f.id == 12).unwrap().suppressed = true;
    assert!(regen::run(&sup).errors.contains_key(&20));
}

#[test]
fn bump_field_changes_dimensions_and_numbers() {
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.depth = Dim("W/2".into());
    let k = bump_field(&FeatureKind::Extrude(e), "depth", 3.0).unwrap();
    let FeatureKind::Extrude(e) = &k else { unreachable!() };
    assert_eq!(e.depth.0, "(W/2) + (3)");
    let k = bump_field(&k, "sketch.points", 1.0);
    assert!(k.is_err(), "a list is no dimension");
}

#[test]
fn saves_and_mcp() {
    let mut m = plate_with_pocket();
    m.features.push(feat(20, dim_pattern(3.0, &incs(20.0, 1.0))));
    let back: ModelData = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
    assert_eq!(back, m);

    let mut s = freo::mcp::Session::new();
    let call = |s: &mut freo::mcp::Session, n: &str, a: serde_json::Value| s.call(n, a.as_object().unwrap()).map(|_| ()).map_err(|e| format!("{n}: {e}"));
    call(&mut s, "new_part", serde_json::json!({ "name": "P" })).unwrap();
    call(&mut s, "add_extrude", serde_json::json!({ "plane": "FRONT", "shapes": [{ "type": "rect", "width": 100, "height": 100 }], "depth": 10 })).unwrap();
    call(&mut s, "add_hole", serde_json::json!({ "plane": "+Z", "x": -40, "y": 0, "diameter": 4, "depth": 5 })).unwrap();
    let hole = s.data().features.last().unwrap().name.clone();
    call(&mut s, "add_pattern", serde_json::json!({ "features": [hole], "kind": "dimension", "count": 4, "increments": [{ "path": "x", "inc": 20 }, { "path": "diameter", "inc": 2 }] })).unwrap();
    let r = s.result();
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    // the fourth hole has diameter 10 at x = 20: its rim on the top face lies at r = 5
    let near = r.polys.iter().flat_map(|p| p.v.iter()).filter(|v| (v.p.z - 10.0).abs() < 1e-6).map(|v| ((v.p.x - 20.0).powi(2) + v.p.y.powi(2)).sqrt()).fold(f64::MAX, f64::min);
    assert!(near > 4.9 && near < 5.1, "hole wall at r = 5: {near}");
}
