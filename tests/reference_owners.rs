//! Face and edge references remember the feature that made them (`FaceRef::owner`,
//! `EdgeRef::owners`). A reference whose owner is suppressed or deleted makes the child fail
//! with "Referenz fehlt" instead of silently binding to the nearest parallel face of another
//! feature; a face that moved with an upstream change is still found.

use freo::kernel::math::V3;
use freo::model::features::*;
use freo::model::regen;
use freo::sketch::sketch::Sketch;

fn feat(id: u64, kind: FeatureKind) -> Feature {
    Feature { id, name: format!("F{id}"), suppressed: false, hidden: false, kind }
}

fn ext(plane: PlaneRef, sk: Sketch, d: f64) -> FeatureKind {
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(plane);
    e.sketch = sk;
    e.depth = Dim::v(d);
    FeatureKind::Extrude(e)
}

fn zmax(r: &regen::RegenResult) -> f64 {
    r.polys.iter().flat_map(|p| p.v.iter()).map(|v| v.p.z).fold(f64::MIN, f64::max)
}

/// The planar face of the regenerated model whose outward normal is +Z and whose centre is
/// nearest `near`, as the app would pick it (with its owner).
fn pick_top(r: &regen::RegenResult, near: V3) -> FaceRef {
    let t = &r.topo;
    let f = (0..t.faces.len())
        .filter(|&f| t.faces[f].planar && t.faces[f].normal.dot(V3::Z) > 0.999)
        .min_by(|&a, &b| (t.faces[a].center - near).length().partial_cmp(&(t.faces[b].center - near).length()).unwrap())
        .unwrap();
    t.face_ref(f)
}

/// Plate 100 × 60 × 20 (feature 10), boss 20 × 20 × 20 on it at x = 30 (feature 11), and a
/// small block (feature 12) placed on the boss top face, picked with its owner.
fn model() -> ModelData {
    let mut m = ModelData::new_part("P");
    m.features.push(feat(10, ext(PlaneRef::Datum(FRONT_ID), Sketch::rect(100.0, 60.0, 0.0, 0.0), 20.0)));
    m.features.push(feat(11, ext(PlaneRef::Face(FaceRef::at(V3::new(0.0, 0.0, 20.0), V3::Z)), Sketch::rect(20.0, 20.0, 30.0, 0.0), 20.0)));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let top = pick_top(&r, V3::new(30.0, 0.0, 40.0));
    assert_eq!(top.owner, Some(11), "a picked face records the feature that made it");
    m.features.push(feat(12, ext(PlaneRef::Face(top), Sketch::rect(6.0, 6.0, 0.0, 0.0), 5.0)));
    m.next_id = 13;
    m
}

#[test]
fn child_follows_its_parent_face_and_fails_when_the_parent_is_suppressed() {
    let mut m = model();
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!((zmax(&r) - 45.0).abs() < 1e-9, "block on the boss top: {}", zmax(&r));

    let i = m.index_of(11).unwrap();
    m.features[i].suppressed = true;
    let r = regen::run(&m);
    let e = r.errors.get(&12).expect("the block must fail, not move onto the plate");
    assert!(e.contains("Referenz fehlt") && e.contains("F11") && e.contains("unterdrückt"), "{e}");
    assert!((zmax(&r) - 20.0).abs() < 1e-9, "only the plate is left: {}", zmax(&r));

    // Zurückholen: the reference is valid again
    m.features[i].suppressed = false;
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!((zmax(&r) - 45.0).abs() < 1e-9);
}

#[test]
fn deleted_parent_is_reported() {
    let mut m = model();
    m.features.retain(|f| f.id != 11);
    let r = regen::run(&m);
    let e = r.errors.get(&12).expect("child of a deleted feature fails");
    assert!(e.contains("Referenz fehlt") && e.contains("gelöscht"), "{e}");
}

#[test]
fn upstream_dimension_change_keeps_the_reference() {
    let mut m = model();
    // plate 20 → 35 thick: boss top moves to z = 55, the block follows
    if let FeatureKind::Extrude(e) = &mut m.features.iter_mut().find(|f| f.id == 10).unwrap().kind {
        e.depth = Dim::v(35.0);
    }
    // the boss's own placement is a hand-written reference (no owner): it still works by position
    if let FeatureKind::Extrude(e) = &mut m.features.iter_mut().find(|f| f.id == 11).unwrap().kind {
        e.plane = Some(PlaneRef::Face(FaceRef::at(V3::new(0.0, 0.0, 35.0), V3::Z)));
    }
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!((zmax(&r) - 60.0).abs() < 1e-9, "block on the moved boss: {}", zmax(&r));
}

#[test]
fn moved_parent_face_is_found_by_owner_not_by_nearest_parallel_face() {
    let mut m = model();
    // move the boss to x = −30: from the stored point (30, 0, 40) the plate top (z = 20,
    // straight below) is nearer than the boss top (x ∈ [−40, −20]); position alone picks the
    // plate, the owner picks the boss
    if let FeatureKind::Extrude(e) = &mut m.features.iter_mut().find(|f| f.id == 11).unwrap().kind {
        e.sketch = Sketch::rect(20.0, 20.0, -30.0, 0.0);
    }
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!((zmax(&r) - 45.0).abs() < 1e-9, "block stays on the boss: {}", zmax(&r));
    // (sketch coordinates on a face frame are measured from the world origin projected onto
    // the face, so the block keeps x = 0; what matters is the plane it sits on: z = 40)
    let block_bottom = r.polys.iter().flat_map(|p| p.v.iter()).filter(|v| v.p.z > 20.0 + 1e-6).map(|v| v.p.z).fold(f64::MAX, f64::min);
    assert!((block_bottom - 40.0).abs() < 1e-9, "block starts on the boss top plane: {block_bottom}");

    // the same model with an owner-less (old-file) reference keeps the old behaviour
    let mut old = m.clone();
    if let FeatureKind::Extrude(e) = &mut old.features.iter_mut().find(|f| f.id == 12).unwrap().kind {
        if let Some(PlaneRef::Face(f)) = &mut e.plane {
            f.owner = None;
        }
    }
    let r = regen::run(&old);
    let on_plate = r.polys.iter().flat_map(|p| p.v.iter()).any(|v| (v.p.z - 25.0).abs() < 1e-9);
    assert!(on_plate && (zmax(&r) - 40.0).abs() < 1e-9, "position-only match puts the block on the plate (top z = 25)");
}

#[test]
fn edge_reference_fails_when_its_feature_is_suppressed() {
    let mut m = model();
    m.features.retain(|f| f.id != 12);
    let r = regen::run(&m);
    let t = &r.topo;
    // a vertical edge of the boss (between two side faces of feature 11)
    let ci = (0..t.chains.len())
        .find(|&c| t.chain_owners(c) == Some([11, 11]) && t.chains[c].points.iter().all(|p| p.z >= 20.0 - 1e-9))
        .expect("boss edge");
    let er = t.edge_ref(ci);
    assert_eq!(er.owners, Some([11, 11]));
    let FeatureKind::Round(mut rd) = FeatureKind::Round(RoundDef { sets: vec![RoundSet::new(2.0)], transitions: vec![], surface: false, fine: false }) else { unreachable!() };
    rd.sets[0].edges = vec![er];
    m.features.push(feat(13, FeatureKind::Round(rd)));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let i = m.index_of(11).unwrap();
    m.features[i].suppressed = true;
    let r = regen::run(&m);
    let e = r.errors.get(&13).expect("round on a suppressed boss edge fails");
    assert!(e.contains("Referenz fehlt"), "{e}");
}

#[test]
fn owners_survive_saving_and_old_files_still_load() {
    let m = model();
    let json = serde_json::to_string(&m).unwrap();
    assert!(json.contains("\"owner\":11"), "owner is written");
    let back: ModelData = serde_json::from_str(&json).unwrap();
    assert_eq!(back, m);
    let r = regen::run(&back);
    assert!(r.errors.is_empty(), "{:?}", r.errors);

    // a reference without an owner (files before this field) reads as None and is not written
    let old = r#"{"point":[1.0,2.0,3.0],"normal":[0.0,0.0,1.0]}"#;
    let f: FaceRef = serde_json::from_str(old).unwrap();
    assert_eq!(f.owner, None);
    assert!(!serde_json::to_string(&f).unwrap().contains("owner"));
    let e: freo::kernel::topology::EdgeRef =
        serde_json::from_str(r#"{"a":[0,0,0],"m":[1,0,0],"b":[2,0,0],"n1":[0,0,1],"n2":[0,1,0],"closed":false}"#).unwrap();
    assert_eq!(e.owners, None);
}

#[test]
fn app_finds_the_parent_through_the_recorded_owner() {
    use freo::app::App;
    let mut app = App::new(None);
    app.data = model();
    app.regenerate(false);
    assert!(app.result.errors.is_empty(), "{:?}", app.result.errors);
    assert!(app.feature_parents(12).contains(&11), "{:?}", app.feature_parents(12));
    assert_eq!(app.feature_descendants(&[11]), vec![12]);
    // the boss far away from the block's stored point: the geometric 8 % heuristic alone would
    // not connect them, the owner does
    if let FeatureKind::Extrude(e) = &mut app.data.features.iter_mut().find(|f| f.id == 11).unwrap().kind {
        e.sketch = Sketch::rect(20.0, 20.0, -45.0, 0.0);
    }
    app.regenerate(false);
    assert!(app.feature_parents(12).contains(&11));
}

/// A file written before owners existed: strip every owner, as an old file has none.
fn strip_owners(m: &ModelData) -> ModelData {
    let mut v = serde_json::to_value(m).unwrap();
    fn walk(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Object(o) => {
                o.remove("owner");
                o.remove("owners");
                o.values_mut().for_each(walk);
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(walk),
            _ => {}
        }
    }
    walk(&mut v);
    serde_json::from_value(v).unwrap()
}

#[test]
fn old_files_get_their_owners_when_opened() {
    let old = strip_owners(&model());
    assert!(!serde_json::to_string(&old).unwrap().contains("owner"));
    let (anchored, n) = regen::anchor_references(&old);
    // the boss's placement face (owner: plate) and the block's (owner: boss)
    assert_eq!(n, 2);
    // geometry is unchanged by anchoring
    let (a, b) = (regen::run(&old), regen::run(&anchored));
    assert_eq!(a.polys.len(), b.polys.len());
    assert!((zmax(&a) - zmax(&b)).abs() < 1e-12);
    // and from now on the old file behaves like a new one
    let mut m = anchored;
    m.features.iter_mut().find(|f| f.id == 11).unwrap().suppressed = true;
    let r = regen::run(&m);
    assert!(r.errors.get(&12).is_some_and(|e| e.contains("Referenz fehlt")), "{:?}", r.errors);
    // anchoring twice changes nothing
    let (again, n2) = regen::anchor_references(&regen::anchor_references(&old).0);
    assert_eq!(n2, 0);
    assert_eq!(again, regen::anchor_references(&old).0);
}

#[test]
fn opening_an_old_file_through_mcp_anchors_its_references() {
    let dir = std::env::temp_dir().join(format!("freo_refowners_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("old.swprt");
    std::fs::write(&p, serde_json::to_string(&strip_owners(&model())).unwrap()).unwrap();
    let mut s = freo::mcp::Session::new();
    let a = serde_json::json!({ "path": p.to_string_lossy() });
    s.call("open_model", a.as_object().unwrap()).unwrap();
    // the MCP server refuses a change that makes a feature fail and rolls it back; the reason it
    // gives shows that the old reference now knows its parent
    let a = serde_json::json!({ "features": [11] });
    let e = s.call("suppress_features", a.as_object().unwrap()).err().expect("suppressing the parent alone is refused");
    assert!(e.contains("Referenz fehlt") && e.contains("F11"), "{e}");
    assert!(s.result().errors.is_empty(), "rolled back: {:?}", s.result().errors);
}
