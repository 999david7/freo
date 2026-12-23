//! Typ ▸ Fläche on Profil, Drehen, Zug and Verbund: the feature makes a Sammelfläche and
//! leaves the solid alone; Geschlossene Enden keeps the caps.

use freo::model::features::*;
use freo::model::regen;
use freo::sketch::sketch::{SkKind, Sketch};
use glam::DVec2 as V2;

fn feat(id: u64, kind: FeatureKind) -> Feature {
    Feature { id, name: format!("F{id}"), suppressed: false, hidden: false, kind }
}

fn extrude(sk: Sketch, surface: bool, capped: bool) -> FeatureKind {
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(PlaneRef::Datum(FRONT_ID));
    e.sketch = sk;
    e.depth = Dim::v(10.0);
    e.surface = surface;
    e.capped = capped;
    FeatureKind::Extrude(e)
}

fn quilt_area(r: &regen::RegenResult, fid: u64) -> f64 {
    r.quilts.iter().filter(|q| q.feature == fid).flat_map(|q| q.polys.iter()).map(|p| {
        let v = &p.v;
        (1..v.len() - 1).map(|i| (v[i].p - v[0].p).cross(v[i + 1].p - v[0].p).length() / 2.0).sum::<f64>()
    }).sum()
}

#[test]
fn surface_extrude_of_a_rectangle_has_no_caps_and_no_solid() {
    let mut m = ModelData::new_part("S");
    m.features.push(feat(10, extrude(Sketch::rect(20.0, 10.0, 0.0, 0.0), true, false)));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(r.polys.is_empty(), "a surface must not add material");
    // four walls: 2·(20 + 10)·10
    assert!((quilt_area(&r, 10) - 600.0).abs() < 1e-6, "{}", quilt_area(&r, 10));
}

#[test]
fn capped_surface_extrude_is_closed() {
    let mut m = ModelData::new_part("S");
    m.features.push(feat(10, extrude(Sketch::rect(20.0, 10.0, 0.0, 0.0), true, true)));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!((quilt_area(&r, 10) - 1000.0).abs() < 1e-6, "{}", quilt_area(&r, 10));
}

#[test]
fn open_sketch_extrudes_to_a_sheet() {
    let mut s = Sketch::default();
    let a = s.add_point(V2::new(0.0, 0.0));
    let b = s.add_point(V2::new(30.0, 0.0));
    let c = s.add_point(V2::new(30.0, 20.0));
    s.add_entity(SkKind::Line, vec![a, b], 0.0, false, false);
    s.add_entity(SkKind::Line, vec![b, c], 0.0, false, false);
    let mut m = ModelData::new_part("S");
    m.features.push(feat(10, extrude(s.clone(), true, false)));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!((quilt_area(&r, 10) - 500.0).abs() < 1e-6, "{}", quilt_area(&r, 10));
    // the same open sketch cannot make a solid
    let mut m = ModelData::new_part("S");
    m.features.push(feat(10, extrude(s, false, false)));
    assert!(regen::run(&m).errors.contains_key(&10));
}

#[test]
fn surface_revolve_of_an_open_line_is_a_cylinder_sheet() {
    let mut s = Sketch::default();
    let a = s.add_point(V2::new(0.0, -20.0));
    let b = s.add_point(V2::new(0.0, 20.0));
    s.add_entity(SkKind::Line, vec![a, b], 0.0, true, true);
    let c = s.add_point(V2::new(5.0, 0.0));
    let d = s.add_point(V2::new(5.0, 10.0));
    s.add_entity(SkKind::Line, vec![c, d], 0.0, false, false);
    let FeatureKind::Revolve(mut rv) = FeatureKind::new_revolve() else { unreachable!() };
    rv.plane = Some(PlaneRef::Datum(FRONT_ID));
    rv.sketch = s;
    rv.surface = true;
    let mut m = ModelData::new_part("R");
    m.features.push(feat(10, FeatureKind::Revolve(rv)));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let exact = 2.0 * std::f64::consts::PI * 5.0 * 10.0;
    assert!((quilt_area(&r, 10) - exact).abs() < 0.01 * exact, "{}", quilt_area(&r, 10));
}

#[test]
fn partial_surface_revolve_drops_its_side_caps() {
    let FeatureKind::Revolve(mut rv) = FeatureKind::new_revolve() else { unreachable!() };
    let mut s = Sketch::rect(4.0, 4.0, 8.0, 0.0);
    let a = s.add_point(V2::new(0.0, -20.0));
    let b = s.add_point(V2::new(0.0, 20.0));
    s.add_entity(SkKind::Line, vec![a, b], 0.0, true, true);
    rv.plane = Some(PlaneRef::Datum(FRONT_ID));
    rv.sketch = s;
    rv.angle = Dim::v(90.0);
    rv.surface = true;
    let mut m = ModelData::new_part("R");
    m.features.push(feat(10, FeatureKind::Revolve(rv.clone())));
    let open = quilt_area(&regen::run(&m), 10);
    rv.capped = true;
    // a fresh model: regeneration caches by model identity
    let mut m = ModelData::new_part("R2");
    m.features.push(feat(10, FeatureKind::Revolve(rv)));
    let closed = quilt_area(&regen::run(&m), 10);
    // the two 4 × 4 caps
    assert!((closed - open - 32.0).abs() < 1e-6, "{open} {closed}");
}

#[test]
fn surface_sweep_and_blend_leave_the_solid_alone() {
    let FeatureKind::Blend(mut b) = FeatureKind::new_blend() else { unreachable!() };
    b.plane = Some(PlaneRef::Datum(TOP_ID));
    b.sections = vec![Sketch::rect(20.0, 20.0, 0.0, 0.0), Sketch::rect(10.0, 10.0, 0.0, 0.0)];
    b.offsets = vec![Dim::v(15.0)];
    b.surface = true;
    let mut m = ModelData::new_part("B");
    m.features.push(feat(10, FeatureKind::Blend(b.clone())));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(r.polys.is_empty());
    let open = quilt_area(&r, 10);
    b.capped = true;
    let mut m = ModelData::new_part("B2");
    m.features.push(feat(10, FeatureKind::Blend(b)));
    let closed = quilt_area(&regen::run(&m), 10);
    assert!((closed - open - 500.0).abs() < 1e-6, "{open} {closed}");
}

