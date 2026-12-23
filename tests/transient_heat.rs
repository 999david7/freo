//! Independent verification of transient Q2 conduction. Synthetic coefficients in mm, W, s.
use freo::kernel::math::V3;
use freo::sim::{
    fea::{self, Ctl, ThermalIn},
    mesh::{Grid, Mesh},
    transient::{self, TimeInput},
};
use std::f64::consts::PI;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

fn block(nx: usize) -> Mesh {
    Mesh::from_grid(Grid { origin: V3::ZERO, h: V3::new(1.0 / nx as f64, 0.25, 0.5), n: [nx, 1, 1], solid: vec![true; nx] }).unwrap()
}

fn run_mode(n: usize, steps: usize) -> (Mesh, Vec<f64>) {
    let mesh = block(n);
    let initial: Vec<_> = mesh.nodes.iter().map(|p| 20.0 + 10.0 * (PI * p.x).cos()).collect();
    let time = TimeInput { capacity_j_mm3k: 1.0, source_w_mm3: 0.0, steps, dt_s: 0.1 / steps as f64 };
    let ctl = Ctl { cancel: &AtomicBool::new(false), progress: &AtomicU32::new(0) };
    let (out, history) = transient::solve(&mesh, &ThermalIn { k: 1.0, ..Default::default() }, time, &initial, &ctl, |_| {}).unwrap();
    assert!(history.steps.iter().all(|s| (s.mean_c - 20.0).abs() < 2e-11 && s.relative_residual <= 1e-10 && s.imbalance_w.abs() < 1e-10));
    assert!(history.steps.windows(2).all(|s| s[0].max_c > s[1].max_c && s[0].min_c < s[1].min_c));
    (mesh, out.t)
}

#[test]
fn time_order_against_insulated_cosine_decay() {
    let exact = 20.0 + 10.0 * (-PI * PI * 0.1).exp();
    let errors = [8, 16, 32, 64].map(|steps| {
        let (mesh, t) = run_mode(24, steps);
        (t[mesh.elems[0][0] as usize] - exact).abs()
    });
    eprintln!("Temporal errors (K): {errors:?}");
    assert!(errors.windows(2).all(|e| (0.90..1.07).contains(&(e[0] / e[1]).log2())));
    assert!(errors[3] < 0.03);
}

#[test]
fn spatial_order_against_continuum_backward_euler_step() {
    // One exact implicit time step removes time truncation from this comparison.
    let errors = [4, 8, 16, 32].map(|n| {
        let (mesh, t) = run_mode(n, 1);
        let mut squared = 0.0;
        for (i, en) in mesh.elems.iter().enumerate() {
            for j in 0..32 {
                let xi = (j as f64 + 0.5) / 32.0;
                let x = (i as f64 + xi) / n as f64;
                let exact = 20.0 + 10.0 * (PI * x).cos() / (1.0 + 0.1 * PI * PI);
                let w = Mesh::weights([xi, 0.5, 0.5]);
                let value: f64 = en.iter().zip(w).map(|(&id, a)| a * t[id as usize]).sum();
                squared += (value - exact).powi(2);
            }
        }
        (squared / (32 * n) as f64).sqrt()
    });
    eprintln!("Spatial RMS errors (K): {errors:?}");
    assert!(errors.windows(2).all(|e| (2.8..3.2).contains(&(e[0] / e[1]).log2())));
    assert!(errors[3] < 3e-5);
}

#[test]
fn exact_insulated_heating_including_disconnected_regions() {
    let mesh = Mesh::from_grid(Grid { origin: V3::ZERO, h: V3::new(0.5, 0.25, 1.0), n: [4, 1, 1], solid: vec![true, false, true, true] }).unwrap();
    let ctl = Ctl { cancel: &AtomicBool::new(false), progress: &AtomicU32::new(0) };
    for source in [-10.0, 0.0, 7.5] {
        let time = TimeInput { capacity_j_mm3k: 2.5, source_w_mm3: source, steps: 8, dt_s: 0.125 };
        let initial: Vec<_> = mesh.component.iter().map(|c| [12.0, 24.0][*c]).collect();
        let (out, history) = transient::solve(&mesh, &ThermalIn { k: 0.7, ..Default::default() }, time, &initial, &ctl, |_| {}).unwrap();
        for (t, t0) in out.t.iter().zip(initial) {
            assert!((t - t0 - source / 2.5).abs() < 1e-11);
        }
        assert!(out.flux.iter().all(|v| v.length() < 1e-10));
        assert!(history.steps.iter().all(|s| (s.storage_w - source * 0.375).abs() < 1e-11));
    }
}

#[test]
fn imposed_jump_and_long_time_limit_agree_with_steady_wall() {
    let mesh = block(6);
    let ctl = Ctl { cancel: &AtomicBool::new(false), progress: &AtomicU32::new(0) };
    let mut input = ThermalIn { k: 0.05, ..Default::default() };
    for (i, p) in mesh.nodes.iter().enumerate() {
        if p.x == 0.0 || p.x == 1.0 {
            input.fixed.push((i as u32, 50.0 - 20.0 * p.x));
        }
    }
    let time = TimeInput { capacity_j_mm3k: 1.0, source_w_mm3: 0.0, steps: 20, dt_s: 10.0 };
    let (out, history) = transient::solve(&mesh, &input, time, &vec![20.0; mesh.nodes.len()], &ctl, |_| {}).unwrap();
    let steady = fea::solve_thermal(&mesh, &input, &ctl, (0.0, 1.0)).unwrap();
    assert!(out.t.iter().zip(steady.t).all(|(t, s)| (t - s).abs() < 1e-9));
    assert!(out.flux.iter().all(|v| (*v - V3::X).length() < 1e-9));
    let energy: f64 = history.steps.iter().map(|s| s.thermostat_w * time.dt_s).sum();
    assert!((energy - 0.125 * (40.0 - 20.0)).abs() < 1e-9);
}

#[test]
fn rejected_inputs_and_cancellation_stop_without_final_fields() {
    let mesh = block(2);
    let init = vec![20.0; mesh.nodes.len()];
    let ctl = Ctl { cancel: &AtomicBool::new(false), progress: &AtomicU32::new(0) };
    let mut inp = ThermalIn { k: 1.0, ..Default::default() };
    let time = TimeInput { capacity_j_mm3k: 1.0, source_w_mm3: 1.0, steps: 4, dt_s: 1.0 };
    for bad in [TimeInput { steps: 0, ..time }, TimeInput { dt_s: f64::NAN, ..time }, TimeInput { capacity_j_mm3k: -1.0, ..time }, TimeInput { source_w_mm3: -500.0, ..time }] {
        assert!(transient::solve(&mesh, &inp, bad, &init, &ctl, |_| panic!()).is_err());
    }
    inp.fixed = vec![(3, 10.0), (3, 11.0)];
    assert!(transient::solve(&mesh, &inp, time, &init, &ctl, |_| panic!()).is_err());
    inp.fixed.clear();
    let mut observed = 0;
    let err = transient::solve(&mesh, &inp, time, &init, &ctl, |_| {
        observed += 1;
        ctl.cancel.store(true, Ordering::Relaxed);
    })
    .err()
    .unwrap();
    assert_eq!(observed, 1);
    assert!(err.contains("abgebrochen"));
}

#[test]
fn large_mesh_pcg_matches_direct_solve_for_same_axial_space() {
    // The exact discrete solution is constant across the insulated cross section.
    // Refining only y and z crosses the 65k free-coordinate threshold without
    // changing the space for the x-dependent field.
    let (small, direct) = run_mode(24, 1);
    let n = [24, 24, 14];
    let mesh = Mesh::from_grid(Grid { origin: V3::ZERO, h: V3::new(1.0 / 24.0, 0.25 / 24.0, 0.5 / 14.0), n, solid: vec![true; n.iter().product()] }).unwrap();
    assert!(mesh.nodes.len() > 65_000);
    let initial: Vec<_> = mesh.nodes.iter().map(|p| 20.0 + 10.0 * (PI * p.x).cos()).collect();
    let time = TimeInput { capacity_j_mm3k: 1.0, source_w_mm3: 0.0, steps: 1, dt_s: 0.1 };
    let ctl = Ctl { cancel: &AtomicBool::new(false), progress: &AtomicU32::new(0) };
    let (out, history) = transient::solve(&mesh, &ThermalIn { k: 1.0, ..Default::default() }, time, &initial, &ctl, |_| {}).unwrap();
    let mut axial = [0.0; 49];
    for (p, t) in small.nodes.iter().zip(direct) {
        axial[(p.x * 48.0).round() as usize] = t;
    }
    let max_error = mesh.nodes.iter().zip(&out.t).map(|(p, t)| (t - axial[(p.x * 48.0).round() as usize]).abs()).fold(0.0, f64::max);
    eprintln!("PCG {} nodes, {} iterations, residual {:.3e}, max difference {:.3e} K", mesh.nodes.len(), out.iters, out.resid, max_error);
    assert!(out.iters > 1 && out.resid <= 1e-10 && max_error < 1e-7);
    assert!(history.steps[0].imbalance_w.abs() < 1e-8);
}
