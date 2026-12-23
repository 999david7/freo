//! Bezugsebene: Mittelebene / Winkelhalbierende, durch drei Punkte, normal zur Achse durch einen
//! Punkt, parallel durch einen Punkt. Checked against exact plane equations, after upstream
//! changes, with suppressed references, through the MCP tool and across saving.

use freo::kernel::math::V3;
use freo::model::features::*;
use freo::model::regen;
use freo::sketch::sketch::Sketch;

fn feat(id: u64, kind: FeatureKind) -> Feature {
    Feature { id, name: format!("F{id}"), suppressed: false, hidden: false, kind }
}

fn point(id: u64, p: V3) -> Feature {
    feat(id, FeatureKind::DatumPoint(DatumPointDef::xyz(p.x, p.y, p.z)))
}

fn plane(kind: PlaneKind, f: impl FnOnce(&mut DatumPlaneDef)) -> FeatureKind {
    let mut d = DatumPlaneDef::builtin(kind);
    f(&mut d);
    FeatureKind::DatumPlane(d)
}

/// (unit normal, signed distance from the origin) of a regenerated datum plane.
fn eq(r: &regen::RegenResult, id: u64) -> (V3, f64) {
    let fr = r.plane(id).unwrap_or_else(|| panic!("plane {id} missing: {:?}", r.errors)).frame;
    let n = fr.z();
    (n, n.dot(fr.origin))
}

fn near(a: V3, b: V3) -> bool {
    (a - b).length() < 1e-9
}

fn box_part(depth: f64) -> ModelData {
    let mut m = ModelData::new_part("B");
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(PlaneRef::Datum(FRONT_ID));
    e.sketch = Sketch::rect(40.0, 30.0, 0.0, 0.0);
    e.depth = Dim::v(depth);
    m.features.push(feat(10, FeatureKind::Extrude(e)));
    m.next_id = 11;
    m
}

#[test]
fn midplane_between_two_faces_follows_the_depth() {
    let mut m = box_part(20.0);
    let r = regen::run(&m);
    let t = &r.topo;
    let face = |n: V3| t.face_ref((0..t.faces.len()).find(|&f| t.faces[f].planar && t.faces[f].normal.dot(n) > 0.999).unwrap());
    let (top, bottom) = (face(V3::Z), face(-V3::Z));
    m.features.push(feat(11, plane(PlaneKind::Midplane, |d| {
        d.reference = Some(PlaneRef::Face(top));
        d.reference2 = Some(PlaneRef::Face(bottom));
    })));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let (n, d) = eq(&r, 11);
    assert!(near(n, V3::Z) && (d - 10.0).abs() < 1e-9, "z = 10 with the top face's normal: {n:?} {d}");

    // depth 20 → 36: the midplane moves to z = 18 (faces found again through their owner)
    if let FeatureKind::Extrude(e) = &mut m.features.iter_mut().find(|f| f.id == 10).unwrap().kind {
        e.depth = Dim::v(36.0);
    }
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let (_, d) = eq(&r, 11);
    assert!((d - 18.0).abs() < 1e-9, "{d}");
}

#[test]
fn bisector_of_two_datum_planes() {
    let mut m = ModelData::new_part("P");
    // FRONT (normal +Z) and TOP (normal +Y) meet along the X axis at 90°
    m.features.push(feat(10, plane(PlaneKind::Midplane, |d| {
        d.reference = Some(PlaneRef::Datum(FRONT_ID));
        d.reference2 = Some(PlaneRef::Datum(TOP_ID));
    })));
    m.features.push(feat(11, plane(PlaneKind::Midplane, |d| {
        d.reference = Some(PlaneRef::Datum(FRONT_ID));
        d.reference2 = Some(PlaneRef::Datum(TOP_ID));
        d.flip = true;
    })));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let s = 0.5f64.sqrt();
    let (n1, d1) = eq(&r, 10);
    let (n2, d2) = eq(&r, 11);
    assert!(near(n1, V3::new(0.0, s, s)) && d1.abs() < 1e-12, "bisector 1: {n1:?}");
    assert!(near(n2, V3::new(0.0, -s, s)) && d2.abs() < 1e-12, "bisector 2: {n2:?}");
    // both contain the X axis and are 45° from each reference
    assert!((n1.dot(V3::Z) - s).abs() < 1e-12 && n1.dot(n2).abs() < 1e-12);
}

#[test]
fn midplane_of_two_offset_datum_planes() {
    let mut m = ModelData::new_part("P");
    m.features.push(feat(10, plane(PlaneKind::Offset, |d| {
        d.reference = Some(PlaneRef::Datum(FRONT_ID));
        d.offset = Dim::v(30.0);
    })));
    m.features.push(feat(11, plane(PlaneKind::Offset, |d| {
        d.reference = Some(PlaneRef::Datum(FRONT_ID));
        d.offset = Dim::v(-10.0);
        d.flip = false;
    })));
    m.features.push(feat(12, plane(PlaneKind::Midplane, |d| {
        d.reference = Some(PlaneRef::Datum(10));
        d.reference2 = Some(PlaneRef::Datum(11));
    })));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let (n, d) = eq(&r, 12);
    assert!(near(n, V3::Z) && (d - 10.0).abs() < 1e-9, "{n:?} {d}");
}

#[test]
fn plane_through_three_points_and_collinear_points() {
    let mut m = ModelData::new_part("P");
    m.features.push(point(10, V3::new(0.0, 0.0, 5.0)));
    m.features.push(point(11, V3::new(10.0, 0.0, 15.0)));
    m.features.push(point(12, V3::new(0.0, 10.0, 5.0)));
    m.features.push(feat(13, plane(PlaneKind::ThreePoints, |d| d.points = vec![10, 11, 12])));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let (n, d) = eq(&r, 13);
    // (p2 − p1) × (p3 − p1) = (10,0,10) × (0,10,0) = (−100, 0, 100)
    let s = 0.5f64.sqrt();
    assert!(near(n, V3::new(-s, 0.0, s)), "{n:?}");
    for p in [V3::new(0.0, 0.0, 5.0), V3::new(10.0, 0.0, 15.0), V3::new(0.0, 10.0, 5.0)] {
        assert!((n.dot(p) - d).abs() < 1e-9, "point on plane");
    }

    // moving a point moves the plane
    if let FeatureKind::DatumPoint(p) = &mut m.features.iter_mut().find(|f| f.id == 11).unwrap().kind {
        p.z = Dim::v(5.0);
    }
    let r = regen::run(&m);
    let (n, d) = eq(&r, 13);
    assert!(near(n, V3::Z) && (d - 5.0).abs() < 1e-9);

    // collinear points are refused
    if let FeatureKind::DatumPoint(p) = &mut m.features.iter_mut().find(|f| f.id == 12).unwrap().kind {
        p.x = Dim::v(20.0);
        p.y = Dim::v(0.0);
    }
    let r = regen::run(&m);
    assert!(r.errors.get(&13).is_some_and(|e| e.contains("Geraden")), "{:?}", r.errors);

    // too few points
    let mut m2 = m.clone();
    if let FeatureKind::DatumPlane(d) = &mut m2.features.iter_mut().find(|f| f.id == 13).unwrap().kind {
        d.points.truncate(2);
    }
    assert!(regen::run(&m2).errors.get(&13).is_some_and(|e| e.contains("Drei")));
}

#[test]
fn suppressed_point_makes_the_plane_fail() {
    let mut m = ModelData::new_part("P");
    m.features.push(point(10, V3::new(0.0, 0.0, 0.0)));
    m.features.push(point(11, V3::new(1.0, 0.0, 0.0)));
    m.features.push(point(12, V3::new(0.0, 1.0, 0.0)));
    m.features.push(feat(13, plane(PlaneKind::ThreePoints, |d| d.points = vec![10, 11, 12])));
    m.features.iter_mut().find(|f| f.id == 11).unwrap().suppressed = true;
    let r = regen::run(&m);
    assert!(r.errors.get(&13).is_some_and(|e| e.contains("unterdrückt")), "{:?}", r.errors);
    assert!(FeatureKind::DatumPlane(DatumPlaneDef { points: vec![10, 11, 12], ..DatumPlaneDef::builtin(PlaneKind::ThreePoints) }).references().contains(&11));
}

#[test]
fn normal_to_axis_through_a_point_and_parallel_through_a_point() {
    let mut m = ModelData::new_part("P");
    m.features.push(point(10, V3::new(3.0, 7.0, -2.0)));
    m.features.push(feat(11, plane(PlaneKind::NormalToAxis, |d| {
        d.axis = Some(AxisRef::WorldY);
        d.points = vec![10];
    })));
    // without a point: through the axis point (the origin for a world axis)
    m.features.push(feat(12, plane(PlaneKind::NormalToAxis, |d| d.axis = Some(AxisRef::WorldX))));
    m.features.push(feat(13, plane(PlaneKind::ParallelThroughPoint, |d| {
        d.reference = Some(PlaneRef::Datum(RIGHT_ID));
        d.points = vec![10];
    })));
    m.features.push(feat(14, plane(PlaneKind::ParallelThroughPoint, |d| {
        d.reference = Some(PlaneRef::Datum(RIGHT_ID));
        d.points = vec![10];
        d.flip = true;
    })));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let (n, d) = eq(&r, 11);
    assert!(near(n, V3::Y) && (d - 7.0).abs() < 1e-12, "y = 7: {n:?} {d}");
    let (n, d) = eq(&r, 12);
    assert!(near(n, V3::X) && d.abs() < 1e-12);
    let (n, d) = eq(&r, 13);
    assert!(near(n, V3::X) && (d - 3.0).abs() < 1e-12, "x = 3 like RECHTS: {n:?} {d}");
    let (n, d) = eq(&r, 14);
    assert!(near(n, -V3::X) && (d + 3.0).abs() < 1e-12, "flipped normal: {n:?} {d}");
}

#[test]
fn sketch_on_a_midplane_extrudes_symmetrically() {
    let mut m = box_part(20.0);
    m.features.push(feat(11, plane(PlaneKind::Midplane, |d| {
        d.reference = Some(PlaneRef::Datum(FRONT_ID));
        d.reference2 = Some(PlaneRef::Face(FaceRef::at(V3::new(0.0, 0.0, 20.0), V3::Z)));
    })));
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(PlaneRef::Datum(11));
    e.sketch = Sketch::rect(10.0, 10.0, 30.0, 0.0);
    e.depth_type = DepthType::Symmetric;
    e.depth = Dim::v(8.0);
    m.features.push(feat(12, FeatureKind::Extrude(e)));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let zs: Vec<f64> = r.polys.iter().flat_map(|p| p.v.iter()).filter(|v| v.p.x > 25.0 - 1e-9 && v.p.x > 20.0 + 1e-9).map(|v| v.p.z).collect();
    let (lo, hi) = zs.iter().fold((f64::MAX, f64::MIN), |a, z| (a.0.min(*z), a.1.max(*z)));
    assert!((lo - 6.0).abs() < 1e-9 && (hi - 14.0).abs() < 1e-9, "boss from z = 6 to 14: {lo} {hi}");
}

#[test]
fn old_files_and_round_trip() {
    // a datum plane written before reference2/points existed
    let old = r#"{"kind":"Offset","reference":{"Datum":3},"offset":"10","axis":null,"angle":"45","flip":false}"#;
    let d: DatumPlaneDef = serde_json::from_str(old).unwrap();
    assert!(d.reference2.is_none() && d.points.is_empty());
    assert!(!serde_json::to_string(&d).unwrap().contains("points"), "empty new fields are not written");
    let mut m = ModelData::new_part("P");
    m.features.push(point(10, V3::new(0.0, 0.0, 1.0)));
    m.features.push(point(11, V3::new(1.0, 0.0, 1.0)));
    m.features.push(point(12, V3::new(0.0, 1.0, 1.0)));
    m.features.push(feat(13, plane(PlaneKind::ThreePoints, |d| d.points = vec![10, 11, 12])));
    let back: ModelData = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
    assert_eq!(back, m);
    let (n, d) = eq(&regen::run(&back), 13);
    assert!(near(n, V3::Z) && (d - 1.0).abs() < 1e-12);
}

#[test]
fn mcp_creates_the_new_plane_kinds() {
    use serde_json::json;
    let mut s = freo::mcp::Session::new();
    let call = |s: &mut freo::mcp::Session, tool: &str, a: serde_json::Value| s.call(tool, a.as_object().unwrap()).map(|r| r.value);
    call(&mut s, "new_part", json!({ "name": "M" })).unwrap();
    call(&mut s, "add_datum_plane", json!({ "kind": "offset", "reference": "FRONT", "offset": 40, "name": "OBEN40" })).unwrap();
    call(&mut s, "add_datum_plane", json!({ "kind": "midplane", "reference": "FRONT", "reference2": "OBEN40", "name": "MITTE" })).unwrap();
    let r = s.result();
    let mid = r.planes.iter().find(|p| p.name == "MITTE").expect("midplane");
    assert!((mid.frame.z().dot(mid.frame.origin) - 20.0).abs() < 1e-9);
    assert!(call(&mut s, "add_datum_plane", json!({ "kind": "three_points", "points": ["MITTE"] })).is_err(), "planes are not points");
    assert!(call(&mut s, "add_datum_plane", json!({ "kind": "midplane" })).is_err(), "reference required");
}
