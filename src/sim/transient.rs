//! Transient Fourier conduction. Q2 bricks, consistent capacity and backward Euler.
//! All element calculations use mm, W, s, °C and f64. See docs/TRANSIENT_HEAT.md.
use super::element::{self, Scalars};
use super::fea::{thermal_flux, Ctl, ThermalIn, ThermalOut};
use super::mesh::{Mesh, NODES};
use super::system::{self, NodeSpace, System};
use crate::kernel::math::V3;
use crate::model::sim::TransientHeat;
use glam::DMat3;
use serde::Serialize;

pub const MAX_STEPS: usize = 10_000;

/// SI inputs are converted once at the CAD boundary.
#[derive(Clone, Copy, Debug)]
pub struct TimeInput {
    pub capacity_j_mm3k: f64,
    pub source_w_mm3: f64,
    pub dt_s: f64,
    pub steps: usize,
}

impl TimeInput {
    pub fn from_study(t: &TransientHeat, material: &str) -> Result<Self, String> {
        let p = &t.properties;
        if t.version != 1 {
            return Err(format!("Unbekannte Version der instationären Studie: {}", t.version));
        }
        if p.name.trim().is_empty() || p.name != material || p.source.trim().is_empty() {
            return Err("Werkstoff oder Quelle der thermischen Kennwerte fehlt oder stimmt nicht überein.".into());
        }
        if !valid_temperature(t.initial_c) || !positive(p.conductivity_w_mk * 1e-3) || !positive(p.density_kg_m3) || !positive(p.specific_heat_j_kgk) {
            return Err("Ungültige Anfangstemperatur oder thermische Kennwerte.".into());
        }
        let input = Self { capacity_j_mm3k: p.density_kg_m3 * p.specific_heat_j_kgk * 1e-9, source_w_mm3: t.source_w_m3 * 1e-9, dt_s: t.dt_s, steps: t.steps };
        input.validate()?;
        Ok(input)
    }

    fn validate(&self) -> Result<(), String> {
        if !(1..=MAX_STEPS).contains(&self.steps) || !positive(self.dt_s) || !positive(self.dt_s * self.steps as f64) {
            return Err(format!("Zeitschritt muss positiv sein, Schrittzahl 1 bis {MAX_STEPS}."));
        }
        if !positive(self.capacity_j_mm3k) || !positive(self.capacity_j_mm3k / self.dt_s) || !self.source_w_mm3.is_finite() {
            return Err("Ungültige Wärmekapazität oder Wärmequelle.".into());
        }
        Ok(())
    }
}

fn positive(v: f64) -> bool {
    v.is_finite() && v > 0.0
}
fn valid_temperature(v: f64) -> bool {
    v.is_finite() && v >= -273.15
}

/// End-of-step powers. Positive thermostat power enters the body, positive film power leaves.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Step {
    pub time_s: f64,
    pub min_c: f64,
    pub max_c: f64,
    pub mean_c: f64,
    pub storage_w: f64,
    pub thermostat_w: f64,
    pub convection_out_w: f64,
    pub imbalance_w: f64,
    pub relative_residual: f64,
    pub iterations: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct History {
    pub initial_mean_c: f64,
    pub nodes: usize,
    pub elements: usize,
    pub cell_mm: [f64; 3],
    pub volume_mm3: f64,
    pub source_w: f64,
    pub surface_load_w: f64,
    pub steps: Vec<Step>,
}

/// Net nodal power excluding heat storage and thermostat reactions. Differences
/// enforce a constant-temperature nullspace even at a large temperature offset.
fn net_power(mesh: &Mesh, inp: &ThermalIn, k: &Scalars, loads: &[V3], temp: &[V3], ctl: &Ctl) -> Result<(Vec<V3>, f64), String> {
    let mut power = loads.to_vec();
    for (e, en) in mesh.elems.iter().enumerate() {
        if e % 512 == 0 {
            ctl.check()?;
        }
        for (a, &i) in en.iter().enumerate() {
            let ti = temp[i as usize].x;
            for (b, &j) in en.iter().enumerate() {
                power[i as usize].x -= k[a][b] * (temp[j as usize].x - ti);
            }
        }
    }
    let mut out = 0.0;
    for (patch, h, ambient) in &inp.conv {
        for (a, &i) in patch.nodes.iter().enumerate() {
            for (b, &j) in patch.nodes.iter().enumerate() {
                let w = h * patch.mass[a][b] * (temp[j as usize].x - ambient);
                power[i as usize].x -= w;
                out += w;
            }
        }
    }
    Ok((power, out))
}

/// Integrate constant loads from nodal initial data. Prescribed temperatures
/// take effect at 0+, including the capacity of constrained nodes. The observer
/// receives only accepted steps. No full field history is allocated.
pub fn solve(mesh: &Mesh, inp: &ThermalIn, time: TimeInput, initial_c: &[f64], ctl: &Ctl, mut observe: impl FnMut(&Step)) -> Result<(ThermalOut, History), String> {
    ctl.check()?;
    time.validate()?;
    let n = mesh.nodes.len();
    let volume = mesh.elem_volume() * mesh.elems.len() as f64;
    if !positive(volume) || !positive(inp.k) || initial_c.len() != n || initial_c.iter().any(|&v| !valid_temperature(v)) {
        return Err("Ungültiges Netz, Temperaturfeld oder Wärmeleitfähigkeit.".into());
    }
    let mut spaces = vec![NodeSpace::default(); n];
    for &(i, t) in &inp.fixed {
        if i as usize >= n || !valid_temperature(t) {
            return Err("Ungültige Temperaturvorgabe.".into());
        }
        spaces[i as usize].prescribe(V3::X, t - initial_c[i as usize])?;
    }
    NodeSpace::finish(&mut spaces, 1);
    let mut film = vec![Vec::new(); n];
    for (patch, h, ambient) in &inp.conv {
        if !h.is_finite() || *h < 0.0 || !valid_temperature(*ambient) || patch.nodes.iter().any(|&i| i as usize >= n) {
            return Err("Ungültige Konvektionsbedingung.".into());
        }
        for (a, &i) in patch.nodes.iter().enumerate() {
            for (b, &j) in patch.nodes.iter().enumerate() {
                let v = h * patch.mass[a][b];
                if !v.is_finite() || !patch.mass[b][a].is_finite() || (patch.mass[a][b] - patch.mass[b][a]).abs() > 1e-12 * mesh.grid.h.max_element().powi(2) {
                    return Err("Ungültige Flächenmatrix.".into());
                }
                film[j as usize].push((i as usize, v));
            }
        }
    }

    let mut k = [[0.0; NODES]; NODES];
    let mut c_dt = [[0.0; NODES]; NODES];
    let mut weights = [0.0; NODES];
    element::gauss(mesh.grid.h, |w, shape, grad| {
        for a in 0..NODES {
            weights[a] += w * shape[a];
            for b in 0..NODES {
                k[a][b] += w * inp.k * grad[a].dot(grad[b]);
                c_dt[a][b] += w * (time.capacity_j_mm3k / time.dt_s) * shape[a] * shape[b];
            }
        }
    });
    let mut lhs = Box::new([[DMat3::ZERO; NODES]; NODES]);
    for a in 0..NODES {
        for b in 0..NODES {
            lhs[a][b].x_axis.x = k[a][b] + c_dt[a][b];
        }
    }
    let mut nodal_volume = vec![0.0; n];
    for en in &mesh.elems {
        for (a, &i) in en.iter().enumerate() {
            nodal_volume[i as usize] += weights[a];
        }
    }
    let mut loads: Vec<_> = nodal_volume.iter().map(|v| V3::X * (v * time.source_w_mm3)).collect();
    for &(i, w) in &inp.heat {
        if !w.is_finite() || i as usize >= n {
            return Err("Ungültiger Wärmestrom.".into());
        }
        loads[i as usize].x += w;
    }
    let mut history = History {
        initial_mean_c: initial_c.iter().zip(&nodal_volume).map(|(t, v)| t * (v / volume)).sum(),
        nodes: n,
        elements: mesh.elems.len(),
        cell_mm: mesh.grid.h.to_array(),
        volume_mm3: volume,
        source_w: volume * time.source_w_mm3,
        surface_load_w: inp.heat.iter().map(|p| p.1).sum(),
        steps: Vec::with_capacity(time.steps),
    };
    if !history.initial_mean_c.is_finite() || !history.source_w.is_finite() || !history.surface_load_w.is_finite() || loads.iter().any(|v| !v.is_finite()) {
        return Err("Überlauf der Anfangswerte oder Wärmequellen.".into());
    }
    let system = System::assemble(mesh, &spaces, &lhs, &film, ctl)?;
    ctl.set(0.15);
    let mut temp: Vec<_> = initial_c.iter().map(|&v| V3::X * v).collect();
    let (mut rhs, _) = net_power(mesh, inp, &k, &loads, &temp, ctl)?;
    // The correction at prescribed nodes is zero after the first step.
    let lift: Vec<_> = spaces.iter().map(|s| s.value).collect();
    if lift.iter().any(|v| v.x != 0.0) {
        for (f, v) in rhs.iter_mut().zip(system::apply_elements(mesh, &lhs, &lift)) {
            *f -= v;
        }
        for (j, col) in film.iter().enumerate() {
            for &(i, v) in col {
                rhs[i].x -= v * lift[j].x;
            }
        }
    }
    let mut delta = vec![0.0; n];
    let mut total_iters = 0;
    let mut worst = 0.0_f64;
    for step in 1..=time.steps {
        let (x, iterations, relative_residual) = system.solve(&system::reduce(&spaces, &rhs), 1e-10, ctl).map_err(|e| format!("Schritt {step}: {e}"))?;
        total_iters += iterations;
        worst = worst.max(relative_residual);
        let (mut min_c, mut max_c, mut integral) = (f64::INFINITY, f64::NEG_INFINITY, 0.0);
        for (i, s) in spaces.iter().enumerate() {
            let old = temp[i].x;
            temp[i].x += s.expand(&x).x + if step == 1 { s.value.x } else { 0.0 };
            let t = temp[i].x;
            if !valid_temperature(t) {
                return Err(format!("Schritt {step}: nichtphysikalische Temperatur am Knoten {i}."));
            }
            delta[i] = t - old;
            integral += t * nodal_volume[i];
            min_c = min_c.min(t);
            max_c = max_c.max(t);
        }
        let (next_rhs, convection_out_w) = net_power(mesh, inp, &k, &loads, &temp, ctl)?;
        rhs = next_rhs;
        let mut thermostat_w = 0.0;
        let mut storage_w = 0.0;
        let mut scale = 0.0;
        for (i, s) in spaces.iter().enumerate() {
            let storage = nodal_volume[i] * time.capacity_j_mm3k * delta[i] / time.dt_s;
            storage_w += storage;
            scale += storage.abs() + loads[i].x.abs() + rhs[i].x.abs();
            if s.dim == 0 {
                thermostat_w -= rhs[i].x;
                for &(e, a) in &mesh.incident[i] {
                    for (b, &j) in mesh.elems[e].iter().enumerate() {
                        thermostat_w += c_dt[a][b] * delta[j as usize];
                    }
                }
            }
        }
        let imbalance_w = history.source_w + history.surface_load_w + thermostat_w - convection_out_w - storage_w;
        let mean_c = integral / volume;
        if !mean_c.is_finite() || !scale.is_finite() || !imbalance_w.is_finite() || imbalance_w.abs() > 1e-9 + 1e-7 * scale {
            return Err(format!("Schritt {step}: Wärmebilanz nicht erfüllt ({imbalance_w:.3e} W). Zeitschritt und Lasten prüfen."));
        }
        let sample = Step { time_s: step as f64 * time.dt_s, min_c, max_c, mean_c, storage_w, thermostat_w, convection_out_w, imbalance_w, relative_residual, iterations };
        observe(&sample);
        history.steps.push(sample);
        ctl.set(0.15 + 0.75 * step as f32 / time.steps as f32);
        ctl.check()?;
    }
    let last = history.steps.last().unwrap();
    let flux = thermal_flux(mesh, inp.k, &temp);
    if flux.iter().any(|v| !v.is_finite() || !v.length().is_finite()) {
        return Err("Nicht endlicher Wärmefluss.".into());
    }
    let result = ThermalOut {
        t: temp.into_iter().map(|v| v.x).collect(),
        flux,
        iters: total_iters,
        resid: worst,
        heat_in: history.surface_load_w,
        thermostat: last.thermostat_w,
        conv_out: last.convection_out_w,
    };
    ctl.check()?;
    Ok((result, history))
}

/// Reject open, non-manifold and inconsistently oriented polygon boundaries
/// before ray filling. Check the same welded vertices used for face picks.
pub(super) fn check_solid(topo: &crate::kernel::topology::Topology) -> Result<(), String> {
    let mut edges = std::collections::HashMap::new();
    for poly in &topo.polys {
        if poly.len() < 3 {
            return Err("Entartete Fläche im Temperaturmodell.".into());
        }
        for (&a, &b) in poly.iter().zip(poly.iter().cycle().skip(1)) {
            if a == b || topo.positions.get(a).is_none_or(|p| !p.is_finite()) {
                return Err("Ungültige Kante im Temperaturmodell.".into());
            }
            let pair = edges.entry((a.min(b), a.max(b))).or_insert([0usize; 2]);
            pair[usize::from(a < b)] += 1;
        }
    }
    if edges.is_empty() || edges.values().any(|counts| *counts != [1, 1]) || !positive(super::mesh::signed_volume(&super::mesh::tris_of(topo), topo.bbox.center())) {
        return Err("Wärmeleitung benötigt ein geschlossenes, konsistent orientiertes Volumen.".into());
    }
    Ok(())
}
