//! Multi-material planning (F04, F05, F06, F08): the filament of every tool, the order of
//! the tools on a layer (fewest changes), flushing into sparse infill and the material
//! compatibility check.
//!
//! Not implemented here, and reported as such: a wipe/prime tower (without `purge_to_infill`
//! a tool change has no flush, so colours bleed for the first few mm³), mixing hot ends
//! (F01 gradients need `MachineCaps::mixing`) and synchronised multi-nozzle printing (F09).

use super::materials::{compat, Bond};
use crate::slicer::config::{Filament, Settings};
use crate::slicer::plan::{Layer, Role};

/// The filament loaded in tool `t` (tool 0 is the profile's filament).
pub fn filament_of(s: &Settings, t: u8) -> &Filament {
    if t == 0 {
        &s.filament
    } else {
        s.process.adv.tool_filaments.get(t as usize - 1).unwrap_or(&s.filament)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub tools: Vec<u8>,
    pub changes: usize,
    /// flush volume that went into sparse infill (mm³)
    pub flushed_into_infill: f64,
    /// flush volume that had no infill to go to (mm³): colour bleeds there
    pub unflushed: f64,
    pub notes: Vec<String>,
}

/// Groups each layer's paths by tool: the tool active at the end of the previous layer comes
/// first, then the others in ascending order; inside a group the planned order is kept. With
/// `purge_to_infill`, a group starts with its sparse infill (it takes the flush).
pub fn order_by_tool(layers: &mut [Layer], purge_to_infill: bool) {
    let mut cur = 0u8;
    for l in layers.iter_mut() {
        let mut tools: Vec<u8> = l.paths.iter().map(|p| p.ext.tool).collect();
        tools.sort_unstable();
        tools.dedup();
        if tools.len() <= 1 {
            if let Some(t) = tools.first() {
                cur = *t;
            }
            continue;
        }
        let mut order: Vec<u8> = vec![];
        if tools.contains(&cur) {
            order.push(cur);
        }
        order.extend(tools.iter().filter(|t| **t != cur));
        let paths = std::mem::take(&mut l.paths);
        let mut out = Vec::with_capacity(paths.len());
        for (k, t) in order.iter().enumerate() {
            let (mut infill, mut rest): (Vec<_>, Vec<_>) = (vec![], vec![]);
            for p in paths.iter().filter(|p| p.ext.tool == *t) {
                if purge_to_infill && k > 0 && p.role == Role::SparseInfill {
                    infill.push(p.clone());
                } else {
                    rest.push(p.clone());
                }
            }
            out.extend(infill);
            out.extend(rest);
        }
        l.paths = out;
        cur = *order.last().unwrap();
    }
}

/// Counts tool changes and where their flush goes (the order of `order_by_tool`).
pub fn account(layers: &[Layer], s: &Settings) -> Report {
    let a = &s.process.adv;
    let mut r = Report::default();
    let mut cur = 0u8;
    let mut credit = 0.0;
    for l in layers {
        for p in &l.paths {
            let t = p.ext.tool;
            if !r.tools.contains(&t) {
                r.tools.push(t);
            }
            if t != cur {
                r.changes += 1;
                r.unflushed += credit;
                credit = a.purge_volume.max(0.0);
                cur = t;
            }
            if credit > 0.0 {
                if a.purge_to_infill && p.role == Role::SparseInfill {
                    let v = super::ir::path_volume(p, l.z);
                    let take = v.min(credit);
                    r.flushed_into_infill += take;
                    credit -= take;
                } else {
                    r.unflushed += credit;
                    credit = 0.0;
                }
            }
        }
    }
    r.unflushed += credit;
    r.tools.sort_unstable();
    if r.changes > 0 {
        r.notes.push(format!(
            "Mehrfarbig (F05): {} Werkzeugwechsel, {:.0} mm³ in die Füllung gespült, {:.0} mm³ ohne Spülung (kein Reinigungsturm: dort mischen sich die Farben).",
            r.changes, r.flushed_into_infill, r.unflushed
        ));
    }
    // F08 compatibility of every pair in use
    for (i, &ta) in r.tools.iter().enumerate() {
        for &tb in &r.tools[i + 1..] {
            let c = compat(filament_of(s, ta), filament_of(s, tb));
            let pair = format!("T{} ({}) / T{} ({})", ta, filament_of(s, ta).material.code(), tb, filament_of(s, tb).material.code());
            match c.bond {
                Bond::Poor => r.notes.push(format!("{}: haften schlecht aneinander – mechanische Verzahnung (Materialverzahnung) einschalten.", pair)),
                Bond::Unknown => r.notes.push(format!("{}: Haftung unbekannt (keine Daten) – vorher an einem Probekörper prüfen.", pair)),
                _ => {}
            }
            for n in c.notes {
                r.notes.push(format!("{}: {}", pair, n));
            }
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::slicer::plan::Path;

    fn path(role: Role, tool: u8, x: f64) -> Path {
        let mut p = Path { role, pts: vec![[x, 0.0], [x + 10.0, 0.0]], closed: false, width: 0.45, height: 0.2, flow: 1.0, speed: 50.0, accel: 1000.0, spiral: false, ext: Default::default() };
        p.ext.tool = tool;
        p
    }

    #[test]
    fn fewest_changes_and_flush_into_infill() {
        let mut layers = vec![
            Layer { z: 0.2, h: 0.2, paths: vec![path(Role::OuterWall, 0, 0.0), path(Role::OuterWall, 1, 1.0), path(Role::SparseInfill, 0, 2.0), path(Role::SparseInfill, 1, 3.0)], ..Default::default() },
            Layer { z: 0.4, h: 0.2, paths: vec![path(Role::OuterWall, 0, 0.0), path(Role::OuterWall, 1, 1.0), path(Role::SparseInfill, 1, 3.0)], ..Default::default() },
        ];
        order_by_tool(&mut layers, true);
        let t: Vec<u8> = layers.iter().flat_map(|l| l.paths.iter().map(|p| p.ext.tool)).collect();
        // layer 1 ends on T1, so layer 2 starts with T1: two changes in all
        assert_eq!(t, vec![0, 0, 1, 1, 1, 1, 0]);
        assert_eq!(layers[0].paths[2].role, Role::SparseInfill);
        let mut s = Settings::default();
        s.process.adv.purge_to_infill = true;
        s.process.adv.purge_volume = 0.5;
        let r = account(&layers, &s);
        assert_eq!(r.changes, 2);
        assert!((r.flushed_into_infill - 0.5).abs() < 1e-9, "{:?}", r);
        // the second change (to T0) is followed by a wall: no infill takes its flush
        assert!((r.unflushed - 0.5).abs() < 1e-9);
    }
}
