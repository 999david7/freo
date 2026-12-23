use freo::kernel::math::V3;
use freo::model::{features::*, regen, sim::*};
use freo::sim::{layers::Bodies, run::*};
use freo::sketch::sketch::Sketch;

fn extrude(d: &mut ModelData, sketch: Sketch, body: u64) {
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(PlaneRef::Datum(TOP_ID));
    e.sketch = sketch;
    e.depth = Dim::v(10.);
    let id = d.next_id;
    d.next_id += 1;
    d.features.push(Feature { id, name: format!("Block {id}"), suppressed: false, hidden: false, kind: FeatureKind::Extrude(e) });
    if body != 0 {
        d.feature_body.insert(id, body);
    }
}

fn main() -> Result<(), String> {
    let mut d = ModelData::new_part("SCHICHTWAND");
    extrude(&mut d, Sketch::rect(10., 10., 5., 0.), 0);
    let id = d.next_id;
    d.next_id += 1;
    d.features.push(Feature {
        id,
        name: "Kupfer".into(),
        suppressed: false,
        hidden: false,
        kind: FeatureKind::Body(BodyDef { op: BodyOp::New, target: 0, tool: 0, plane: None, flip: false }),
    });
    extrude(&mut d, Sketch::rect(20., 10., 20., 0.), id);
    let model = regen::run(&d);
    assert!(model.errors.is_empty(), "{:?}", model.errors);
    let mut study = Study::new(1, "Stahl und Kupfer".into(), StudyKind::LayeredThermal);
    study.material = "Je Körper".into();
    let cfg = study.layers.as_mut().unwrap();
    cfg.perfect_contact = true;
    for (body_id, prefix) in [(0, "Edelstahl"), (id, "Kupfer (rein)")] {
        let materials = freo::eng::materials::builtin();
        let properties = ThermalProperties::from_record(materials.iter().find(|m| m.name.starts_with(prefix)).unwrap())?;
        cfg.regions.push(HeatRegion { body_id, properties, source_w_m3: 0. });
    }
    for (sign, x, value, name) in [(-1., 0., 100., "Heiß"), (1., 30., 20., "Kalt")] {
        let i = model.topo.faces.iter().position(|f| f.normal.dot(V3::X) * sign > 0.99999 && (f.center.x - x).abs() < 1e-8).unwrap();
        let mut item = SimItem::new(study.next_item, name.into(), ItemKind::Temperature);
        study.next_item += 1;
        item.faces.push(SimFace::of(&model.topo, i));
        item.value = value;
        study.items.push(item);
    }
    d.sims.push(study.clone());
    let bodies = Bodies::capture(&model)?;
    let q = 80. * 1e-4 / (0.01 / 15. + 0.02 / 401.);
    for fidelity in [0., 0.35] {
        let input = SimInput { topo: model.topo.clone(), study: study.clone(), fidelity };
        for _ in 0..3 {
            let out = run_with_bodies(&input, Some(&bodies))?;
            let report = out.layer_report.unwrap();
            let f = &report.interfaces[0];
            println!(
                "f={fidelity}, {:?} Q2, {} nodes, {:.6} s, T={:.10} °C, Q={:.10}/{:.10} W, imbalance={:.3e} W",
                report.grid, report.nodes, out.seconds, f.mean_c, f.power_from_low_w, f.power_into_high_w, report.imbalance_w
            );
            assert!((f.mean_c - (100. - q * 0.01 / (15. * 1e-4))).abs() < 1e-7);
            assert!((f.power_from_low_w - q).abs() < 1e-7 && (f.power_into_high_w - q).abs() < 1e-7);
        }
    }
    if let Some(path) = std::env::args().nth(1) {
        if !path.ends_with(".swprt") || std::path::Path::new(&path).exists() {
            return Err("Neuen Dateinamen mit Endung .swprt angeben.".into());
        }
        freo::model::fileio::write_atomic(path, serde_json::to_vec_pretty(&d).unwrap()).map_err(|e| e.to_string())?;
    }
    Ok(())
}
