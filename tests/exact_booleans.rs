//! Exact geometry through booleans: vertices the polygon booleans create lie on the true
//! surfaces and their intersection curves, not on facet chords.

use freo::kernel::csg;
use freo::model::exact_snap::Implicit;
use freo::model::features::*;
use freo::model::regen;
use freo::sketch::sketch::Sketch;
use std::f64::consts::PI;

fn feat(id: u64, plane: u64, sk: Sketch, depth: f64, remove: bool, symmetric: bool) -> Feature {
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(PlaneRef::Datum(plane));
    e.sketch = sk;
    e.depth = Dim::v(depth);
    e.remove = remove;
    if symmetric {
        e.depth_type = DepthType::Symmetric;
    }
    Feature { id, name: format!("F{id}"), suppressed: false, hidden: false, kind: FeatureKind::Extrude(e) }
}

/// Every vertex of a polygon on an exact curved surface lies on that surface.
fn max_off_surface(r: &regen::RegenResult) -> (f64, usize) {
    let mask = (1u32 << freo::kernel::topology::BODY_SHIFT) - 1;
    let mut worst = 0.0f64;
    let mut n = 0;
    for p in &r.polys {
        let Some(imp) = r.exact_surfaces.get(&(p.tag & mask)).and_then(Implicit::of) else { continue };
        for q in &p.v {
            worst = worst.max(imp.eval(q.p).0.abs());
            n += 1;
        }
    }
    (worst, n)
}

#[test]
fn crossing_cylinders_meet_on_their_true_curve() {
    // Steinmetz solid: two cylinders r = 10 crossing at right angles; V = 16 r³ / 3
    let mut m = ModelData::new_part("S");
    m.features.push(feat(10, FRONT_ID, Sketch::circle(10.0, 0.0, 0.0), 40.0, false, true));
    // everything outside the second cylinder is cut away: a frame with a round hole
    let mut sk = Sketch::rect(100.0, 100.0, 0.0, 0.0);
    let c = sk.add_point(freo::kernel::math::V2::new(0.0, 0.0));
    sk.add_circle(c, 10.0);
    m.features.push(feat(11, RIGHT_ID, sk, 100.0, true, true));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let mask = (1u32 << freo::kernel::topology::BODY_SHIFT) - 1;
    let curved: std::collections::BTreeSet<u32> = r.polys.iter().map(|p| p.tag & mask).filter(|t| r.exact_surfaces.get(t).and_then(Implicit::of).is_some()).collect();
    assert_eq!(curved.len(), 2, "both cylinders keep their exact surfaces");
    let (off, n) = max_off_surface(&r);
    assert!(n > 0);
    assert!(off < 1e-8, "vertices off their surfaces by {off}");
    let v = csg::signed_volume(&r.polys);
    let exact = 16.0 * 1000.0 / 3.0;
    assert!((v - exact).abs() < 0.02 * exact, "{v} vs {exact}");
    let mp = freo::app::export::mass_properties(&r, 1.0);
    assert!((mp.volume - exact).abs() < 0.01 * exact, "{} vs {exact}", mp.volume);
}

#[test]
fn cross_drilled_holes_stay_watertight_and_exact() {
    let mut m = ModelData::new_part("K");
    m.features.push(feat(10, TOP_ID, Sketch::rect(60.0, 60.0, 0.0, 0.0), 60.0, false, false));
    let mut h = feat(11, FRONT_ID, Sketch::circle(8.0, 0.0, 30.0), 100.0, true, true);
    if let FeatureKind::Extrude(e) = &mut h.kind {
        e.depth_type = DepthType::Symmetric;
    }
    m.features.push(h);
    m.features.push(feat(12, RIGHT_ID, Sketch::circle(6.0, 0.0, 30.0), 100.0, true, true));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    if std::env::var("SW_SNAP_DEBUG").is_ok() {
        let mask = (1u32 << freo::kernel::topology::BODY_SHIFT) - 1;
        let tags: std::collections::BTreeSet<u32> = r.polys.iter().map(|p| p.tag & mask).collect();
        for t in tags {
            let worst = r.polys.iter().filter(|p| p.tag & mask == t).flat_map(|p| p.v.iter()).map(|q| r.exact_surfaces.get(&t).and_then(Implicit::of).map(|i| i.eval(q.p).0.abs()).unwrap_or(-1.0)).fold(0.0f64, f64::max);
            eprintln!("tag {t}: {:?} worst {worst}", r.exact_surfaces.get(&t).map(|s| s.name()));
        }
    }
    let (off, _) = max_off_surface(&r);
    assert!(off < 1e-8, "{off}");
    assert_eq!(freo::model::flex::open_edges(&r.polys), 0);
    // the mesh stays one closed solid with the expected size
    let v = csg::signed_volume(&r.polys);
    assert!(v > 0.0 && v < 60.0f64.powi(3) - PI * 36.0 * 60.0);
}

#[test]
fn crossing_holes_export_smooth_curves() {
    let mut m = ModelData::new_part("K");
    m.features.push(feat(10, TOP_ID, Sketch::rect(60.0, 60.0, 0.0, 0.0), 60.0, false, false));
    m.features.push(feat(11, FRONT_ID, Sketch::circle(8.0, 0.0, 30.0), 100.0, true, true));
    m.features.push(feat(12, RIGHT_ID, Sketch::circle(6.0, 0.0, 30.0), 100.0, true, true));
    let r = regen::run(&m);
    let text = freo::model::step_export::step_text(&r, "K", "k.stp").expect("exact export");
    assert!(text.matches("CYLINDRICAL_SURFACE").count() >= 2);
    // the curve where the holes cross is a cubic spline, not a polyline
    assert!(std::env::var("SW_STEP_POLYLINE").is_ok() || text.contains("B_SPLINE_CURVE_WITH_KNOTS('',3,"), "no cubic intersection curve");
    // and the file reads back as a solid of the same size
    let back = freo::model::step_import::import(&text).expect("reimport");
    assert_eq!(back.skipped, 0, "every face reads back");
    let mut v1 = 0.0;
    for f in &back.faces {
        for t in &f.tris {
            let (a, b, c) = (f.verts[t[0] as usize].0, f.verts[t[1] as usize].0, f.verts[t[2] as usize].0);
            v1 += a.dot(b.cross(c)) / 6.0;
        }
    }
    let v0 = csg::signed_volume(&r.polys);
    assert!((v0 - v1).abs() < 2e-3 * v0, "{v0} vs {v1}");
}

#[test]
fn patterned_holes_keep_their_exact_surfaces() {
    // a 120 x 120 x 10 plate, one Ø6 hole and a 5 x 5 fill pattern of it
    let mut m = ModelData::new_part("P");
    m.features.push(feat(10, TOP_ID, Sketch::rect(120.0, 120.0, 0.0, 0.0), 10.0, false, false));
    let mut h = feat(11, TOP_ID, Sketch::circle(3.0, 0.0, 0.0), 100.0, true, true);
    if let FeatureKind::Extrude(e) = &mut h.kind {
        e.depth_type = DepthType::Symmetric;
    }
    m.features.push(h);
    let FeatureKind::Pattern(mut p) = FeatureKind::new_pattern() else { unreachable!() };
    p.features = vec![11];
    p.kind = PatternKind::Fill;
    p.sketch_plane = Some(PlaneRef::Datum(TOP_ID));
    p.sketch = Sketch::rect(90.0, 90.0, 0.0, 0.0);
    p.fill_spacing = Dim::v(20.0);
    m.features.push(Feature { id: 12, name: "M".into(), suppressed: false, hidden: false, kind: FeatureKind::Pattern(p) });
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    // every copy is a true cylinder: the exact volume, not the facets'
    let exact = 120.0 * 120.0 * 10.0 - 25.0 * PI * 9.0 * 10.0;
    let mp = freo::app::export::mass_properties(&r, 1.0);
    assert!((mp.volume - exact).abs() < 1e-6 * exact, "{} vs {exact}", mp.volume);
    let text = freo::model::step_export::step_text(&r, "P", "p.stp").expect("exact export");
    assert_eq!(text.matches("CYLINDRICAL_SURFACE").count(), 25);
}
