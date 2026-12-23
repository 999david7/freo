//! Belastungstest: how hard a part of a chosen material is worked by its loads, where it is
//! worked hardest and how much of it does next to nothing; and, when that is worth it, taking
//! the idle material away.
//!
//! The test itself is solved like any structural Live-Simulation. The removal works on the
//! voxel mesh of the topology optimiser: the least stressed cells go, a few per cent at a
//! time, and the rest is solved again, until everything left is worked, or the permitted
//! stress or deformation is reached. Its stresses are scaled to those of the test.

use super::making::{self, Make, Print, Rules};
use super::smoothshape::{self as smooth, Blob, Shape};
use super::topopt::{self, OptInput};
use crate::kernel::math::*;
use crate::kernel::topology::Topology;
use crate::model::sim::{all_materials, material, Material, Study, StudyKind};
use crate::sim::run::{self, fmt, DispSet, Field, Shared, SimInput, SimOutput, Surface};
use crate::sim::voxel8::fea::{self, Ctl, Op};
use crate::sim::voxel8::mesh::{tris_of, Mesh, NONE};
use crate::sim::voxel8::struct_input;
use std::sync::Arc;

/// Name of the result field: stress in per cent of the permitted stress.
pub const USE: &str = "Auslastung";

pub struct TestResult {
    pub out: Arc<SimOutput>,
    /// von Mises stress at every node
    stresses: Arc<Vec<f64>>,
    /// highest von Mises stress, MPa, and where
    pub max: f64,
    pub hot: V3,
    /// permitted stress: yield strength / safety factor
    pub allow: f64,
    pub yield_mpa: f64,
    /// share of the part below `idle_below` of the permitted stress
    pub idle: f64,
    pub idle_below: f64,
    pub umax: f64,
    /// mm³
    pub volume: f64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    /// above the yield strength
    Breaks,
    /// holds, but without the wanted safety
    Weak,
    /// holds, and much of the material is idle
    Slim,
    /// holds, and most of the material is needed
    Fine,
}

impl TestResult {
    /// The same stresses against another safety factor or idea of idle.
    pub fn rejudged(&self, safety: f64, idle_below: f64) -> TestResult {
        let allow = self.yield_mpa / safety.max(1.0);
        let idle = self.stresses.iter().filter(|s| **s < allow * idle_below).count() as f64 / self.stresses.len().max(1) as f64;
        let mut out = self.out.clone();
        if allow != self.allow {
            let mut o = SimOutput::clone(&out);
            let used = o.fields[1].vals.iter().map(|v| v / allow as f32 * 100.0).collect();
            o.fields[0] = Field::new(USE, "%", used, Some(0));
            out = Arc::new(o);
        }
        TestResult { out, stresses: self.stresses.clone(), allow, idle, idle_below, ..*self }
    }

    pub fn verdict(&self) -> Verdict {
        if self.max > self.yield_mpa {
            Verdict::Breaks
        } else if self.max > self.allow {
            Verdict::Weak
        } else if self.idle >= 0.25 {
            Verdict::Slim
        } else {
            Verdict::Fine
        }
    }

    pub fn safety(&self) -> f64 {
        self.yield_mpa / self.max.max(1e-9)
    }

    /// Materials that carry this stress with their usual safety. (The stress of a part under
    /// given forces hardly depends on its material.)
    pub fn suited(&self) -> Vec<&'static str> {
        all_materials().filter(|m| m.yield_mpa / m.group().safety() >= self.max).map(|m| m.name).collect()
    }
}

pub fn volume(topo: &Topology) -> f64 {
    let p = |i: usize| topo.positions[i];
    topo.polys.iter().flat_map(|q| (1..q.len().saturating_sub(1)).map(move |k| p(q[0]).dot(p(q[k]).cross(p(q[k + 1]))) / 6.0)).sum::<f64>().abs()
}

fn ready(study: &Study) -> Result<(), String> {
    if study.kind != StudyKind::Structural {
        return Err("Der Belastungstest braucht eine Struktur-Studie.".into());
    }
    if !study.items.iter().any(|i| i.kind.is_load() && !i.kind.is_thermal()) {
        return Err("Es fehlt eine Last: Kraft, Druck oder Eigengewicht hinzufügen.".into());
    }
    if !study.items.iter().any(|i| !i.kind.is_load() && !i.kind.is_thermal()) {
        return Err("Das Teil ist nirgends befestigt: eine Fläche festhalten.".into());
    }
    Ok(())
}

pub fn test(input: &SimInput, safety: f64, idle_below: f64, sh: &Shared) -> Result<TestResult, String> {
    ready(&input.study)?;
    let t0 = std::time::Instant::now();
    let mat = material(&input.study.material);
    let mut out = run::run(input, sh, None)?;
    let col = out.table.0.iter().position(|c| c == "von_mises_MPa").ok_or("Das Ergebnis hat keine Spannungen.")?;
    let rows = &out.table.1;
    let hot = rows.iter().max_by(|a, b| a[col].total_cmp(&b[col])).ok_or("Das Netz ist leer.")?;
    let max = hot[col].max(out.fields[0].max as f64);
    let hot = V3::new(hot[0], hot[1], hot[2]);
    let umax = out.fields.iter().find(|f| f.name.starts_with("Verschiebung (")).map_or(0.0, |f| f.max as f64);
    let used = vec![0.0; out.fields[0].vals.len()];
    out.fields.insert(0, Field::new(USE, "%", used, Some(0)));
    out.seconds = t0.elapsed().as_secs_f64();
    let stresses = Arc::new(rows_of(&out, col));
    let t = TestResult { out: Arc::new(out), stresses, max, hot, allow: 0.0, yield_mpa: mat.yield_mpa, idle: 0.0, idle_below, umax, volume: volume(&input.topo) };
    Ok(t.rejudged(safety, idle_below))
}

fn rows_of(out: &SimOutput, col: usize) -> Vec<f64> {
    out.table.1.iter().map(|r| r[col]).collect()
}

#[derive(Clone)]
pub struct SlimInput {
    pub topo: Arc<Topology>,
    pub study: Study,
    /// target element count
    pub elements: usize,
    /// from the test: highest and permitted stress, MPa; deformation, mm
    pub max: f64,
    pub allow: f64,
    pub umax: f64,
    /// what counts as idle, as a share of the permitted stress
    pub idle_below: f64,
    /// the part may give this many times as much as before
    pub give: f64,
    pub keep_holes: bool,
    pub symmetry: Option<usize>,
    /// smallest thickness and 3D printing
    pub make: Make,
    /// find symmetry and the lightest shape alone, and check it on a finer mesh
    pub auto: bool,
}

pub struct AutoResult {
    pub test: TestResult,
    /// None: the part is overloaded as it is
    pub slim: Option<Result<SlimResult, String>>,
}

/// Deformation that is always all right: a thousandth of the size of the part.
const STIFF: f64 = 1e-3;

/// Test, search for the lightest shape that holds, and check: no settings needed.
pub fn auto(input: &SimInput, safety: f64, keep_holes: bool, make: Make, sh: &Shared) -> Result<AutoResult, String> {
    const IDLE: f64 = 0.2;
    let test = test(input, safety, IDLE, sh)?;
    if test.max > test.allow {
        return Ok(AutoResult { test, slim: None });
    }
    let give = (input.topo.bbox.diagonal() * STIFF / test.umax.max(1e-12)).max(2.0);
    let inp = SlimInput {
        topo: input.topo.clone(),
        study: input.study.clone(),
        elements: 8_000,
        max: test.max,
        allow: test.allow,
        umax: test.umax,
        idle_below: IDLE,
        give,
        keep_holes,
        symmetry: None,
        make,
        auto: true,
    };
    let r = slim(&inp, sh);
    if matches!(&r, Err(e) if e == "abgebrochen") {
        return Err("abgebrochen".into());
    }
    Ok(AutoResult { test, slim: Some(r) })
}

pub struct SlimResult {
    pub out: Arc<SimOutput>,
    pub stl: Vec<u8>,
    /// share of the material that stays
    pub kept: f64,
    pub max: f64,
    pub umax: f64,
    pub reason: &'static str,
    /// `max` and `umax` come from the check on the finer mesh
    pub checked: bool,
    /// found by the automatic search
    pub auto: bool,
    /// the finished smooth surface (otherwise the shape made of cubes)
    pub smooth: bool,
    /// the axis that points up when printed (true: its positive direction)
    pub up: Option<(usize, bool)>,
    /// smallest thickness asked for, mm
    pub thick: f64,
    /// thinnest strut of the finished surface, mm; None: nothing thinner than asked for
    pub thin: Option<f64>,
    /// mm² that need support when printed, now and in the part before (`making::hangs`)
    pub steep: f64,
    pub own_steep: f64,
}

/// Round holes: curved faces that close around their axis with the material outside.
pub fn holes(topo: &Topology) -> Vec<usize> {
    let hole = |f: &usize| {
        let face = &topo.faces[*f];
        if face.planar {
            return false;
        }
        let pts: Vec<(V3, V3)> = face.polys.iter().flat_map(|&q| topo.polys[q].iter().zip(&topo.vnormals[q]).map(|(v, n)| (topo.positions[*v], *n))).collect();
        let k = pts.len().max(1) as f64;
        let mid = pts.iter().map(|p| p.0).sum::<V3>() / k;
        let turn = pts.iter().map(|p| p.1).sum::<V3>() / k;
        turn.length() < 0.7 && pts.iter().map(|(p, n)| (*p - mid).dot(*n)).sum::<f64>() < 0.0
    };
    (0..topo.faces.len()).filter(hole).collect()
}

/// One solved state of the shape.
#[derive(Clone)]
struct State {
    alive: Vec<bool>,
    u: Vec<f64>,
    vm: Vec<f64>,
    max: f64,
    umax: f64,
}

pub fn slim(inp: &SlimInput, sh: &Shared) -> Result<SlimResult, String> {
    let t0 = std::time::Instant::now();
    let stage = |s: String| *sh.stage.lock().unwrap() = s;
    let ctl = Ctl { cancel: &sh.cancel, progress: &sh.progress };
    ready(&inp.study)?;
    if inp.max > inp.allow {
        return Err("Das Teil ist schon jetzt überlastet: hier kann nichts weg.".into());
    }
    let topo = &*inp.topo;
    let mat = material(&inp.study.material);
    stage("Netz".into());
    let mesh = Mesh::build(topo, inp.elements.max(500))?;
    let mut warnings = vec![];
    let sin = struct_input(&mesh, topo, &inp.study, &mat, &mut warnings)?;
    let (ne, nn, g) = (mesh.elems.len(), mesh.nodes.len(), &mesh.grid);
    let el = fea::elem_struct(g.h, mat.e, mat.nu);
    let (free, u0, extra) = fea::supports(&mesh, &sin, el.ke[0]);
    let mut force = vec![V3::ZERO; nn];
    for (n, v) in &sin.forces {
        force[*n as usize] += *v;
    }
    // cells that always stay: under loads and supports, and around holes
    let mut held = vec![false; nn];
    let mut key = vec![false; nn];
    sin.fixed.iter().map(|n| n.0).chain(sin.slide.iter().map(|n| n.0)).for_each(|n| held[n as usize] = true);
    sin.forces.iter().for_each(|n| key[n.0 as usize] = true);
    if inp.auto {
        // two cells under a load: a single one leaves a ragged sheet
        let first = key.clone();
        for en in mesh.elems.iter().filter(|en| en.iter().any(|&n| first[n as usize])) {
            en.iter().for_each(|&n| key[n as usize] = true);
        }
    }
    let mut around = vec![false; nn];
    if inp.keep_holes {
        for n in mesh.map_faces(topo, &holes(topo)).nodes {
            around[n.0 as usize] = true;
        }
    }
    let any = |e: usize, on: &[bool]| mesh.elems[e].iter().any(|&n| on[n as usize]);
    let held: Vec<bool> = (0..ne).map(|e| any(e, &held)).collect();
    let loaded: Vec<bool> = (0..ne).map(|e| any(e, &key)).collect();
    let keep: Vec<bool> = (0..ne).map(|e| held[e] || loaded[e] || any(e, &around)).collect();

    let cell = |q: [i32; 3]| {
        let inside = (0..3).all(|a| q[a] >= 0 && (q[a] as usize) < g.n[a]);
        if inside { mesh.cell_elem[g.cell(q[0] as usize, q[1] as usize, q[2] as usize)] } else { NONE }
    };
    let ijk = |e: usize| mesh.elem_ijk[e].map(|v| v as i32);
    // neighbourhood over which stresses are averaged, so that no single cells drop out
    let r = 1.8f64;
    let mut ball = vec![];
    for k in -1i32..=1 {
        for j in -1i32..=1 {
            for i in -1i32..=1 {
                let d = ((i * i + j * j + k * k) as f64).sqrt();
                if d < r {
                    ball.push(([i, j, k], r - d));
                }
            }
        }
    }
    let near: Vec<Vec<(u32, f64)>> = (0..ne)
        .map(|e| {
            let q = ijk(e);
            ball.iter().map(|(o, w)| (cell([q[0] + o[0], q[1] + o[1], q[2] + o[2]]), *w)).filter(|c| c.0 != NONE).collect()
        })
        .collect();
    let mirror_at = |ax: usize| -> Vec<u32> {
        (0..ne)
            .map(|e| {
                let mut q = ijk(e);
                q[ax] = g.n[ax] as i32 - 1 - q[ax];
                cell(q)
            })
            .collect()
    };
    let rules = Rules::new(&mesh, &inp.make);
    let mut axes: Vec<usize> = inp.symmetry.into_iter().collect();
    if inp.auto {
        // planes about which part, supports and loads are all alike
        let place = |p: V3| ((p - g.origin) / g.h).to_array().map(|v| v.round() as i64);
        let at: std::collections::HashMap<[i64; 3], usize> = mesh.nodes.iter().enumerate().map(|(i, p)| (place(*p), i)).collect();
        let still = sin.spin.is_none() && sin.fixed.iter().all(|f| f.1.iter().all(|v| v.is_none_or(|v| v == 0.0)));
        let tol = 1e-3 * force.iter().map(|f| f.length()).fold(0.0, f64::max);
        axes = (0..3)
            .filter(|&ax| {
                let m = mirror_at(ax);
                let cells = (0..ne).all(|e| m[e] != NONE && keep[e] == keep[m[e] as usize] && held[e] == held[m[e] as usize]);
                still && cells && [1.0, -1.0].iter().any(|sign| {
                    let flip = |mut v: V3| {
                        v[ax] = -v[ax];
                        v * *sign
                    };
                    (flip(sin.accel) - sin.accel).length() < 1e-9 * (1.0 + sin.accel.length())
                        && mesh.nodes.iter().enumerate().all(|(i, p)| {
                            let mut q = place(*p);
                            q[ax] = g.n[ax] as i64 - q[ax];
                            at.get(&q).is_some_and(|&j| (flip(force[i]) - force[j]).length() <= tol)
                        })
                })
            })
            .collect();
    }
    // (a shape for printing differs between top and bottom)
    axes.retain(|a| rules.up.is_none_or(|u| u.0 != *a));
    let mirrors: Vec<Vec<u32>> = axes.iter().map(|&a| mirror_at(a)).collect();

    let vol = mesh.elem_volume();
    let solve = |alive: Vec<bool>, mut u: Vec<f64>, span: (f32, f32)| -> Result<State, String> {
        let scale: Vec<f64> = alive.iter().map(|a| if *a { 1.0 } else { 1e-4 }).collect();
        // weight and rotation load only what is there
        let mut f = force.clone();
        if sin.accel != V3::ZERO || sin.spin.is_some() {
            for (e, en) in mesh.elems.iter().enumerate().filter(|x| alive[x.0]) {
                let q = mesh.elem_ijk[e];
                let c = g.center(q[0] as usize, q[1] as usize, q[2] as usize);
                let spin = sin.spin.map_or(V3::ZERO, |(p, ax, w)| (c - p - ax * (c - p).dot(ax)) * w * w);
                en.iter().for_each(|&n| f[n as usize] += (sin.accel + spin) * (sin.rho * vol / 8.0));
            }
        }
        let rhs: Vec<f64> = (0..3 * nn).map(|i| if free[i] { f[i / 3][i % 3] } else { u0[i] }).collect();
        let op = Op { mesh: &mesh, d: 3, ke: &el.ke, free: &free, extra: &extra, scale: Some(&scale) };
        let (_, resid) = fea::pcg(&op, &rhs, &mut u, 1e-5, 6000, &ctl, span)?;
        if resid > 0.02 {
            return Err("unlösbar".into());
        }
        let (mut max, mut umax) = (0.0f64, 0.0f64);
        let mut vm = vec![0.0; ne];
        for (e, en) in mesh.elems.iter().enumerate().filter(|x| alive[x.0]) {
            let mut s = [0.0f64; 6];
            for (r, s) in s.iter_mut().enumerate() {
                for (a, &n) in en.iter().enumerate() {
                    for c in 0..3 {
                        *s += (0..8).map(|gp| el.stress[gp][r][a * 3 + c]).sum::<f64>() / 8.0 * u[n as usize * 3 + c];
                    }
                }
            }
            vm[e] = fea::von_mises(&s);
            max = max.max(vm[e]);
            for &n in en {
                let n = n as usize * 3;
                umax = umax.max(V3::new(u[n], u[n + 1], u[n + 2]).length());
            }
        }
        Ok(State { alive, u, vm, max, umax })
    };
    // everything reached from `todo` through cells that are there
    let reach = |alive: &[bool], mut todo: Vec<usize>| -> Vec<bool> {
        let mut on = vec![false; ne];
        todo.iter().for_each(|&e| on[e] = true);
        while let Some(e) = todo.pop() {
            let q = ijk(e);
            for (a, s) in [(0, 1), (0, -1), (1, 1), (1, -1), (2, 1), (2, -1)] {
                let mut p = q;
                p[a] += s;
                let o = cell(p);
                if o != NONE && alive[o as usize] && !on[o as usize] {
                    on[o as usize] = true;
                    todo.push(o as usize);
                }
            }
        }
        on
    };
    // one cell of each body of the part; from there all that has to stay must be reached
    let mut starts = vec![];
    let mut seen = vec![false; ne];
    for e in 0..ne {
        if held[e] && !seen[e] {
            starts.push(e);
            reach(&vec![true; ne], vec![e]).iter().zip(&mut seen).for_each(|(r, s)| *s |= r);
        }
    }
    // loose pieces go; None when the part would fall apart
    let tidy = |alive: &[bool]| -> Option<Vec<bool>> {
        let on = reach(alive, starts.clone());
        (0..ne).all(|e| !keep[e] || !seen[e] || on[e]).then_some(on)
    };

    stage("Ausgangsform".into());
    let first = solve(vec![true; ne], u0.clone(), (0.0, 0.05)).map_err(|e| if e == "unlösbar" { "Das Teil ist nicht ausreichend befestigt.".to_string() } else { e })?;
    if first.max <= 0.0 {
        return Err("Die Last erzeugt keine Spannung.".into());
    }
    // voxel stresses → stresses of the test
    let to_test = inp.max / first.max;
    let limit = inp.allow / to_test;
    let give = inp.give.max(1.0) * first.umax;
    let idle = inp.idle_below * limit;
    let least = {
        let (mut a, mut s) = (keep.clone(), first.vm.clone());
        rules.rank(&mut s, &keep);
        rules.complete(&mut a, &s, &mirrors);
        a.iter().filter(|a| **a).count().max(ne / 20)
    };
    let shape = |s: &State, partial: bool, to_test: f64| -> Result<(SimOutput, Vec<u8>), String> {
        let x: Vec<f64> = s.alive.iter().map(|a| if *a { 1.0 } else { 0.0 }).collect();
        let opt = OptInput { topo: inp.topo.clone(), study: inp.study.clone(), volume: 0.5, iterations: 1, elements: ne, filter: 1.0, symmetry: axes.first().copied(), keep_skin: false, keep_faces: vec![], make: Make::default() };
        let (mut o, stl) = topopt::output(&mesh, &x, &s.u, &el, &mat, partial, &opt, &[], 0.0, 0.0, t0, &[])?;
        let stress: Vec<f32> = o.fields[0].vals.iter().map(|v| v * to_test as f32).collect();
        let used = stress.iter().map(|v| v / inp.allow as f32 * 100.0).collect();
        o.fields[0] = Field::new("Von-Mises-Spannung", "MPa", stress, Some(0));
        o.fields.insert(0, Field::new(USE, "%", used, Some(0)));
        let kept = s.alive.iter().filter(|a| **a).count() as f64 / ne as f64;
        o.summary = vec![
            ("Material".into(), mat.name.into()),
            ("Material übrig".into(), format!("{:.0} %", kept * 100.0)),
            ("Max. Von-Mises-Spannung".into(), format!("{} MPa", fmt(s.max * to_test))),
            ("Max. Verschiebung".into(), format!("{} mm", fmt(s.umax * inp.umax / first.umax.max(1e-30)))),
            ("Netz".into(), format!("{} Elemente ({} mm)", ne, fmt(g.h.x))),
        ];
        o.warnings = warnings.clone();
        Ok((o, stl))
    };

    let share = |s: &State| s.alive.iter().filter(|a| **a).count() as f64 / ne as f64;
    let show = |s: &State| {
        if let Ok(o) = shape(s, true, to_test) {
            *sh.partial.lock().unwrap() = Some(o.0);
        }
    };
    // one try: does this shape hold?
    let attempt = |alive: &[bool], from: &State, p: (f32, f32)| -> Result<Result<State, &'static str>, String> {
        const APART: &str = "Mit noch weniger Material fiele das Teil auseinander.";
        let Some(a) = tidy(alive) else { return Ok(Err(APART)) };
        Ok(match solve(a, from.u.clone(), p) {
            Ok(n) if n.max > limit => Err("Die zulässige Spannung ist erreicht."),
            Ok(n) if n.umax > give => Err("Die zulässige Verformung ist erreicht."),
            Ok(n) => Ok(n),
            Err(e) if e == "unlösbar" => Err(APART),
            Err(e) => return Err(e),
        })
    };
    const RULES: &str = "Weniger Material lässt die Herstellung nicht zu (Mindeststärke, 3D-Druck).";
    // takes idle cells away step by step; all shapes on the way, the lightest last
    let carve = |start: State, mut step: f64, span: (f32, f32)| -> Result<(Vec<State>, &'static str), String> {
        let mut way = vec![start];
        let mut old: Option<Vec<f64>> = None;
        let mut reason = "Alles übrige Material ist belastet.";
        for it in 0..150 {
            if ctl.cancelled() {
                return Err("abgebrochen".into());
            }
            let best = way.last().unwrap();
            let count = best.alive.iter().filter(|a| **a).count();
            stage(format!("Schritt {}: noch {:.0} % Material", it + 1, 100.0 * count as f64 / ne as f64));
            let mut s: Vec<f64> = near.iter().map(|v| v.iter().map(|(o, w)| best.vm[*o as usize] * w).sum::<f64>() / v.iter().map(|x| x.1).sum::<f64>()).collect();
            for m in &mirrors {
                let c = s.clone();
                (0..ne).filter(|e| m[*e] != NONE).for_each(|e| s[e] = 0.5 * (c[e] + c[m[e] as usize]));
            }
            if let Some(o) = &old {
                s.iter_mut().zip(o).for_each(|(a, b)| *a = 0.5 * (*a + b));
            }
            let plain = s.clone();
            rules.rank(&mut s, &keep);
            let idle_cells = (0..ne).filter(|&e| best.alive[e] && !keep[e] && s[e] < idle).count();
            let take = idle_cells.min((step * ne as f64) as usize).min(count.saturating_sub(least));
            if take == 0 || (take as f64) < 0.001 * ne as f64 {
                if count <= least + ne / 500 {
                    reason = "Nur Befestigung, Lastflächen und Bohrungen sind übrig.";
                }
                break;
            }
            // the most stressed cells stay; one taken away too early may come back
            let Some(alive) = rules.select(&s, &keep, count - take, &mirrors) else {
                reason = RULES;
                break;
            };
            let p = span.0 + (span.1 - span.0) * (1.0 - (-(it as f32) / 18.0).exp());
            match attempt(&alive, best, (p, p + 0.01))? {
                Ok(n) => {
                    way.push(n);
                    old = Some(plain);
                    if it % 2 == 1 {
                        show(way.last().unwrap());
                    }
                }
                // too much at once: less, then it is the limit
                Err(why) => {
                    reason = why;
                    step *= 0.5;
                    if step < 0.006 {
                        break;
                    }
                }
            }
        }
        Ok((way, reason))
    };

    let (mut found, mut reason) = carve(first.clone(), 0.04, (0.05, if inp.auto { 0.25 } else { 0.95 }))?;
    let mut best = found.pop().unwrap();
    let (mut max, mut umax) = (best.max * to_test, best.umax * inp.umax / first.umax.max(1e-30));
    // the lightest shape that held in the check as it was, made of cubes
    let mut sure: Option<(State, f64, f64)> = None;
    if inp.auto {
        const NEAR: f64 = 1.25;
        const CHECK: &str = "Mit noch weniger Material besteht das Teil die Nachprüfung nicht.";
        let most = inp.give.max(1.0) * inp.umax;
        let verify = |s: &State| {
            stage(format!("Nachprüfen: {:.0} % Material", share(s) * 100.0));
            let r = check(&mesh, doubled(&mesh, &s.alive), &s.u, topo, &inp.study, &mat, &ctl)?;
            Ok::<_, String>((r.max, r.umax))
        };
        // The corners of the cubes raise the stress: a little above the limit is still worth
        // the check of the smooth surface, which decides.
        let fine = |max: f64, umax: f64| max <= NEAR * inp.allow && umax <= most;
        (max, umax) = verify(&best)?;
        // back to the first shape on the way that also holds in the check
        while !fine(max, umax) {
            reason = CHECK;
            let (m, u) = (best.max * (inp.allow / max).min(1.0), best.umax * (most / umax).min(1.0));
            let Some(i) = found.iter().rposition(|s| s.max <= m && s.umax <= u && share(s) > share(&best)) else {
                (best, max, umax) = (first.clone(), inp.max, inp.umax);
                break;
            };
            found.truncate(i + 1);
            best = found.pop().unwrap();
            if share(&best) > 0.98 {
                (max, umax) = (inp.max, inp.umax);
                break;
            }
            (max, umax) = verify(&best)?;
        }
        if max <= inp.allow {
            sure = Some((best.clone(), max, umax));
        }
        // the stiffest shape for less and less material, as long as it holds
        let mut lo = least as f64 / ne as f64;
        let silent = std::sync::atomic::AtomicU32::new(0);
        let quiet = Ctl { cancel: &sh.cancel, progress: &silent };
        let keep_faces = if inp.keep_holes { holes(topo) } else { vec![] };
        for n in 0..5 {
            // (the topology optimiser knows no rotation)
            if share(&best) - lo < 0.03 || sin.spin.is_some() {
                break;
            }
            let v = 0.5 * (lo + share(&best));
            stage(format!("Form {} von höchstens 5: {:.0} % Material", n + 1, v * 100.0));
            let p = 0.3 + 0.12 * n as f32;
            ctl.set(p);
            let opt = OptInput {
                topo: inp.topo.clone(),
                study: inp.study.clone(),
                volume: v,
                iterations: if rules.up.is_some() { 35 } else { 30 },
                elements: inp.elements.max(500),
                filter: (0.7 * inp.make.thick / g.h.min_element()).clamp(1.8, 4.0),
                symmetry: axes.first().copied(),
                keep_skin: false,
                keep_faces: keep_faces.clone(),
                make: Make { thick: 0.0, print: rules.up.map_or(Print::Free, |u| Print::Up(u.0, u.1)) },
            };
            let run = topopt::run_with(&opt, &quiet, 1e-3, &|_| {}, &|_| {})?;
            if run.x.len() != ne {
                return Err("Die Netze der Optimierung passen nicht zusammen.".into());
            }
            let mut x = run.x;
            rules.rank(&mut x, &keep);
            let Some(alive) = rules.select(&x, &keep, (v * ne as f64) as usize, &mirrors) else {
                (lo, reason) = (v, RULES);
                continue;
            };
            let mut holds = false;
            match attempt(&alive, &first, (p + 0.08, p + 0.09))? {
                Ok(s) => {
                    show(&s);
                    let r = verify(&s)?;
                    if fine(r.0, r.1) {
                        holds = true;
                        if r.0 <= inp.allow {
                            sure = Some((s.clone(), r.0, r.1));
                        }
                        (best, max, umax) = (s, r.0, r.1);
                    } else {
                        reason = CHECK;
                    }
                }
                Err(why) => reason = why,
            }
            if !holds {
                lo = v;
            }
        }
        // what is idle in it goes too
        if share(&best) < 0.98 {
            let (more, _) = carve(best.clone(), 0.02, (0.9, 0.94))?;
            // the lightest that holds: the last, or one on the way there
            let mut last = more.len() - 1;
            for _ in 0..3 {
                let s = &more[last];
                if share(s) >= share(&best) - 0.002 {
                    break;
                }
                let r = verify(s)?;
                if fine(r.0, r.1) {
                    if r.0 <= inp.allow {
                        sure = Some((s.clone(), r.0, r.1));
                    }
                    (best, max, umax) = (s.clone(), r.0, r.1);
                    break;
                }
                last = last * 2 / 3;
            }
        }
        if share(&best) > 0.98 {
            return Err("Keine leichtere Form gefunden, die sicher hält: das Teil ist schon sparsam.".into());
        }
    }
    // the finished surface, checked as it is; if smoothing has cost too much, a little more stays
    let most = inp.give.max(1.0) * inp.umax;
    let full = volume(topo).max(1e-9);
    let own_steep = rules.up.map_or(0.0, |up| making::hangs(tris_of(topo).into_iter(), up));
    let mut tries = vec![(best, max, umax)];
    if tries[0].1 > inp.allow {
        tries.extend(sure);
    }
    let mut done: Option<(f64, SlimResult)> = None;
    for (best, ..) in &tries {
        // (good already: the second one need not be tried)
        if done.as_ref().is_some_and(|d| d.0 == 0.0 && d.1.kept < 1.08 * share(&tries[0].0)) {
            break;
        }
        let busy: Vec<bool> = best.vm.iter().zip(&best.alive).map(|(v, a)| *a && *v > 0.3 * limit).collect();
        let blob = Blob::new(&mesh, &best.alive, &busy, inp.make.thick > g.h.min_element());
        let body = Shape::new(topo, &mesh, &blob);
        let mut wanted = share(&best);
        let mut last = 1.0;
        // holds, but misses something asked for: taken if nothing better turns up
        let mut spare: Option<(f64, SlimResult)> = None;
        for n in 0..8 {
            if ctl.cancelled() {
                return Err("abgebrochen".into());
            }
            if n > 4 && spare.is_some() {
                break;
            }
            stage(format!("Oberfläche glätten und nachprüfen: {:.0} % Material", wanted * 100.0));
            ctl.set(0.95 + 0.006 * n as f32);
            let iso = body.level(wanted).min(0.5);
            wanted = (wanted * 1.06).min(1.0);
            if iso >= last {
                continue;
            }
            last = iso;
            let r = check(&mesh, body.cells(g.origin, g.h * 0.5, g.n.map(|n| 2 * n), iso).solid, &best.u, topo, &inp.study, &mat, &ctl)?;
            if r.max > inp.allow || r.umax > most || !smooth::covers(&r.mesh, &mesh, (0..ne).filter(|&e| held[e] || loaded[e])) {
                continue;
            }
            // (where two sheets just touch the mesh is not clean: a hair more material parts them)
            let Some(skin) = (0..6).map(|k| body.mesh(iso - 0.002 * k as f64)).find(|s| s.is_closed()) else { continue };
            let kept = skin.volume().abs() / full;
            if kept > 0.98 {
                break;
            }
            let thin = if inp.make.thick > 0.0 { body.thinnest(iso, 0.9 * inp.make.thick) } else { None };
            let steep = rules.up.map_or(0.0, |up| making::hangs((0..skin.tris.len()).map(|f| skin.tri(f)), up));
            // how far it misses what was asked for: too thin, or in need of support
            let miss = thin.map_or(0.0, |t| 1.0 - t / inp.make.thick) + ((steep - own_steep).max(0.0) / 20.0 - 1.0).max(0.0);
            if spare.as_ref().is_some_and(|s| s.0 < miss + 0.05) {
                continue;
            }
            let stl = smooth::stl(&skin, g.h.min_element() * 0.01);
            let mut out = paint(&skin, &r, &shape(best, true, to_test)?.0, inp.allow);
            out.summary = vec![
                ("Material".into(), mat.name.into()),
                ("Material übrig".into(), format!("{:.0} %", kept * 100.0)),
                ("Max. Von-Mises-Spannung".into(), format!("{} MPa", fmt(r.max))),
                ("Max. Verschiebung".into(), format!("{} mm", fmt(r.umax))),
                ("Netz der Nachprüfung".into(), format!("{} Elemente ({} mm)", r.mesh.elems.len(), fmt(r.mesh.grid.h.x))),
            ];
            out.seconds = t0.elapsed().as_secs_f64();
            spare = Some((miss, SlimResult { out: Arc::new(out), stl, kept, max: r.max, umax: r.umax, reason, checked: true, auto: inp.auto, smooth: true, up: rules.up, thick: inp.make.thick, thin, steep, own_steep }));
            if miss == 0.0 {
                break;
            }
        }
        if let Some(n) = spare {
            if done.as_ref().is_none_or(|d| (n.0, n.1.kept) < (d.0, d.1.kept)) {
                done = Some(n);
            }
        }
    }
    if let Some((_, s)) = done {
        ctl.set(1.0);
        return Ok(s);
    }
    let (best, max, umax) = tries.pop().unwrap();
    if share(&best) > 0.98 || max > inp.allow {
        return Err("Keine leichtere Form gefunden, die sicher hält: das Teil ist schon sparsam.".into());
    }
    // the shape made of cubes, as the search has found it
    let (mut out, stl) = shape(&best, false, max / best.max.max(1e-30))?;
    if let Some(u) = out.summary.iter_mut().find(|s| s.0 == "Max. Verschiebung") {
        u.1 = format!("{} mm", fmt(umax));
    }
    out.seconds = t0.elapsed().as_secs_f64();
    ctl.set(1.0);
    Ok(SlimResult { out: Arc::new(out), stl, kept: share(&best), max, umax, reason, checked: inp.auto, auto: inp.auto, smooth: false, up: rules.up, thick: inp.make.thick, thin: None, steep: 0.0, own_steep: 0.0 })
}

/// The smooth surface with the results of its check.
fn paint(skin: &crate::kernel::mesh::TriMesh, r: &Checked, like: &SimOutput, allow: f64) -> SimOutput {
    let f3 = |v: V3| [v.x as f32, v.y as f32, v.z as f32];
    let sample = |p: V3, n: V3| -> (f64, V3) {
        let Some((e, l)) = r.mesh.locate(p, n) else { return (0.0, V3::ZERO) };
        let w = Mesh::weights(l);
        r.mesh.elems[e].iter().zip(w).fold((0.0, V3::ZERO), |a, (&i, w)| {
            let i = i as usize;
            (a.0 + w * r.stress[i], a.1 + V3::new(r.u[3 * i], r.u[3 * i + 1], r.u[3 * i + 2]) * w)
        })
    };
    let point: Vec<(f64, V3)> = skin.pos.iter().zip(skin.vertex_normals()).map(|(p, n)| sample(*p, n)).collect();
    let corners = || skin.tris.iter().flatten().map(|&v| v as usize);
    let sharp: Vec<usize> = skin.feature_edges(0.6).iter().flat_map(|e| [e.0 as usize, e.1 as usize]).collect();
    let surface = Surface {
        pos: corners().map(|v| f3(skin.pos[v])).collect(),
        nrm: smooth::normals(skin).into_iter().map(f3).collect(),
        edges: sharp.iter().map(|&v| f3(skin.pos[v])).collect(),
    };
    let stress: Vec<f32> = corners().map(|v| point[v].0 as f32).collect();
    let used = stress.iter().map(|v| v / allow as f32 * 100.0).collect();
    let mut out = like.clone();
    out.partial = false;
    out.surface = Arc::new(surface);
    out.fields = vec![
        Field::new(USE, "%", used, Some(0)),
        Field::new("Von-Mises-Spannung", "MPa", stress, Some(0)),
        Field::new("Verschiebung (Betrag)", "mm", corners().map(|v| point[v].1.length() as f32).collect(), Some(0)),
    ];
    out.disps = vec![DispSet { d: corners().map(|v| f3(point[v].1)).collect(), edge_d: sharp.iter().map(|&v| f3(point[v].1)).collect(), max: r.umax as f32, harmonic: false }];
    out
}

/// The cells that stay, each cut into eight.
fn doubled(mesh: &Mesh, alive: &[bool]) -> Vec<bool> {
    let n = mesh.grid.n.map(|n| 2 * n);
    let mut solid = vec![false; n[0] * n[1] * n[2]];
    for (_, q) in mesh.elem_ijk.iter().enumerate().filter(|x| alive[x.0]) {
        for a in 0..8 {
            let c = [0, 1, 2].map(|i| 2 * q[i] as usize + (a >> i & 1));
            solid[c[0] + n[0] * (c[1] + n[1] * c[2])] = true;
        }
    }
    solid
}

struct Checked {
    mesh: Mesh,
    u: Vec<f64>,
    /// von Mises stress at the nodes
    stress: Vec<f64>,
    max: f64,
    umax: f64,
}

/// Highest stress (averaged at the nodes, as in the test) and deformation of a shape, solved
/// again with cells of half the size: the search sees thin struts and corners too kindly.
/// `solid`: cells of half the size; `start`: the deformation the search has found.
fn check(mesh: &Mesh, solid: Vec<bool>, start: &[f64], topo: &Topology, study: &Study, mat: &Material, ctl: &Ctl) -> Result<Checked, String> {
    let g = &mesh.grid;
    let n = g.n.map(|n| 2 * n);
    let fine = Mesh::from_grid(crate::sim::voxel8::mesh::Grid { origin: g.origin, h: g.h * 0.5, n, solid })?;
    let sin = struct_input(&fine, topo, study, mat, &mut vec![])?;
    let el = fea::elem_struct(fine.grid.h, mat.e, mat.nu);
    let (free, u0, extra) = fea::supports(&fine, &sin, el.ke[0]);
    let nn = fine.nodes.len();
    let mut f = vec![V3::ZERO; nn];
    sin.forces.iter().for_each(|(i, v)| f[*i as usize] += *v);
    let vol = fine.elem_volume();
    let mut u = vec![0.0; 3 * nn];
    for (e, en) in fine.elems.iter().enumerate() {
        let q = fine.elem_ijk[e].map(|v| v as usize);
        let c = fine.grid.center(q[0], q[1], q[2]);
        let spin = sin.spin.map_or(V3::ZERO, |(p, ax, w)| (c - p - ax * (c - p).dot(ax)) * w * w);
        let from = mesh.cell_elem[g.cell(q[0] / 2, q[1] / 2, q[2] / 2)];
        for a in 0..8 {
            let at = [0, 1, 2].map(|i| (q[i] % 2 + (a >> i & 1)) as f64 * 0.5);
            let w = Mesh::weights(at);
            let i = en[a] as usize;
            f[i] += (sin.accel + spin) * (sin.rho * vol / 8.0);
            for c in (0..3).filter(|_| from != NONE) {
                u[3 * i + c] = (0..8).map(|b| w[b] * start[3 * mesh.elems[from as usize][b] as usize + c]).sum();
            }
        }
    }
    (0..3 * nn).filter(|&i| !free[i]).for_each(|i| u[i] = u0[i]);
    let rhs: Vec<f64> = (0..3 * nn).map(|i| if free[i] { f[i / 3][i % 3] } else { u0[i] }).collect();
    let silent = std::sync::atomic::AtomicU32::new(0);
    let op = Op { mesh: &fine, d: 3, ke: &el.ke, free: &free, extra: &extra, scale: None };
    let (_, resid) = fea::pcg(&op, &rhs, &mut u, 1e-4, 8000, &Ctl { cancel: ctl.cancel, progress: &silent }, (0.0, 1.0))?;
    if resid > 0.01 {
        return Ok(Checked { mesh: fine, u, stress: vec![0.0; nn], max: f64::INFINITY, umax: f64::INFINITY });
    }
    let mut stress = vec![[0.0f64; 6]; nn];
    let mut count = vec![0.0f64; nn];
    for en in &fine.elems {
        for a in 0..8 {
            let i = en[a] as usize;
            count[i] += 1.0;
            for (r, t) in stress[i].iter_mut().enumerate() {
                *t += (0..24).map(|j| el.stress[a][r][j] * u[3 * en[j / 3] as usize + j % 3]).sum::<f64>();
            }
        }
    }
    let stress: Vec<f64> = stress.iter().zip(&count).map(|(s, c)| fea::von_mises(s) / c.max(1.0)).collect();
    let max = stress.iter().copied().fold(0.0, f64::max);
    let umax = (0..nn).map(|i| V3::new(u[3 * i], u[3 * i + 1], u[3 * i + 2]).length()).fold(0.0, f64::max);
    Ok(Checked { mesh: fine, u, stress, max, umax })
}

/// kg of a volume in mm³.
pub fn mass(m: &Material, volume: f64) -> f64 {
    m.rho * 1e-9 * volume
}
