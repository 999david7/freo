//! 2D-Konstruktion: running any engine command from the ribbon, the generic command dialog for
//! commands that take settings instead of picks (AutoCAD's dialog commands), and the searchable
//! browser of all commands ("Alle Befehle").

use super::catalog::{self, Grp};
use super::*;
use crate::app::dlgkit::{self, lbl, lbl_bold, lbl_dim};
use crate::app::ribbon::{group, group_drop, group_menu, large, menu_item, small, stack};
use crate::draft::engine::cmd::{command_specs, find_command};
use eframe::egui::{self, vec2, Pos2};
use serde_json::{json, Value};

/// The generic dialog of a command that takes settings (`UNITS`, `DIMSTYLE`, `LIMITS` …).
#[derive(Clone, Debug)]
pub struct CmdDlg {
    pub id: String,
    /// (parameter, value as typed, required)
    pub fields: Vec<(String, String, bool)>,
    /// The parameter description the engine gives.
    pub doc: String,
    /// The last answer of the engine, pretty-printed.
    pub result: Option<String>,
}

/// Commands whose answer to empty parameters is a plain reading of the current settings: their
/// dialog opens filled in with it.
const READS_WITH_EMPTY: &[&str] = &[
    "units",
    "linetype",
    "dsettings",
    "options",
    "pagesetup",
    "ddptype",
    "mlstyle",
    "tablestyle",
    "mleaderstyle",
    "stylesmanager",
    "plotstyle",
    "drawingrecovery",
    "aliasedit",
    "constraintsettings",
    "parameters",
    "xref",
];

/// Commands that take a file: (id, file types, save dialog).
const FILE_CMDS: &[(&str, &[&str], bool)] = &[
    ("import", &["dxf", "dwg", "svg"], false),
    ("pdfimport", &["pdf"], false),
    ("imageattach", &["png", "jpg", "jpeg", "bmp", "tif", "tiff"], false),
    ("xattach", &["dxf", "dwg"], false),
    ("compare", &["dxf", "dwg"], false),
    ("recover", &["dxf", "dwg"], false),
    ("appload", &["lsp"], false),
    ("script", &["scr"], false),
    ("export", &["dxf", "svg", "png", "pdf"], true),
    ("exportpdf", &["pdf"], true),
    ("publish", &["pdf"], true),
    ("pdfbook", &["pdf"], true),
    ("attout", &["txt"], true),
    ("stlout", &["stl"], true),
    ("attin", &["txt"], false),
];

/// The parameters an engine command's description names: (name, required). The description
/// reads like `{name, color?, at: [x,y]} | {…}`; the first alternative is taken.
pub fn param_keys(doc: &str) -> Vec<(String, bool)> {
    let Some(start) = doc.find('{') else { return Vec::new() };
    let mut depth = 0i32;
    let mut body = String::new();
    for c in doc[start..].chars() {
        match c {
            '{' | '[' | '(' => {
                depth += 1;
                if depth == 1 {
                    continue;
                }
            }
            '}' | ']' | ')' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            _ => {}
        }
        if depth == 1 && c == ',' {
            body.push('\u{1}');
        } else if depth >= 1 {
            body.push(c);
        }
    }
    let mut out: Vec<(String, bool)> = Vec::new();
    for piece in body.split('\u{1}') {
        let p = piece.trim();
        let key: String = p.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        if key.is_empty() || !key.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
            continue;
        }
        let rest = p[key.len()..].trim_start();
        // `a | b` inside one field names alternatives: both optional
        let required = !rest.starts_with('?') && !p.contains('|');
        if !out.iter().any(|(k, _)| *k == key) {
            out.push((key, required));
        }
    }
    out
}

/// A typed field value as JSON: numbers, booleans, arrays and objects as written, else text.
fn field_value(t: &str) -> Value {
    let t = t.trim();
    serde_json::from_str::<Value>(t).ok().filter(|v| !v.is_string()).unwrap_or_else(|| Value::String(t.to_string()))
}

fn value_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        _ => v.to_string(),
    }
}

/// Whether a command opens a window (a file choice, its settings dialog or one of the module's
/// own windows) instead of running on the command line.
pub fn needs_window(id: &str) -> bool {
    if matches!(id, "new" | "open" | "qsave" | "saveas" | "close" | "closeall" | "layer" | "parameters" | "plot" | "preview") || FILE_CMDS.iter().any(|f| f.0 == id) {
        return true;
    }
    find_command(id).is_some_and(|spec| spec.interactive.is_none() && (spec.menu.last().is_some_and(|m| m.ends_with("...")) || param_keys(spec.params).iter().any(|(_, r)| *r)))
}

/// The text shown for a command: its German label, else the engine's.
pub fn cmd_label(id: &str) -> String {
    catalog::label(id).map(str::to_string).or_else(|| find_command(id).map(|c| c.label.to_string())).unwrap_or_else(|| id.to_uppercase())
}

impl App {
    /// Run an engine command the way its ribbon button does: commands that ask for picks start
    /// on the command line, those that take a file ask for it, those that take settings open
    /// their dialog, and the rest run at once.
    pub fn d2_invoke(&mut self, id: &str) {
        match id {
            "new" => {
                let n = format!("KONSTR{:04}", (draft::title(&self.d2.s).trim_start_matches("KONSTR").parse::<u32>().unwrap_or(0) + 1).min(9999));
                return self.d2_new(&n);
            }
            "open" => return self.d2_open_dialog(),
            "qsave" => return self.d2_save(false),
            "saveas" => return self.d2_save(true),
            "close" | "closeall" => return self.d2_close(),
            "layer" => {
                self.d2.layers_open = true;
                return;
            }
            "parameters" => {
                self.d2.params_open = true;
                return;
            }
            "plot" | "preview" => {
                self.d2.plot = Some(PlotDlg::default());
                return;
            }
            "etransmit" => return self.d2_etransmit(),
            _ => {}
        }
        let Some(spec) = find_command(id) else {
            return self.d2.s.echo(format!("Unbekannter Befehl: {id}"));
        };
        if let Some((_, exts, save)) = FILE_CMDS.iter().find(|f| f.0 == id) {
            let title = cmd_label(id);
            let label = format!("{} (.{})", exts.join(", ").to_uppercase(), exts.join(", ."));
            let (mode, name) = if *save { (super::creo::PickMode::Save, format!("{}.{}", draft::title(&self.d2.s), exts[0])) } else { (super::creo::PickMode::Open, String::new()) };
            let (dir, id) = (self.work_dir.clone(), id.to_string());
            self.pick(mode, &title, &label, exts, Some(dir), &name, move |app, p| app.d2_file_cmd(&id, p));
            return;
        }
        if spec.interactive.is_some() {
            return self.d2.start(id);
        }
        if !needs_window(id) {
            // commands that work on the selection (and do not ask for one): pick first
            if spec.params.contains("handles?") && self.d2.s.selection().is_empty() {
                return self.d2.s.echo(format!("{}: zuerst die Objekte wählen, dann den Befehl erneut starten.", cmd_label(id)));
            }
            self.d2.start(id);
            self.d2.list = None;
            return;
        }
        self.d2_open_cmd_dialog(id);
    }

    /// A file command (IMPORT, XATTACH, …) with the file chosen for it.
    fn d2_file_cmd(&mut self, id: &str, p: std::path::PathBuf) {
        {
            self.d2.s.echo(format!("Befehl: {}", id.to_uppercase()));
            if let Some(v) = self.d2.run(id, json!({ "path": p.to_string_lossy() })) {
                self.d2_echo_result(&v);
                if let Some(data) = v.get("data").and_then(Value::as_str) {
                    // commands that return the file instead of writing it
                    use base64::Engine as _;
                    if let Ok(b) = base64::engine::general_purpose::STANDARD.decode(data) {
                        let _ = std::fs::write(&p, b);
                    }
                }
            }
            self.d2.list = None;
        }
    }

    /// ETRANSMIT: the drawing as DXF and every file it references (external references,
    /// images) copied into a folder the user picks, with a list of what went in and what was
    /// missing.
    fn d2_etransmit(&mut self) {
        let Some(v) = self.d2.run("etransmit", json!({})) else { return };
        let wd = self.work_dir.clone();
        self.pick(super::creo::PickMode::Folder, "eTransmit: Zielordner wählen", "Ordner", &[], Some(wd), "", move |app, dir| app.d2_etransmit_to(v, dir));
    }

    fn d2_etransmit_to(&mut self, v: Value, dir: std::path::PathBuf) {
        let title = draft::title(&self.d2.s);
        let stem = std::path::Path::new(&title).file_stem().map_or_else(|| title.clone(), |s| s.to_string_lossy().into_owned());
        let out = dir.join(format!("{stem}-eTransmit"));
        if let Err(e) = std::fs::create_dir_all(&out) {
            return self.d2.s.echo(format!("eTransmit: Ordner {} kann nicht angelegt werden: {e}", out.display()));
        }
        let dxf = out.join(format!("{stem}.dxf"));
        if self.d2.run("export", json!({ "path": dxf.to_string_lossy(), "format": "dxf" })).is_none() {
            return;
        }
        let mut report = format!("eTransmit von {title}\n\nZeichnung: {}\n", dxf.display());
        let (mut copied, mut missing) = (0, 0);
        for f in v.get("files").and_then(Value::as_array).into_iter().flatten() {
            let path = f.get("path").and_then(Value::as_str).unwrap_or("");
            let kind = if f.get("kind").and_then(Value::as_str) == Some("image") { "Bild" } else { "Referenz" };
            let src = std::path::Path::new(path);
            let copied_ok = f.get("found") == Some(&json!(true))
                && src.file_name().is_some_and(|n| std::fs::copy(src, out.join(n)).is_ok());
            if copied_ok {
                copied += 1;
                report.push_str(&format!("{kind}: {path}\n"));
            } else {
                missing += 1;
                report.push_str(&format!("{kind} FEHLT: {path}\n"));
            }
        }
        let _ = std::fs::write(out.join("Transmittal.txt"), report);
        self.d2.s.echo(format!("eTransmit: Zeichnung und {copied} Dateien nach {} kopiert{}", out.display(), if missing > 0 { format!(", {missing} fehlen") } else { String::new() }));
    }

    fn d2_open_cmd_dialog(&mut self, id: &str) {
        let Some(spec) = find_command(id) else { return };
        let mut fields: Vec<(String, String, bool)> = param_keys(spec.params).into_iter().map(|(k, r)| (k, String::new(), r)).collect();
        let mut result = None;
        if READS_WITH_EMPTY.contains(&id) {
            if let Ok(v) = self.d2.s.execute(id, &json!({})) {
                if let Some(o) = v.as_object() {
                    for (k, val) in o {
                        if val.is_object() || (val.is_array() && val.as_array().is_some_and(|a| a.iter().any(|x| x.is_object()))) {
                            continue;
                        }
                        match fields.iter_mut().find(|f| f.0 == *k) {
                            Some(f) => f.1 = value_text(val),
                            None => fields.push((k.clone(), value_text(val), false)),
                        }
                    }
                }
                result = Some(serde_json::to_string_pretty(&v).unwrap_or_default());
            }
        }
        // the selection fills `handles` / `handle`
        let sel: Vec<String> = self.d2.s.selection().iter().map(|h| h.hex()).collect();
        if !sel.is_empty() {
            for f in fields.iter_mut() {
                if f.0 == "handles" && f.1.is_empty() {
                    f.1 = serde_json::to_string(&sel).unwrap_or_default();
                } else if f.0 == "handle" && f.1.is_empty() {
                    f.1 = sel[0].clone();
                }
            }
        }
        self.d2.cmd_dlg = Some(CmdDlg { id: id.to_string(), fields, doc: spec.params.to_string(), result });
    }

    fn d2_echo_result(&mut self, v: &Value) {
        let t = match v {
            Value::Null => return,
            Value::Object(o) if o.is_empty() => return,
            Value::Object(o) => o
                .iter()
                .filter(|(k, _)| *k != "data")
                .take(6)
                .map(|(k, v)| {
                    let s = value_text(v);
                    format!("{k}: {}", if s.chars().count() > 60 { format!("{}…", s.chars().take(60).collect::<String>()) } else { s })
                })
                .collect::<Vec<_>>()
                .join(", "),
            _ => value_text(v).chars().take(200).collect(),
        };
        if !t.is_empty() {
            self.d2.s.echo(t);
        }
    }

    /// The groups of a ribbon page drawn from the catalog.
    pub(super) fn d2_catalog_groups(&mut self, ui: &mut egui::Ui, groups: &'static [Grp]) {
        for g in groups {
            self.d2_catalog_group(ui, g);
        }
    }

    pub(super) fn d2_catalog_group(&mut self, ui: &mut egui::Ui, g: &'static Grp) {
        let mut start: Option<&str> = None;
        if g.big.is_empty() && g.small.is_empty() {
            // collapsed: one button whose menu holds the group
            let first = g.more.first().map(|i| i.0).unwrap_or("");
            let on = g.more.iter().any(|(id, _)| self.d2.s.running.as_ref().is_some_and(|r| r.id == *id));
            let r = group(ui, g.title, |ui| large(ui, cmd_icon(first), &short_title(g.title), true, on));
            let r = r.on_hover_text(g.more.iter().map(|i| i.1).collect::<Vec<_>>().join(" · "));
            group_menu(ui, &format!("d2c_{}", g.title), &r, |ui| {
                for (id, label) in g.more {
                    if menu_item(ui, cmd_icon(id), label, true) {
                        start = Some(id);
                    }
                }
            });
            if let Some(id) = start {
                self.d2_invoke(id);
            }
            return;
        }
        let body = |this: &mut Self, ui: &mut egui::Ui, start: &mut Option<&'static str>| {
            for (id, label) in g.big {
                if this.d2_item(ui, id, label, true) {
                    *start = Some(id);
                }
            }
            for chunk in g.small.chunks(3) {
                stack(ui, |ui| {
                    for (id, label) in chunk {
                        if this.d2_item(ui, id, label, false) {
                            *start = Some(id);
                        }
                    }
                });
            }
        };
        if g.more.is_empty() {
            group(ui, g.title, |ui| body(self, ui, &mut start));
        } else {
            let (_, t) = group_drop(ui, g.title, |ui| body(self, ui, &mut start));
            group_menu(ui, &format!("d2c_{}", g.title), &t, |ui| {
                for (id, label) in g.more {
                    if menu_item(ui, cmd_icon(id), label, true) {
                        start = Some(id);
                    }
                }
            });
        }
        if let Some(id) = start {
            self.d2_invoke(id);
        }
    }

    fn d2_item(&mut self, ui: &mut egui::Ui, id: &str, label: &str, big: bool) -> bool {
        let on = self.d2.s.running.as_ref().is_some_and(|r| r.id == id) || self.d2.cmd_dlg.as_ref().is_some_and(|d| d.id == id);
        let r = if big { large(ui, cmd_icon(id), label, true, on) } else { small(ui, cmd_icon(id), label, true, on) };
        r.on_hover_text(cmd_tip(id, label)).clicked()
    }

    /// "Alle Befehle": the browser of every command, as the last group of each page.
    pub(super) fn d2_all_commands_group(&mut self, ui: &mut egui::Ui) {
        group(ui, "Befehle", |ui| {
            if large(ui, Icon::Search, "Alle\nBefehle", true, self.d2.browser.is_some()).on_hover_text("Alle Befehle der 2D-Konstruktion durchsuchen und starten").clicked() {
                self.d2.browser = if self.d2.browser.is_some() { None } else { Some(String::new()) };
            }
        });
    }

    // ------------------------------------------------------------------ windows

    pub(super) fn d2_cmd_windows(&mut self, ctx: &egui::Context, at: Pos2) {
        if let Some(mut d) = self.d2.cmd_dlg.clone() {
            let mut run = false;
            let mut close = false;
            let title = format!("{} ({})", cmd_label(&d.id), d.id.to_uppercase());
            let open = dlgkit::cwin(ctx, "d2_cmd_dlg", &title, at + vec2(120.0, 70.0), 440.0, |ui| {
                dlgkit::pad(ui, 10.0, |ui| {
                    if d.fields.is_empty() {
                        lbl_dim(ui, "Dieser Befehl hat keine Einstellungen.");
                    }
                    egui::ScrollArea::vertical().id_salt("d2_cmd_fields").max_height(320.0).show(ui, |ui| {
                        egui::Grid::new("d2_cmd_grid").num_columns(2).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
                            for (k, v, req) in d.fields.iter_mut() {
                                lbl(ui, &format!("{k}{}", if *req { " *" } else { "" }));
                                ui.add(dlgkit::edit(v).desired_width(260.0));
                                ui.end_row();
                            }
                        });
                    });
                    ui.add_space(4.0);
                    egui::CollapsingHeader::new("Beschreibung der Einstellungen").id_salt("d2_cmd_doc").show(ui, |ui| {
                        lbl_dim(ui, &d.doc);
                    });
                    if let Some(r) = &d.result {
                        egui::CollapsingHeader::new("Antwort").id_salt("d2_cmd_res").default_open(true).show(ui, |ui| {
                            egui::ScrollArea::vertical().id_salt("d2_cmd_res_s").max_height(180.0).show(ui, |ui| {
                                ui.add(egui::Label::new(egui::RichText::new(r).monospace().size(11.5)).wrap());
                            });
                        });
                    }
                    lbl_dim(ui, "* erforderlich · Zahlen, true/false, [x, y] und Listen wie in JSON");
                    match super::dlgkit::footer(ui, &[], &[("Ausführen", true), ("Schließen", true)]) {
                        Some("Ausführen") => run = true,
                        Some("Schließen") => close = true,
                        _ => {}
                    }
                });
            });
            if run {
                let mut p = serde_json::Map::new();
                for (k, v, _) in &d.fields {
                    if !v.trim().is_empty() {
                        p.insert(k.clone(), field_value(v));
                    }
                }
                self.d2.s.echo(format!("Befehl: {}", d.id.to_uppercase()));
                match self.d2.s.execute(&d.id, &Value::Object(p)) {
                    Ok(v) => {
                        self.d2_echo_result(&v);
                        d.result = Some(if v.is_null() { "Ausgeführt.".into() } else { serde_json::to_string_pretty(&v).unwrap_or_default() });
                    }
                    Err(e) => {
                        self.d2.s.echo(e.to_string());
                        d.result = Some(format!("Fehler: {e}"));
                    }
                }
                self.d2.list = None;
            }
            self.d2.cmd_dlg = if open && !close { Some(d) } else { None };
        }
        if let Some(mut q) = self.d2.browser.clone() {
            let mut start = None;
            let open = dlgkit::cwin(ctx, "d2_browser", "Alle Befehle", at + vec2(60.0, 40.0), 820.0, |ui| {
                dlgkit::pad(ui, 10.0, |ui| {
                    let r = ui.add(dlgkit::edit(&mut q).hint_text("Suchen: Name, Befehl oder Menü (z. B. „Bogen“, DIMBASELINE, Bemaßung)").desired_width(f32::INFINITY));
                    if r.gained_focus() || ui.memory(|m| m.focused().is_none()) {
                        r.request_focus();
                    }
                    ui.add_space(6.0);
                    let needle = q.trim().to_lowercase();
                    let mut rows: Vec<(String, String, &'static str, String)> = command_specs()
                        .iter()
                        .filter(|c| !c.menu.is_empty() || catalog::label(c.id).is_some())
                        .map(|c| {
                            let path = if c.menu.is_empty() { String::new() } else { format!("{} ▸ {}", catalog::menu_de(c.menu[0]), c.menu[1..].join(" ▸ ").trim_end_matches("...")) };
                            let de_name = draft::de::COMMANDS.iter().find(|x| x.1 == c.id).map(|x| x.0).unwrap_or("");
                            (cmd_label(c.id), path, c.id, de_name.to_string())
                        })
                        .filter(|(l, p, id, de)| needle.is_empty() || l.to_lowercase().contains(&needle) || p.to_lowercase().contains(&needle) || id.contains(&needle) || de.to_lowercase().contains(&needle))
                        .collect();
                    rows.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
                    lbl_dim(ui, &format!("{} Befehl(e)", rows.len()));
                    egui::ScrollArea::vertical().id_salt("d2_browser_list").max_height(420.0).show(ui, |ui| {
                        egui::Grid::new("d2_browser_grid").num_columns(3).striped(true).spacing(vec2(10.0, 3.0)).show(ui, |ui| {
                            for (label, path, id, de) in &rows {
                                if ui.add(egui::Button::new(label.as_str()).frame(false)).on_hover_text(cmd_tip(id, label)).clicked() {
                                    start = Some(*id);
                                }
                                lbl_bold(ui, &if de.is_empty() { id.to_uppercase() } else { format!("{de} · {}", id.to_uppercase()) });
                                lbl_dim(ui, path);
                                ui.end_row();
                            }
                        });
                    });
                });
            });
            self.d2.browser = if open { Some(q) } else { None };
            if let Some(id) = start {
                self.d2_invoke(id);
            }
        }
    }
}

/// The label of a collapsed group's button (its title stays under it).
fn short_title(t: &str) -> String {
    let s = match t {
        "Beschriftungsskalierung" => "Maßstäbe",
        "Zeichnungsreihenfolge" => "Reihen-\nfolge",
        "Dienstprogramme" => "Messen,\nAuswahl",
        "Anwendungen" => "Anwen-\ndungen",
        "Koordinaten" => "BKS",
        "Vergleichen" => "Ver-\ngleichen",
        "Bereinigen" => "Berei-\nnigen",
        "Mittellinien" => "Mittel-\nlinien",
        "Markierung" => "Markie-\nrung",
        t => t,
    };
    format!("{s} ▾")
}

/// Tooltip of a ribbon button: label, German and English command names.
pub fn cmd_tip(id: &str, label: &str) -> String {
    let de_name = draft::de::COMMANDS.iter().find(|c| c.1 == id).map(|c| c.0).unwrap_or("");
    let menu = find_command(id).map(|c| c.menu.join(" ▸ ")).unwrap_or_default();
    let name = if de_name.is_empty() { id.to_uppercase() } else { format!("{de_name} oder {}", id.to_uppercase()) };
    let label = label.replace('\n', "");
    if menu.is_empty() { format!("{label}\n\nBefehl: {name}") } else { format!("{label}\n\nBefehl: {name}\nAutoCAD-Menü: {}", menu.trim_end_matches("...")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ribbon buttons that run at once must not fail for want of parameters.
    #[test]
    fn instant_ribbon_commands_run() {
        let mut bad = Vec::new();
        for (_, _, (id, _)) in catalog::all_items() {
            let spec = find_command(id).unwrap();
            if spec.interactive.is_some() || needs_window(id) {
                continue;
            }
            let mut s = crate::draft::new_session();
            let _ = s.execute("line", &json!({"points": [[0, 0], [10, 0]]}));
            if let Err(e) = s.cmdline(id) {
                let m = e.to_string();
                // states the button is pressed in at the wrong time, which the user reads as such
                let picks_first = spec.params.contains("handles?") && m.contains("select");
                if !picks_first && !m.contains("not available right now") && !m.contains("No isolated") && !m.contains("No previous") && !m.contains("Model Tab") {
                    bad.push(format!("{id}: {m}"));
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    #[test]
    fn reads_parameter_names() {
        assert_eq!(param_keys("{name, color?, linetype?, at: [x,y]}"), vec![("name".into(), true), ("color".into(), false), ("linetype".into(), false), ("at".into(), true)]);
        assert_eq!(param_keys("{path | data: base64, name?} → {index}"), vec![("path".into(), false), ("name".into(), false)]);
        assert!(param_keys("").is_empty());
    }
}
