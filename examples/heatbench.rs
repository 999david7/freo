//! Generate a reproducible native part and time the full post-regeneration study.
use freo::kernel::math::V3;
use freo::model::{features::*, fileio::write_atomic, regen, sim::*};
use freo::sim::run::{run_blocking, SimInput};
use freo::sketch::sketch::Sketch;

fn main() -> Result<(), String> {
    let mut part = ModelData::new_part("THERMAL_WALL");
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(PlaneRef::Datum(TOP_ID));
    e.sketch = Sketch::rect(20.0, 10.0, 10.0, 0.0);
    e.depth = Dim::v(10.0);
    let id = part.next_id;
    part.next_id += 1;
    part.features.push(Feature { id, name: "Wand".into(), suppressed: false, hidden: false, kind: FeatureKind::Extrude(e) });
    let model = regen::run(&part);
    assert!(model.errors.is_empty());
    let mut study = Study::new(1, "Wand mit Wärmequelle".into(), StudyKind::TransientThermal);
    let t = study.transient.as_mut().unwrap();
    t.source_w_m3 = 1.0e6;
    t.dt_s = 0.5;
    t.steps = 20;
    let mut film = SimItem::new(1, "Kühlung".into(), ItemKind::Convection);
    let face = model.topo.faces.iter().position(|f| f.normal.dot(V3::X) > 0.99999).unwrap();
    film.faces.push(SimFace::of(&model.topo, face));
    film.value = 1000.0;
    film.value2 = 20.0;
    study.items.push(film);
    study.next_item = 2;
    part.sims.push(study.clone());
    if let Some(path) = std::env::args().nth(1) {
        if !path.ends_with(".swprt") || std::path::Path::new(&path).exists() {
            return Err("Bitte neuen Dateinamen mit Endung .swprt angeben.".into());
        }
        write_atomic(path, serde_json::to_vec_pretty(&part).unwrap()).map_err(|e| e.to_string())?;
    }
    for fidelity in [0.0, 0.35] {
        let input = SimInput { topo: model.topo.clone(), study: study.clone(), fidelity };
        for _ in 0..3 {
            let out = run_blocking(&input)?;
            let h = out.thermal_history.unwrap();
            let last = h.steps.last().unwrap();
            let worst = h.steps.iter().map(|s| s.imbalance_w.abs()).fold(0.0, f64::max);
            assert!((h.source_w - 2.0).abs() < 1e-10 && worst < 1e-8);
            println!(
                "f={fidelity}, {} Q2, {} nodes, {:.6} s, Tmean={:.10} °C, max imbalance={worst:.3e} W, {} iterations",
                h.elements,
                h.nodes,
                out.seconds,
                last.mean_c,
                h.steps.iter().map(|s| s.iterations).sum::<usize>()
            );
        }
    }
    Ok(())
}
