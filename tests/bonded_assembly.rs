//! Assemblies treated as one part (Formenbau, Live-Simulation): touching components fuse into
//! one welded solid; faces of different components keep separate tags.

use freo::kernel::csg;
use freo::kernel::topology::{Topology, BODY_SHIFT};
use freo::model::assembly::bonded_solid;
use freo::model::features::*;
use freo::model::regen;
use freo::sketch::sketch::Sketch;

fn block(w: f64, cx: f64, h: f64) -> Vec<csg::CPolygon> {
    let mut m = ModelData::new_part("B");
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(PlaneRef::Datum(TOP_ID));
    e.sketch = Sketch::rect(w, 10.0, cx, 0.0);
    e.depth = Dim::v(h);
    m.features.push(Feature { id: 10, name: "P".into(), suppressed: false, hidden: false, kind: FeatureKind::Extrude(e) });
    regen::run(&m).polys
}

#[test]
fn touching_components_fuse_into_one_shell() {
    let mut polys = block(10.0, 0.0, 10.0);
    for mut p in block(10.0, 10.0, 5.0) {
        p.tag |= 1 << BODY_SHIFT;
        polys.push(p);
    }
    let fused = bonded_solid(&polys);
    let v = csg::signed_volume(&fused);
    assert!((v - 1500.0).abs() < 1e-6, "{v}");
    // one body: no tag carries a component number any more
    assert!(fused.iter().all(|p| p.tag >> BODY_SHIFT == 0));
    let t = Topology::new(&fused);
    assert!(!t.faces.is_empty());
    // the fused tags of the two components never coincide
    let a: std::collections::HashSet<u32> = fused.iter().filter(|p| p.v.iter().all(|q| q.p.x <= 5.0 + 1e-9)).map(|p| p.tag).collect();
    let b: std::collections::HashSet<u32> = fused.iter().filter(|p| p.v.iter().all(|q| q.p.x >= 5.0 - 1e-9) && p.v.iter().any(|q| q.p.x > 5.0 + 1e-9)).map(|p| p.tag).collect();
    assert!(a.is_disjoint(&b));
}

#[test]
fn a_single_part_is_unchanged() {
    let polys = block(10.0, 0.0, 10.0);
    let fused = bonded_solid(&polys);
    assert!((csg::signed_volume(&fused) - 1000.0).abs() < 1e-9);
}
