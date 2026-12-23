//! SolidWork headless command line: engineering calculations, component generators, file
//! conversion, validation, mass properties and scripted workflows, with machine-readable
//! output for CI pipelines.
//!
//! Exit codes: 0 success, 1 runtime failure, 2 usage error, 3 invalid input,
//! 4 validation found problems.

#[path = "solidwork-cli/heat.rs"]
mod heat;

use freo::eng::{self, Args};
use freo::mcp::Session;
use serde_json::{json, Map, Value};
use std::process::ExitCode;

const USAGE: &str = "solidwork-cli [--json] [--imperial] <Befehl> …

Befehle:
  calc --list                              verfügbare Berechnungen
  calc <name> key=wert …                   Berechnung (Werte mit Einheit erlaubt: d=\"1/2 in\")
  generate <art> key=wert … -o teil.swprt  Bauteil erzeugen; Arten: spur-gear, helical-gear,
                                           internal-gear, rack, compression-spring, ball-bearing,
                                           sprocket (pitch, roller, teeth, width),
                                           shaft (sections=20x30,30x40),
                                           planetary (zs, zp, planets, module → .swasm)
           [--export datei.step|stl|3mf|obj|gltf]
  rebuild <teil.swprt> [NAME=wert …] [-o ziel]  Generatorteil mit neuen Parametern neu erzeugen
  info <datei>                             Modellinformationen
  massprops <datei> [--density g/cm3]      Volumen, Masse, Schwerpunkt, Trägheit
  heat <teil.swprt> [study=ID] [fidelity=0..1] [-o knoten.csv]
                                           Wärmeverlauf oder Schichtwärme, --json für Details
  validate <datei>                         Regenerationsfehler und offene Kanten (Exit 4 bei Fehlern)
  convert <ein> <aus> [--format fmt]       z. B. teil.swprt → teil.step, teil.step → teil.stl
  run <skript.json>                        Arbeitsablauf: [{\"tool\": name, \"args\": {…}} | {\"calc\": name, \"inputs\": {…}}]
  mesh-check <netz.stl> [-o repariert.stl] Netzanalyse (Löcher, Kanten, Orientierung, Durchdringungen,
                                           dünne Wände < 0,4 mm); mit -o reparieren (Exit 4 bei Fehlern)
  resin <netz.stl> -o druck.sl1|ordner [layer=0.05 exposure=6 bottom_exposure=30 bottom_layers=4]
                                           MSLA-Belichtungsmasken (experimentell, nicht an Hardware
                                           validiert); .sl1 = Prusa-SL1-Archiv, sonst PNG-Stapel
  materials [suche]                        Werkstoffdatenbank (mit Quellen)
  materials --import datei.json            eigene Werkstoffe hinzufügen (Feld source ist Pflicht)
  tools                                    Werkzeugnamen für Skripte
  project init NAME                        Projekt mit Tresor im aktuellen Ordner anlegen
  project add DATEI…                       Dateien aufnehmen (Revision 1, schreibgeschützt)
  project checkout|checkin|undo DATEI      Auschecken / Einchecken (-m Kommentar, --keep) / verwerfen
  project status | history DATEI           Zustand aller Dateien / Revisionen einer Datei
  project restore DATEI REV                Revision in die ausgecheckte Datei zurückholen
  project release|revise DATEI             Freigeben / wieder in Arbeit nehmen
  project verify                           alle Revisionen gegen ihre Prüfsumme prüfen
                                           (--user NAME, sonst $SOLIDWORK_USER bzw. Login;
                                            --project ORDNER, sonst der nächste darüber)

massprops akzeptiert --material NAME statt --density.";

struct Fail(u8, String);

fn usage(s: impl Into<String>) -> Fail {
    Fail(2, s.into())
}
fn input(s: impl Into<String>) -> Fail {
    Fail(3, s.into())
}
fn runtime(s: impl Into<String>) -> Fail {
    Fail(1, s.into())
}

struct Opts {
    json: bool,
    imperial: bool,
    out: Option<String>,
    export: Option<String>,
    format: Option<String>,
    density: Option<String>,
    material: Option<String>,
    import: Option<String>,
    user: Option<String>,
    project: Option<String>,
    message: String,
    keep: bool,
    rest: Vec<String>,
}

fn opts(args: Vec<String>) -> Result<Opts, Fail> {
    let mut o = Opts { json: false, imperial: false, out: None, export: None, format: None, density: None, material: None, import: None, user: None, project: None, message: String::new(), keep: false, rest: vec![] };
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        let mut val = |n: &str| it.next().ok_or_else(|| usage(format!("{n} braucht einen Wert.")));
        match a.as_str() {
            "--json" => o.json = true,
            "--imperial" => o.imperial = true,
            "-o" | "--output" => o.out = Some(val("-o")?),
            "--export" => o.export = Some(val("--export")?),
            "--format" => o.format = Some(val("--format")?),
            "--density" => o.density = Some(val("--density")?),
            "--material" => o.material = Some(val("--material")?),
            "--import" => o.import = Some(val("--import")?),
            "--user" => o.user = Some(val("--user")?),
            "--project" => o.project = Some(val("--project")?),
            "-m" | "--message" => o.message = val("-m")?,
            "--keep" => o.keep = true,
            "-h" | "--help" => return Err(Fail(0, USAGE.into())),
            _ => o.rest.push(a),
        }
    }
    Ok(o)
}

fn call(s: &mut Session, tool: &str, args: Value) -> Result<Value, Fail> {
    let map = args.as_object().cloned().unwrap_or_default();
    s.call(tool, &map).map(|o| o.value).map_err(|e| runtime(format!("{tool}: {e}")))
}

fn open(s: &mut Session, path: &str) -> Result<Value, Fail> {
    if !std::path::Path::new(path).exists() {
        return Err(input(format!("{path}: Datei nicht gefunden.")));
    }
    call(s, "open_model", json!({ "path": path })).map_err(|Fail(_, m)| input(m))
}

fn save_and_export(s: &mut Session, o: &Opts) -> Result<Value, Fail> {
    let mut out = Map::new();
    if let Some(p) = &o.out {
        out.insert("saved".into(), call(s, "save_model", json!({ "path": p }))?);
    }
    if let Some(p) = &o.export {
        let mut a = json!({ "path": p });
        if let Some(f) = &o.format {
            a["format"] = json!(f);
        }
        out.insert("exported".into(), call(s, "export_model", a)?);
    }
    out.insert("model".into(), call(s, "get_model_info", json!({}))?);
    Ok(Value::Object(out))
}

fn stl_binary(m: &freo::slicer::mesh::Mesh) -> Vec<u8> {
    let mut b = vec![0u8; 80];
    b.extend_from_slice(&(m.t.len() as u32).to_le_bytes());
    for i in 0..m.t.len() {
        let t = m.tri(i);
        let n = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero();
        for p in [n, t[0], t[1], t[2]] {
            for c in [p.x, p.y, p.z] {
                b.extend_from_slice(&(c as f32).to_le_bytes());
            }
        }
        b.extend_from_slice(&[0, 0]);
    }
    b
}

fn run(o: Opts) -> Result<(Value, String, u8), Fail> {
    let mut rest = o.rest.clone().into_iter();
    let cmd = rest.next().ok_or_else(|| usage(USAGE))?;
    let rest: Vec<String> = rest.collect();
    let mut s = Session::new();
    match cmd.as_str() {
        "heat" => heat::run(&rest, &o),
        "calc" => {
            let name = rest.first().ok_or_else(|| usage("calc <name> key=wert …"))?;
            if name == "--list" || name == "list" {
                let v: Vec<Value> = eng::CALCULATIONS.iter().map(|(n, d)| json!({ "name": n, "description": d })).collect();
                let t = eng::CALCULATIONS.iter().map(|(n, d)| format!("{n:<20} {d}")).collect::<Vec<_>>().join("\n");
                return Ok((json!(v), t, 0));
            }
            let a = Args::parse(rest[1..].iter().map(String::as_str)).map_err(usage)?;
            let r = eng::run(name, &a).map_err(input)?;
            Ok((r.to_json(o.imperial), r.to_text(o.imperial), 0))
        }
        "generate" => {
            let kind = rest.first().ok_or_else(|| usage("generate <art> key=wert …"))?;
            let a = Args::parse(rest[1..].iter().map(String::as_str)).map_err(usage)?;
            if kind == "planetary" {
                let int = |k: &str, d: i64| -> Result<u32, Fail> { u32::try_from(a.int(k).map_err(input)?.unwrap_or(d)).map_err(|_| input(format!("{k} muss positiv sein."))) };
                let m = a.or("module", "mm", 1.0).map_err(input)?;
                let spec = eng::planetary::PlanetarySpec {
                    module: m,
                    sun: int("zs", 0)?,
                    planet: int("zp", 0)?,
                    planets: int("planets", 3)?,
                    pressure_angle: a.or("pressure_angle", "deg", 20.0).map_err(input)?,
                    width: a.or("width", "mm", 8.0 * m).map_err(input)?,
                    sun_bore: a.or("sun_bore", "mm", 0.0).map_err(input)?,
                    planet_bore: a.or("planet_bore", "mm", 0.0).map_err(input)?,
                    backlash: a.or("backlash", "mm", 0.0).map_err(input)?,
                };
                let asm = eng::planetary::assembly(&spec).map_err(input)?;
                let out = o.out.clone().ok_or_else(|| usage("generate planetary braucht -o getriebe.swasm"))?;
                let text = serde_json::to_string_pretty(&asm).map_err(|e| runtime(e.to_string()))?;
                freo::model::fileio::write_atomic(&out, text).map_err(|e| runtime(format!("{out}: {e}")))?;
                return Ok((json!({ "saved": out, "components": asm.components.len(), "ratio": 1.0 + spec.ring() as f64 / spec.sun as f64 }), format!("Planetengetriebe mit {} Komponenten nach {out} geschrieben (i = {:.4}).", asm.components.len(), 1.0 + spec.ring() as f64 / spec.sun as f64), 0));
            }
            let spec = eng::generators::spec_from_args(kind, &a).map_err(input)?;
            let data = eng::generators::generate(&spec).map_err(input)?;
            s.load(data, None);
            if !s.result().errors.is_empty() {
                return Err(runtime(format!("Regeneration fehlgeschlagen: {:?}", s.result().errors)));
            }
            if o.out.is_none() && o.export.is_none() {
                return Err(usage("generate braucht -o teil.swprt oder --export datei."));
            }
            let v = save_and_export(&mut s, &o)?;
            let mut t = format!("{} erzeugt.\n", spec.label());
            if let Some(k) = eng::generators::spring_rate(&spec) {
                t += &format!("Federrate (EN 13906-1, n = Windungen − 2, Federstahl): {k:.4} N/mm\n");
            }
            t += &format!("Volumen {:.3} mm³", freo::kernel::csg::signed_volume(&s.result().polys));
            Ok((v, t, 0))
        }
        "mesh-check" => {
            let file = rest.first().ok_or_else(|| usage("mesh-check <netz.stl> [-o repariert.stl]"))?;
            let bytes = std::fs::read(file).map_err(|e| input(format!("{file}: {e}")))?;
            let m = freo::slicer::mesh::Mesh::from_stl(&bytes).map_err(input)?;
            let tol = 1e-5 * (m.bbox().1 - m.bbox().0).length().max(1.0);
            let a = freo::slicer::meshfix::analyze(&m, tol);
            let th = freo::slicer::meshfix::thickness(&m, 0.4);
            let mut v = json!({
                "triangles": a.triangles, "vertices": a.vertices, "components": a.components, "holes": a.holes,
                "boundary_edges": a.boundary_edges, "nonmanifold_edges": a.nonmanifold_edges, "flipped_edges": a.flipped_edges,
                "degenerate": a.degenerate, "duplicate": a.duplicate, "self_intersections": a.self_intersections,
                "volume_mm3": a.volume, "printable": a.printable(), "thin_area_mm2": th.thin_area, "min_wall_mm": th.min,
            });
            let mut t = format!("{}\nWände dünner als 0,4 mm: {:.1} mm² (dünnste {:.2} mm)", a.summary(), th.thin_area, th.min);
            let mut code = if a.printable() && a.self_intersections == 0 { 0 } else { 4 };
            if let Some(out) = &o.out {
                let (fixed, r) = freo::slicer::meshfix::repair(&m, tol);
                std::fs::write(out, stl_binary(&fixed)).map_err(|e| runtime(format!("{out}: {e}")))?;
                t += &format!("\nRepariert: {} Punkte verschweißt, {} entartete und {} doppelte Dreiecke entfernt, {} gedreht, {} Teile umgekehrt, {} Löcher gefüllt.\n{}\nGeschrieben: {out}", r.welded, r.removed_degenerate, r.removed_duplicate, r.flipped, r.inverted_components, r.holes_filled, r.after.summary());
                v["repaired"] = json!({ "path": out, "holes_filled": r.holes_filled, "flipped": r.flipped, "printable": r.after.printable(), "self_intersections": r.after.self_intersections });
                code = if r.after.printable() && r.after.self_intersections == 0 { 0 } else { 4 };
            }
            Ok((v, t, code))
        }
        "resin" => {
            use freo::slicer::resin;
            let file = rest.first().ok_or_else(|| usage("resin <netz.stl> -o druck.sl1"))?;
            let out = o.out.clone().ok_or_else(|| usage("resin braucht -o druck.sl1 oder -o ordner"))?;
            let a = Args::parse(rest[1..].iter().map(String::as_str)).map_err(usage)?;
            let mut s = resin::ResinSettings::default();
            s.layer_h = a.or("layer", "mm", s.layer_h).map_err(input)?;
            s.exposure = a.or("exposure", "s", s.exposure).map_err(input)?;
            s.bottom_exposure = a.or("bottom_exposure", "s", s.bottom_exposure).map_err(input)?;
            s.bottom_layers = a.int("bottom_layers").map_err(input)?.map(|v| v.max(0) as u32).unwrap_or(s.bottom_layers);
            let bytes = std::fs::read(file).map_err(|e| input(format!("{file}: {e}")))?;
            let m = freo::slicer::mesh::Mesh::from_stl(&bytes).map_err(input)?;
            let (lo, hi) = m.bbox();
            let [aw, ah] = s.area_mm();
            let m = m.translated(glam::DVec3::new(aw / 2.0 - (lo.x + hi.x) / 2.0, ah / 2.0 - (lo.y + hi.y) / 2.0, -lo.z));
            let job = resin::slice_job(&m, &s).map_err(input)?;
            let name = std::path::Path::new(file).file_stem().and_then(|x| x.to_str()).unwrap_or("job").to_string();
            if out.to_lowercase().ends_with(".sl1") {
                let z = resin::write_sl1(&job, &s, &name).map_err(runtime)?;
                freo::model::fileio::write_atomic(&out, z).map_err(|e| runtime(format!("{out}: {e}")))?;
            } else {
                freo::slicer::backend::check(freo::slicer::backend::Technology::Msla, freo::slicer::backend::Output::PngStack).map_err(runtime)?;
                std::fs::create_dir_all(&out).map_err(|e| runtime(format!("{out}: {e}")))?;
                for (i, mk) in resin::masks(&job, &s).iter().enumerate() {
                    let mut img = image::GrayImage::new(mk.w, mk.h);
                    for (k, p) in mk.px.iter().enumerate() {
                        img.put_pixel(k as u32 % mk.w, mk.h - 1 - k as u32 / mk.w, image::Luma([*p]));
                    }
                    img.save(std::path::Path::new(&out).join(format!("{i:05}.png"))).map_err(|e| runtime(e.to_string()))?;
                }
                let desc = json!({ "pixels": s.px, "pitch_mm": s.pitch, "layer_height_mm": s.layer_h, "layers": job.layers.len(), "exposure_s": s.exposure, "bottom_exposure_s": s.bottom_exposure, "bottom_layers": s.bottom_layers });
                std::fs::write(std::path::Path::new(&out).join("job.json"), serde_json::to_string_pretty(&desc).unwrap()).map_err(|e| runtime(e.to_string()))?;
            }
            let issues: Vec<String> = job.issues.iter().map(|i| match i {
                resin::Issue::Island { layer, area, .. } => format!("Insel in Schicht {layer} ({area:.1} mm²) – braucht Stützen"),
                resin::Issue::SuctionCup { from, to, .. } => format!("Saugnapf Schicht {from}–{to} – Entlüftungsloch vorsehen"),
                resin::Issue::TrappedResin { from, to, .. } => format!("Eingeschlossenes Harz Schicht {from}–{to} – Ablaufloch vorsehen"),
            }).collect();
            let t = format!("{} Schichten, {:.2} ml Harz, ca. {:.0} min, größter Querschnitt {:.0} mm² (Schicht {}).\n{}\nGeschrieben: {out} (experimentell, nicht an Hardware validiert)", job.layers.len(), job.volume_ml, job.time_s / 60.0, job.max_area.0, job.max_area.1, if issues.is_empty() { "Keine Inseln, Saugnäpfe oder Harzeinschlüsse.".to_string() } else { issues.join("\n") });
            Ok((json!({ "layers": job.layers.len(), "volume_ml": job.volume_ml, "time_s": job.time_s, "issues": issues, "output": out }), t, 0))
        }
        "rebuild" => {
            let file = rest.first().ok_or_else(|| usage("rebuild <teil.swprt> [NAME=wert …]"))?;
            open(&mut s, file)?;
            let a = Args::parse(rest[1..].iter().map(String::as_str)).map_err(usage)?;
            let mut data = s.data().clone();
            for (k, v) in &a.0 {
                let p = data.parameters.iter_mut().find(|p| p.name.eq_ignore_ascii_case(k)).ok_or_else(|| input(format!("Parameter {k} gibt es im Teil nicht.")))?;
                p.expr = v.clone();
            }
            let data = eng::generators::rebuild(&data).map_err(input)?;
            s.load(data, Some(file.into()));
            if !s.result().errors.is_empty() {
                return Err(runtime(format!("Regeneration fehlgeschlagen: {:?}", s.result().errors)));
            }
            let o2 = Opts { out: Some(o.out.clone().unwrap_or_else(|| file.clone())), ..o };
            let v = save_and_export(&mut s, &o2)?;
            Ok((v, format!("{file} neu erzeugt."), 0))
        }
        "info" => {
            let file = rest.first().ok_or_else(|| usage("info <datei>"))?;
            open(&mut s, file)?;
            let v = call(&mut s, "get_model_info", json!({}))?;
            Ok((v.clone(), serde_json::to_string_pretty(&v).unwrap_or_default(), 0))
        }
        "massprops" => {
            let file = rest.first().ok_or_else(|| usage("massprops <datei>"))?;
            open(&mut s, file)?;
            let mut a = json!({});
            if let Some(d) = &o.density {
                a["density_g_cm3"] = json!(freo::eng::units::parse_in(d, "g/cm3").map_err(input)?);
            }
            if let Some(name) = &o.material {
                let (all, _) = eng::materials::all();
                let hits = eng::materials::search(&all, name);
                let m = all.iter().find(|m| m.name.eq_ignore_ascii_case(name)).or_else(|| if hits.len() == 1 { Some(hits[0]) } else { None }).ok_or_else(|| input(format!("Werkstoff {name:?} nicht eindeutig gefunden ({} Treffer).", hits.len())))?;
                a["density_g_cm3"] = json!(m.density / 1000.0);
            }
            let v = call(&mut s, "mass_properties", a)?;
            Ok((v.clone(), serde_json::to_string_pretty(&v).unwrap_or_default(), 0))
        }
        "validate" => {
            let file = rest.first().ok_or_else(|| usage("validate <datei>"))?;
            open(&mut s, file)?;
            let r = s.result();
            let open_edges = freo::model::flex::open_edges(&r.polys);
            let vol = freo::kernel::csg::signed_volume(&r.polys);
            let mut problems: Vec<String> = r.errors.iter().map(|(id, e)| format!("Feature {id}: {e}")).collect();
            problems.extend(r.param_errors.iter().cloned());
            if r.polys.is_empty() {
                problems.push("Kein Volumenkörper.".into());
            }
            if open_edges > 0 {
                problems.push(format!("{open_edges} offene Kanten: der Körper ist nicht geschlossen."));
            }
            if vol < 0.0 {
                problems.push("Negatives Volumen: Flächen sind falsch orientiert.".into());
            }
            let ok = problems.is_empty();
            let v = json!({ "file": file, "valid": ok, "problems": problems, "open_edges": open_edges, "volume_mm3": vol, "polygons": r.polys.len() });
            let t = if ok { format!("{file}: gültig ({} Polygone, {vol:.3} mm³)", r.polys.len()) } else { format!("{file}: {} Problem(e)\n  {}", problems.len(), problems.join("\n  ")) };
            Ok((v, t, if ok { 0 } else { 4 }))
        }
        "convert" => {
            let (src, dst) = match rest.as_slice() {
                [a, b, ..] => (a, b),
                _ => return Err(usage("convert <ein> <aus>")),
            };
            open(&mut s, src)?;
            let lower = dst.to_lowercase();
            let v = if freo::filetypes::is_part(&lower) || lower.ends_with(".json") {
                call(&mut s, "save_model", json!({ "path": dst }))?
            } else {
                let mut a = json!({ "path": dst });
                if let Some(f) = &o.format {
                    a["format"] = json!(f);
                }
                call(&mut s, "export_model", a)?
            };
            Ok((v, format!("{src} → {dst}"), 0))
        }
        "run" => {
            let file = rest.first().ok_or_else(|| usage("run <skript.json>"))?;
            let text = std::fs::read_to_string(file).map_err(|e| input(format!("{file}: {e}")))?;
            let steps: Vec<Value> = serde_json::from_str(&text).map_err(|e| input(format!("{file}: kein gültiges JSON-Array: {e}")))?;
            let mut results = Vec::new();
            for (i, st) in steps.iter().enumerate() {
                let r = if let Some(t) = st.get("tool").and_then(Value::as_str) {
                    call(&mut s, t, st.get("args").cloned().unwrap_or(json!({})))
                } else if let Some(c) = st.get("calc").and_then(Value::as_str) {
                    let inputs = st.get("inputs").and_then(Value::as_object).cloned().unwrap_or_default();
                    eng::run(c, &Args::from_json(&inputs)).map(|r| r.to_json(o.imperial)).map_err(input)
                } else {
                    Err(input(format!("Schritt {}: \"tool\" oder \"calc\" fehlt.", i + 1)))
                };
                match r {
                    Ok(v) => results.push(json!({ "step": i + 1, "ok": true, "result": v })),
                    Err(Fail(code, m)) => {
                        results.push(json!({ "step": i + 1, "ok": false, "error": m }));
                        let v = json!({ "completed": i, "steps": results });
                        return Ok((v, format!("Schritt {} fehlgeschlagen: {m}", i + 1), code.max(1)));
                    }
                }
            }
            let n = results.len();
            Ok((json!({ "completed": n, "steps": results }), format!("{n} Schritte ausgeführt."), 0))
        }
        "materials" => {
            if let Some(f) = &o.import {
                let text = std::fs::read_to_string(f).map_err(|e| input(format!("{f}: {e}")))?;
                let recs = eng::materials::parse_user(&text).map_err(input)?;
                let n = eng::materials::import_user(recs).map_err(runtime)?;
                return Ok((json!({ "imported": n }), format!("{n} Werkstoff(e) importiert."), 0));
            }
            let (all, err) = eng::materials::all();
            let q = rest.first().map(String::as_str).unwrap_or("");
            let hits = eng::materials::search(&all, q);
            let v = serde_json::to_value(&hits).unwrap_or_default();
            let mut t = hits.iter().map(|m| format!("{:<38} {:>7} kg/m³  Re {:>6}  Quelle: {}", m.name, m.density, m.yield_strength.map_or("–".into(), |x| format!("{x}")), m.source)).collect::<Vec<_>>().join("\n");
            if let Some(e) = err {
                t += &format!("\nWarnung: {e}");
            }
            Ok((v, t, 0))
        }
        "project" => project(&o, &rest),
        "tools" => {
            let names: Vec<Value> = freo::mcp::tool_list().into_iter().map(|t| t["name"].clone()).collect();
            let t = names.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n");
            Ok((json!(names), t, 0))
        }
        other => Err(usage(format!("Unbekannter Befehl {other:?}.\n\n{USAGE}"))),
    }
}

fn project(o: &Opts, rest: &[String]) -> Result<(Value, String, u8), Fail> {
    use freo::pdm::{current_user, Project};
    use std::path::PathBuf;
    let sub = rest.first().ok_or_else(|| usage("project <init|add|checkout|checkin|undo|status|history|restore|release|revise|verify> …"))?;
    let user = o.user.clone().unwrap_or_else(current_user);
    let here = match &o.project {
        Some(p) => PathBuf::from(p),
        None => std::env::current_dir().map_err(|e| runtime(e.to_string()))?,
    };
    let file = |i: usize| rest.get(i).map(PathBuf::from).ok_or_else(|| usage(format!("project {sub} braucht eine Datei.")));
    if sub == "init" {
        let name = rest.get(1).ok_or_else(|| usage("project init NAME"))?;
        let p = Project::init(&here, name).map_err(input)?;
        return Ok((json!({ "root": p.root }), format!("Projekt {name} in {} angelegt.", p.root.display()), 0));
    }
    let p = Project::find(&here).map_err(input)?;
    let done = |v: Value, t: String| Ok((v, t, 0));
    match sub.as_str() {
        "add" => {
            if rest.len() < 2 {
                return Err(usage("project add DATEI…"));
            }
            let files: Vec<PathBuf> = rest[1..].iter().map(PathBuf::from).collect();
            let names = p.add(&files, &user, &o.message).map_err(input)?;
            done(json!({ "added": names }), format!("{} Datei(en) aufgenommen.", names.len()))
        }
        "checkout" => {
            let item = p.check_out(&file(1)?, &user).map_err(input)?;
            done(json!({ "item": item, "user": user }), format!("{item} für {user} ausgecheckt."))
        }
        "checkin" => {
            let f = file(1)?;
            let n = p.check_in(&f, &user, &o.message, o.keep).map_err(input)?;
            done(json!({ "revision": n }), format!("Eingecheckt als Revision {n}{}.", if o.keep { " (bleibt ausgecheckt)" } else { "" }))
        }
        "undo" => {
            p.undo_check_out(&file(1)?, &user).map_err(input)?;
            done(json!({ "undone": true }), "Auschecken verworfen, Datei auf letzter Revision.".into())
        }
        "status" => {
            let st = p.status().map_err(runtime)?;
            let t = st
                .iter()
                .map(|s| format!("{:<40} Rev. {:<3} {:<12} {}{}", s.path, s.revision, s.state.name(), if s.missing { "fehlt " } else if s.modified { "geändert " } else { "" }, s.locked_by.as_ref().map(|u| format!("ausgecheckt: {u}")).unwrap_or_default()))
                .collect::<Vec<_>>()
                .join("\n");
            done(serde_json::to_value(&st).unwrap_or_default(), if t.is_empty() { "Das Projekt enthält noch keine Dateien.".into() } else { t })
        }
        "history" => {
            let h = p.history(&file(1)?).map_err(input)?;
            let t = h.iter().map(|r| format!("Rev. {:<3} {:<12} {:>9} B  {}{}", r.n, r.user, r.size, r.comment, if r.released { "  [freigegeben]" } else { "" })).collect::<Vec<_>>().join("\n");
            done(serde_json::to_value(&h).unwrap_or_default(), t)
        }
        "restore" => {
            let n: u32 = rest.get(2).and_then(|s| s.parse().ok()).ok_or_else(|| usage("project restore DATEI REV"))?;
            p.restore(&file(1)?, n, &user).map_err(input)?;
            done(json!({ "restored": n }), format!("Revision {n} in die Arbeitsdatei geschrieben; einchecken macht sie zur neuesten."))
        }
        "release" => {
            let n = p.release(&file(1)?, &user).map_err(input)?;
            done(json!({ "released": n }), format!("Revision {n} freigegeben."))
        }
        "revise" => {
            p.revise(&file(1)?).map_err(input)?;
            done(json!({ "state": "InWork" }), "Wieder in Arbeit.".into())
        }
        "verify" => {
            let bad = p.verify().map_err(runtime)?;
            if bad.is_empty() {
                done(json!({ "damaged": [] }), "Alle Revisionen sind unversehrt.".into())
            } else {
                Ok((json!({ "damaged": bad }), format!("Beschädigt: {}", bad.join(", ")), 4))
            }
        }
        other => Err(usage(format!("Unbekannter Projektbefehl {other:?}."))),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let json_mode = args.iter().any(|a| a == "--json");
    let res = opts(args).and_then(run);
    match res {
        Ok((v, text, code)) => {
            if json_mode {
                println!("{}", serde_json::to_string_pretty(&json!({ "ok": code == 0, "result": v })).unwrap_or_default());
            } else {
                println!("{text}");
            }
            ExitCode::from(code)
        }
        Err(Fail(0, text)) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Err(Fail(code, msg)) => {
            if json_mode {
                println!("{}", json!({ "ok": false, "exit_code": code, "error": msg }));
            } else {
                eprintln!("solidwork-cli: {msg}");
            }
            ExitCode::from(code)
        }
    }
}
