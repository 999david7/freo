//! Punktmuster (skizzierte Punkte, Bezugspunkte) und Referenzmuster (folgt einem vorhandenen
//! Muster: Werkzeug-KEs wie Bohrungen und KEs ohne Werkzeugkörper wie Fasen).

use freo::kernel::csg::signed_volume;
use freo::kernel::math::V3;
use freo::model::features::*;
use freo::model::regen;
use freo::sketch::sketch::{SkKind, Sketch};

fn feat(id: u64, kind: FeatureKind) -> Feature {
    Feature { id, name: format!("F{id}"), suppressed: false, hidden: false, kind }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-7 * b.abs().max(1.0)
}

/// Volume differences agree up to the floating-point noise of the polygon booleans, which is
/// relative to the whole part (1e-8 of its 100000 mm³), not to the small difference itself.
fn close_diff(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-8 * 100000.0
}

/// Plate 100 × 100 × 10 (z 0…10), datum plane 11 on its top, a Ø 6 through hole at (−30, −30).
fn plate_with_hole() -> ModelData {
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
    let FeatureKind::Hole(mut h) = FeatureKind::new_hole() else { unreachable!() };
    h.plane = Some(PlaneRef::Datum(11));
    h.x = Dim::v(-30.0);
    h.y = Dim::v(-30.0);
    h.diameter = Dim::v(6.0);
    h.through_all = true;
    m.features.push(feat(12, FeatureKind::Hole(h)));
    m
}

fn points(pts: &[(f64, f64)]) -> Sketch {
    let mut s = Sketch::default();
    for p in pts {
        let id = s.add_point(glam::DVec2::new(p.0, p.1));
        s.add_entity(SkKind::Point, vec![id], 0.0, false, false);
    }
    s
}

fn point_pattern(sk: Sketch, ids: Vec<u64>) -> FeatureKind {
    let FeatureKind::Pattern(mut p) = FeatureKind::new_pattern() else { unreachable!() };
    p.kind = PatternKind::Point;
    p.features = vec![12];
    p.sketch_plane = Some(PlaneRef::Datum(11));
    p.sketch = sk;
    p.point_ids = ids;
    FeatureKind::Pattern(p)
}

/// Smallest distance of a vertex on the top face to (x, y): the hole rim radius there.
fn rim(r: &regen::RegenResult, x: f64, y: f64) -> f64 {
    r.polys.iter().flat_map(|p| p.v.iter()).filter(|v| (v.p.z - 10.0).abs() < 1e-6).map(|v| ((v.p.x - x).powi(2) + (v.p.y - y).powi(2)).sqrt()).fold(f64::MAX, f64::min)
}

#[test]
fn point_pattern_on_sketched_and_datum_points() {
    let mut m = plate_with_hole();
    let one = signed_volume(&regen::run(&m).polys);
    let hole = 100000.0 - one;
    // a datum point at (30, 30) on the top
    let mut dp = DatumPointDef::xyz(30.0, 30.0, 10.0);
    dp.kind = PointKind::Offset;
    m.features.push(feat(13, FeatureKind::DatumPoint(dp)));
    // sketched points: the leader's own point (no instance), (30, −30), (0, 20)
    m.features.push(feat(20, point_pattern(points(&[(-30.0, -30.0), (30.0, -30.0), (0.0, 20.0)]), vec![13])));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(r.pattern_instances[&20].len(), 3);
    assert!(close(signed_volume(&r.polys), 100000.0 - 4.0 * hole), "{}", signed_volume(&r.polys));
    for (x, y) in [(30.0, -30.0), (0.0, 20.0), (30.0, 30.0)] {
        assert!((rim(&r, x, y) - 3.0).abs() < 0.05, "hole at ({x}, {y}): rim {}", rim(&r, x, y));
    }
    // moving the datum point moves its instance; leaving one out
    if let FeatureKind::DatumPoint(d) = &mut m.features.iter_mut().find(|f| f.id == 13).unwrap().kind {
        d.x = Dim::v(-30.0);
        d.y = Dim::v(30.0);
    }
    if let FeatureKind::Pattern(p) = &mut m.features.iter_mut().find(|f| f.id == 20).unwrap().kind {
        p.excluded = vec![[3, 1]];
    }
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(close(signed_volume(&r.polys), 100000.0 - 3.0 * hole));
    assert!((rim(&r, -30.0, 30.0) - 3.0).abs() < 0.05);
    assert!(rim(&r, 0.0, 20.0) > 10.0, "left out");
    // the datum point is a parent; no points / no plane are errors
    assert!(m.features.iter().find(|f| f.id == 20).unwrap().kind.references().contains(&13));
    let mut bad = plate_with_hole();
    bad.features.push(feat(20, point_pattern(Sketch::default(), vec![])));
    assert!(regen::run(&bad).errors.get(&20).is_some_and(|e| e.contains("Punkte")));
}

/// The plate with the hole patterned 3 × along X, 30 apart (pattern 20).
fn patterned_holes() -> ModelData {
    let mut m = plate_with_hole();
    let FeatureKind::Pattern(mut p) = FeatureKind::new_pattern() else { unreachable!() };
    p.kind = PatternKind::Direction;
    p.features = vec![12];
    p.dir1 = AxisRef::WorldX;
    p.count1 = Dim::v(3.0);
    p.spacing1 = Dim::v(30.0);
    m.features.push(feat(20, FeatureKind::Pattern(p)));
    m
}

fn reference_pattern(leader: u64, follow: Option<u64>) -> FeatureKind {
    let FeatureKind::Pattern(mut p) = FeatureKind::new_pattern() else { unreachable!() };
    p.kind = PatternKind::Reference;
    p.features = vec![leader];
    p.ref_pattern = follow;
    FeatureKind::Pattern(p)
}

#[test]
fn reference_pattern_of_a_chamfer_on_patterned_holes() {
    let mut m = patterned_holes();
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let before = signed_volume(&r.polys);
    // chamfer 1 mm on the leader hole's top rim
    let t = &r.topo;
    let ci = (0..t.chains.len()).find(|&i| t.chains[i].closed && t.chains[i].points.iter().all(|p| (p.z - 10.0).abs() < 1e-6 && ((p.x + 30.0).powi(2) + (p.y + 30.0).powi(2)).sqrt() < 3.5)).expect("leader rim");
    let FeatureKind::Chamfer(mut c) = FeatureKind::new_chamfer() else { unreachable!() };
    c.primary.edges = vec![t.edge_ref(ci)];
    c.primary.d1 = Dim::v(1.0);
    m.features.push(feat(30, FeatureKind::Chamfer(c)));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let one = before - signed_volume(&r.polys);
    assert!(one > 0.0);
    // the reference pattern finds the hole pattern by itself (the chamfer's edge belongs to the hole)
    m.features.push(feat(31, reference_pattern(30, None)));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(r.pattern_instances[&31].len(), 2);
    assert!(close_diff(before - signed_volume(&r.polys), 3.0 * one), "{} vs {}", before - signed_volume(&r.polys), 3.0 * one);
    // the followed pattern grows to 4 at 30 mm: the fourth hole (x = 60) misses the plate, so
    // its chamfer has no edge: an error, not a chamfer bound to some other edge
    if let FeatureKind::Pattern(p) = &mut m.features.iter_mut().find(|f| f.id == 20).unwrap().kind {
        p.count1 = Dim::v(4.0);
    }
    let r = regen::run(&m);
    assert!(r.errors.get(&31).is_some_and(|e| e.contains("Instanz 4") && e.contains("keine passende Kante")), "{:?}", r.errors);
    // 4 at 25 mm (x −30 … 45, all on the plate): the chamfers follow
    if let FeatureKind::Pattern(p) = &mut m.features.iter_mut().find(|f| f.id == 20).unwrap().kind {
        p.spacing1 = Dim::v(25.0);
    }
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let hole = 100000.0 - signed_volume(&regen::run(&plate_with_hole()).polys);
    assert!(close_diff(100000.0 - 4.0 * hole - 4.0 * one, signed_volume(&r.polys)), "{} expected {} (hole {hole}, chamfer {one}, instances {:?})", signed_volume(&r.polys), 100000.0 - 4.0 * hole - 4.0 * one, r.pattern_instances[&31]);
    // an instance left out in the followed pattern has no chamfer either
    if let FeatureKind::Pattern(p) = &mut m.features.iter_mut().find(|f| f.id == 20).unwrap().kind {
        p.excluded = vec![[2, 1]];
    }
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(r.pattern_instances[&31].len(), 2);
    assert!(close_diff(100000.0 - 3.0 * hole - 3.0 * one, signed_volume(&r.polys)));
}

#[test]
fn reference_pattern_of_a_tool_feature_and_errors() {
    // a counterbore ring (Ø 10 pocket 2 deep) around the leader hole, followed onto the others
    let mut m = patterned_holes();
    let before = signed_volume(&regen::run(&m).polys);
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(PlaneRef::Datum(11));
    e.sketch = Sketch::circle(5.0, -30.0, -30.0);
    e.depth = Dim::v(2.0);
    e.remove = true;
    e.flip = true;
    m.features.push(feat(30, FeatureKind::Extrude(e)));
    let one = before - signed_volume(&regen::run(&m).polys);
    // this pocket has no parent in the hole pattern: it must be named
    m.features.push(feat(31, reference_pattern(30, None)));
    assert!(regen::run(&m).errors.get(&31).is_some_and(|e| e.contains("Muster zum Folgen")), "{:?}", regen::run(&m).errors);
    if let FeatureKind::Pattern(p) = &mut m.features.iter_mut().find(|f| f.id == 31).unwrap().kind {
        p.ref_pattern = Some(20);
    }
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(close(before - signed_volume(&r.polys), 3.0 * one));
    assert!(m.features.iter().find(|f| f.id == 31).unwrap().kind.references().contains(&20));
    // a dimension pattern cannot be followed
    if let FeatureKind::Pattern(p) = &mut m.features.iter_mut().find(|f| f.id == 20).unwrap().kind {
        p.kind = PatternKind::Dimension;
        p.dim_incs = vec![DimIncrement { path: "x".into(), inc: Dim::v(30.0) }];
    }
    let r = regen::run(&m);
    assert!(r.errors.get(&31).is_some_and(|e| e.contains("Bemaßungsmuster")), "{:?}", r.errors);
}

#[test]
fn saving_and_mcp() {
    let mut m = patterned_holes();
    m.features.push(feat(31, reference_pattern(12, Some(20))));
    m.features.push(feat(32, point_pattern(points(&[(10.0, 10.0)]), vec![])));
    let back: ModelData = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
    assert_eq!(back, m);

    let mut s = freo::mcp::Session::new();
    let call = |s: &mut freo::mcp::Session, n: &str, a: serde_json::Value| s.call(n, a.as_object().unwrap()).map(|_| ()).map_err(|e| format!("{n}: {e}"));
    call(&mut s, "new_part", serde_json::json!({ "name": "P" })).unwrap();
    call(&mut s, "add_extrude", serde_json::json!({ "plane": "FRONT", "shapes": [{ "type": "rect", "width": 100, "height": 100 }], "depth": 10 })).unwrap();
    call(&mut s, "add_hole", serde_json::json!({ "plane": "+Z", "x": 0, "y": 0, "diameter": 4, "through_all": true })).unwrap();
    let hole = s.data().features.last().unwrap().name.clone();
    let v1 = signed_volume(&s.result().polys);
    call(&mut s, "add_pattern", serde_json::json!({ "features": [hole], "kind": "point", "plane": "+Z", "points": [[20, 0], [0, 20], [-20, -20]] })).unwrap();
    let v = signed_volume(&s.result().polys);
    assert!(close(100000.0 - v, 4.0 * (100000.0 - v1)), "{v}");
    let _ = V3::ZERO;
}

#[test]
fn reference_pattern_of_a_cosmetic_thread() {
    // a cosmetic thread has no tool body: each instance is the thread again on the moved face
    let mut m = patterned_holes();
    let r = regen::run(&m);
    let t = &r.topo;
    let wall = (0..t.faces.len()).find(|&f| !t.faces[f].planar && ((t.faces[f].center.x + 30.0).powi(2) + (t.faces[f].center.y + 30.0).powi(2)).sqrt() < 4.0).expect("leader hole wall");
    let FeatureKind::Thread(mut th) = FeatureKind::new_thread() else { unreachable!() };
    th.face = Some(freo::model::flex::face_ref(t, wall));
    th.diameter = Dim::v(6.0);
    th.pitch = Dim::v(1.0);
    th.length = Dim::v(8.0);
    m.features.push(feat(30, FeatureKind::Thread(th)));
    m.features.push(feat(31, reference_pattern(30, None)));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let mut xs: Vec<f64> = r.cosmetics.iter().filter(|c| c.feature == 31).map(|c| c.base.x).collect();
    xs.sort_by(f64::total_cmp);
    assert_eq!(xs.len(), 2);
    assert!((xs[0] - 0.0).abs() < 1e-6 && (xs[1] - 30.0).abs() < 1e-6, "{xs:?}");
    let lead = r.cosmetics.iter().find(|c| c.feature == 30).unwrap();
    for c in r.cosmetics.iter().filter(|c| c.feature == 31) {
        assert!((c.radius - lead.radius).abs() < 1e-12 && (c.length - lead.length).abs() < 1e-12 && (c.base.y - lead.base.y).abs() < 1e-6);
    }
    // the holes grow to Ø 8: the threads follow on every hole
    if let FeatureKind::Hole(h) = &mut m.features.iter_mut().find(|f| f.id == 12).unwrap().kind {
        h.diameter = Dim::v(8.0);
    }
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(r.cosmetics.iter().filter(|c| c.feature == 31).count(), 2);
}

#[test]
fn thread_reference_needs_a_hole_at_every_instance() {
    // the followed hole pattern reaches past the plate (x = 60): no hole wall there → error
    let mut m = patterned_holes();
    if let FeatureKind::Pattern(p) = &mut m.features.iter_mut().find(|f| f.id == 20).unwrap().kind {
        p.count1 = Dim::v(4.0);
    }
    let r = regen::run(&m);
    let t = &r.topo;
    let wall = (0..t.faces.len()).find(|&f| !t.faces[f].planar && ((t.faces[f].center.x + 30.0).powi(2) + (t.faces[f].center.y + 30.0).powi(2)).sqrt() < 4.0).unwrap();
    let FeatureKind::Thread(mut th) = FeatureKind::new_thread() else { unreachable!() };
    th.face = Some(freo::model::flex::face_ref(t, wall));
    th.diameter = Dim::v(6.0);
    m.features.push(feat(30, FeatureKind::Thread(th)));
    m.features.push(feat(31, reference_pattern(30, None)));
    let r = regen::run(&m);
    assert!(r.errors.get(&31).is_some_and(|e| e.contains("Instanz 4") && e.contains("Fläche")), "{:?}", r.errors);
}
