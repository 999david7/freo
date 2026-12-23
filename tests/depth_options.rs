//! Profil-Tiefenoptionen: Seite 2 „Bis zur nächsten“ und „Bis zur ausgewählten“ (Ebene oder
//! Bezugspunkt), Seite 1 bis zu einem Bezugspunkt, Drehen mit zweiter Seite; Eltern-KE der
//! Endreferenzen, alte Dateien, MCP.

use freo::kernel::math::V3;
use freo::model::features::*;
use freo::model::regen;
use freo::sketch::sketch::Sketch;
use glam::DVec2 as V2;

fn feat(id: u64, kind: FeatureKind) -> Feature {
    Feature { id, name: format!("F{id}"), suppressed: false, hidden: false, kind }
}

fn volume(r: &regen::RegenResult) -> f64 {
    r.polys
        .iter()
        .map(|p| {
            let v: Vec<V3> = p.v.iter().map(|x| x.p).collect();
            (1..v.len() - 1).map(|k| v[0].dot(v[k].cross(v[k + 1]))).sum::<f64>() / 6.0
        })
        .sum()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-8 * b.abs().max(1.0)
}

fn bbox(r: &regen::RegenResult) -> (V3, V3) {
    r.polys.iter().flat_map(|p| p.v.iter().map(|x| x.p)).fold((V3::splat(f64::MAX), V3::splat(f64::MIN)), |(a, b), v| (a.min(v), b.max(v)))
}

fn offset_plane(id: u64, off: f64) -> Feature {
    let mut d = DatumPlaneDef::builtin(PlaneKind::Offset);
    d.reference = Some(PlaneRef::Datum(FRONT_ID));
    d.offset = Dim::v(off);
    feat(id, FeatureKind::DatumPlane(d))
}

fn ext(plane: PlaneRef, w: f64, h: f64, depth: f64) -> ExtrudeDef {
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(plane);
    e.sketch = Sketch::rect(w, h, 0.0, 0.0);
    e.depth = Dim::v(depth);
    e
}

/// Plate 60 × 60 × 10 on VORNE, DTM at z = 30, a 10 × 10 post sketched on DTM going up 5.
fn post_model(side2: Side2) -> ModelData {
    let mut m = ModelData::new_part("D");
    m.features.push(feat(10, FeatureKind::Extrude(ext(PlaneRef::Datum(FRONT_ID), 60.0, 60.0, 10.0))));
    m.features.push(offset_plane(11, 30.0));
    let mut e = ext(PlaneRef::Datum(11), 10.0, 10.0, 5.0);
    e.side2 = side2;
    m.features.push(feat(12, FeatureKind::Extrude(e)));
    m
}

fn post(m: &mut ModelData) -> &mut ExtrudeDef {
    match &mut m.features.iter_mut().find(|f| f.id == 12).unwrap().kind {
        FeatureKind::Extrude(e) => e,
        _ => unreachable!(),
    }
}

#[test]
fn side_two_up_to_the_next_surface() {
    let mut m = post_model(Side2::ToNext);
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    // post from the plate top (z = 10) to z = 35
    assert!(close(volume(&r), 36000.0 + 100.0 * 25.0), "{}", volume(&r));
    let (lo, hi) = bbox(&r);
    assert!((hi.z - 35.0).abs() < 1e-9 && lo.z.abs() < 1e-9);
    // a thicker plate: the post follows (plate top z = 20)
    if let FeatureKind::Extrude(x) = &mut m.features.iter_mut().find(|f| f.id == 10).unwrap().kind {
        x.depth = Dim::v(20.0);
    }
    let r = regen::run(&m);
    assert!(close(volume(&r), 72000.0 + 100.0 * 15.0), "{}", volume(&r));
    // nothing below: reported
    m.features.retain(|f| f.id != 10);
    assert!(regen::run(&m).errors.get(&12).is_some_and(|e| e.contains("Seite 2")));
}

#[test]
fn side_two_up_to_a_plane_or_a_point() {
    let mut m = post_model(Side2::ToSelected);
    m.features.retain(|f| f.id != 10);
    post(&mut m).to_ref2 = Some(PlaneRef::Datum(FRONT_ID));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(close(volume(&r), 100.0 * 35.0), "z 0…35: {}", volume(&r));

    // up to a datum point at z = 12 (anywhere sideways)
    m.features.insert(1, feat(13, FeatureKind::DatumPoint(DatumPointDef::xyz(50.0, -40.0, 12.0))));
    post(&mut m).to_point2 = Some(13);
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(close(volume(&r), 100.0 * 23.0), "z 12…35: {}", volume(&r));
    // the point on the wrong side
    if let FeatureKind::DatumPoint(p) = &mut m.features.iter_mut().find(|f| f.id == 13).unwrap().kind {
        p.z = Dim::v(40.0);
    }
    assert!(regen::run(&m).errors.get(&12).is_some_and(|e| e.contains("zweiten Seite")));
    // the end references are parents
    let refs = m.features.iter().find(|f| f.id == 12).unwrap().kind.references();
    assert!(refs.contains(&13) && refs.contains(&11), "{refs:?}");
}

#[test]
fn side_one_up_to_a_datum_point() {
    let mut m = ModelData::new_part("P");
    m.features.push(offset_plane(11, 30.0));
    m.features.push(feat(13, FeatureKind::DatumPoint(DatumPointDef::xyz(3.0, 4.0, 42.0))));
    let mut e = ext(PlaneRef::Datum(11), 10.0, 10.0, 5.0);
    e.depth_type = DepthType::ToSelected;
    e.to_point = Some(13);
    m.features.push(feat(12, FeatureKind::Extrude(e)));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(close(volume(&r), 100.0 * 12.0), "{}", volume(&r));
    // the point moves: the depth follows
    if let FeatureKind::DatumPoint(p) = &mut m.features.iter_mut().find(|f| f.id == 13).unwrap().kind {
        p.z = Dim::v(50.0);
    }
    assert!(close(volume(&regen::run(&m)), 100.0 * 20.0));
    // behind the sketch plane
    if let FeatureKind::DatumPoint(p) = &mut m.features.iter_mut().find(|f| f.id == 13).unwrap().kind {
        p.z = Dim::v(10.0);
    }
    assert!(regen::run(&m).errors.get(&12).is_some_and(|e| e.contains("Profilrichtung")));
    // the point suppressed
    m.features.iter_mut().find(|f| f.id == 13).unwrap().suppressed = true;
    assert!(regen::run(&m).errors.contains_key(&12));
}

#[test]
fn revolve_with_a_second_side() {
    // ring section x 10…20, y 0…10 on VORNE, axis = Y
    let mk = |angle: f64, angle2: Option<f64>| {
        let FeatureKind::Revolve(mut d) = FeatureKind::new_revolve() else { unreachable!() };
        d.plane = Some(PlaneRef::Datum(FRONT_ID));
        let mut s = Sketch::rect(10.0, 10.0, 15.0, 5.0);
        let a = s.add_point(V2::new(0.0, -5.0));
        let b = s.add_point(V2::new(0.0, 15.0));
        s.add_entity(freo::sketch::sketch::SkKind::Line, vec![a, b], 0.0, false, true);
        d.sketch = s;
        d.angle = Dim::v(angle);
        d.angle2 = angle2.map(Dim::v);
        let mut m = ModelData::new_part("R");
        m.features.push(feat(10, FeatureKind::Revolve(d)));
        m
    };
    let one = regen::run(&mk(135.0, None));
    let two = regen::run(&mk(90.0, Some(45.0)));
    assert!(one.errors.is_empty() && two.errors.is_empty(), "{:?} {:?}", one.errors, two.errors);
    assert!(close(volume(&two), volume(&one)), "same sweep, other start: {} {}", volume(&two), volume(&one));
    // the section plane z = 0 is now inside the sweep: points on both sides of VORNE
    let (lo, hi) = bbox(&two);
    assert!(lo.z < -5.0 && hi.z > 5.0, "{lo:?} {hi:?}");
    let (lo1, _) = bbox(&one);
    assert!(lo1.z > -1e-9 || bbox(&one).1.z < 1e-9, "one side only");
    // more than a full turn is refused
    assert!(regen::run(&mk(300.0, Some(90.0))).errors.contains_key(&10));
    // the symmetric option ignores side 2
    let mut sym = mk(90.0, Some(45.0));
    if let FeatureKind::Revolve(d) = &mut sym.features.iter_mut().find(|f| f.id == 10).unwrap().kind {
        d.symmetric = true;
    }
    let s = regen::run(&sym);
    assert!(s.errors.is_empty());
    assert!(close(volume(&s), volume(&one) * 90.0 / 135.0), "{}", volume(&s));
}

#[test]
fn old_files_keep_their_depths() {
    let FeatureKind::Extrude(e) = FeatureKind::new_extrude() else { unreachable!() };
    let mut v = serde_json::to_value(&e).unwrap();
    let o = v.as_object_mut().unwrap();
    for k in ["to_point", "to_ref2", "to_point2"] {
        assert!(!o.contains_key(k), "unused fields are not written: {k}");
    }
    let back: ExtrudeDef = serde_json::from_value(v).unwrap();
    assert_eq!(back, e);
    let FeatureKind::Revolve(r) = FeatureKind::new_revolve() else { unreachable!() };
    let mut v = serde_json::to_value(&r).unwrap();
    v.as_object_mut().unwrap().remove("angle2");
    assert_eq!(serde_json::from_value::<RevolveDef>(v).unwrap(), r);
    let mut m = post_model(Side2::ToNext);
    post(&mut m).to_point2 = Some(99);
    let back: ModelData = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
    assert_eq!(back, m);
}

#[test]
fn mcp_depth_options() {
    let mut s = freo::mcp::Session::new();
    let call = |s: &mut freo::mcp::Session, n: &str, a: serde_json::Value| s.call(n, a.as_object().unwrap()).map(|_| ()).map_err(|e| format!("{n}: {e}"));
    call(&mut s, "new_part", serde_json::json!({ "name": "D" })).unwrap();
    call(&mut s, "add_extrude", serde_json::json!({ "plane": "FRONT", "shapes": [{ "type": "rect", "width": 60, "height": 60 }], "depth": 10 })).unwrap();
    call(&mut s, "add_datum_plane", serde_json::json!({ "reference": "FRONT", "offset": 30 })).unwrap();
    call(&mut s, "add_feature_json", serde_json::json!({ "kind": { "DatumPoint": { "x": "0", "y": "0", "z": "40" } }, "name": "TOP_PT" })).unwrap();
    call(&mut s, "add_extrude", serde_json::json!({ "plane": "DTM1", "shapes": [{ "type": "rect", "width": 10, "height": 10 }], "depth_type": "to_selected", "to": { "point": "TOP_PT" }, "side2": "to_next" })).unwrap();
    assert!(close(volume(s.result()), 36000.0 + 100.0 * 30.0), "{}", volume(s.result()));
    assert!(call(&mut s, "add_extrude", serde_json::json!({ "plane": "DTM1", "shapes": [{ "type": "rect", "width": 4, "height": 4 }], "depth_type": "to_selected" })).unwrap_err().contains("to"));
    call(&mut s, "add_revolve", serde_json::json!({ "plane": "FRONT", "shapes": [
        { "type": "centerline", "from": [0, -10], "to": [0, 10] },
        { "type": "rect", "width": 5, "height": 5, "cx": 40, "cy": 2.5 }
    ], "angle": 30, "angle2": 30 })).unwrap();
}

/// Horizontal cylinder r = 20 along X (x −30…30) and a 6 × 6 post sketched at y = 50 going down
/// "Durch bis" its curved face.
fn post_on_cylinder() -> (ModelData, regen::RegenResult) {
    let mut m = ModelData::new_part("C");
    let FeatureKind::Extrude(mut c) = FeatureKind::new_extrude() else { unreachable!() };
    c.plane = Some(PlaneRef::Datum(RIGHT_ID));
    c.sketch = freo::sketch::sketch::Sketch::circle(20.0, 0.0, 0.0);
    c.depth_type = DepthType::Symmetric;
    c.depth = Dim::v(60.0);
    m.features.push(feat(10, FeatureKind::Extrude(c)));
    let mut d = DatumPlaneDef::builtin(PlaneKind::Offset);
    d.reference = Some(PlaneRef::Datum(TOP_ID));
    d.offset = Dim::v(50.0);
    m.features.push(feat(11, FeatureKind::DatumPlane(d)));
    let r = regen::run(&m);
    (m, r)
}

fn owned_ys(r: &regen::RegenResult, id: u64) -> Vec<f64> {
    let tags: std::collections::HashSet<u32> = r.tag_owner.iter().filter(|(_, o)| **o == id).map(|(t, _)| *t).collect();
    r.polys.iter().filter(|p| tags.contains(&p.tag)).flat_map(|p| p.v.iter().map(|v| v.p.y)).collect()
}

#[test]
fn through_until_a_cylinder() {
    let (mut m, r) = post_on_cylinder();
    let t = &r.topo;
    let side = (0..t.faces.len()).find(|&f| !t.faces[f].planar).unwrap();
    let mut e = ext(PlaneRef::Datum(11), 6.0, 6.0, 5.0);
    e.depth_type = DepthType::ThroughUntil;
    e.until_face = Some(freo::model::flex::face_ref(t, side));
    e.flip = true;
    m.features.push(feat(12, FeatureKind::Extrude(e)));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let ys = owned_ys(&r, 12);
    let lo = ys.iter().cloned().fold(f64::MAX, f64::min);
    // the post ends on the cylinder: at the corners z = ±3 the surface is at √391 = 19.77
    assert!(lo > 391f64.sqrt() - 0.1 && lo < 20.0 + 1e-9, "post bottom on the surface: {lo}");
    // nothing of the post below the cylinder (the far side is not reached)
    let (_, hi) = bbox(&r);
    assert!((hi.y - 50.0).abs() < 1e-9);
    let (lo_all, _) = bbox(&r);
    assert!((lo_all.y + 20.0).abs() < 0.05, "the part ends at the cylinder bottom: {}", lo_all.y);
    // the cylinder grows (r 20 → 25): the post follows
    if let FeatureKind::Extrude(c) = &mut m.features.iter_mut().find(|f| f.id == 10).unwrap().kind {
        c.sketch.entities[0].r = 25.0;
    }
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let lo = owned_ys(&r, 12).iter().cloned().fold(f64::MAX, f64::min);
    assert!(lo > 616f64.sqrt() - 0.1 && lo < 25.0 + 1e-9, "{lo}");
}

#[test]
fn through_until_a_plane_and_errors() {
    let mut m = post_model(Side2::None);
    let r = regen::run(&m);
    let t = &r.topo;
    let top = (0..t.faces.len()).find(|&f| t.faces[f].planar && t.faces[f].normal.z > 0.999 && (t.faces[f].center.z - 10.0).abs() < 1e-9).unwrap();
    let e = post(&mut m);
    e.depth_type = DepthType::ThroughUntil;
    e.until_face = Some(t.face_ref(top));
    e.flip = true;
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(close(volume(&r), 36000.0 + 100.0 * 20.0), "post z 10…30: {}", volume(&r));
    post(&mut m).until_face = None;
    assert!(regen::run(&m).errors.get(&12).is_some_and(|e| e.contains("Durch bis")));
}

#[test]
fn mcp_through_until() {
    let mut s = freo::mcp::Session::new();
    let call = |s: &mut freo::mcp::Session, n: &str, a: serde_json::Value| s.call(n, a.as_object().unwrap()).map(|_| ()).map_err(|e| format!("{n}: {e}"));
    call(&mut s, "new_part", serde_json::json!({ "name": "D" })).unwrap();
    call(&mut s, "add_extrude", serde_json::json!({ "plane": "FRONT", "shapes": [{ "type": "rect", "width": 60, "height": 60 }], "depth": 10 })).unwrap();
    call(&mut s, "add_datum_plane", serde_json::json!({ "reference": "FRONT", "offset": 30 })).unwrap();
    call(&mut s, "add_extrude", serde_json::json!({ "plane": "DTM1", "shapes": [{ "type": "rect", "width": 10, "height": 10 }], "depth_type": "through_until", "until": "+Z", "flip": true })).unwrap();
    assert!(close(volume(s.result()), 36000.0 + 100.0 * 20.0), "{}", volume(s.result()));
}
