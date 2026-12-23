//! Flächen desselben Features mit gleicher Normale (G-004): die Referenz merkt sich, welches
//! Skizzenelement die Fläche erzeugt hat, und findet sie auch, wenn sie an einer parallelen
//! Fläche desselben Features vorbeiwandert. Kanten ebenso; alte Dateien bekommen den Schlüssel
//! beim Öffnen.

use freo::kernel::math::V3;
use freo::model::features::*;
use freo::model::regen;
use freo::sketch::sketch::Sketch;
use glam::DVec2 as V2;

fn feat(id: u64, kind: FeatureKind) -> Feature {
    Feature { id, name: format!("F{id}"), suppressed: false, hidden: false, kind }
}

/// Stepped profile on VORNE, 20 deep: low step top at y = `low` (x 20…40), high step top at
/// y = 30 (x 0…20). Returns the sketch and the point ids of the low step's top corners.
fn step(low: f64) -> (Sketch, [i64; 2]) {
    let mut s = Sketch::default();
    let pts = [V2::new(0.0, 0.0), V2::new(40.0, 0.0), V2::new(40.0, low), V2::new(20.0, low), V2::new(20.0, 30.0), V2::new(0.0, 30.0)];
    let ids: Vec<i64> = pts.iter().map(|p| s.add_point(*p)).collect();
    for i in 0..ids.len() {
        s.add_line(ids[i], ids[(i + 1) % ids.len()]);
    }
    (s, [ids[2], ids[3]])
}

fn model() -> (ModelData, [i64; 2]) {
    let mut m = ModelData::new_part("T");
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(PlaneRef::Datum(FRONT_ID));
    let (s, low) = step(10.0);
    e.sketch = s;
    e.depth = Dim::v(20.0);
    m.features.push(feat(10, FeatureKind::Extrude(e)));
    (m, low)
}

/// Move the low step's top to height y.
fn set_low(m: &mut ModelData, ids: [i64; 2], y: f64) {
    if let FeatureKind::Extrude(e) = &mut m.features.iter_mut().find(|f| f.id == 10).unwrap().kind {
        for p in e.sketch.points.iter_mut() {
            if ids.contains(&p.id) {
                p.p.y = y;
            }
        }
    }
}

fn ymax_of(r: &regen::RegenResult, id: u64) -> f64 {
    let tags: std::collections::HashSet<u32> = r.tag_owner.iter().filter(|(_, o)| **o == id).map(|(t, _)| *t).collect();
    r.polys.iter().filter(|p| tags.contains(&p.tag)).flat_map(|p| p.v.iter().map(|v| v.p.y)).fold(f64::MIN, f64::max)
}

fn low_face(r: &regen::RegenResult) -> FaceRef {
    let t = &r.topo;
    let f = (0..t.faces.len()).find(|&f| t.faces[f].planar && t.faces[f].normal.dot(V3::Y) > 0.999 && (t.faces[f].center.y - 10.0).abs() < 1e-9).unwrap();
    t.face_ref(f)
}

#[test]
fn a_face_is_found_after_it_passes_its_parallel_sibling() {
    let (mut m, low) = model();
    let r = regen::run(&m);
    let face = low_face(&r);
    assert!(face.key.is_some(), "extruded faces carry their generator key");
    // a 6 × 6 × 5 block on the low step
    let FeatureKind::Extrude(mut b) = FeatureKind::new_extrude() else { unreachable!() };
    b.plane = Some(PlaneRef::Face(face));
    b.sketch = Sketch::rect(6.0, 6.0, 30.0, -10.0);
    b.depth = Dim::v(5.0);
    m.features.push(feat(11, FeatureKind::Extrude(b)));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!((ymax_of(&r, 11) - 15.0).abs() < 1e-9);

    // the low step rises to 40, past the high step (30): the block follows its own face
    set_low(&mut m, low, 40.0);
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!((ymax_of(&r, 11) - 45.0).abs() < 1e-9, "on the moved face, not on the high step: {}", ymax_of(&r, 11));

    // control: the same reference without its key goes to the nearer high step (y = 30), where
    // the block ends up inside the risen step and leaves no face of its own
    let mut nokey = m.clone();
    if let FeatureKind::Extrude(b) = &mut nokey.features.iter_mut().find(|f| f.id == 11).unwrap().kind {
        if let Some(PlaneRef::Face(f)) = &mut b.plane {
            f.key = None;
        }
    }
    let rn = regen::run(&nokey);
    assert!(ymax_of(&rn, 11) < 44.0, "positional match takes the wrong face: {}", ymax_of(&rn, 11));
    assert!((rn.frames[&11].origin.y - 30.0).abs() < 1e-9, "placed on the high step");
}

#[test]
fn an_edge_is_found_by_its_faces_generators() {
    let (mut m, low) = model();
    let r = regen::run(&m);
    let t = &r.topo;
    // the front edge of the low step's top: between the +Y face at y = 10 and the +Z cap
    let c = (0..t.chains.len())
        .find(|&c| t.chains[c].points.iter().all(|p| (p.y - 10.0).abs() < 1e-9 && (p.z - 20.0).abs() < 1e-9 && p.x > 19.0))
        .unwrap();
    let e = t.edge_ref(c);
    assert!(e.keys.is_some());
    set_low(&mut m, low, 40.0);
    let r = regen::run(&m);
    let t = &r.topo;
    let found = t.match_chain(&e).unwrap();
    assert!(t.chains[found].points.iter().all(|p| (p.y - 40.0).abs() < 1e-9), "edge followed its faces");
}

#[test]
fn keys_save_and_old_files_get_them() {
    let (mut m, _) = model();
    let r = regen::run(&m);
    let face = low_face(&r);
    let FeatureKind::Extrude(mut b) = FeatureKind::new_extrude() else { unreachable!() };
    b.plane = Some(PlaneRef::Face(face));
    b.sketch = Sketch::rect(6.0, 6.0, 30.0, -10.0);
    b.depth = Dim::v(5.0);
    m.features.push(feat(11, FeatureKind::Extrude(b)));
    let back: ModelData = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
    assert_eq!(back, m);
    // an older file: owner but no key, or neither
    let mut old = m.clone();
    if let FeatureKind::Extrude(b) = &mut old.features.iter_mut().find(|f| f.id == 11).unwrap().kind {
        if let Some(PlaneRef::Face(f)) = &mut b.plane {
            f.key = None;
            f.owner = None;
        }
    }
    let (anchored, n) = regen::anchor_references(&old);
    assert!(n >= 1);
    let FeatureKind::Extrude(b) = &anchored.features.iter().find(|f| f.id == 11).unwrap().kind else { unreachable!() };
    let Some(PlaneRef::Face(f)) = b.plane else { panic!() };
    assert_eq!((f.owner, f.key), (face.owner, face.key));
    assert_eq!(regen::anchor_references(&anchored).1, 0, "idempotent");
}
