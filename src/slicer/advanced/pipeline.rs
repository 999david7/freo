//! The advanced slicing pipeline around the planar planner:
//!
//! 1. capability gates: features the machine cannot run are switched off with a warning that
//!    says why (never silently);
//! 2. geometry compensation (shrinkage G04, surface correction D10) on the mesh;
//! 3. warp into slicing space (curved, conical, belt);
//! 4. layer heights (adaptive A03) and the planar planner (`plan::plan_core`), which also
//!    runs the per-layer advanced features (infill, modifiers, seams, textures, gap fill,
//!    brick layers, arc overhangs, sublayers);
//! 5. post passes: non-planar top surfaces, mapping warped layers back, path order
//!    optimisation, thermal ordering;
//! 6. validation of the finished plan (finite coordinates, positive volume, bounds, slopes,
//!    layer order, collisions), engineering estimates.

use super::machine::{gate, Feature, Gate};
use super::settings::WarpMode;
use super::Report;
use crate::slicer::config::{Brim, Settings};
use crate::slicer::mesh::Mesh;
use crate::slicer::plan::{self, Plan, Progress};
use glam::DVec3;

/// Plans a placed mesh with every advanced feature of the settings.
pub fn plan(mesh: &Mesh, s0: &Settings, prog: &Progress) -> Result<Plan, String> {
    let a0 = &s0.process.adv;
    if !a0.any() && s0.printer.caps.kinematics == super::machine::Kinematics::ThreeAxis {
        // nothing advanced: the planar planner exactly as before
        return plan::plan_core(mesh, s0, prog, None);
    }
    let mut s = s0.clone();
    s.process.adv.migrate();
    let mut rep = Report::default();
    let mut warnings: Vec<String> = vec![];
    // ---- 1. gates ----
    {
        let p = s.printer.clone();
        let a = &mut s.process.adv;
        let block = |on: &mut bool, f: Feature, what: &str, rep: &mut Report, warnings: &mut Vec<String>| {
            if !*on {
                return;
            }
            match gate(&p, f) {
                Gate::Blocked(r) => {
                    *on = false;
                    warnings.push(format!("{} ist ausgeschaltet: {}", what, r));
                    rep.blocked.push(what.to_string());
                }
                Gate::Experimental => rep.experimental.push(what.to_string()),
                Gate::Available => rep.used.push(what.to_string()),
            }
        };
        block(&mut a.nonplanar_top, Feature::NonPlanarTop, "Nicht-planare Oberseiten (A01)", &mut rep, &mut warnings);
        block(&mut a.brick_layers, Feature::BrickLayers, "Ziegel-Schichten (B02)", &mut rep, &mut warnings);
        block(&mut a.arc_overhang, Feature::ArcOverhang, "Bogen-Überhänge (B03)", &mut rep, &mut warnings);
        block(&mut a.arc_fitting, Feature::ArcFitting, "Bogen-Annäherung G2/G3 (H01)", &mut rep, &mut warnings);
        block(&mut a.adaptive_pa, Feature::AdaptivePa, "Adaptiver Pressure Advance (H05)", &mut rep, &mut warnings);
        block(&mut a.sequential, Feature::Sequential, "Objekt für Objekt (B10)", &mut rep, &mut warnings);
        let warp_feature = match a.warp {
            WarpMode::Planar => None,
            WarpMode::Conical => Some((Feature::Conical, "Konische Schichten (B01)")),
            WarpMode::Curved => Some((Feature::Curved, "Gekrümmte Schichten (A02)")),
            WarpMode::Belt => Some((Feature::Belt, "Förderband-Schichten (B09)")),
        };
        if let Some((f, what)) = warp_feature {
            let mut on = true;
            block(&mut on, f, what, &mut rep, &mut warnings);
            if !on {
                a.warp = WarpMode::Planar;
            }
        }
        if p.caps.kinematics == super::machine::Kinematics::Belt && a.warp != WarpMode::Belt {
            return Err("Förderband-Drucker: Schichtform „Förderband“ wählen (planare Schichten passen nicht zur gekippten Brücke).".into());
        }
        if p.caps.kinematics == super::machine::Kinematics::FiveAxisAC {
            warnings.push("5-Achs-Maschine: die Bahnen werden für ein senkrechtes Werkzeug geplant (A = C = 0). Gekippte Werkzeugorientierungen (A05) sind in SolidWork nicht umgesetzt.".into());
        }
        let tools_used = a.modifiers.iter().filter_map(|m| m.tool).max().unwrap_or(0) as u32 + 1;
        if tools_used > p.caps.tools.max(1) {
            return Err(format!("Ein Modifikator nutzt Werkzeug {}, der Drucker hat nur {}.", tools_used, p.caps.tools.max(1)));
        }
        if tools_used > 1 {
            if let Gate::Blocked(r) = gate(&p, Feature::MultiTool) {
                return Err(format!("Mehrere Werkzeuge: {}", r));
            }
            rep.used.push(format!("Mehrere Werkzeuge (F04): {}", tools_used));
        }
    }
    // ---- 2. compensation ----
    let mut mesh = mesh.clone();
    {
        let a = &s.process.adv;
        if a.shrink_xy.abs() > 1e-9 || a.shrink_z.abs() > 1e-9 {
            let (lo, hi) = mesh.bbox();
            let c = DVec3::new((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0, 0.0);
            let kxy = 1.0 + a.shrink_xy / 100.0;
            let kz = 1.0 + a.shrink_z / 100.0;
            for v in mesh.v.iter_mut() {
                *v = DVec3::new(c.x + (v.x - c.x) * kxy, c.y + (v.y - c.y) * kxy, v.z * kz);
            }
            rep.used.push(format!("Schrumpfausgleich (G04): XY {:+.2} %, Z {:+.2} %", a.shrink_xy, a.shrink_z));
        }
    }
    // ---- 3. warp ----
    let warp = super::warp::Warp::build(&mesh, &s)?;
    let mut wrep = super::warp::Report::default();
    if let Some(w) = &warp {
        mesh = super::warp::warp_mesh(&mesh, w, &mut wrep);
        let q = &mut s.process;
        // features that assume a flat bed under planar layers do not apply in slicing space
        let mut off = vec![];
        if q.support {
            q.support = false;
            off.push("Stützen");
        }
        if !matches!(q.brim, Brim::None) {
            q.brim = Brim::None;
            off.push("Rand");
        }
        if q.skirt_loops > 0 {
            q.skirt_loops = 0;
            off.push("Schürze");
        }
        if q.spiral_vase {
            q.spiral_vase = false;
            off.push("Spiralvase");
        }
        if q.adv.nonplanar_top {
            q.adv.nonplanar_top = false;
            off.push("nicht-planare Oberseiten");
        }
        if q.adv.adaptive_layers {
            q.adv.adaptive_layers = false;
            off.push("adaptive Schichthöhe");
        }
        if q.adv.brick_layers || q.adv.arc_overhang {
            q.adv.brick_layers = false;
            q.adv.arc_overhang = false;
            off.push("Ziegel-Schichten/Bogen-Überhänge");
        }
        q.elephant_foot = 0.0;
        if !off.is_empty() {
            warnings.push(format!("Mit {} Schichten ausgeschaltet: {}.", s.process.adv.warp.name(), off.join(", ")));
        }
    }
    // ---- 4. layers and the planar planner ----
    let bounds = if s.process.adv.adaptive_layers {
        let a = &s.process.adv;
        let b = super::adaptive::bounds(&mesh, s.process.first_layer_height, a.cusp, a.adaptive_min, a.adaptive_max, a.adaptive_ratio);
        if b.is_empty() {
            None
        } else {
            rep.used.push(format!("Adaptive Schichthöhe (A03): {} Schichten", b.len()));
            Some(b)
        }
    } else {
        None
    };
    if s.process.adv.target_mass > 0.0 {
        let d = super::engineering::solve_target_mass(&mesh, &s, prog)?;
        warnings.push(format!(
            "Zielgewicht (G09): Fülldichte {:.0} % ergibt {:.1} g (Ziel {:.1} g, Abweichung {:+.1} g).",
            d.density * 100.0,
            d.mass,
            s.process.adv.target_mass,
            d.mass - s.process.adv.target_mass
        ));
        s.process.infill_density = d.density;
        rep.target_mass = Some(d);
    }
    let mut pl = if s.process.adv.sequential {
        sequential_plan(&mesh, &s, prog, &mut rep, &mut warnings)?
    } else {
        plan::plan_core(&mesh, &s, prog, bounds)?
    };
    if prog.cancelled() {
        return Err("Slicen abgebrochen.".into());
    }
    // ---- 5. post passes ----
    prog.set("Nicht-planar / Nachbearbeitung", 880);
    if s.process.adv.nonplanar_top {
        let r = super::nonplanar::apply(&mut pl.layers, &mesh, &s);
        if r.candidates > 0 && r.accepted == 0 {
            warnings.push(format!("Nicht-planare Oberseiten: keine der {} Flächen ist mit diesem Druckkopf sicher druckbar – sie bleiben planar.", r.candidates));
        } else if r.candidates == 0 {
            warnings.push(format!("Nicht-planare Oberseiten: keine flach geneigte Oberseite (≤ {:.0}°) gefunden – das Teil wird planar gedruckt.", s.process.adv.np_max_angle));
        }
        warnings.extend(r.rejected.iter().cloned());
        rep.nonplanar = Some(r);
    }
    if let Some(w) = &warp {
        super::warp::unwarp(&mut pl.layers, w, &s, &mut wrep)?;
        warnings.extend(wrep.notes.iter().cloned());
        rep.warp = Some(wrep);
    }
    if s.process.adv.optimize_order {
        rep.travel_saved = super::order::optimize(&mut pl.layers);
    }
    if s.process.adv.thermal_order {
        super::order::thermal(&mut pl.layers, &s);
    }
    if s.process.adv.dynamic_accel {
        super::motion::dynamic_accel(&mut pl.layers, &s);
    }
    if pl.layers.iter().any(|l| l.paths.iter().any(|p| p.ext.tool != 0)) {
        super::tools::order_by_tool(&mut pl.layers, s.process.adv.purge_to_infill);
        let t = super::tools::account(&pl.layers, &s);
        warnings.extend(t.notes.iter().cloned());
        rep.tools = Some(t);
    }
    if s.process.adv.adaptive_pa && super::motion::effective(&s).pa.is_empty() {
        warnings.push("Adaptiver Pressure Advance: mindestens zwei Kalibrierpunkte (Fluss, PA) eintragen – bis dahin bleibt der PA des Filaments.".into());
    }
    // extents after the post passes
    let mut max_z: f64 = 0.0;
    for l in &pl.layers {
        max_z = max_z.max(l.z);
        for p in &l.paths {
            for &z in &p.ext.z {
                max_z = max_z.max(z);
            }
        }
    }
    pl.max_z = max_z;
    // ---- 6. validation and estimates ----
    let v = super::validate::plan(&pl, &s);
    if !v.errors.is_empty() {
        return Err(format!("Validierung fehlgeschlagen:\n{}", v.errors.join("\n")));
    }
    warnings.extend(v.warnings.iter().cloned());
    rep.validation = Some(v);
    rep.estimates = Some(super::engineering::estimate(&pl, &s));
    warnings.append(&mut pl.warnings);
    pl.warnings = warnings;
    rep.used.extend(std::mem::take(&mut pl.adv.used));
    pl.adv = rep;
    Ok(pl)
}

/// B10: every object planned on its own, in the order `sequential::arrange` allows.
fn sequential_plan(mesh: &Mesh, s: &Settings, prog: &Progress, rep: &mut Report, warnings: &mut Vec<String>) -> Result<Plan, String> {
    let a = &s.process.adv;
    if a.warp != WarpMode::Planar || a.nonplanar_top {
        return Err("Objekt für Objekt lässt sich nicht mit nicht-planaren oder verformten Schichten kombinieren.".into());
    }
    let objs = super::sequential::arrange(mesh, &s.printer.caps)?;
    if objs.len() < 2 {
        warnings.push("Objekt für Objekt: nur ein Objekt auf dem Bett – normal gedruckt.".into());
        return plan::plan_core(mesh, s, prog, None);
    }
    rep.used.push(format!("Objekt für Objekt (B10): {} Objekte", objs.len()));
    let mut all: Option<Plan> = None;
    for (k, o) in objs.iter().enumerate() {
        let bounds = if a.adaptive_layers {
            Some(super::adaptive::bounds(&o.mesh, s.process.first_layer_height, a.cusp, a.adaptive_min, a.adaptive_max, a.adaptive_ratio)).filter(|b| !b.is_empty())
        } else {
            None
        };
        let mut pl = plan::plan_core(&o.mesh, s, prog, bounds).map_err(|e| format!("Objekt {}: {}", k + 1, e))?;
        for l in pl.layers.iter_mut() {
            l.object = k as u16;
        }
        match all.as_mut() {
            None => all = Some(pl),
            Some(acc) => {
                acc.layers.append(&mut pl.layers);
                acc.warnings.append(&mut pl.warnings);
                acc.first_min = [acc.first_min[0].min(pl.first_min[0]), acc.first_min[1].min(pl.first_min[1])];
                acc.first_max = [acc.first_max[0].max(pl.first_max[0]), acc.first_max[1].max(pl.first_max[1])];
                acc.max_z = acc.max_z.max(pl.max_z);
                acc.adv.used.append(&mut pl.adv.used);
            }
        }
    }
    Ok(all.unwrap())
}
