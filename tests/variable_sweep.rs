//! Zug mit variablem Querschnitt: TRAJPAR und zusätzliche Leitkurven (TRAJn_X/Y).
//! Referenzwerte: Rechteckquerschnitt, dessen Höhe linear entlang einer Geraden wächst – die
//! Flanken sind dann eben, das Volumen exakt das eines Keilstumpfs.

use freo::kernel::csg::signed_volume;
use freo::model::features::*;
use freo::model::regen;
use freo::sketch::sketch::{SkCType, SkConstraint, Sketch};
use freo::kernel::math::V2;

fn feat(id: u64, kind: FeatureKind) -> Feature {
    Feature { id, name: format!("F{id}"), suppressed: false, hidden: false, kind }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-7 * b.abs().max(1.0)
}

fn line(a: V2, b: V2) -> Sketch {
    let mut s = Sketch::default();
    let (p, q) = (s.add_point(a), s.add_point(b));
    s.add_line(p, q);
    s
}

/// Rectangle 10 wide, bottom edge fixed on the section's x axis, height driven by `expr`.
fn section(expr: &str) -> Sketch {
    let mut s = Sketch::rect(10.0, 5.0, 0.0, 2.5);
    let ids: Vec<i64> = s.points.iter().map(|p| p.id).filter(|&i| i != 0).collect(); // id 0: origin
    for (i, x) in [(0, -5.0), (1, 5.0)] {
        let mut c = SkConstraint::new(SkCType::Fix, vec![ids[i]], vec![]);
        c.fixed = Some(V2::new(x, 0.0));
        s.add_constraint(c);
    }
    let mut c = SkConstraint::new(SkCType::VDistance, vec![ids[1], ids[2]], vec![]);
    c.value = 5.0;
    c.expr = Some(expr.into());
    s.add_constraint(c);
    s
}

fn sweep(expr: &str, rails: Vec<Sketch>) -> ModelData {
    let mut m = ModelData::new_part("Z");
    let FeatureKind::Sweep(mut d) = FeatureKind::new_sweep() else { unreachable!() };
    d.plane = Some(PlaneRef::Datum(FRONT_ID));
    d.trajectory = line(V2::new(0.0, 0.0), V2::new(100.0, 0.0));
    d.section = section(expr);
    d.trajectories = rails;
    m.features.push(feat(10, FeatureKind::Sweep(d)));
    m
}

#[test]
fn trajpar_drives_the_section_height() {
    // h = 5 + 5·trajpar over 100 mm: V = 10 · ∫₀¹⁰⁰ (5 + 5x/100) dx = 7500
    let r = regen::run(&sweep("5 + 5*trajpar", vec![]));
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(close(signed_volume(&r.polys), 7500.0), "{}", signed_volume(&r.polys));
    // the end section is 10 × 10, the start 10 × 5
    let b = &r.topo.bbox;
    assert!(close(b.max.x - b.min.x, 100.0));
    // a constant expression gives the plain prism
    let r = regen::run(&sweep("5", vec![]));
    assert!(close(signed_volume(&r.polys), 5000.0));
    // a parameter used together with trajpar
    let mut m = sweep("H + H*trajpar", vec![]);
    m.parameters.push(Parameter::new("H", "4"));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(close(signed_volume(&r.polys), 10.0 * 6.0 * 100.0));
}

#[test]
fn extra_trajectory_drives_the_section() {
    // rail from (0, 10) to (100, 20) in the trajectory plane: its distance from the trajectory is
    // 10 + x/10, so h = that distance gives V = 10 · ∫₀¹⁰⁰ (10 + x/10) dx = 15000
    let rail = line(V2::new(0.0, 10.0), V2::new(100.0, 20.0));
    let r = regen::run(&sweep("sqrt(traj1_x^2 + traj1_y^2)", vec![rail]));
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(close(signed_volume(&r.polys), 15000.0), "{}", signed_volume(&r.polys));
    // the extra trajectory shows as a curve of the feature
    assert!(r.curves.iter().filter(|c| c.feature == 10).map(|c| c.polylines.len()).sum::<usize>() >= 2);
}

#[test]
fn errors_are_reported() {
    // a rail that stops halfway
    let short = line(V2::new(0.0, 10.0), V2::new(50.0, 10.0));
    let r = regen::run(&sweep("sqrt(traj1_x^2 + traj1_y^2)", vec![short]));
    assert!(r.errors.get(&10).is_some_and(|e| e.contains("Leitkurve 1 reicht nicht")), "{:?}", r.errors);
    // trajpar in a Volumenzug
    let mut m = sweep("5 + 5*trajpar", vec![]);
    if let FeatureKind::Sweep(d) = &mut m.features.iter_mut().find(|f| f.id == 10).unwrap().kind {
        d.mode = SweepMode::Volume;
    }
    let r = regen::run(&m);
    assert!(r.errors.get(&10).is_some_and(|e| e.contains("nur im normalen Zug")), "{:?}", r.errors);
    // an unknown name stays an error
    let r = regen::run(&sweep("5 + traj2_x", vec![]));
    assert!(r.errors.contains_key(&10));
}

#[test]
fn saving_keeps_the_trajectories() {
    let rail = line(V2::new(0.0, 10.0), V2::new(100.0, 20.0));
    let m = sweep("sqrt(traj1_x^2 + traj1_y^2)", vec![rail]);
    let json = serde_json::to_string(&m).unwrap();
    let back: ModelData = serde_json::from_str(&json).unwrap();
    assert!(close(signed_volume(&regen::run(&back).polys), 15000.0));
    // old files without the field still load
    let plain = serde_json::to_string(&sweep("5", vec![])).unwrap();
    assert!(!plain.contains("trajectories"));
}

#[test]
fn curved_trajectory_matches_the_plain_sweep() {
    // quarter arc R 50: a variable sweep whose section does not change must give the plain
    // sweep's solid (the extra stations lie on the same chords)
    let arc = || {
        let mut s = Sketch::default();
        let c = s.add_point(V2::new(0.0, 50.0));
        let a = s.add_point(V2::new(0.0, 0.0));
        let b = s.add_point(V2::new(50.0, 50.0));
        s.add_arc(c, a, b);
        s
    };
    let mut plain = sweep("5", vec![]);
    let mut var = sweep("5 + 0*trajpar", vec![]);
    for m in [&mut plain, &mut var] {
        if let FeatureKind::Sweep(d) = &mut m.features.iter_mut().find(|f| f.id == 10).unwrap().kind {
            d.trajectory = arc();
        }
    }
    let (rp, rv) = (regen::run(&plain), regen::run(&var));
    assert!(rp.errors.is_empty() && rv.errors.is_empty(), "{:?} {:?}", rp.errors, rv.errors);
    let (vp, vv) = (signed_volume(&rp.polys), signed_volume(&rv.polys));
    assert!(vp > 0.0 && (vp - vv).abs() <= 1e-9 * vp, "{vp} {vv}");
}

#[test]
fn mcp_feature_json_with_trajectories() {
    let rail = line(V2::new(0.0, 10.0), V2::new(100.0, 20.0));
    let m = sweep("sqrt(traj1_x^2 + traj1_y^2)", vec![rail]);
    let kind = serde_json::to_value(&m.features.iter().find(|f| f.id == 10).unwrap().kind).unwrap();
    let mut s = freo::mcp::Session::new();
    let mut call = |n: &str, a: serde_json::Value| s.call(n, a.as_object().unwrap()).map(|o| o.value).map_err(|e| format!("{n}: {e}"));
    call("new_part", serde_json::json!({ "name": "Z" })).unwrap();
    call("add_feature_json", serde_json::json!({ "kind": kind })).unwrap();
    let mp = call("mass_properties", serde_json::json!({})).unwrap();
    let v = mp["volume_mm3"].as_f64().unwrap();
    assert!((v - 15000.0).abs() < 0.01, "{mp}");
}

#[test]
fn trajpar_with_constant_normal_direction() {
    // trajectory along X, section plane held normal to X: the same wedge, V = 7500
    let mut m = sweep("5 + 5*trajpar", vec![]);
    if let FeatureKind::Sweep(d) = &mut m.features.iter_mut().find(|f| f.id == 10).unwrap().kind {
        d.orient = SweepOrient::ConstantNormal;
        d.orient_dir = Some(AxisRef::WorldX);
    }
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(close(signed_volume(&r.polys), 7500.0), "{}", signed_volume(&r.polys));
}
