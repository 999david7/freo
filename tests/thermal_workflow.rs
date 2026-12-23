use freo::app::{App, Tab};
use freo::kernel::math::V3;
use freo::model::{features::*, regen, sim::*};
use freo::sim::run::{run_blocking, SimInput};
use freo::sketch::sketch::Sketch;
use std::process::Command;

fn wall() -> ModelData {
    let mut part = ModelData::new_part("WALL");
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(PlaneRef::Datum(TOP_ID));
    e.sketch = Sketch::rect(20.0, 10.0, 10.0, 0.0);
    e.depth = Dim::v(10.0);
    part.features.push(Feature { id: 10, name: "Wand".into(), suppressed: false, hidden: false, kind: FeatureKind::Extrude(e) });
    part.next_id = 11;
    part
}

fn heated() -> ModelData {
    let mut part = wall();
    let mut st = Study::new(42, "Test".into(), StudyKind::TransientThermal);
    let t = st.transient.as_mut().unwrap();
    t.dt_s = 0.25;
    t.steps = 8;
    t.source_w_m3 = 1e6;
    part.sims.push(st);
    part
}

#[test]
fn native_file_cli_and_cad_agree_on_insulated_volume() {
    let d = tempfile::tempdir().unwrap();
    let part = heated();
    let file = d.path().join("wall.swprt");
    let bytes = serde_json::to_vec_pretty(&part).unwrap();
    std::fs::write(&file, &bytes).unwrap();
    let mut app = App::new(None);
    app.data = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(app.data.sims, part.sims);
    app.regenerate(false);
    app.tab = Tab::LiveSim;
    app.sim.fidelity = 0.0;
    app.sim_solve_blocking();
    let out = app.sim.out.as_ref().unwrap();
    let p = &part.sims[0].transient.as_ref().unwrap().properties;
    let exact = 20.0 + 2.0e6 / (p.density_kg_m3 * p.specific_heat_j_kgk);
    assert!(out.fields[0].vals.iter().all(|t| (*t as f64 - exact).abs() < 2e-6));
    assert!(out.table.1.iter().all(|row| (row[3] - exact).abs() < 1e-10 && row[5] == 2.0));
    let history = out.thermal_history.as_ref().unwrap();
    assert!((history.source_w - 2.0).abs() < 1e-11);
    assert!(history.steps.iter().all(|s| (s.storage_w - 2.0).abs() < 1e-10));
    let cli = |args: &[&str]| Command::new(env!("CARGO_BIN_EXE_solidwork-cli")).current_dir(d.path()).args(["--json", "heat", "wall.swprt"]).args(args).output().unwrap();
    let result = cli(&["study=42", "fidelity=0", "-o", "out.csv"]);
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stdout));
    let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["result"]["history"], serde_json::to_value(history).unwrap());
    assert_eq!(report["result"]["experimental_validation"], false);
    let csv = std::fs::read_to_string(d.path().join("out.csv")).unwrap();
    assert_eq!(csv.lines().count(), history.nodes + 1);
    assert!(csv.starts_with("x_mm;y_mm;z_mm;temperatur_C;waermefluss_kW_m2;zeit_s"));
    for args in [&["study=1"][..], &["fidelity=1.5"], &["fidelity=NaN"], &["-o", "wall.swprt"]] {
        assert!(!cli(args).status.success());
    }
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
}

#[test]
fn face_power_and_convection_have_correct_units_and_long_time_limit() {
    let mut part = heated();
    let model = regen::run(&part);
    let mut st = part.sims.remove(0);
    let t = st.transient.as_mut().unwrap();
    let k = t.properties.conductivity_w_mk;
    t.source_w_m3 = 0.0;
    t.dt_s = 500.0;
    t.steps = 14;
    for (i, kind, axis, value) in [(1, ItemKind::HeatFlow, -V3::X, 1.0), (2, ItemKind::Convection, V3::X, 1000.0)] {
        let f = model.topo.faces.iter().position(|f| f.normal.dot(axis) > 0.99999).unwrap();
        let mut item = SimItem::new(i, kind.name().into(), kind);
        item.faces.push(SimFace::of(&model.topo, f));
        item.value = value;
        item.value2 = 20.0;
        st.items.push(item);
    }
    let input = SimInput { topo: model.topo, study: st, fidelity: 0.0 };
    let out = run_blocking(&input).unwrap();
    let history = out.thermal_history.unwrap();
    let last = history.steps.last().unwrap();
    assert!((last.convection_out_w - 1.0).abs() < 1e-9);
    assert!(history.steps.iter().all(|s| s.imbalance_w.abs() < 1e-9));
    for r in out.table.1 {
        let exact = 30.0 + (20.0 - r[0]) * 10.0 / k;
        assert!((r[3] - exact).abs() < 1e-8 && (r[4] - 10.0).abs() < 1e-8);
    }
}

#[test]
fn invalid_material_time_load_and_stale_faces_are_rejected() {
    let mut part = heated();
    let model = regen::run(&part);
    let st = part.sims.remove(0);
    let check = |study| assert!(run_blocking(&SimInput { topo: model.topo.clone(), study, fidelity: 0.0 }).is_err());
    for i in 0..7 {
        let mut s = st.clone();
        let t = s.transient.as_mut().unwrap();
        match i {
            0 => t.properties.source.clear(),
            1 => t.properties.specific_heat_j_kgk = 0.0,
            2 => t.version = 2,
            3 => s.transient = None,
            4 => s.items.push(SimItem::new(2, "Force".into(), ItemKind::Force)),
            5 => t.initial_c = -274.0,
            _ => {
                let mut item = SimItem::new(1, "T".into(), ItemKind::Temperature);
                let mut face = SimFace::of(&model.topo, 0);
                face.face.point += face.face.normal * 500.0;
                item.faces.push(face);
                s.items.push(item);
            }
        }
        check(s);
    }
    let legacy = Study::new(7, "Old".into(), StudyKind::Thermal);
    let bytes = serde_json::to_string(&legacy).unwrap();
    assert!(!bytes.contains("transient"));
    assert_eq!(serde_json::from_str::<Study>(&bytes).unwrap(), legacy);
}

#[test]
fn stale_completion_is_ignored_and_undo_invalidates_even_when_paused() {
    let mut app = App::new(None);
    app.data = wall();
    app.regenerate(false);
    app.tab = Tab::LiveSim;
    app.sim.fidelity = 0.0;
    app.sim_new_study(StudyKind::TransientThermal);
    let ctx = egui::Context::default();
    let _ = ctx.run(Default::default(), |ctx| app.sim_windows(ctx));
    assert!(app.sim.settings_open);
    app.sim.settings_open = false;
    app.commit("Wärmequelle", |m| m.sims[0].transient.as_mut().unwrap().source_w_m3 = 1e6);
    app.sim_tick(&ctx);
    let old = app.sim.job.as_ref().unwrap().shared.clone();
    let start = std::time::Instant::now();
    while old.done.lock().unwrap().is_none() {
        assert!(start.elapsed().as_secs() < 30);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    app.sim.paused = true;
    app.commit("Zeitschritt", |m| m.sims[0].transient.as_mut().unwrap().dt_s = 2.0);
    app.sim_tick(&ctx);
    assert!(app.sim.job.is_none() && app.sim.out.is_none());
    app.sim_solve_blocking();
    assert!(app.sim_showing());
    app.sim.report_open = true;
    let _ = ctx.run(Default::default(), |ctx| app.sim_windows(ctx));
    assert!(app.sim.report_open);
    app.do_undo();
    app.sim_tick(&ctx);
    assert_eq!(app.data.sims[0].transient.as_ref().unwrap().dt_s, 1.0);
    assert!(!app.sim_showing() && app.sim.out.is_none());
}

#[test]
fn open_shell_is_rejected_before_voxelization() {
    let part = heated();
    let mut model = regen::run(&part);
    model.polys.pop();
    let topo = std::sync::Arc::new(freo::kernel::topology::Topology::new(&model.polys));
    let err = run_blocking(&SimInput { topo, study: part.sims[0].clone(), fidelity: 0.0 }).err().unwrap();
    assert!(err.contains("geschlossenes"), "{err}");
}

#[test]
fn supplied_native_wall_converges_to_robin_series() {
    // Independent continuum mean for a uniformly heated slab insulated at
    // x=0 and cooled at x=L. Expand the constant source in cos(beta*x/L).
    let part: ModelData = serde_json::from_str(include_str!("../examples/thermal_wall.swprt")).unwrap();
    let topo = regen::run(&part).topo;
    let (length, film, k, capacity) = (0.02, 1000.0, 53.334, 7850.0 * 439.80176);
    let bi = film * length / k;
    let fo = k * 10.0 / (capacity * length * length);
    let mut exact = 20.0;
    for m in 0..64 {
        let mut lo = m as f64 * std::f64::consts::PI;
        let mut hi = lo + std::f64::consts::FRAC_PI_2;
        for _ in 0..60 {
            let mid = 0.5 * (lo + hi);
            if mid * mid.tan() > bi {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        let b = 0.5 * (lo + hi);
        let norm = 0.5 + (2.0 * b).sin() / (4.0 * b);
        exact += 1e6 * length * length / k * (b.sin() / b).powi(2) / norm * (1.0 - (-b * b * fo).exp()) / (b * b);
    }
    let errors = [20, 40].map(|steps| {
        let mut study = part.sims[0].clone();
        let data = study.transient.as_mut().unwrap();
        data.steps = steps;
        data.dt_s = 10.0 / steps as f64;
        let result = run_blocking(&SimInput { topo: topo.clone(), study, fidelity: 0.0 }).unwrap();
        let history = result.thermal_history.unwrap();
        assert!(history.steps.iter().all(|s| s.imbalance_w.abs() < 1e-9));
        (history.steps.last().unwrap().mean_c - exact).abs()
    });
    eprintln!("Robin mean at 10 s: {exact:.10} °C, errors {errors:?} K");
    assert!(errors[0] < 0.009 && errors[1] < 0.0045 && (1.95..2.05).contains(&(errors[0] / errors[1])));
}
