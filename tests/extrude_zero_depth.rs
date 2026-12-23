//! A depth of 0 on the first side of a Profil is valid when the second side gives it depth.

use freo::app::export;
use freo::model::features::*;
use freo::model::regen;
use freo::sketch::sketch::Sketch;

fn model(depth: f64, side2: Side2, depth2: f64) -> ModelData {
    let mut m = ModelData::new_part("NULL");
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(PlaneRef::Datum(FRONT_ID));
    e.sketch = Sketch::rect(20.0, 10.0, 0.0, 0.0);
    e.depth = Dim::v(depth);
    e.side2 = side2;
    e.depth2 = Dim::v(depth2);
    m.features.push(Feature { id: 10, name: "Profil 1".into(), suppressed: false, hidden: false, kind: FeatureKind::Extrude(e) });
    m
}

fn z_range(m: &ModelData) -> (f64, f64) {
    let r = regen::run(m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let tris = export::triangles(&r);
    assert!(!tris.is_empty());
    let zs = tris.iter().flat_map(|t| t.iter().map(|p| p.z));
    zs.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| (lo.min(z), hi.max(z)))
}

#[test]
fn zero_depth_with_a_second_side_extrudes_to_that_side_only() {
    let (lo, hi) = z_range(&model(0.0, Side2::Blind, 7.0));
    assert!((lo + 7.0).abs() < 1e-6 && hi.abs() < 1e-6, "{lo} {hi}");
}

#[test]
fn zero_depth_on_the_second_side_is_fine_too() {
    let (lo, hi) = z_range(&model(5.0, Side2::Blind, 0.0));
    assert!(lo.abs() < 1e-6 && (hi - 5.0).abs() < 1e-6, "{lo} {hi}");
}

#[test]
fn zero_total_depth_gives_a_clear_error() {
    for m in [model(0.0, Side2::None, 0.0), model(0.0, Side2::Blind, 0.0)] {
        let r = regen::run(&m);
        let err = r.errors.get(&10).expect("a zero-depth extrusion must fail");
        assert!(err.contains("0"), "{err}");
    }
}
