use freo::kernel::math::{V2, V3};
use freo::model::{features::*, regen, sim::*};
use freo::sim::{
    mesh::{tris_of, Grid, Mesh},
    run::*,
};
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

#[test]
fn oblique_face_refinement() {
    let mut d = ModelData::new_part("Keil");
    let mut s = Sketch::default();
    let pts = [[0., 0.], [10., 0.], [10., 6.3], [0., 10.]].map(|p| s.add_point(V2::from_array(p)));
    for i in 0..4 {
        s.add_line(pts[i], pts[(i + 1) % 4]);
    }
    extrude(&mut d, s, 0);
    let r = regen::run(&d);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let topo = &r.topo;
    let face = topo.faces.iter().position(|f| f.normal.x.abs() > 0.1 && f.normal.x.abs() < 0.9).unwrap();
    let area = 10. * 10f64.hypot(3.7);
    let mut last = f64::INFINITY;
    for n in [5, 10, 20, 40] {
        let h = 10. / n as f64;
        let g = Grid::voxelize(&tris_of(topo), topo.bbox.min, V3::splat(h), [n; 3]);
        // Integrate the absolute height error exactly, including each crossing.
        let mut diff = 0.;
        for i in 0..n {
            let height = (0..n).filter(|&k| g.solid[g.cell(i, 0, k)]).count() as f64 * h;
            let a = 10. - 0.37 * i as f64 * h - height;
            let b = a - 0.37 * h;
            diff += 10. * h * 0.5 * if a * b < 0. { (a * a + b * b) / (a - b) } else { a.abs() + b.abs() };
        }
        let m = Mesh::from_grid(g).unwrap();
        let map = m.map_faces(topo, &[face], false).unwrap();
        let power = map.nodes.iter().map(|(_, w, _)| w * 0.02).sum::<f64>();
        let volume = m.elem_volume() * m.elems.len() as f64;
        println!("n={n} volume={volume} symmetric difference={diff:.8} mm³ power={power:.12} W");
        assert!(diff < last && diff < 70. * h && (volume - 815.).abs() <= diff + 1e-8);
        assert!((power - 0.02 * area).abs() < 1e-9);
        last = diff;
    }
}

use freo::app::{App, Tab};
use freo::sim::layers::Bodies;
use std::process::Command;

fn part() -> ModelData {
    serde_json::from_str(include_str!("../examples/layered_wall.swprt")).unwrap()
}
fn solve(m: &regen::RegenResult, s: &Study, fidelity: f32) -> Result<SimOutput, String> {
    let bodies = Bodies::capture(m)?;
    run_with_bodies(&SimInput { study: s.clone(), topo: m.topo.clone(), fidelity }, Some(&bodies))
}
fn near(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() < tol, "{a} vs {b}, tolerance {tol}");
}
#[test]
fn series_resistance_equal_flux_and_stable_body_ids() {
    let mut d = part();
    let m = regen::run(&d);
    let s = &mut d.sims[0];
    s.layers.as_mut().unwrap().regions.reverse();
    let q = 80. * 1e-4 / (0.01 / 15. + 0.02 / 401.);
    for fidelity in [0., 0.35] {
        let out = solve(&m, s, fidelity).unwrap();
        let r = out.layer_report.unwrap();
        assert_eq!(r.axis, 'X');
        assert_eq!(r.interfaces.len(), 1);
        let f = &r.interfaces[0];
        assert_eq!(f.bodies, [0, 11]);
        near(f.coordinate_mm, 10., 1e-10);
        near(f.area_mm2, 100., 1e-9);
        near(r.regions[0].volume_mm3, 1000., 1e-8);
        near(r.regions[1].volume_mm3, 2000., 1e-8);
        near(f.power_from_low_w, q, 1e-7);
        near(f.power_into_high_w, q, 1e-7);
        near(f.mean_c, 100. - q * 0.01 / (15. * 1e-4), 1e-7);
        near(r.imbalance_w, 0., 1e-8);
        assert!(out.fields.iter().all(|f| f.vals.len() == out.surface.pos.len() && f.vals.iter().all(|v| v.is_finite())));
        for row in out.table.1 {
            let x = row[0] * 1e-3;
            near(row[3], 100. - q / 1e-4 * (x.min(0.01) / 15. + (x - 0.01).max(0.) / 401.), 1e-7);
            near(row[4], q * 10., 1e-6);
        }
    }
}

#[test]
fn source_in_one_body_and_film_reproduce_quadratic_solution() {
    let mut d = part();
    let m = regen::run(&d);
    let s = &mut d.sims[0];
    s.items.remove(0);
    s.items[0].kind = ItemKind::Convection;
    s.items[0].value = 1000.;
    s.items[0].value2 = 20.;
    s.layers.as_mut().unwrap().regions[0].source_w_m3 = 2e6;
    let out = solve(&m, s, 0.).unwrap();
    let r = out.layer_report.unwrap();
    near(r.regions[0].source_w, 2., 1e-10);
    near(r.regions[1].source_w, 0., 1e-10);
    near(r.convection_out_w, 2., 1e-8);
    near(r.interfaces[0].power_from_low_w, 2., 1e-8);
    near(r.interfaces[0].power_into_high_w, 2., 1e-8);
    for row in out.table.1 {
        let x = row[0] * 1e-3;
        let temp = 40. + 20000. * (0.03 - x.max(0.01)) / 401. + 2e6 * (1e-4 - x.min(0.01).powi(2)) / 30.;
        near(row[3], temp, 1e-7);
        near(row[4], 2e3 * x.min(0.01), 1e-6);
    }
}

#[test]
fn flux_and_power_have_consistent_units_and_reverse_direction() {
    let mut d = part();
    let m = regen::run(&d);
    for (kind, value) in [(ItemKind::HeatFlux, 0.03), (ItemKind::HeatFlow, 3.)] {
        let s = &mut d.sims[0];
        s.items[1].kind = kind;
        s.items[1].value = value;
        let out = solve(&m, s, 0.).unwrap();
        let r = out.layer_report.unwrap();
        near(r.applied_w, 3., 1e-10);
        near(r.thermostat_w, -3., 1e-8);
        near(r.interfaces[0].power_from_low_w, -3., 1e-8);
        near(r.interfaces[0].power_into_high_w, -3., 1e-8);
        near(r.interfaces[0].mean_c, 120., 1e-7);
    }
}

#[test]
fn invalid_geometries_are_rejected_before_solving() {
    for (start, width, height, msg) in
        [(10.1, 19.9, 10., "Spalt"), (9.9, 20.1, 10., "Überlappung"), (10., 20., 9., "Querschnitt"), (10., 0.001, 10., "auflösbar"), (10., 19.12345, 10., "auflösbar")]
    {
        let mut d = part();
        let FeatureKind::Extrude(e) = &mut d.features.last_mut().unwrap().kind else { unreachable!() };
        e.sketch = Sketch::rect(width, height, start + width / 2., 0.);
        let m = regen::run(&d);
        let mut s = d.sims.remove(0);
        s.items.pop();
        let err = solve(&m, &s, 0.).err().unwrap();
        assert!(err.contains(msg), "{msg} vs {err}");
    }
    let d = part();
    let mut m = regen::run(&d);
    for p in &mut m.polys[..m.bodies[0].1] {
        p.flip();
    }
    assert!(solve(&m, &d.sims[0], 0.).err().unwrap().contains("orientiert"));
    m.bodies[0].1 = 0;
    assert!(Bodies::capture(&m).is_err());
}

#[test]
fn stale_and_unconfirmed_assignments_or_interior_loads_fail_closed() {
    let d = part();
    let m = regen::run(&d);
    let s = &d.sims[0];
    let input = SimInput { topo: m.topo.clone(), study: s.clone(), fidelity: 0. };
    assert!(run_blocking(&input).is_err());
    assert!(run_with_bodies(&input, Some(&Bodies::capture(&regen::run(&d)).unwrap())).is_err());
    for i in 0..10 {
        let mut z = s.clone();
        let c = z.layers.as_mut().unwrap();
        match i {
            0 => c.perfect_contact = false,
            1 => c.regions[0].body_id = 11,
            2 => c.regions[0].properties.conductivity_w_mk = 0.,
            3 => c.regions[1].source_w_m3 = f64::NAN,
            4 => z.items.clear(),
            5 => z.items[0].value = -274.,
            6 => c.version = 2,
            7 => z.layers = None,
            8 => z.items[0].kind = ItemKind::Fixed,
            _ => {
                let f = m.topo.faces.iter().position(|f| f.normal.x > 0.99 && (f.center.x - 10.).abs() < 1e-8).unwrap();
                z.items[0].faces[0] = SimFace::of(&m.topo, f);
            }
        }
        assert!(solve(&m, &z, 0.).is_err(), "case {i}");
    }
}

#[test]
fn live_worker_and_cli_match_after_native_round_trip() {
    let mut app = App::new(None);
    app.data = part();
    app.regenerate(false);
    app.tab = Tab::LiveSim;
    app.sim.fidelity = 0.;
    app.sim_run_now();
    let ctx = egui::Context::default();
    let start = std::time::Instant::now();
    loop {
        app.sim_tick(&ctx);
        if app.sim.out.is_some() {
            break;
        }
        assert!(app.sim.error.is_none() && start.elapsed().as_secs() < 15, "{:?}", app.sim.error);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let out = app.sim.out.as_ref().unwrap();
    let r = out.layer_report.as_ref().unwrap();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("test.swprt"), serde_json::to_vec_pretty(&app.data).unwrap()).unwrap();
    let cmd = Command::new(env!("CARGO_BIN_EXE_solidwork-cli"))
        .current_dir(dir.path())
        .args(["--json", "heat", "test.swprt", "study=1", "fidelity=0", "-o", "nodes.csv"])
        .output()
        .unwrap();
    assert!(cmd.status.success(), "{}", String::from_utf8_lossy(&cmd.stdout));
    let report: serde_json::Value = serde_json::from_slice(&cmd.stdout).unwrap();
    assert_eq!(report["result"]["layers"], serde_json::to_value(r).unwrap());
    assert_eq!(report["result"]["experimental_validation"], false);
    let csv = std::fs::read_to_string(dir.path().join("nodes.csv")).unwrap();
    assert_eq!(csv.lines().count(), r.nodes + 1);
    for (line, row) in csv.lines().skip(1).zip(&out.table.1) {
        assert_eq!(&line.split(';').map(|v| v.parse::<f64>().unwrap()).collect::<Vec<_>>(), row);
    }
    app.data.sims[0].layers.as_mut().unwrap().perfect_contact = false;
    app.sim_tick(&ctx);
    assert!(app.sim.out.is_none());
    app.sim_new_study(StudyKind::LayeredThermal);
    let cfg = app.sim_study().unwrap().layers.as_ref().unwrap();
    assert!(!cfg.perfect_contact && cfg.regions.len() == 2 && app.sim.settings_open);
}

#[test]
fn parallel_paths_share_temperature_but_carry_distinct_flux() {
    let mut d = part();
    let m = regen::run(&d);
    let s = &mut d.sims[0];
    for (item, sign) in s.items.iter_mut().zip([-1., 1.]) {
        item.faces = m.topo.faces.iter().enumerate().filter(|(_, f)| f.normal.y * sign > 0.99999).map(|(i, _)| SimFace::of(&m.topo, i)).collect();
    }
    let out = solve(&m, s, 0.).unwrap();
    let r = out.layer_report.unwrap();
    near(r.interfaces[0].mean_c, 60., 1e-7);
    near(r.interfaces[0].power_from_low_w, 0., 1e-7);
    near(r.interfaces[0].power_into_high_w, 0., 1e-7);
    for row in out.table.1 {
        near(row[3], 100. - row[1] * 8., 1e-7);
        if (row[0] - 10.).abs() > 1e-8 {
            near(row[4], 8. * if row[0] < 10. { 15. } else { 401. }, 1e-5);
        }
    }
}

#[test]
fn three_layers_along_each_axis() {
    use freo::kernel::{math::Xform, topology::Topology};
    let mut d = part();
    let id = d.next_id;
    d.next_id += 1;
    d.features.push(Feature { id, name: "Deckel".into(), kind: FeatureKind::new_body(BodyOp::New), suppressed: false, hidden: false });
    extrude(&mut d, Sketch::rect(10., 10., 35., 0.), id);
    let mut s = d.sims.remove(0);
    let regions = &mut s.layers.as_mut().unwrap().regions;
    regions.push(HeatRegion { body_id: id, ..regions[0].clone() });
    let q = 80. * 1e-4 / (0.02 / 15. + 0.02 / 401.);
    for (axis, rotation) in [V3::X, V3::Z, -V3::Y].into_iter().enumerate() {
        let mut m = regen::run(&d);
        let x = Xform::rotation(V3::ZERO, rotation, std::f64::consts::FRAC_PI_2);
        m.polys = m.polys.iter().map(|p| p.transformed(&x)).collect();
        m.topo = std::sync::Arc::new(Topology::new(&m.polys));
        for (item, coord) in s.items.iter_mut().zip([0., 40.]) {
            let face = m.topo.faces.iter().position(|f| f.normal[axis].abs() > 0.99 && (f.center[axis] - coord).abs() < 1e-8).unwrap();
            item.faces = vec![SimFace::of(&m.topo, face)];
        }
        let r = solve(&m, &s, 0.).unwrap().layer_report.unwrap();
        assert_eq!(r.axis, ['X', 'Y', 'Z'][axis]);
        assert_eq!(r.interfaces.len(), 2);
        for f in r.interfaces {
            near(f.power_from_low_w, q, 1e-7);
            near(f.power_into_high_w, q, 1e-7);
        }
    }
}
