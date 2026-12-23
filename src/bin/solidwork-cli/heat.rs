//! Reproduce a saved heat study without starting the GUI.
use super::{input, runtime, usage, Fail, Opts};
use freo::model::{features::ModelData, fileio::write_atomic, regen, sim::StudyKind};
use freo::sim::run::{run_with_bodies, SimInput};
use serde_json::{json, Value};
use std::fmt::Write;

pub(super) fn run(args: &[String], opts: &Opts) -> Result<(Value, String, u8), Fail> {
    let path = args.first().ok_or_else(|| usage("heat <teil.swprt> [study=ID] [fidelity=0..1] [-o knoten.csv]"))?;
    if !freo::filetypes::is_part(path) || opts.imperial || opts.material.is_some() || opts.density.is_some() || opts.format.is_some() || opts.export.is_some() {
        return Err(usage("heat benötigt eine Teildatei und verwendet die Kennwerte der Studie in metrischen Einheiten."));
    }
    if opts.out.as_ref().is_some_and(|p| !p.to_ascii_lowercase().ends_with(".csv")) {
        return Err(usage("Die Ausgabedatei muss auf .csv enden."));
    }
    let mut id = None;
    let mut fidelity = None;
    for arg in &args[1..] {
        match arg.split_once('=') {
            Some(("study", v)) if id.is_none() => id = Some(v.parse::<u64>().map_err(|_| input("Ungültige Studien-ID."))?),
            Some(("fidelity", v)) if fidelity.is_none() => fidelity = Some(v.parse::<f32>().map_err(|_| input("Ungültige Netzauflösung."))?),
            _ => return Err(usage(format!("Unbekanntes oder doppeltes Argument: {arg}"))),
        }
    }
    let bytes = std::fs::read(path).map_err(|e| input(format!("{path}: {e}")))?;
    let digest = ring::digest::digest(&ring::digest::SHA256, &bytes);
    let sha256 = digest.as_ref().iter().map(|b| format!("{b:02x}")).collect::<String>();
    let part: ModelData = serde_json::from_slice(&bytes).map_err(|e| input(format!("{path}: {e}")))?;
    let study = match id {
        None => part.sims.get(part.sim_active).ok_or_else(|| input("Keine aktive Studie."))?,
        Some(id) => {
            let mut matching = part.sims.iter().filter(|s| s.id == id);
            let one = matching.next().ok_or_else(|| input("Studien-ID nicht gefunden."))?;
            if matching.next().is_some() {
                return Err(input("Mehrdeutige Studien-ID."));
            }
            one
        }
    };
    if !matches!(study.kind, StudyKind::TransientThermal | StudyKind::LayeredThermal) {
        return Err(input("Eine instationäre Wärme- oder Schichtstudie auswählen."));
    }
    let model = regen::run(&regen::anchor_references(&part).0);
    if !model.errors.is_empty() || !model.param_errors.is_empty() {
        return Err(input(format!("Fehler bei der Regenerierung: {:?} {:?}", model.errors, model.param_errors)));
    }
    let fidelity = fidelity.unwrap_or(0.35);
    let layered = study.kind == StudyKind::LayeredThermal;
    let bodies = layered.then(|| freo::sim::layers::Bodies::capture(&model)).transpose().map_err(input)?;
    let out = run_with_bodies(&SimInput { topo: model.topo, study: study.clone(), fidelity }, bodies.as_ref()).map_err(runtime)?;
    if let Some(csv) = &opts.out {
        let mut data = out.table.0.join(";");
        data.push('\n');
        for row in &out.table.1 {
            for (i, value) in row.iter().enumerate() {
                if i > 0 {
                    data.push(';');
                }
                write!(data, "{value}").unwrap();
            }
            data.push('\n');
        }
        write_atomic(csv, data).map_err(|e| runtime(format!("{csv}: {e}")))?;
    }
    let mut report = json!({
        "schema": 1, "input_sha256": sha256, "study": study, "fidelity": fidelity,
        "solver": if layered { "Q2-layered-steady-v1" } else { "Q2-backward-euler-v1" }, "solidwork": env!("CARGO_PKG_VERSION"), "architecture": std::env::consts::ARCH,
        "precision": "f64", "status": "converged", "experimental_validation": false,
        "warnings": out.warnings, "csv": opts.out, "seconds": out.seconds,
    });
    if layered {
        report["layers"] = json!(out.layer_report.as_ref().ok_or_else(|| runtime("Schichtbericht fehlt."))?);
    } else {
        report["history"] = json!(out.thermal_history.as_ref().ok_or_else(|| runtime("Zeitverlauf fehlt."))?);
    }
    let mut text = format!("{} · {}\n", part.name, study.name);
    for (name, value) in &out.summary {
        writeln!(text, "{name}  {value}").unwrap();
    }
    for warning in &out.warnings {
        writeln!(text, "Hinweis  {warning}").unwrap();
    }
    Ok((report, text, 0))
}
