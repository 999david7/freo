//! Referenzen ersetzen: Skizzier-/Platzierungsebenen, Flächen und Kanten eines KE durch andere
//! Referenzen ersetzen, mit Prüfung von Typ und Reihenfolge. Referenzwerte: Lage der Quader
//! (Ebenenabstand exakt), unverändertes Volumen bei symmetrischer Ersetzung.

use freo::model::features::*;
use freo::model::regen;
use freo::sketch::sketch::Sketch;

fn feat(id: u64, kind: FeatureKind) -> Feature {
    Feature { id, name: format!("F{id}"), suppressed: false, hidden: false, kind }
}

fn offset_plane(id: u64, off: f64) -> Feature {
    let mut d = DatumPlaneDef::builtin(PlaneKind::Offset);
    d.reference = Some(PlaneRef::Datum(FRONT_ID));
    d.offset = Dim::v(off);
    feat(id, FeatureKind::DatumPlane(d))
}

fn block(id: u64, plane: PlaneRef, w: f64, depth: f64, x: f64) -> Feature {
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(plane);
    e.sketch = Sketch::rect(w, w, x, 0.0);
    e.depth = Dim::v(depth);
    feat(id, FeatureKind::Extrude(e))
}

fn plane_of(m: &ModelData, id: u64) -> PlaneRef {
    match &m.feature(id).unwrap().kind {
        FeatureKind::Extrude(e) => e.plane.unwrap(),
        _ => unreachable!(),
    }
}

/// Datum DTM (z = 30), block on FRONT (z 0…10).
fn model() -> ModelData {
    let mut m = ModelData::new_part("R");
    m.features.push(offset_plane(10, 30.0));
    m.features.push(block(11, PlaneRef::Datum(FRONT_ID), 20.0, 10.0, 0.0));
    m
}

#[test]
fn sketch_plane_to_datum_and_back() {
    let mut m = model();
    assert_eq!(list_refs(&m.feature(11).unwrap().kind), vec![RefItem::Datum(FRONT_ID)]);
    let changed = m.replace_references(&RefItem::Datum(FRONT_ID), &RefItem::Datum(10), &[11]).unwrap();
    assert_eq!(changed, vec![11]);
    assert_eq!(plane_of(&m, 11), PlaneRef::Datum(10));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!((r.topo.bbox.min.z - 30.0).abs() < 1e-9 && (r.topo.bbox.max.z - 40.0).abs() < 1e-9, "{:?}", r.topo.bbox);
    // the datum plane itself still refers to FRONT: only the chosen feature changed
    assert!(matches!(&m.feature(10).unwrap().kind, FeatureKind::DatumPlane(d) if d.reference == Some(PlaneRef::Datum(FRONT_ID))));
    m.replace_references(&RefItem::Datum(10), &RefItem::Datum(FRONT_ID), &[11]).unwrap();
    let r = regen::run(&m);
    assert!((r.topo.bbox.min.z).abs() < 1e-9 && (r.topo.bbox.max.z - 10.0).abs() < 1e-9);
}

#[test]
fn datum_to_face_and_face_to_datum() {
    let mut m = model();
    m.features.push(block(12, PlaneRef::Datum(FRONT_ID), 6.0, 5.0, 0.0));
    let top = {
        let r = regen::run(&m);
        let t = &r.topo;
        let f = (0..t.faces.len()).find(|&f| t.faces[f].planar && t.faces[f].normal.z > 0.999 && (t.faces[f].center.z - 10.0).abs() < 1e-9).unwrap();
        t.face_ref(f)
    };
    assert_eq!(top.owner, Some(11));
    // the second block now stands on the top face of the first: z 10…15
    m.replace_references(&RefItem::Datum(FRONT_ID), &RefItem::Face(top), &[12]).unwrap();
    assert!(matches!(plane_of(&m, 12), PlaneRef::Face(_)));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!((r.topo.bbox.max.z - 15.0).abs() < 1e-9, "{:?}", r.topo.bbox);
    // and onto the datum plane DTM (z 30…35) instead of the face
    m.replace_references(&RefItem::Face(top), &RefItem::Datum(10), &[12]).unwrap();
    assert_eq!(plane_of(&m, 12), PlaneRef::Datum(10));
    let r = regen::run(&m);
    assert!((r.topo.bbox.max.z - 35.0).abs() < 1e-9, "{:?}", r.topo.bbox);
}

#[test]
fn everywhere_or_one_feature() {
    let mut m = model();
    m.features.push(block(12, PlaneRef::Datum(FRONT_ID), 6.0, 4.0, 40.0));
    let changed = m.clone().replace_references(&RefItem::Datum(FRONT_ID), &RefItem::Datum(TOP_ID), &[]).unwrap();
    // the datum plane DTM, both blocks
    assert_eq!(changed, vec![10, 11, 12]);
    let mut m2 = m.clone();
    m2.features.retain(|f| f.id != 10);
    let changed = m2.replace_references(&RefItem::Datum(FRONT_ID), &RefItem::Datum(RIGHT_ID), &[]).unwrap();
    assert_eq!(changed, vec![11, 12]);
    assert!(regen::run(&m2).errors.is_empty());
}

#[test]
fn errors() {
    let mut m = model();
    // a later feature cannot be the new reference
    m.features.push(offset_plane(12, 50.0));
    let e = m.replace_references(&RefItem::Datum(FRONT_ID), &RefItem::Datum(12), &[11]).unwrap_err();
    assert!(e.contains("erst danach"), "{e}");
    // a plane cannot become an axis
    m.features.insert(1, feat(13, FeatureKind::DatumAxis(DatumAxisDef::new(AxisKind::World))));
    let e = m.replace_references(&RefItem::Datum(FRONT_ID), &RefItem::Datum(13), &[11]).unwrap_err();
    assert!(e.contains("Ebene erwartet"), "{e}");
    // unused, identical, not a datum
    assert!(m.replace_references(&RefItem::Datum(RIGHT_ID), &RefItem::Datum(10), &[11]).unwrap_err().contains("Kein KE"));
    assert!(m.replace_references(&RefItem::Datum(10), &RefItem::Datum(10), &[]).unwrap_err().contains("gleich"));
    assert!(m.replace_references(&RefItem::Datum(FRONT_ID), &RefItem::Datum(11), &[]).is_err());
    // nothing was changed by the failed attempts
    assert_eq!(plane_of(&m, 11), PlaneRef::Datum(FRONT_ID));
}

#[test]
fn round_edge_replaced() {
    let mut m = model();
    let edges = {
        let r = regen::run(&m);
        let t = &r.topo;
        // the four edges parallel to Z of the block
        let mut v: Vec<usize> = (0..t.chains.len())
            .filter(|&i| {
                let c = &t.chains[i];
                !c.closed && (c.points[0] - *c.points.last().unwrap()).normalize().z.abs() > 0.999
            })
            .collect();
        v.sort_by(|a, b| t.chains[*a].mid().x.partial_cmp(&t.chains[*b].mid().x).unwrap().then(t.chains[*a].mid().y.partial_cmp(&t.chains[*b].mid().y).unwrap()));
        v.iter().map(|&i| t.edge_ref(i)).collect::<Vec<_>>()
    };
    assert_eq!(edges.len(), 4);
    let FeatureKind::Round(mut rd) = FeatureKind::new_round() else { unreachable!() };
    rd.sets[0].edges = vec![edges[0]];
    m.features.push(feat(12, FeatureKind::Round(rd)));
    let v0 = freo::kernel::csg::signed_volume(&regen::run(&m).polys);
    m.replace_references(&RefItem::Edge(edges[0]), &RefItem::Edge(edges[3]), &[12]).unwrap();
    let FeatureKind::Round(rd) = &m.feature(12).unwrap().kind else { unreachable!() };
    assert_eq!(rd.sets[0].edges[0], edges[3]);
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    // the same round on the opposite corner of the square block: the same volume
    let v1 = freo::kernel::csg::signed_volume(&r.polys);
    assert!((v1 - v0).abs() < 1e-8 * 4000.0, "{v0} {v1}");
    assert!(v1 < 4000.0 - 1.0);
    // an edge cannot replace a face reference and so on
    assert!(m.replace_references(&RefItem::Edge(edges[3]), &RefItem::Datum(10), &[12]).unwrap_err().contains("Kante erwartet"));
}

#[test]
fn mcp() {
    let mut s = freo::mcp::Session::new();
    let mut call = |n: &str, a: serde_json::Value| s.call(n, a.as_object().unwrap()).map(|o| o.value).map_err(|e| format!("{n}: {e}"));
    call("new_part", serde_json::json!({ "name": "R" })).unwrap();
    let d = call("add_datum_plane", serde_json::json!({ "reference": "FRONT", "offset": 30 })).unwrap();
    let b = call("add_extrude", serde_json::json!({ "plane": "FRONT", "shapes": [{ "type": "rect", "width": 20, "height": 20 }], "depth": 10 })).unwrap();
    let (dtm, blk) = (d["id"].as_u64().unwrap(), b["id"].as_u64().unwrap());
    let refs = call("list_references", serde_json::json!({ "feature": blk })).unwrap();
    assert_eq!(refs.as_array().unwrap().len(), 1, "{refs}");
    let out = call("replace_references", serde_json::json!({ "feature": blk, "from": 0, "to": dtm })).unwrap();
    assert_eq!(out["changed"].as_array().unwrap().len(), 1);
    let info = call("get_feature", serde_json::json!({ "feature": blk })).unwrap();
    assert!(info.to_string().contains("\"Datum\""), "{info}");
    // a refused replacement leaves the model as it was
    assert!(call("replace_references", serde_json::json!({ "feature": dtm, "from": "FRONT", "to": blk })).is_err());
    call("undo", serde_json::json!({})).unwrap();
    let info = call("get_feature", serde_json::json!({ "feature": blk })).unwrap();
    assert!(info.to_string().contains(&format!("\"Datum\":{}", FRONT_ID)), "{info}");
}
