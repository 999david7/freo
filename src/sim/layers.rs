//! Conforming Q2 conduction for stacks of native rectangular CAD bodies.
//! All geometry is in mm. Interface power is signed along the positive stack axis.
use super::{
    element,
    fea::{self, Ctl, ThermalOut},
    mesh::{signed_volume, tris_of, Grid, Mesh},
    run::{item_faces, thermal_input, SimInput},
};
use crate::{
    kernel::{csg::CPolygon, math::V3, topology::Topology},
    model::{regen::RegenResult, sim::*},
};
use serde::Serialize;
use std::sync::Arc;

/// Preserve the raw, separate shells before the display topology welds touching faces.
pub struct Bodies {
    topo: Arc<Topology>,
    shells: Vec<(u64, Vec<CPolygon>)>,
}

impl Bodies {
    pub fn capture(model: &RegenResult) -> Result<Self, String> {
        if !model.errors.is_empty() || !model.param_errors.is_empty() || !(2..=32).contains(&model.bodies.len()) {
            return Err("Ein fehlerfreies Mehrkörperteil mit 2 bis 32 Quadern wählen.".into());
        }
        let mut rest = &model.polys[..];
        let mut shells = vec![];
        for &(id, count) in &model.bodies {
            if count == 0 || count > rest.len() || shells.iter().any(|(i, _)| *i == id) {
                return Err("Leerer oder mehrdeutiger Körper im Schichtmodell.".into());
            }
            shells.push((id, rest[..count].to_vec()));
            rest = &rest[count..];
        }
        if !rest.is_empty() {
            return Err("Nicht zugeordnete Flächen im Schichtmodell.".into());
        }
        Ok(Self { topo: model.topo.clone(), shells })
    }
}

#[derive(Clone, Serialize, Debug)]
pub struct Region {
    pub body_id: u64,
    pub elements: usize,
    pub volume_mm3: f64,
    pub source_w: f64,
}
#[derive(Clone, Serialize, Debug)]
pub struct Interface {
    pub bodies: [u64; 2],
    pub coordinate_mm: f64,
    pub area_mm2: f64,
    pub mean_c: f64,
    pub power_from_low_w: f64,
    pub power_into_high_w: f64,
}
#[derive(Clone, Serialize, Debug)]
pub struct Report {
    pub axis: char,
    pub grid: [usize; 3],
    pub nodes: usize,
    pub regions: Vec<Region>,
    pub interfaces: Vec<Interface>,
    pub applied_w: f64,
    pub thermostat_w: f64,
    pub convection_out_w: f64,
    pub imbalance_w: f64,
    pub relative_residual: f64,
    pub iterations: usize,
}
struct Block<'a> {
    material: &'a HeatRegion,
    min: V3,
    max: V3,
    tris: Vec<[V3; 3]>,
}
pub(super) struct Fitted<'a> {
    pub mesh: Mesh,
    axis: usize,
    layers: Vec<Block<'a>>,
    owners: Vec<usize>,
    planes: Vec<usize>,
}

pub(super) fn fit<'a>(input: &'a SimInput, bodies: &Bodies, target: usize, ctl: &Ctl) -> Result<Fitted<'a>, String> {
    let s = &input.study;
    let cfg = s.layers.as_ref().ok_or("Schichtdaten fehlen.")?;
    if !Arc::ptr_eq(&input.topo, &bodies.topo) || cfg.version != 1 || !cfg.perfect_contact || cfg.regions.len() != bodies.shells.len() || !(0.0..=1.0).contains(&input.fidelity) {
        return Err("Körperzuordnung, Version, Netzauflösung und idealen Kontakt prüfen.".into());
    }
    let bbox = &input.topo.bbox;
    let size = bbox.size();
    let tol = 1e-9 * size.max_element().max(1.);
    let mut layers = vec![];
    for (id, polys) in &bodies.shells {
        ctl.check()?;
        let material = cfg.regions.iter().find(|r| r.body_id == *id).ok_or("Werkstoffzuordnung veraltet. Körper neu zuordnen.")?;
        let p = &material.properties;
        if p.name.trim().is_empty()
            || p.source.trim().is_empty()
            || !material.source_w_m3.is_finite()
            || [p.conductivity_w_mk, p.specific_heat_j_kgk, p.density_kg_m3].iter().any(|&v| !v.is_finite() || v <= 0.)
        {
            return Err(format!("Ungültige Kennwerte für Körper {id}."));
        }
        let t = Topology::new(polys);
        super::transient::check_solid(&t)?;
        let (min, max) = (t.bbox.min, t.bbox.max);
        let d = max - min;
        let tris = tris_of(&t);
        let vol = d.x * d.y * d.z;
        if !d.is_finite()
            || d.min_element() <= tol
            || !vol.is_finite()
            || (signed_volume(&tris, t.bbox.center()) - vol).abs() > 1e-9 * vol
            || tris.iter().any(|tri| !(0..3).any(|a| [min[a], max[a]].iter().any(|&x| tri.iter().all(|v| (v[a] - x).abs() <= tol))))
        {
            return Err(format!("Körper {id} ist kein auflösbarer, achsenparalleler Quader."));
        }
        layers.push(Block { material, min, max, tris });
    }
    let axis = (0..3)
        .find(|&a| (0..3).filter(|&b| b != a).all(|b| layers.iter().all(|l| (l.min[b] - bbox.min[b]).abs() <= tol && (l.max[b] - bbox.max[b]).abs() <= tol)))
        .ok_or("Alle Schichten benötigen denselben Querschnitt.")?;
    layers.sort_by(|l, r| l.min[axis].total_cmp(&r.min[axis]));
    if layers.windows(2).any(|p| (p[0].max[axis] - p[1].min[axis]).abs() > tol) {
        return Err("Spalt oder Überlappung zwischen den Körpern.".into());
    }
    for it in &s.items {
        if !it.kind.is_thermal() || (it.kind == ItemKind::Temperature && it.value < -273.15) || (it.kind == ItemKind::Convection && it.value2 < -273.15) {
            return Err("Unzulässige Last oder Temperatur im Schichtmodell.".into());
        }
        for f in item_faces(&input.topo, it)? {
            let face = &input.topo.faces[f];
            if face.normal[axis].abs() > 0.5 && (face.center[axis] - bbox.min[axis]).abs() > tol && (face.center[axis] - bbox.max[axis]).abs() > tol {
                return Err("Randbedingungen nur auf Außenflächen anwenden.".into());
            }
        }
    }
    // A region must have a positive, integer number of cells. Never round a contact into a nearby layer.
    let mut n = Grid::plan(size, target, false);
    let fractions: Vec<_> = layers.iter().map(|l| (l.max[axis] - bbox.min[axis]) / size[axis]).collect();
    let transverse = n[(axis + 1) % 3] * n[(axis + 2) % 3];
    n[axis] = (n[axis]..=600.min(60_000 / transverse))
        .find(|&m| {
            let mut prev = 0.;
            fractions.iter().all(|&f| {
                let x = f * m as f64;
                let ok = x.round() > prev && (x - x.round()).abs() < 1e-8;
                prev = x.round();
                ok
            })
        })
        .ok_or("Grenzfläche im Netz nicht auflösbar. Schichtdicken oder Netzauflösung ändern.")?;
    let planes: Vec<_> = fractions.iter().map(|f| (f * n[axis] as f64).round() as usize).collect();
    let h = size / V3::from_array(n.map(|i| i as f64));
    let mut cells = vec![usize::MAX; n.iter().product()];
    let stride = [1, n[0], n[0] * n[1]][axis];
    for (r, layer) in layers.iter().enumerate() {
        ctl.check()?;
        // A 90° CAD rotation can leave an ulp on a shared triangle diagonal. Work
        // in grid units and canonicalize only coordinates already on grid planes.
        // This keeps the ray parity test half-open on both sides of that diagonal.
        let triangles: Vec<_> = layer
            .tris
            .iter()
            .map(|tri| {
                tri.map(|p| {
                    let mut u = (p - bbox.min) / h;
                    for a in 0..3 {
                        if (u[a] - u[a].round()).abs() < 1e-8 {
                            u[a] = u[a].round();
                        }
                    }
                    u
                })
            })
            .collect();
        let grid = Grid::voxelize(&triangles, V3::ZERO, V3::ONE, n);
        for (i, &solid) in grid.solid.iter().enumerate() {
            let j = i / stride % n[axis];
            if solid != (j < planes[r] && (r == 0 || j >= planes[r - 1])) || (solid && cells[i] != usize::MAX) {
                return Err("Körper bei der Vernetzung verloren oder mehrfach belegt.".into());
            }
            if solid {
                cells[i] = r;
            }
        }
    }
    let mesh = Mesh::from_grid(Grid { origin: bbox.min, h, n, solid: cells.iter().map(|&r| r != usize::MAX).collect() })?;
    if mesh.elems.len() != cells.len() {
        return Err("Unvollständige Schichtvernetzung.".into());
    }
    let mut owners = vec![0; cells.len()];
    for (&e, r) in mesh.cell_elem.iter().zip(cells) {
        owners[e as usize] = r;
    }
    Ok(Fitted { mesh, owners, axis, layers, planes })
}

impl Fitted<'_> {
    pub fn exterior(&self, topo: &Topology, pi: usize) -> bool {
        let a = self.axis;
        let x = topo.positions[topo.polys[pi][0]][a];
        let tol = 1e-9 * topo.bbox.size().max_element().max(1.);
        topo.planes[pi].n[a].abs() < 0.5 || (x - topo.bbox.min[a]).abs() <= tol || (x - topo.bbox.max[a]).abs() <= tol
    }

    pub fn solve(&self, input: &SimInput, ctl: &Ctl) -> Result<(ThermalOut, Report), String> {
        let m = &self.mesh;
        let k: Vec<_> = self.layers.iter().map(|l| l.material.properties.conductivity_w_mk * 1e-3).collect();
        let mut load = thermal_input(m, &input.topo, &input.study, self.layers[0].material.properties.conductivity_w_mk)?;
        let applied_w = load.heat.iter().map(|(_, w)| w).sum();
        let mut regions: Vec<_> = self.layers.iter().map(|l| Region { body_id: l.material.body_id, elements: 0, volume_mm3: 0., source_w: 0. }).collect();
        let mut source = vec![0.; m.nodes.len()];
        for (nodes, &r) in m.elems.iter().zip(&self.owners) {
            let power = self.layers[r].material.source_w_m3 * 1e-9 * m.elem_volume();
            regions[r].elements += 1;
            regions[r].volume_mm3 += m.elem_volume();
            regions[r].source_w += power;
            if power != 0. {
                for (a, &i) in nodes.iter().enumerate() {
                    let w = |j: usize| [1., 4., 1.][j % 3];
                    source[i as usize] += power * w(a) * w(a / 3) * w(a / 9) / 216.;
                }
            }
        }
        load.heat.extend(source.into_iter().enumerate().filter(|(_, q)| *q != 0.).map(|(i, q)| (i as u32, q)));
        let t = fea::solve_regions(m, &load, ctl, (0.05, 0.9), &k, &self.owners)?;
        let imbalance_w = t.heat_in + t.thermostat - t.conv_out;
        let scale = 1. + load.heat.iter().map(|(_, v)| v.abs()).sum::<f64>() + t.thermostat.abs() + t.conv_out.abs();
        if !imbalance_w.is_finite()
            || imbalance_w.abs() > 1e-7 * scale
            || !t.resid.is_finite()
            || t.resid > 1e-8
            || t.t.iter().any(|&v| v < -273.15 || !(v as f32).is_finite())
            || t.flux.iter().any(|v| !((v.length() * 1e3) as f32).is_finite())
        {
            return Err("Temperatur, Restfehler oder Leistungsbilanz unzulässig.".into());
        }
        let mut interfaces = vec![];
        for r in 0..regions.len() - 1 {
            ctl.check()?;
            let a = self.axis;
            let b = (a + 1) % 3;
            let c = (a + 2) % 3;
            let g = &m.grid;
            let mut powers = [0.; 2];
            let mut integrated = 0.;
            let mut area = 0.;
            // Simpson tensor rule integrates the Q2 trace and each one-sided normal derivative exactly.
            for j in 0..g.n[b] {
                for l in 0..g.n[c] {
                    for (side, q) in powers.iter_mut().enumerate() {
                        let mut cell = [0; 3];
                        cell[a] = self.planes[r] - 1 + side;
                        cell[b] = j;
                        cell[c] = l;
                        let nodes = &m.elems[m.cell_elem[g.cell(cell[0], cell[1], cell[2])] as usize];
                        for i in 0..9 {
                            let mut p = [0.; 3];
                            p[a] = (1 - side) as f64;
                            p[b] = (i % 3) as f64 / 2.;
                            p[c] = (i / 3) as f64 / 2.;
                            let da = g.h[b] * g.h[c] * [1., 4., 1.][i % 3] * [1., 4., 1.][i / 3] / 36.;
                            let grad = element::gradient(p, g.h);
                            for (v, &node) in nodes.iter().enumerate() {
                                *q -= da * k[r + side] * grad[v][a] * (t.t[node as usize] - t.t[nodes[0] as usize]);
                            }
                            if side == 0 {
                                area += da;
                                integrated += da * nodes.iter().zip(Mesh::weights(p)).map(|(&v, w)| w * t.t[v as usize]).sum::<f64>();
                            }
                        }
                    }
                }
            }
            if !powers.iter().all(|x| x.is_finite()) || !(integrated / area).is_finite() {
                return Err("Ungültige Grenzflächenbilanz.".into());
            }
            interfaces.push(Interface {
                bodies: [regions[r].body_id, regions[r + 1].body_id],
                coordinate_mm: self.layers[r].max[a],
                area_mm2: area,
                mean_c: integrated / area,
                power_from_low_w: powers[0],
                power_into_high_w: powers[1],
            });
        }
        let report = Report {
            axis: ['X', 'Y', 'Z'][self.axis],
            grid: m.grid.n,
            nodes: m.nodes.len(),
            regions,
            interfaces,
            applied_w,
            thermostat_w: t.thermostat,
            convection_out_w: t.conv_out,
            imbalance_w,
            relative_residual: t.resid,
            iterations: t.iters,
        };
        Ok((t, report))
    }
}
