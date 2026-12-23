//! Volumen-Spiralzug: ein rotationssymmetrisches Werkzeug (Querschnitt um seine Mittellinie
//! gedreht) wird entlang einer Spirale geführt.
//!
//! Referenz: Eine Kugel vom Radius r, entlang einer Helix der Länge L geführt, überstreicht ein
//! Rohr: V = π r² L + 4/3 π r³ (Rohrformel; gilt, solange r kleiner als der Krümmungsradius ist
//! und sich die Windungen nicht berühren). Das Werkzeug ist ein Polyeder in der Kugel; daraus
//! folgen beweisbare Schranken statt einer geschätzten Toleranz (siehe `sphere_tool_bounds`).

use freo::kernel::csg::signed_volume;
use freo::kernel::math::V2;
use freo::model::features::*;
use freo::model::regen;
use freo::sketch::sketch::{SkKind, Sketch};
use std::f64::consts::PI;

fn feat(id: u64, kind: FeatureKind) -> Feature {
    Feature { id, name: format!("F{id}"), suppressed: false, hidden: false, kind }
}

fn centerline(s: &mut Sketch, a: (f64, f64), b: (f64, f64)) {
    let (p, q) = (s.add_point(V2::new(a.0, a.1)), s.add_point(V2::new(b.0, b.1)));
    s.add_entity(SkKind::Line, vec![p, q], 0.0, true, true);
}

fn polygon(s: &mut Sketch, pts: &[V2]) {
    let ids: Vec<i64> = pts.iter().map(|p| s.add_point(*p)).collect();
    for i in 0..ids.len() {
        s.add_line(ids[i], ids[(i + 1) % ids.len()]);
    }
}

const N: usize = 8; // segments of the half circle
const R: f64 = 20.0;
const RT: f64 = 3.0;

/// Half circle of radius RT about (R, 0) on the +x side, closed along its own centerline.
fn sphere_section() -> Sketch {
    let mut s = Sketch::default();
    let pts: Vec<V2> = (0..=N).map(|k| {
        let t = -PI / 2.0 + PI * k as f64 / N as f64;
        V2::new(R + RT * t.cos(), RT * t.sin())
    }).collect();
    polygon(&mut s, &pts);
    centerline(&mut s, (R, -5.0), (R, 5.0));
    s
}

fn helix(section: Sketch, length: f64, pitch: f64, remove: bool) -> HelixDef {
    let mut prof = Sketch::default();
    centerline(&mut prof, (0.0, 0.0), (0.0, 10.0));
    let (a, b) = (prof.add_point(V2::new(R, 0.0)), prof.add_point(V2::new(R, length)));
    prof.add_line(a, b);
    let FeatureKind::Helix(mut d) = FeatureKind::new_helix() else { unreachable!() };
    d.plane = Some(PlaneRef::Datum(FRONT_ID));
    d.profile = prof;
    d.section = section;
    d.pitch = Dim::v(pitch);
    d.remove = remove;
    d.volume = true;
    d
}

#[test]
fn sphere_tool_bounds() {
    // 2 turns, pitch 15 (> 2 r: the turns stay apart; R > r: below the curvature radius)
    let (len, pitch) = (30.0, 15.0);
    let mut m = ModelData::new_part("V");
    m.features.push(feat(10, FeatureKind::Helix(helix(sphere_section(), len, pitch, false))));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let v = signed_volume(&r.polys);
    let turns = len / pitch;
    let l = turns * ((2.0 * PI * R).powi(2) + pitch * pitch).sqrt();
    // lower: the polyhedral tool contains the ball of its inradius (≥ r·cos(π/2N)·cos(π/32): half
    // circle in N, revolution in 32 steps); the hulls contain the capsules of that ball along the
    // chords, whose pieces between the bisector planes are disjoint and of volume π r_in² ·
    // chord length; chords per step of ≤ 10° are ≥ sin 5° / (5° in rad) of their arc
    let r_in = RT * (PI / (2.0 * N as f64)).cos() * (PI / 32.0).cos();
    let lower = PI * r_in * r_in * l * ((5f64).to_radians().sin() / (5f64).to_radians());
    // upper: every hull lies in the capsule of the ball r along its chord, inside the tube of
    // radius r + s around the helix, s = chord sagitta ≤ (R + r)(1 − cos 5°)
    let s = (R + RT) * (1.0 - (5f64).to_radians().cos());
    let upper = PI * (RT + s).powi(2) * l + 4.0 / 3.0 * PI * (RT + s).powi(3);
    assert!(lower <= v && v <= upper, "{lower} <= {v} <= {upper}");
    // the exact tube lies inside the same bounds
    let tube = PI * RT * RT * l + 4.0 / 3.0 * PI * RT.powi(3);
    assert!(lower <= tube && tube <= upper);
}

#[test]
fn removes_material_from_a_shaft() {
    // shaft Ø 46 (r 23) along the helix axis: the sphere (centre at R 20) grinds a groove
    let mut m = ModelData::new_part("W");
    let mut sk = Sketch::default();
    centerline(&mut sk, (0.0, -10.0), (0.0, 50.0));
    polygon(&mut sk, &[V2::new(0.0, -5.0), V2::new(23.0, -5.0), V2::new(23.0, 35.0), V2::new(0.0, 35.0)]);
    let FeatureKind::Revolve(mut rv) = FeatureKind::new_revolve() else { unreachable!() };
    rv.plane = Some(PlaneRef::Datum(FRONT_ID));
    rv.sketch = sk;
    m.features.push(feat(5, FeatureKind::Revolve(rv)));
    let shaft = signed_volume(&regen::run(&m).polys);
    m.features.push(feat(10, FeatureKind::Helix(helix(sphere_section(), 30.0, 15.0, true))));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let v = signed_volume(&r.polys);
    // something is removed, less than the whole tube
    let l = 2.0 * ((2.0 * PI * R).powi(2) + 225.0).sqrt();
    assert!(v < shaft - 100.0 && v > shaft - PI * 9.0 * l * 1.1, "{shaft} → {v}");
}

#[test]
fn errors() {
    let mut m = ModelData::new_part("E");
    // no centerline in the section
    let mut s = Sketch::default();
    polygon(&mut s, &[V2::new(19.0, -1.0), V2::new(21.0, -1.0), V2::new(21.0, 1.0), V2::new(19.0, 1.0)]);
    m.features.push(feat(10, FeatureKind::Helix(helix(s.clone(), 30.0, 15.0, false))));
    let r = regen::run(&m);
    assert!(r.errors.get(&10).is_some_and(|e| e.contains("Mittellinie")), "{:?}", r.errors);
    // a ring tool (section away from its axis) is not convex
    centerline(&mut s, (15.0, -5.0), (15.0, 5.0));
    *m.features.last_mut().unwrap() = feat(10, FeatureKind::Helix(helix(s.clone(), 30.0, 15.0, false)));
    let r = regen::run(&m);
    assert!(r.errors.get(&10).is_some_and(|e| e.contains("konvex")), "{:?}", r.errors);
    // a section on both sides of its axis
    let mut s2 = Sketch::default();
    polygon(&mut s2, &[V2::new(19.0, -1.0), V2::new(21.0, -1.0), V2::new(21.0, 1.0), V2::new(19.0, 1.0)]);
    centerline(&mut s2, (20.0, -5.0), (20.0, 5.0));
    *m.features.last_mut().unwrap() = feat(10, FeatureKind::Helix(helix(s2, 30.0, 15.0, false)));
    let r = regen::run(&m);
    assert!(r.errors.get(&10).is_some_and(|e| e.contains("einer Seite")), "{:?}", r.errors);
}

#[test]
fn saving() {
    let d = helix(sphere_section(), 30.0, 15.0, false);
    let json = serde_json::to_string(&FeatureKind::Helix(d.clone())).unwrap();
    assert!(json.contains("\"volume\":true"));
    let back: FeatureKind = serde_json::from_str(&json).unwrap();
    assert_eq!(back, FeatureKind::Helix(d.clone()));
    let mut plain = d;
    plain.volume = false;
    assert!(!serde_json::to_string(&FeatureKind::Helix(plain)).unwrap().contains("volume"));
}

#[test]
fn mcp_feature_json() {
    let kind = serde_json::to_value(FeatureKind::Helix(helix(sphere_section(), 30.0, 15.0, false))).unwrap();
    let mut s = freo::mcp::Session::new();
    let mut call = |n: &str, a: serde_json::Value| s.call(n, a.as_object().unwrap()).map(|o| o.value).map_err(|e| format!("{n}: {e}"));
    call("new_part", serde_json::json!({ "name": "V" })).unwrap();
    call("add_feature_json", serde_json::json!({ "kind": kind })).unwrap();
    let mp = call("mass_properties", serde_json::json!({})).unwrap();
    let (v, area) = (mp["volume_mm3"].as_f64().unwrap(), mp["area_mm2"].as_f64().unwrap());
    // the same solid as the direct regeneration (whose bounds `sphere_tool_bounds` checks)
    let mut m = ModelData::new_part("V");
    m.features.push(feat(10, FeatureKind::Helix(helix(sphere_section(), 30.0, 15.0, false))));
    let r = regen::run(&m);
    let direct = signed_volume(&r.polys);
    // mass_properties integrates the topology, whose vertices are welded within
    // max(2e-8 · diagonal, 1e-6) (`Topology::build`): the volumes differ by at most the surface
    // area times that distance
    let weld = (r.topo.bbox.diagonal() * 2e-8).max(1e-6);
    assert!((v - direct).abs() <= area * weld + 1e-4, "{v} vs {direct} (area {area}, weld {weld})");
}
