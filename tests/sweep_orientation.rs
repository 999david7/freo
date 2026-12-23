//! Zug: Schnittebenensteuerung (Normal zu Leitkurve, Normal zu Projektion, Konstante
//! Normalenrichtung). Referenzwerte nach Cavalieri: Bleibt die Schnittebene senkrecht zu einer
//! festen Richtung, ist das Volumen Fläche × Weg in dieser Richtung; bei gehrungsgeschnittenen
//! Ecken Fläche × Länge der Leitkurve (Schwerpunkt auf der Leitkurve).

use freo::kernel::csg::{bbox, signed_volume};
use freo::kernel::math::V2;
use freo::model::features::*;
use freo::model::regen;
use freo::sketch::sketch::Sketch;

fn feat(id: u64, kind: FeatureKind) -> Feature {
    Feature { id, name: format!("F{id}"), suppressed: false, hidden: false, kind }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * b.abs().max(1.0)
}

/// (0,0) → (50,0) → (100,50) on FRONT (world XY), section 10 × 4 about the trajectory
fn model(orient: SweepOrient, dir: Option<AxisRef>) -> ModelData {
    let mut m = ModelData::new_part("O");
    let FeatureKind::Sweep(mut d) = FeatureKind::new_sweep() else { unreachable!() };
    d.plane = Some(PlaneRef::Datum(FRONT_ID));
    let mut t = Sketch::default();
    let p: Vec<i64> = [(0.0, 0.0), (50.0, 0.0), (100.0, 50.0)].iter().map(|q| t.add_point(V2::new(q.0, q.1))).collect();
    t.add_line(p[0], p[1]);
    t.add_line(p[1], p[2]);
    d.trajectory = t;
    d.section = Sketch::rect(10.0, 4.0, 0.0, 0.0);
    d.orient = orient;
    d.orient_dir = dir;
    m.features.push(feat(10, FeatureKind::Sweep(d)));
    m
}

const A: f64 = 40.0;

#[test]
fn constant_normal_direction() {
    // section plane always normal to X: V = A · Δx = 40 · 100
    let r = regen::run(&model(SweepOrient::ConstantNormal, Some(AxisRef::WorldX)));
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(close(signed_volume(&r.polys), A * 100.0), "{}", signed_volume(&r.polys));
    let b = bbox(&r.polys);
    assert!(close(b.max.x - b.min.x, 100.0) && close(b.min.x, 0.0));
}

#[test]
fn normal_to_projection() {
    // direction Y: both segments project onto +X, the section stays in planes x = const with its
    // y axis along Y: V = A · 100; extent in z = section width 10, in y = −2 … 52
    let r = regen::run(&model(SweepOrient::NormalToProjection, Some(AxisRef::WorldY)));
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(close(signed_volume(&r.polys), A * 100.0), "{}", signed_volume(&r.polys));
    let b = bbox(&r.polys);
    assert!(close(b.max.z - b.min.z, 10.0) && close(b.min.y, -2.0) && close(b.max.y, 52.0), "{b:?}");
    // direction Z (normal of the trajectory plane): the projection is the trajectory itself, a
    // mitred sweep: V = A · (50 + 50√2), like normal to the trajectory
    let r = regen::run(&model(SweepOrient::NormalToProjection, Some(AxisRef::WorldZ)));
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let expect = A * (50.0 + 50.0 * 2f64.sqrt());
    assert!(close(signed_volume(&r.polys), expect), "{}", signed_volume(&r.polys));
    let plain = regen::run(&model(SweepOrient::NormalToTrajectory, None));
    assert!(close(signed_volume(&plain.polys), expect));
}

#[test]
fn errors() {
    let err = |m: ModelData| regen::run(&m).errors.get(&10).cloned().unwrap_or_default();
    // the first segment (along X) is normal to Y: the section would not advance
    assert!(err(model(SweepOrient::ConstantNormal, Some(AxisRef::WorldY))).contains("senkrecht"));
    // the first segment is parallel to X: its projection is a point
    assert!(err(model(SweepOrient::NormalToProjection, Some(AxisRef::WorldX))).contains("parallel"));
    // no direction
    assert!(err(model(SweepOrient::ConstantNormal, None)).contains("Richtung"));
    // only for the normal sweep
    let mut m = model(SweepOrient::ConstantNormal, Some(AxisRef::WorldX));
    if let FeatureKind::Sweep(d) = &mut m.features.iter_mut().find(|f| f.id == 10).unwrap().kind {
        d.mode = SweepMode::Volume;
    }
    assert!(err(m).contains("nur für das normale"));
}

#[test]
fn saving_and_mcp() {
    let m = model(SweepOrient::NormalToProjection, Some(AxisRef::WorldY));
    let kind = serde_json::to_value(&m.features.iter().find(|f| f.id == 10).unwrap().kind).unwrap();
    assert!(kind.to_string().contains("NormalToProjection"));
    let back: ModelData = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
    assert!(close(signed_volume(&regen::run(&back).polys), A * 100.0));
    assert!(!serde_json::to_string(&model(SweepOrient::NormalToTrajectory, None)).unwrap().contains("orient"));
    let mut s = freo::mcp::Session::new();
    let mut call = |n: &str, a: serde_json::Value| s.call(n, a.as_object().unwrap()).map(|o| o.value).map_err(|e| format!("{n}: {e}"));
    call("new_part", serde_json::json!({ "name": "O" })).unwrap();
    call("add_feature_json", serde_json::json!({ "kind": kind })).unwrap();
    let v = call("mass_properties", serde_json::json!({})).unwrap()["volume_mm3"].as_f64().unwrap();
    // mass_properties rounds to 4 decimals
    assert!((v - A * 100.0).abs() < 1e-3, "{v}");
}

#[test]
fn direction_from_a_plane() {
    // RECHTS (normal X) as the constant normal: the same solid as the X axis
    let r = regen::run(&model(SweepOrient::ConstantNormal, None).tap(|d| d.orient_plane = Some(PlaneRef::Datum(RIGHT_ID))));
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(close(signed_volume(&r.polys), A * 100.0), "{}", signed_volume(&r.polys));
}

/// Straight trajectory along X with an extra trajectory `rail` and the section 10 × 2 on the
/// +x side of the trajectory (x 0 … 10, y −1 … 1)
fn x_traj_model(rail: [(f64, f64); 2], x_traj: Option<usize>) -> ModelData {
    let mut m = ModelData::new_part("X");
    let FeatureKind::Sweep(mut d) = FeatureKind::new_sweep() else { unreachable!() };
    d.plane = Some(PlaneRef::Datum(FRONT_ID));
    let line = |a: (f64, f64), b: (f64, f64)| {
        let mut t = Sketch::default();
        let (p, q) = (t.add_point(V2::new(a.0, a.1)), t.add_point(V2::new(b.0, b.1)));
        t.add_line(p, q);
        t
    };
    d.trajectory = line((0.0, 0.0), (100.0, 0.0));
    d.trajectories = vec![line(rail[0], rail[1])];
    d.section = Sketch::rect(10.0, 2.0, 5.0, 0.0);
    d.x_traj = x_traj;
    m.features.push(feat(10, FeatureKind::Sweep(d)));
    m
}

#[test]
fn x_trajectory_turns_the_section() {
    // rail at y = 10: the section's x axis points to +Y, so the solid spans y 0 … 10, z −1 … 1
    let r = regen::run(&x_traj_model([(0.0, 10.0), (100.0, 10.0)], Some(0)));
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(close(signed_volume(&r.polys), 20.0 * 100.0), "{}", signed_volume(&r.polys));
    let b = bbox(&r.polys);
    assert!(b.min.y.abs() < 1e-9 && close(b.max.y, 10.0) && close(b.min.z, -1.0) && close(b.max.z, 1.0), "{b:?}");
    // the section is sketched in that frame too
    let FeatureKind::Sweep(d) = &x_traj_model([(0.0, 10.0), (100.0, 10.0)], Some(0)).features.iter().find(|f| f.id == 10).unwrap().kind.clone() else { unreachable!() };
    let f = r.sweep_section_plane(d, &[freo::kernel::math::V3::ZERO, freo::kernel::math::V3::X * 100.0], false);
    assert!((f.x - freo::kernel::math::V3::Y).length() < 1e-12, "{:?}", f.x);
    // rail on the other side: y −10 … 0
    let r = regen::run(&x_traj_model([(0.0, -10.0), (100.0, -10.0)], Some(0)));
    let b = bbox(&r.polys);
    assert!(close(b.min.y, -10.0) && b.max.y.abs() < 1e-9, "{b:?}");
}

#[test]
fn x_trajectory_errors() {
    let err = |m: ModelData| regen::run(&m).errors.get(&10).cloned().unwrap_or_default();
    // the rail crosses the trajectory at x = 50
    assert!(err(x_traj_model([(0.0, 10.0), (100.0, -10.0)], Some(0))).contains("durch die Hauptleitkurve"));
    // no such extra trajectory
    assert!(err(x_traj_model([(0.0, 10.0), (100.0, 10.0)], Some(3))).contains("gibt es nicht"));
    // only for the normal sweep
    let mut m = x_traj_model([(0.0, 10.0), (100.0, 10.0)], Some(0));
    if let FeatureKind::Sweep(d) = &mut m.features.iter_mut().find(|f| f.id == 10).unwrap().kind {
        d.mode = SweepMode::Volume;
    }
    assert!(err(m).contains("nur für das normale"));
}

trait Tap {
    fn tap(self, f: impl FnOnce(&mut SweepDef)) -> Self;
}
impl Tap for ModelData {
    fn tap(mut self, f: impl FnOnce(&mut SweepDef)) -> Self {
        if let FeatureKind::Sweep(d) = &mut self.features.iter_mut().find(|x| x.id == 10).unwrap().kind {
            f(d);
        }
        self
    }
}
