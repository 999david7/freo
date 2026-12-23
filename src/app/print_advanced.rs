//! The "Erweitert" tab of the print settings (slicer::advanced), the machine capabilities in
//! the printer dialog and the diagnostics of the last slice. A child of `print3d`, so it uses
//! the same rows, sections and switches as every other tab.
//!
//! Settings are shown by level (Grundlagen, Erweitert, Experte, Experimentell). A feature the
//! printer cannot do is shown switched off with the reason (machine gate), never hidden
//! silently and never sent to the planner.

use super::*;
use crate::slicer::advanced::machine::{gate, Feature, Gate, Kinematics, MachineCaps};
use crate::slicer::advanced::settings::{Advanced, Axis, DensityField, InfillExt, ModShape, Modifier, Texture, WarpMode};

const LEVELS: [&str; 4] = ["Grundlagen", "Erweitert", "Experte", "Experimentell"];

fn level(ui: &egui::Ui) -> usize {
    ui.ctx().data_mut(|d| *d.get_persisted_mut_or_default::<usize>(egui::Id::new("pr_adv_level"))).min(3)
}

/// A switch for a feature behind a machine gate: off and explained when the printer cannot.
fn gated(ui: &mut egui::Ui, label: &str, v: &mut bool, g: &Gate) -> bool {
    match g {
        Gate::Blocked(why) => {
            let mut off = false;
            ui.add_enabled_ui(false, |ui| flag(ui, label, &mut off));
            note(ui, &format!("Nicht verfügbar: {}", why));
            if *v {
                // the planner would switch it off anyway; say so where it is set
                note(ui, "Die gespeicherte Einstellung ist an, wird aber nicht angewendet.");
            }
            false
        }
        Gate::Experimental => {
            let c = flag(ui, &format!("{} (experimentell)", label), v);
            c
        }
        Gate::Available => flag(ui, label, v),
    }
}

fn text_row(ui: &mut egui::Ui, label: &str, v: &mut String, hint: &str) -> bool {
    row(ui, label, 220.0, |ui| ui.add_sized(vec2(220.0, CTRL_H), egui::TextEdit::singleline(v).hint_text(hint)).changed())
}

impl App {
    /// The "Erweitert" settings tab.
    pub(super) fn print_advanced_tab(&mut self, ui: &mut egui::Ui) {
        let lv = if searching() { 3 } else { level(ui) };
        if !searching() {
            ui.horizontal(|ui| {
                ui.add_space(ROW_PAD);
                let mut cur = lv;
                for (k, n) in LEVELS.iter().enumerate() {
                    if ui.selectable_label(cur == k, *n).clicked() {
                        cur = k;
                    }
                }
                if cur != lv {
                    ui.ctx().data_mut(|d| d.insert_persisted(egui::Id::new("pr_adv_level"), cur));
                }
            });
            note(ui, "Alles hier ist standardmäßig aus; ausgeschaltet schneidet SolidWork genau wie ohne diesen Bereich. Experimentelle Funktionen sind am Drucker nicht erprobt – erst an einem Probekörper testen.");
        }
        let p = self.print.settings.printer.clone();
        let nozzle = p.nozzle;
        let a: &mut Advanced = &mut self.print.settings.process.adv;
        // ---------------- Grundlagen ----------------
        section(ui, "Schichten");
        flag(ui, "Adaptive Schichthöhe (nach Krümmung)", &mut a.adaptive_layers);
        if a.adaptive_layers {
            num(ui, "Max. Stufenhöhe (Cusp)", &mut a.cusp, 0.01, 0.5, "mm", 3);
            num(ui, "Min. Schichthöhe", &mut a.adaptive_min, 0.04, nozzle * 0.85, "mm", 2);
            num(ui, "Max. Schichthöhe", &mut a.adaptive_max, 0.04, nozzle * 0.85, "mm", 2);
            num(ui, "Übergangsverhältnis", &mut a.adaptive_ratio, 1.0, 3.0, "×", 2);
        }
        section(ui, "Wände und Naht");
        flag(ui, "Spaltfüllung mit variabler Breite", &mut a.gap_fill);
        if a.gap_fill && lv >= 1 {
            pct(ui, "Kleinste Breite (× Düse)", &mut a.gap_min, 0.1, 1.0);
            pct(ui, "Größte Breite (× Düse)", &mut a.gap_max, 1.0, 3.0);
        }
        flag(ui, "Naht bewertet (Sichtbarkeit, Ecke, Weg)", &mut a.seam_scored);
        if a.seam_scored && lv >= 1 {
            num(ui, "Gewicht Sichtbarkeit", &mut a.seam_w_visibility, 0.0, 5.0, "", 2);
            num(ui, "Gewicht Ecke", &mut a.seam_w_curvature, 0.0, 5.0, "", 2);
            num(ui, "Gewicht Weg", &mut a.seam_w_travel, 0.0, 5.0, "", 2);
        }
        flag(ui, "Naht versetzt (gestaffelt)", &mut a.seam_stagger);
        if a.seam_stagger {
            num(ui, "Versatz je Schicht", &mut a.seam_stagger_step, 0.1, 50.0, "mm", 1);
        }
        flag(ui, "Schäl-Naht (Scarf)", &mut a.scarf_seam);
        if a.scarf_seam {
            num(ui, "Rampenlänge", &mut a.scarf_length, 1.0, 50.0, "mm", 1);
            pct(ui, "Starthöhe", &mut a.scarf_start, 0.0, 0.95);
        }
        section(ui, "Maßhaltigkeit");
        num(ui, "Lochausgleich (Radius)", &mut a.hole_comp, -0.5, 0.5, "mm", 2);
        num(ui, "Schrumpfausgleich XY", &mut a.shrink_xy, -5.0, 5.0, "%", 2);
        num(ui, "Schrumpfausgleich Z", &mut a.shrink_z, -5.0, 5.0, "%", 2);
        num(ui, "Zielgewicht (0 = aus)", &mut a.target_mass, 0.0, 5000.0, "g", 1);
        if lv < 1 {
            return;
        }
        // ---------------- Erweitert ----------------
        section(ui, "Füllung (erweitert)");
        pick(ui, "pr_adv_inf", "Füllmuster", &mut a.infill_ext, &InfillExt::ALL, |x| x.name());
        match a.infill_ext {
            InfillExt::Classic => note(ui, "Klassisch = das Füllmuster im Reiter „Festigkeit“."),
            InfillExt::Directional => {
                num(ui, "Richtung", &mut a.directional_angle, -180.0, 180.0, "°", 0);
            }
            InfillExt::Voronoi => {
                let mut seed = a.voronoi_seed as u32;
                if int(ui, "Zufallsstart", &mut seed, 0, 100000, "") {
                    a.voronoi_seed = seed as u64;
                }
            }
            InfillExt::Equation => {
                text_row(ui, "Gleichung f(x, y, z, cell)", &mut a.equation, "sin(x)+cos(y)");
                if let Err(e) = crate::slicer::advanced::expr::Expr::parse(&a.equation) {
                    note(ui, &format!("Gleichung: {}", e));
                }
                note(ui, "Linien entlang f = 0. Erlaubt: + − × ÷ ^, sin cos tan abs sqrt min max pow floor exp ln fract, pi, e. Keine Schleifen, kein Dateizugriff.");
            }
            InfillExt::Stress => {
                text_row(ui, "Spannungsdatei (CSV)", &mut a.stress_file, "x,y,z,sx,sy,sz,txy,tyz,tzx");
                note(ui, "Linien folgen der größten Hauptspannung (Druckkoordinaten). Ohne Datei bleibt das gewählte Muster.");
            }
            _ => {}
        }
        if !matches!(a.infill_ext, InfillExt::Classic | InfillExt::Directional | InfillExt::Stress) {
            num(ui, "Zellgröße (0 = aus Dichte)", &mut a.cell_size, 0.0, 50.0, "mm", 1);
        }
        pick(ui, "pr_adv_dens", "Dichteverlauf", &mut a.density_field, &DensityField::ALL, |x| x.name());
        if a.density_field != DensityField::Uniform {
            pct(ui, "Dichte min.", &mut a.density_min, 0.0, 1.0);
            pct(ui, "Dichte max.", &mut a.density_max, 0.0, 1.0);
            match a.density_field {
                DensityField::Linear => {
                    pick(ui, "pr_adv_axis", "Achse", &mut a.gradient_axis, &Axis::ALL, |x| x.name());
                }
                DensityField::WallDistance => {
                    num(ui, "Übergangsbreite", &mut a.gradient_distance, 0.5, 50.0, "mm", 1);
                }
                DensityField::Stress => {
                    text_row(ui, "Spannungsdatei (CSV)", &mut a.stress_file, "x,y,z,sx,…");
                }
                _ => {}
            }
        }
        section(ui, "Oberfläche");
        pick(ui, "pr_adv_tex", "Textur", &mut a.texture, &Texture::ALL, |x| x.name());
        if a.texture != Texture::None {
            num(ui, "Tiefe (− = graviert)", &mut a.texture_depth, -nozzle, nozzle * 2.0, "mm", 2);
            num(ui, "Periode", &mut a.texture_period, 0.2, 50.0, "mm", 1);
            if a.texture == Texture::Brushed {
                num(ui, "Winkel", &mut a.texture_angle, -90.0, 90.0, "°", 0);
            }
            if a.texture == Texture::Image {
                text_row(ui, "Bild (PNG/JPEG)", &mut a.texture_image, "Pfad");
                num(ui, "Breite am Umfang", &mut a.texture_image_size[0], 1.0, 1000.0, "mm", 1);
                num(ui, "Höhe", &mut a.texture_image_size[1], 1.0, 1000.0, "mm", 1);
            }
            num(ui, "Ab Höhe", &mut a.texture_z_from, 0.0, 2000.0, "mm", 1);
            note(ui, "Die Außenwand wird entlang ihrer Normalen verschoben; feiner als eine halbe Düse wird nicht aufgelöst. Gravuren reichen höchstens eine halbe Linienbreite nach innen.");
        }
        flag(ui, "Glätten angepasst (Richtung, schmale Stellen auslassen)", &mut a.adaptive_ironing);
        section(ui, "Überhänge und Stützen");
        gated(ui, "Bogen-Überhänge (ohne Stützen)", &mut a.arc_overhang, &gate(&p, Feature::ArcOverhang));
        if a.arc_overhang {
            num(ui, "Bogengeschwindigkeit", &mut a.arc_speed, 1.0, 30.0, "mm/s", 0);
            num(ui, "Größte Fläche", &mut a.arc_max_area, 10.0, 20000.0, "mm²", 0);
        }
        flag(ui, "Stützendichte angepasst (dicht unter dem Teil)", &mut a.support_adaptive);
        if a.support_adaptive {
            num(ui, "Abstand nah", &mut a.support_min_spacing, 0.5, 10.0, "mm", 1);
            num(ui, "Abstand fern", &mut a.support_max_spacing, 0.5, 20.0, "mm", 1);
        }
        flag(ui, "Minimale Kontaktfläche der Stützen", &mut a.support_minimal_contact);
        section(ui, "Bewegung und G-Code");
        gated(ui, "Bögen G2/G3", &mut a.arc_fitting, &gate(&p, Feature::ArcFitting));
        if a.arc_fitting {
            num(ui, "Bogentoleranz", &mut a.arc_tolerance, 0.001, 0.2, "mm", 3);
        }
        flag(ui, "Kollinearen G-Code zusammenfassen", &mut a.compress);
        flag(ui, "Beschleunigung nach Bahnform", &mut a.dynamic_accel);
        flag(ui, "Kühlung für kleine Wände", &mut a.dynamic_cooling);
        num(ui, "Sicherheitsabstand Leerfahrt", &mut a.safe_travel_clearance, 0.0, 10.0, "mm", 1);
        flag(ui, "Reihenfolge optimieren (Leerwege)", &mut a.optimize_order);
        flag(ui, "Inseln nach Wärme ordnen", &mut a.thermal_order);
        gated(ui, "Adaptiver Pressure Advance", &mut a.adaptive_pa, &gate(&p, Feature::AdaptivePa));
        if a.adaptive_pa {
            let mut txt: String = a.pa_points.iter().map(|q| format!("{}:{}", q[0], q[1])).collect::<Vec<_>>().join(" ");
            if text_row(ui, "Fluss:PA-Punkte", &mut txt, "2:0.045 15:0.03") {
                a.pa_points = txt.split_whitespace().filter_map(|t| t.split_once(':')).filter_map(|(f, k)| Some([f.trim().replace(',', ".").parse().ok()?, k.trim().replace(',', ".").parse().ok()?])).collect();
            }
            note(ui, "Gemessene Punkte (Volumenstrom mm³/s : PA). Ohne mindestens zwei Punkte bleibt der PA des Filaments.");
        }
        if lv < 2 {
            return;
        }
        // ---------------- Experte ----------------
        section(ui, "Unterschichten und Ziegel");
        int(ui, "Außenwand-Unterschichten (1 = aus)", &mut a.outer_sublayers, 1, 8, "");
        if a.outer_sublayers > 1 {
            num(ui, "Nur flacher als", &mut a.sublayer_slope, 1.0, 89.0, "°", 0);
        }
        gated(ui, "Ziegel-Schichten (versetzte Innenwände)", &mut a.brick_layers, &gate(&p, Feature::BrickLayers));
        section(ui, "Modifikatoren");
        note(ui, "Bereiche mit eigener Füllung, massiv oder mit anderem Werkzeug. Koordinaten wie auf dem Druckbett; ein späterer Modifikator gewinnt.");
        let mut remove = None;
        let tools = p.caps.tools.max(1);
        for (k, m) in a.modifiers.iter_mut().enumerate() {
            draw_section(ui, &format!("Modifikator {}", k + 1));
            text_row(ui, "Name", &mut m.name, "");
            flag(ui, "Aktiv", &mut m.enabled);
            pick(ui, &format!("pr_mod_shape{}", k), "Form", &mut m.shape, &ModShape::ALL, |x| x.name());
            for (i, ax) in ["X", "Y", "Z"].iter().enumerate() {
                num(ui, &format!("Mitte {}", ax), &mut m.center[i], -1000.0, 3000.0, "mm", 1);
            }
            for (i, ax) in ["X", "Y", "Z"].iter().enumerate() {
                num(ui, &format!("Größe {}", ax), &mut m.size[i], 0.1, 3000.0, "mm", 1);
            }
            flag(ui, "Massiv", &mut m.solid);
            if !m.solid {
                let mut d = m.infill_density.unwrap_or(-0.01);
                let mut own = d >= 0.0;
                if flag(ui, "Eigene Dichte", &mut own) {
                    m.infill_density = own.then_some(0.2);
                }
                if own {
                    d = d.max(0.0);
                    if pct(ui, "Dichte", &mut d, 0.0, 1.0) {
                        m.infill_density = Some(d);
                    }
                }
            }
            if tools > 1 {
                let mut t = m.tool.unwrap_or(0) as u32;
                if int(ui, "Werkzeug", &mut t, 0, tools - 1, "") {
                    m.tool = (t > 0).then_some(t as u8);
                }
            }
            ui.horizontal(|ui| {
                ui.add_space(ROW_PAD);
                if ui.small_button("Entfernen").clicked() {
                    remove = Some(k);
                }
            });
        }
        if let Some(k) = remove {
            a.modifiers.remove(k);
        }
        ui.horizontal(|ui| {
            ui.add_space(ROW_PAD);
            if ui.button("Modifikator hinzufügen").clicked() {
                let (bx, by) = p.bed_size();
                a.modifiers.push(Modifier { name: format!("Bereich {}", a.modifiers.len() + 1), center: [bx / 2.0, by / 2.0, 10.0], ..Default::default() });
            }
        });
        section(ui, "Mehrere Werkzeuge");
        let mt = gate(&p, Feature::MultiTool);
        if let Gate::Blocked(why) = &mt {
            note(ui, &format!("Nicht verfügbar: {}", why));
        } else {
            while a.tool_filaments.len() + 1 < tools as usize {
                a.tool_filaments.push(self.print.settings.filament.clone());
            }
            a.tool_filaments.truncate(tools as usize - 1);
            for (k, f) in a.tool_filaments.iter_mut().enumerate() {
                num(ui, &format!("T{} Düsentemperatur", k + 1), &mut f.nozzle_temp, 150.0, 350.0, "°C", 0);
                num(ui, &format!("T{} Fluss", k + 1), &mut f.flow_ratio, 0.5, 1.5, "", 3);
            }
            num(ui, "Spülvolumen je Wechsel", &mut a.purge_volume, 0.0, 1000.0, "mm³", 0);
            flag(ui, "In die Füllung spülen", &mut a.purge_to_infill);
            note(ui, "Es gibt keinen Reinigungsturm: ohne „In die Füllung spülen“ mischen sich die Farben am Anfang jedes Wechsels.");
        }
        section(ui, "Objekt für Objekt");
        gated(ui, "Jedes Objekt ganz fertig drucken", &mut a.sequential, &gate(&p, Feature::Sequential));
        if lv < 3 {
            return;
        }
        // ---------------- Experimentell ----------------
        section(ui, "Nicht-planar (experimentell)");
        gated(ui, "Nicht-planare Oberseiten", &mut a.nonplanar_top, &gate(&p, Feature::NonPlanarTop));
        if a.nonplanar_top {
            num(ui, "Größte Neigung", &mut a.np_max_angle, 1.0, 60.0, "°", 0);
            int(ui, "Schalen", &mut a.np_shells, 1, 6, "");
            flag(ui, "Nicht-planar glätten", &mut a.np_ironing);
        }
        let mut wm = a.warp;
        pick(ui, "pr_adv_warp", "Schichtform", &mut wm, &WarpMode::ALL, |x| x.name());
        let wg = match wm {
            WarpMode::Planar => Gate::Available,
            WarpMode::Conical => gate(&p, Feature::Conical),
            WarpMode::Curved => gate(&p, Feature::Curved),
            WarpMode::Belt => gate(&p, Feature::Belt),
        };
        if let Gate::Blocked(why) = &wg {
            note(ui, &format!("{} nicht verfügbar: {}", wm.name(), why));
            wm = WarpMode::Planar;
        }
        a.warp = wm;
        match a.warp {
            WarpMode::Conical => {
                num(ui, "Kegelwinkel (− = Trichter)", &mut a.cone_angle, -60.0, 60.0, "°", 1);
                num(ui, "Größte Bahnneigung", &mut a.warp_max_slope, 1.0, 60.0, "°", 0);
            }
            WarpMode::Curved => {
                num(ui, "Größte Bahnneigung", &mut a.warp_max_slope, 1.0, 60.0, "°", 0);
            }
            _ => {}
        }
        if a.warp != WarpMode::Planar || a.nonplanar_top {
            note(ui, "Jede schräge Bahn wird gegen die Kopfform aus dem Drucker-Dialog geprüft; was kollidieren würde, wird abgelehnt – nicht stillschweigend planar gedruckt.");
        }
        section(ui, "Nicht umgesetzt");
        note(ui, "Mehrachs-Bahnen (5 Achsen), Farbverläufe mit Mischdüse, Echtzeit-Anpassung aus Sensoren, Wiederaufnahme ab einer Schicht und Topologie-Optimierung sind in dieser Version nicht enthalten (siehe docs/SLICER_ADVANCED_LEDGER.md).");
    }

    /// Diagnostics of the advanced part of the last slice (below the tab).
    pub(super) fn print_advanced_report(&mut self, ui: &mut egui::Ui) {
        if searching() {
            return;
        }
        let Some(r) = self.print.ready.clone() else { return };
        let adv = &r.sliced.plan.adv;
        if adv.used.is_empty() && adv.experimental.is_empty() && adv.blocked.is_empty() && adv.validation.is_none() {
            return;
        }
        draw_section(ui, "Letztes Slicen");
        let line = |ui: &mut egui::Ui, t: String| {
            ui.horizontal(|ui| {
                ui.add_space(ROW_PAD);
                ui.add(egui::Label::new(egui::RichText::new(t).size(12.0).color(TEXT)).wrap());
            });
        };
        for u in &adv.used {
            line(ui, format!("✓ {}", u));
        }
        for u in &adv.experimental {
            line(ui, format!("⚠ {} (experimentell)", u));
        }
        for u in &adv.blocked {
            line(ui, format!("✗ {} (ausgeschaltet)", u));
        }
        if let Some(n) = &adv.nonplanar {
            line(ui, format!("Nicht-planar: {} von {} Flächen, {:.0} mm², größte Neigung {:.1}°", n.accepted, n.candidates, n.area, n.max_slope));
        }
        if let Some(w) = &adv.warp {
            line(ui, format!("Schichtform {}: {} Dreiecke verfeinert, größte Neigung {:.1}°, {} Punkte geprüft", w.mode, w.refined_triangles, w.max_slope, w.checked_points));
        }
        if let Some(v) = &adv.validation {
            line(ui, format!("Prüfung: {} Bahnen, {} Punkte ({} nicht-planar), {} Kollisionsprüfungen, tiefstes Eindringen {:.3} mm", v.paths, v.points, v.nonplanar_points, v.collision_checks, v.worst_intrusion));
        }
        if let Some(t) = &adv.tools {
            line(ui, format!("Werkzeuge {:?}: {} Wechsel, {:.0} mm³ in die Füllung gespült, {:.0} mm³ ohne Spülung", t.tools, t.changes, t.flushed_into_infill, t.unflushed));
        }
        let st = &r.sliced.out.stats;
        if st.arcs > 0 || st.merged > 0 {
            line(ui, format!("G-Code: {} Bögen, {} Züge zusammengefasst", st.arcs, st.merged));
        }
        if let Some(e) = &adv.estimates {
            line(ui, format!("Schätzung: {:.1} g, Schwerpunkt ({:.1}, {:.1}, {:.1}) mm", e.mass_g, e.cog[0], e.cog[1], e.cog[2]));
            for k in &e.risks {
                line(ui, format!("{} {}: {} – {}", ["●", "▲", "■"][k.level.min(2) as usize], k.name, k.value, k.advice));
            }
            if !e.assumptions.is_empty() {
                note(ui, &format!("Annahmen: {}", e.assumptions.join("; ")));
            }
        }
    }
}

/// Machine capabilities in the printer dialog (head shape, kinematics, tools, firmware).
pub(super) fn caps_section(ui: &mut egui::Ui, c: &mut MachineCaps) {
    section(ui, "Fähigkeiten (erweitertes Slicen)");
    pick(ui, "pr_caps_kin", "Kinematik", &mut c.kinematics, &Kinematics::ALL, |x| x.name());
    if c.kinematics == Kinematics::Belt {
        num(ui, "Bandwinkel", &mut c.belt_angle, 10.0, 80.0, "°", 1);
    }
    int(ui, "Werkzeuge", &mut c.tools, 1, 8, "");
    flag(ui, "G2/G3 unterstützt (Klipper [gcode_arcs], Marlin ARC_SUPPORT)", &mut c.arcs);
    section(ui, "Kopfform (für nicht-planare Bahnen)");
    flag(ui, "Kopf vermessen", &mut c.head_measured);
    num(ui, "Düsenspitze Radius", &mut c.tip_radius, 0.1, 5.0, "mm", 2);
    num(ui, "Flankenwinkel der Düse", &mut c.flank_angle, 10.0, 85.0, "°", 0);
    num(ui, "Freie Düsenlänge", &mut c.nozzle_length, 0.0, 30.0, "mm", 1);
    num(ui, "Kopfradius (Heizblock, Lüfter)", &mut c.head_radius, 5.0, 100.0, "mm", 1);
    section(ui, "Objekt für Objekt");
    num(ui, "Höhe der Brücke über dem Bett", &mut c.gantry_height, 0.0, 500.0, "mm", 1);
    num(ui, "Wagenradius", &mut c.carriage_radius, 0.0, 200.0, "mm", 1);
    note(ui, "Werte am eigenen Drucker messen: nicht-planare und konische Bahnen sowie Objekt-für-Objekt sind erst mit vermessenem Kopf freigegeben. Zu kleine Werte führen zu Kollisionen.");
}
