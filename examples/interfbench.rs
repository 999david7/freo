//! Times the global interference check with and without the exact interference curves
//! (face–face intersection): `cargo run --release --example interfbench`.

use freo::model::assembly::{self as am, AsmCType, AsmConstraint, AssemblyData, Component, PartCache, Placement, RegenOpts};
use freo::model::features::*;
use freo::sketch::sketch::Sketch;
use glam::{DQuat, DVec3 as V3};
use std::time::Instant;

fn feat(id: u64, kind: FeatureKind) -> Feature {
    Feature { id, name: format!("F{id}"), suppressed: false, hidden: false, kind }
}

fn extrude(sk: Sketch, depth: f64) -> FeatureKind {
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(PlaneRef::Datum(TOP_ID));
    e.sketch = sk;
    e.depth = Dim::v(depth);
    FeatureKind::Extrude(e)
}

fn part(name: &str, sk: Sketch, depth: f64) -> ModelData {
    let mut m = ModelData::new_part(name);
    m.features.push(feat(10, extrude(sk, depth)));
    m
}

fn asm_of(parts: Vec<(ModelData, Placement)>) -> AssemblyData {
    let mut asm = AssemblyData::new("ASM0001");
    for (k, (m, pl)) in parts.into_iter().enumerate() {
        let name = asm.add_part(m, None);
        let mut c = Component::new(100 + k as u64, &name, pl);
        c.constraints.push(AsmConstraint::new(if k == 0 { AsmCType::Default } else { AsmCType::Fix }));
        asm.components.push(c);
    }
    asm
}

fn main() {
    let plate_pin = asm_of(vec![
        (part("PLATE", Sketch::rect(40.0, 40.0, 0.0, 0.0), 10.0), Placement::default()),
        (part("PIN", Sketch::circle(5.0, 0.0, 0.0), 30.0), Placement::translation(V3::new(5.0, -10.0, 3.0))),
    ]);
    let cross = asm_of(vec![
        (part("PIN", Sketch::circle(5.0, 0.0, 0.0), 30.0), Placement::translation(V3::new(0.0, -10.0, 0.0))),
        (part("PIN3", Sketch::circle(3.0, 0.0, 0.0), 30.0), Placement { rot: DQuat::from_rotation_z(-std::f64::consts::FRAC_PI_2), pos: V3::new(-5.0, 5.0, 0.0) }),
    ]);
    let planetary = {
        use freo::eng::planetary::*;
        let s = PlanetarySpec { module: 1.0, sun: 12, planet: 18, planets: 3, pressure_angle: 20.0, width: 5.0, sun_bore: 4.0, planet_bore: 4.0, backlash: 0.0 };
        let mut a = assembly(&s).unwrap();
        a.components[1].placement.rot *= DQuat::from_rotation_y(std::f64::consts::PI / 18.0);
        a
    };
    for (name, asm) in [("plate+pin", plate_pin), ("crossing pins", cross), ("planetary", planetary)] {
        let res = am::regen(&asm, &mut PartCache::default(), &RegenOpts::default());
        let mut t_vol = f64::INFINITY;
        let mut t_curves = f64::INFINITY;
        let mut summary = String::new();
        for _ in 0..5 {
            let t = Instant::now();
            let hits = am::interference(&asm, &res);
            t_vol = t_vol.min(t.elapsed().as_secs_f64());
            let t = Instant::now();
            let cs: Vec<am::InterferenceCurve> = hits.iter().flat_map(|(a, b, _)| am::interference_curves(&asm, &res, *a, *b)).collect();
            t_curves = t_curves.min(t.elapsed().as_secs_f64());
            summary = format!("{} pairs, {} curves, {:.3} mm, kinds {:?}", hits.len(), cs.len(), cs.iter().map(|c| c.length).sum::<f64>(), cs.iter().map(|c| c.kind).collect::<Vec<_>>());
        }
        println!("{name:<14} volume check {:>8.2} ms   + curves {:>8.2} ms   {summary}", t_vol * 1e3, t_curves * 1e3);
    }
}
