//! Breadboard view, extended parts: the palette of semiconductors, ICs, sensors, actuators
//! and instruments, their property editors, the live time-step simulation with slow motion,
//! damage that stays, the event log, the oscilloscope window and the instrument displays.

use super::breadboard::BbTool;
use super::*;
use crate::kernel::math::V3;
use crate::pcb::bb_models::*;
use crate::pcb::bb_parts::*;
use crate::pcb::bb_sim::{self, Trace};
use crate::pcb::breadboard::*;
use crate::pcb::breadboard3d as b3;
use crate::pcb::circuit::Mode;
use crate::pcb::devices::LedColor;
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke};

/// Palette groups: (title, catalogue indices).
const GROUPS: [(&str, &[usize]); 4] = [
    ("Halbleiter", &[0, 1, 2, 3, 4, 5]),
    ("ICs und Regler", &[6, 7, 8, 9, 10]),
    ("Anzeigen, Sensoren, Aktoren", &[11, 12, 13, 14, 15, 16, 17, 18, 19]),
    ("Messgeräte", &[20, 21]),
];

/// Simulated seconds per real second offered in the panel.
pub const SPEEDS: [(f64, &str); 6] = [(1.0, "Echtzeit"), (0.1, "× 0,1"), (0.01, "× 0,01"), (1e-3, "× 0,001"), (1e-4, "× 0,0001"), (1e-5, "× 0,00001")];

/// Most wall time one frame may spend on time steps.
const FRAME_BUDGET: std::time::Duration = std::time::Duration::from_millis(14);

fn c32(c: [f32; 3]) -> Color32 {
    Color32::from_rgb((c[0].min(1.0) * 255.0) as u8, (c[1].min(1.0) * 255.0) as u8, (c[2].min(1.0) * 255.0) as u8)
}

fn small_label(ui: &mut egui::Ui, s: &str) {
    ui.label(egui::RichText::new(s).size(11.5).color(Color32::from_rgb(110, 116, 124)));
}

/// Step size that resolves everything dynamic on the board (None: DC is enough).
pub fn step_size(bb: &Breadboard) -> Option<f64> {
    let caps = bb.parts.iter().any(|p| matches!(p.kind, PartKind::Capacitor { .. }));
    let ext = bb.parts.iter().filter_map(|p| match &p.kind {
        PartKind::Ext(e) => bb_sim::time_scale(e),
        _ => None,
    });
    let min_ext = ext.fold(f64::INFINITY, f64::min);
    match (caps, min_ext.is_finite()) {
        (false, false) => None,
        (true, false) => Some(2e-3),
        (c, true) => Some(if c { min_ext.min(2e-3) } else { min_ext }.clamp(1e-7, 2e-3)),
    }
}

impl App {
    /// Runs the circuit for this frame: DC, or as many time steps as fit the frame.
    pub(super) fn bb_simulate(&mut self, ctx: &egui::Context) {
        let now = std::time::Instant::now();
        let u = &mut self.pcb.bb;
        let bb = &self.pcb.project.breadboard;
        let stim_now = |u: &super::breadboard::BbUi| Stimulus { pressed: u.stim.pressed.clone(), time: u.stim.time };
        let sol = if !u.running {
            u.last = None;
            simulate_with(bb, &stim_now(u), &u.state)
        } else {
            let frame = u.last.map_or(0.0, |t| now.duration_since(t).as_secs_f64()).min(0.1);
            u.last = Some(now);
            let blink = bb.parts.iter().any(|p| matches!(&p.kind, PartKind::Board { programs, .. } if programs.iter().any(|pr| matches!(pr.mode, Mode::Blink(_)))));
            match step_size(bb) {
                None => {
                    u.stim.time += frame * u.speed;
                    u.state.time = u.stim.time;
                    u.lag = 1.0;
                    if blink || u.held.is_some() {
                        ctx.request_repaint_after(std::time::Duration::from_millis(30));
                    }
                    simulate_with(bb, &stim_now(u), &u.state)
                }
                Some(h) => {
                    let want = frame * u.speed;
                    let started = std::time::Instant::now();
                    let mut done = 0.0;
                    let mut last = None;
                    while done < want - 1e-15 {
                        let dt = h.min(want - done);
                        u.stim.time = u.state.time + dt;
                        last = Some(step(bb, &stim_now(u), &mut u.state, dt));
                        done += dt;
                        if started.elapsed() > FRAME_BUDGET {
                            break;
                        }
                    }
                    u.lag = if want > 0.0 { done / want } else { 1.0 };
                    ctx.request_repaint_after(std::time::Duration::from_millis(16));
                    match last {
                        Some(s) => s,
                        None => simulate_with(bb, &stim_now(u), &u.state),
                    }
                }
            }
        };
        // parts destroyed by this frame stay broken (one undo step)
        let newly: Vec<u64> = bb.parts.iter().filter(|p| !p.broken && can_break(&p.kind) && sol.part(p.id).is_some_and(|s| s.destroyed)).map(|p| p.id).collect();
        self.pcb.bb.sol = Some(sol);
        if !newly.is_empty() {
            self.pcb_push();
            let sol = self.pcb.bb.sol.clone().unwrap();
            let labels = self.pcb.project.breadboard.apply_damage(&sol);
            let t = self.pcb.bb.state.time;
            for l in &labels {
                self.pcb.bb.state.ext.log(t, format!("{l} ist durch Überlastung zerstört worden."));
            }
            self.say(format!("Zerstört: {} – im Eigenschaftenfenster „Ersetzen“ wählen (Rückgängig macht es ungeschehen).", labels.join(", ")), MsgKind::Warning);
        }
    }

    /// Palette entries of the extended parts.
    pub(super) fn bb_ext_palette(&mut self, ui: &mut egui::Ui) {
        if self.pcb.bb.ext_palette.len() != catalogue().len() {
            self.pcb.bb.ext_palette = catalogue();
        }
        for (title, idx) in GROUPS {
            ui.add_space(4.0);
            small_label(ui, title);
            ui.horizontal_wrapped(|ui| {
                for &k in idx {
                    let e = self.pcb.bb.ext_palette[k].clone();
                    let active = matches!(&self.pcb.bb.tool, BbTool::Place(PartKind::Ext(a), _) if std::mem::discriminant(a) == std::mem::discriminant(&e) && same_variant(a, &e));
                    let resp = ui.add_sized(vec2(84.0, 22.0), egui::Button::new(egui::RichText::new(e.short()).size(12.0)).selected(active));
                    if resp.on_hover_text(format!("{}\n{}", e.name(), e.description())).clicked() {
                        self.pcb.bb.ext_sel = k;
                        self.bb_place(PartKind::Ext(e));
                    }
                }
            });
        }
        // settings of the part about to be plugged
        if let BbTool::Place(PartKind::Ext(cur), rot) = self.pcb.bb.tool.clone() {
            let k = self.pcb.bb.ext_sel.min(self.pcb.bb.ext_palette.len() - 1);
            let mut e = cur.clone();
            ui.add_space(4.0);
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.label(egui::RichText::new(e.name()).strong());
                ext_props(ui, &mut e, u64::MAX);
            });
            if e != cur {
                self.pcb.bb.ext_palette[k] = e.clone();
                self.pcb.bb.tool = BbTool::Place(PartKind::Ext(e), rot);
            }
        }
    }

    fn bb_place(&mut self, k: PartKind) {
        self.pcb.bb.tool = BbTool::Place(k, 0);
        self.pcb.bb.pending.clear();
    }

    /// Simulation speed, reset, event log and broken parts (below the simulation buttons).
    pub(super) fn bb_ext_sim_panel(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("Zeit:");
            let mut speed = self.pcb.bb.speed;
            dlgkit::list("bb_speed").selected_text(SPEEDS.iter().find(|s| (s.0 - speed).abs() < 1e-12).map_or("?", |s| s.1)).width(110.0).show_ui(ui, |ui| {
                for (v, name) in SPEEDS {
                    ui.selectable_value(&mut speed, v, name);
                }
            });
            self.pcb.bb.speed = speed;
            if let Some(h) = step_size(self.bb_ref()) {
                small_label(ui, &format!("Schritt {}", time_text(h)));
            }
        });
        if self.pcb.bb.running && self.pcb.bb.lag < 0.95 {
            small_label(ui, &format!("Rechnet langsamer als eingestellt (× {:.2}) – Zeitlupe wählen.", self.pcb.bb.lag).replace('.', ","));
        }
        let broken: Vec<(u64, String)> = self.bb_ref().broken_parts().iter().map(|p| (p.id, p.label.clone())).collect();
        if !broken.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new("Defekt:").color(Color32::from_rgb(200, 40, 20)));
                for (id, l) in &broken {
                    if ui.small_button(format!("{l} ersetzen")).clicked() {
                        self.pcb_push();
                        self.pcb.project.breadboard.repair(*id);
                    }
                }
            });
        }
        let events = self.pcb.bb.state.ext.events.clone();
        if !events.is_empty() {
            egui::CollapsingHeader::new(format!("Ereignisse ({})", events.len())).default_open(true).show(ui, |ui| {
                for (t, e) in events.iter().rev().take(8) {
                    ui.label(egui::RichText::new(format!("{} · {e}", time_text(*t))).size(12.0).color(Color32::from_rgb(170, 60, 20)));
                }
                if ui.small_button("Liste leeren").clicked() {
                    self.pcb.bb.state.ext.events.clear();
                }
            });
        }
        let scopes: Vec<(u64, String)> = self.bb_ref().parts.iter().filter(|p| matches!(p.kind, PartKind::Ext(ExtPart::Scope { .. }))).map(|p| (p.id, p.label.clone())).collect();
        for (id, l) in scopes {
            if ui.button(format!("Bildschirm {l} öffnen")).clicked() {
                self.pcb.bb.scope_open = Some(id);
            }
        }
    }

    fn bb_ref(&self) -> &Breadboard {
        &self.pcb.project.breadboard
    }

    /// Displays of the instruments and part readings drawn over the 3D view.
    pub(super) fn bb_ext_overlays(&self, painter: &egui::Painter, rect: Rect, to_screen: &dyn Fn(V3) -> Option<Pos2>) {
        let u = &self.pcb.bb;
        let bb = self.bb_ref();
        let px_per_mm = rect.height() / (2.0 * u.cam.scale as f32);
        let bodies = b3::lead_bodies(bb);
        let sol = u.sol.as_ref();
        for (id, c, w, d) in crate::pcb::bb_draw::screens(bb, &bodies) {
            let Some(p) = bb.part(id) else { continue };
            let corners = [c + V3::new(-w / 2.0, 0.0, -d / 2.0), c + V3::new(w / 2.0, 0.0, d / 2.0)];
            let (Some(a), Some(b)) = (to_screen(corners[0]), to_screen(corners[1])) else { continue };
            let r = Rect::from_two_pos(a, b);
            if r.width() < 30.0 || !rect.intersects(r) {
                continue;
            }
            match &p.kind {
                PartKind::Ext(ExtPart::Scope { scope }) => {
                    let tr = u.state.traces.get(&id);
                    draw_scope(painter, r, tr, scope, false);
                }
                PartKind::Ext(ExtPart::FunctionGen { gen }) => {
                    let text = if gen.on { format!("{} {}  {} Vss", wave_symbol(gen.wave), hertz_text(gen.freq), num(2.0 * gen.amp)) } else { "OFF".into() };
                    painter.rect_filled(r, 2.0, Color32::from_rgb(8, 24, 40));
                    let fs = (r.height() * 0.6).clamp(8.0, 24.0);
                    painter.text(r.center(), Align2::CENTER_CENTER, text, FontId::monospace(fs), Color32::from_rgb(120, 210, 255));
                }
                _ => {}
            }
        }
        // readings on parts that show a value (digit, rpm, temperature)
        if px_per_mm > 1.6 {
            for p in &bb.parts {
                let PartKind::Ext(e) = &p.kind else { continue };
                if !matches!(e, ExtPart::Motor | ExtPart::Regulator { .. } | ExtPart::Transistor { .. }) {
                    continue;
                }
                let Some(st) = sol.and_then(|s| s.part(p.id)) else { continue };
                let Some(text) = &st.reading else { continue };
                let at = match e {
                    ExtPart::Motor => bodies.iter().find(|b| b.0 == p.id).map(|b| b.1 + V3::new(0.0, b.2.y / 2.0 + 8.0, 0.0)),
                    _ => p.pins.first().map(|h| b3::hole_world(bb.size, *h) + V3::new(2.5, 16.0, 0.0)),
                };
                if let Some(s) = at.and_then(to_screen) {
                    let galley = painter.layout_no_wrap(text.clone(), FontId::proportional(12.0), Color32::from_rgb(20, 20, 24));
                    let rr = Rect::from_center_size(s, galley.size() + vec2(8.0, 4.0));
                    painter.rect_filled(rr, 3.0, Color32::from_rgba_unmultiplied(255, 250, 220, 230));
                    painter.galley(rr.min + vec2(4.0, 2.0), galley, Color32::from_rgb(20, 20, 24));
                }
            }
        }
        // recent events (spikes, trips) in the lower right corner
        let t = u.state.time;
        let mut y = rect.bottom() - 34.0;
        for (et, e) in u.state.ext.events.iter().rev().filter(|(et, _)| t - et < 3.0).take(3) {
            let text = format!("⚡ {} · {e}", time_text(*et));
            let galley = painter.layout_no_wrap(text, FontId::proportional(12.5), Color32::from_rgb(170, 50, 10));
            let rr = Rect::from_min_size(pos2(rect.right() - galley.size().x - 22.0, y - galley.size().y), galley.size() + vec2(10.0, 6.0));
            painter.rect_filled(rr, 3.0, Color32::from_rgba_unmultiplied(255, 240, 225, 235));
            let gh = galley.size().y;
            painter.galley(rr.min + vec2(5.0, 3.0), galley, Color32::from_rgb(170, 50, 10));
            y -= gh + 10.0;
        }
    }

    /// The oscilloscope's own window: large screen, knobs, measurements.
    pub(super) fn bb_scope_window(&mut self, ctx: &egui::Context) {
        let Some(id) = self.pcb.bb.scope_open else { return };
        let Some(p) = self.bb_ref().part(id).cloned() else {
            self.pcb.bb.scope_open = None;
            return;
        };
        let PartKind::Ext(ExtPart::Scope { scope }) = &p.kind else {
            self.pcb.bb.scope_open = None;
            return;
        };
        let mut s = scope.clone();
        let mut open = true;
        let trace = self.pcb.bb.state.traces.get(&id).cloned();
        let running = self.pcb.bb.running;
        let mut clear = false;
        open &= dlgkit::Dlg::new("bb_scope", format!("{} – Oszilloskop", p.label)).resizable(vec2(660.0, 520.0)).show(ctx, |ui| {
            let avail = ui.available_width().max(320.0);
            let (r, _) = ui.allocate_exact_size(vec2(avail, avail * 0.62), Sense::hover());
            draw_scope(ui.painter(), r, trace.as_ref(), &s, true);
            ui.horizontal(|ui| {
                ui.label("Zeit/Div");
                if ui.small_button("−").clicked() {
                    s.time_div = step_125(s.time_div, false).max(1e-6);
                }
                ui.label(egui::RichText::new(time_text(s.time_div)).monospace());
                if ui.small_button("+").clicked() {
                    s.time_div = step_125(s.time_div, true).min(10.0);
                }
                ui.separator();
                for ch in 0..2 {
                    ui.label(egui::RichText::new(format!("CH{}", ch + 1)).color(if ch == 0 { CH1 } else { CH2 }));
                    if ui.small_button("−").clicked() {
                        s.volts_div[ch] = step_125(s.volts_div[ch], false).max(1e-3);
                    }
                    ui.label(egui::RichText::new(format!("{} V", num(s.volts_div[ch]))).monospace());
                    if ui.small_button("+").clicked() {
                        s.volts_div[ch] = step_125(s.volts_div[ch], true).min(50.0);
                    }
                }
                dlgkit::check(ui, &mut s.ch2, "CH2 an");
            });
            ui.horizontal(|ui| {
                ui.label("Trigger CH1 ↑");
                ui.add(egui::DragValue::new(&mut s.trigger).speed(0.05).range(-50.0..=50.0).suffix(" V"));
                if ui.button("Aufzeichnung löschen").clicked() {
                    clear = true;
                }
                if !running {
                    small_label(ui, "Simulation angehalten – Starten zeichnet auf.");
                }
            });
            if let Some(tr) = &trace {
                let span = s.time_div * 10.0;
                if let Some(t1) = tr.t.last() {
                    for ch in 0..if s.ch2 { 2 } else { 1 } {
                        if let Some(m) = tr.measure(ch, t1 - span, *t1) {
                            let f = m.freq.map(|f| format!(" · f {}", hertz_text((f * 100.0).round() / 100.0))).unwrap_or_default();
                            let duty = m.duty.map(|d| format!(" · Tastgrad {:.0} %", d * 100.0)).unwrap_or_default();
                            ui.label(egui::RichText::new(format!("CH{}: Vss {} · Min {} · Max {} · Mittel {} · Eff {}{f}{duty}", ch + 1, fmt_v(m.vpp()), fmt_v(m.min), fmt_v(m.max), fmt_v(m.mean), fmt_v(m.rms))).monospace().size(12.0).color(if ch == 0 { CH1 } else { CH2 }));
                        }
                    }
                }
            }
        });
        if clear {
            self.pcb.bb.state.traces.remove(&id);
        }
        if s != *scope {
            if let Some(PartKind::Ext(ExtPart::Scope { scope })) = self.pcb.project.breadboard.part_mut(id).map(|p| &mut p.kind) {
                *scope = s;
            }
        }
        if !open {
            self.pcb.bb.scope_open = None;
        }
    }
}

/// Whether two extended parts are the same palette entry (variant and model).
fn same_variant(a: &ExtPart, b: &ExtPart) -> bool {
    match (a, b) {
        (ExtPart::Transistor { model: x }, ExtPart::Transistor { model: y }) => x == y,
        (ExtPart::Mosfet { model: x }, ExtPart::Mosfet { model: y }) => x == y,
        (ExtPart::Regulator { model: x, .. }, ExtPart::Regulator { model: y, .. }) => x == y,
        _ => std::mem::discriminant(a) == std::mem::discriminant(b),
    }
}

pub const CH1: Color32 = Color32::from_rgb(240, 210, 40);
pub const CH2: Color32 = Color32::from_rgb(60, 190, 255);

fn wave_symbol(w: Wave) -> &'static str {
    match w {
        Wave::Sine => "∿",
        Wave::Square => "⊓",
        Wave::Triangle => "⋀",
        Wave::Saw => "⟋",
    }
}

/// Draws an oscilloscope screen: 10 × 8 divisions, triggered on CH1.
pub fn draw_scope(painter: &egui::Painter, r: Rect, trace: Option<&Trace>, s: &ScopeSettings, big: bool) {
    painter.rect_filled(r, 3.0, Color32::from_rgb(8, 14, 12));
    let grid = Color32::from_rgba_unmultiplied(80, 120, 100, 90);
    for k in 0..=10 {
        let x = r.left() + r.width() * k as f32 / 10.0;
        painter.line_segment([pos2(x, r.top()), pos2(x, r.bottom())], Stroke::new(if k == 5 { 1.0_f32 } else { 0.5 }, grid));
    }
    for k in 0..=8 {
        let y = r.top() + r.height() * k as f32 / 8.0;
        painter.line_segment([pos2(r.left(), y), pos2(r.right(), y)], Stroke::new(if k == 4 { 1.0_f32 } else { 0.5 }, grid));
    }
    let span = s.time_div * 10.0;
    let fs = if big { 12.0 } else { (r.height() / 12.0).clamp(7.0, 11.0) };
    painter.text(r.left_top() + vec2(4.0, 3.0), Align2::LEFT_TOP, format!("{}/Div", time_text(s.time_div)), FontId::monospace(fs), Color32::from_rgb(170, 200, 180));
    painter.text(r.right_top() + vec2(-4.0, 3.0), Align2::RIGHT_TOP, format!("CH1 {} V", num(s.volts_div[0])), FontId::monospace(fs), CH1);
    if s.ch2 {
        painter.text(r.right_top() + vec2(-4.0, 3.0 + fs + 2.0), Align2::RIGHT_TOP, format!("CH2 {} V", num(s.volts_div[1])), FontId::monospace(fs), CH2);
    }
    let Some(tr) = trace.filter(|t| !t.is_empty()) else {
        painter.text(r.center(), Align2::CENTER_CENTER, "keine Aufzeichnung", FontId::proportional(fs + 2.0), Color32::from_rgb(120, 150, 130));
        return;
    };
    let end = *tr.t.last().unwrap();
    // trigger one division from the left; otherwise roll
    let (t0, trig) = match tr.trigger(s.trigger, span * 0.9) {
        Some(tt) if end - tt < span * 4.0 => (tt - span * 0.1, true),
        _ => (end - span, false),
    };
    let t1 = t0 + span;
    let mid_y = r.center().y;
    // trigger level marker
    let ty = mid_y - (s.trigger / s.volts_div[0]) as f32 * r.height() / 8.0;
    if ty > r.top() && ty < r.bottom() {
        painter.text(pos2(r.left() + 1.0, ty), Align2::LEFT_CENTER, "T▸", FontId::monospace(fs), Color32::from_rgb(255, 140, 60));
    }
    for ch in 0..if s.ch2 { 2 } else { 1 } {
        let col = if ch == 0 { CH1 } else { CH2 };
        let range = tr.range(t0, t1);
        let n = range.len();
        if n < 2 {
            continue;
        }
        // at most two points per pixel column (min and max)
        let cols = r.width().max(1.0) as usize;
        let mut pts = Vec::with_capacity(cols * 2);
        let per = (n as f64 / cols as f64).max(1.0);
        let mut k = range.start;
        while k < range.end {
            let stop = ((k as f64 + per) as usize).min(range.end).max(k + 1);
            let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
            for j in k..stop {
                lo = lo.min(tr.ch[ch][j]);
                hi = hi.max(tr.ch[ch][j]);
            }
            let x = r.left() + ((tr.t[k] - t0) / span) as f32 * r.width();
            for v in if per > 1.5 { vec![lo, hi] } else { vec![tr.ch[ch][k]] } {
                let y = (mid_y - (v / s.volts_div[ch]) as f32 * r.height() / 8.0).clamp(r.top(), r.bottom());
                pts.push(pos2(x, y));
            }
            k = stop;
        }
        painter.add(egui::Shape::line(pts, Stroke::new(if big { 1.6_f32 } else { 1.2 }, col)));
    }
    painter.text(r.left_bottom() + vec2(4.0, -3.0), Align2::LEFT_BOTTOM, if trig { "Trig'd" } else { "Auto" }, FontId::monospace(fs), if trig { Color32::from_rgb(120, 230, 140) } else { Color32::from_rgb(230, 170, 60) });
}

/// Property editor of an extended part (also used for the palette's part about to be plugged).
pub fn ext_props(ui: &mut egui::Ui, e: &mut ExtPart, id: u64) {
    let salt = |s: &str| (s.to_string(), id);
    match e {
        ExtPart::Transistor { model } => {
            ui.horizontal(|ui| {
                for m in BjtType::ALL {
                    ui.selectable_value(model, m, m.name());
                }
            });
            let p = model.params();
            small_label(ui, &format!("Beine (flache Seite vorn, von links): {} · β ≈ {:.0} · I_C max {:.0} mA · U_CEO {:.0} V", model.pins().join(" – "), p.bf, p.ic_max * 1000.0, p.vceo));
        }
        ExtPart::Mosfet { model } => {
            ui.horizontal(|ui| {
                for m in MosType::ALL {
                    ui.selectable_value(model, m, m.name());
                }
            });
            let p = model.params();
            small_label(ui, &format!("Beine: {} · U_th ≈ {} · I_D max {} A", model.pins().join(" – "), fmt_v(p.vth), num(p.id_max)));
        }
        ExtPart::Zener { model } => {
            ui.horizontal(|ui| {
                for m in ZenerType::ALL {
                    ui.selectable_value(model, m, format!("{} V", num(m.volts())));
                }
            });
            small_label(ui, "Kathode K (Ring) an Plus: in Sperrrichtung stabilisiert sie auf U_Z.");
        }
        ExtPart::Regulator { model, heatsink } => {
            ui.horizontal(|ui| {
                for m in RegType::ALL {
                    ui.selectable_value(model, m, m.name());
                }
            });
            dlgkit::check(ui, heatsink, "Kühlkörper");
            let p = model.params();
            small_label(ui, &format!("Beine: {} · Dropout {} · max. {} A · Eingang bis {:.0} V", model.pins().join(" – "), fmt_v(p.dropout), num(p.i_max), p.vin_max));
        }
        ExtPart::OpAmp => small_label(ui, "Pin 1 OUT1, 2 IN1−, 3 IN1+, 4 GND, 5 IN2+, 6 IN2−, 7 OUT2, 8 VCC. Kerbe zeigt zu Pin 1."),
        ExtPart::Logic { chip } => {
            dlgkit::list(salt("bb_chip")).selected_text(chip.name()).width(180.0).show_ui(ui, |ui| {
                for c in LogicChip::ALL {
                    ui.selectable_value(chip, c, c.name());
                }
            });
            let pins = chip.pins();
            small_label(ui, &format!("Pins 1–7: {} · Pins 8–14: {}", pins[..7].join(" "), pins[7..].join(" ")));
        }
        ExtPart::Timer555 => small_label(ui, "Pin 1 GND, 2 TRIG, 3 OUT, 4 RESET, 5 CTRL, 6 THR, 7 DIS, 8 VCC. Astabil: f = 1,44 / ((R1 + 2·R2)·C)."),
        ExtPart::SevenSeg { color } => {
            ui.horizontal(|ui| {
                for c in LedColor::ALL {
                    ui.selectable_value(color, c, c.name());
                }
            });
            small_label(ui, "Unten (Pin 1–5): e d COM c dp · oben (Pin 6–10): b a COM f g");
        }
        ExtPart::RgbLed => small_label(ui, "Beine: R, − (langes Bein, gemeinsame Kathode), G, B. Jede Farbe mit eigenem Vorwiderstand."),
        ExtPart::Relay => small_label(ui, "A1/A2 Spule (5 V, 70 Ω), COM mit NC in Ruhe, mit NO angezogen. Treiber: Transistor + Freilaufdiode."),
        ExtPart::Motor => small_label(ui, "Rote Leitung +, schwarze −. Umpolen kehrt die Drehrichtung um. Nicht direkt an einen GPIO."),
        ExtPart::Buzzer { active } => {
            ui.horizontal(|ui| {
                ui.selectable_value(active, true, "aktiv (Gleichspannung)");
                ui.selectable_value(active, false, "passiv (Wechselsignal)");
            });
        }
        ExtPart::Ldr { lux } => {
            ui.add(egui::Slider::new(lux, 0.0..=100_000.0).logarithmic(true).text("lx Beleuchtung"));
            ui.horizontal(|ui| {
                for (v, n) in [(0.0, "dunkel"), (10.0, "Dämmerung"), (300.0, "Zimmer"), (10_000.0, "Tageslicht"), (100_000.0, "Sonne")] {
                    if ui.small_button(n).clicked() {
                        *lux = v;
                    }
                }
            });
            small_label(ui, &format!("Widerstand jetzt {}", ohm_text(ldr_ohms(*lux))));
        }
        ExtPart::Ntc { celsius } => {
            ui.add(egui::Slider::new(celsius, -40.0..=150.0).text("°C"));
            small_label(ui, &format!("Widerstand jetzt {}", ohm_text(ntc_ohms(*celsius))));
        }
        ExtPart::Inductor { henry, ohms } => {
            let mut mh = *henry * 1e3;
            ui.horizontal(|ui| {
                if ui.add(egui::DragValue::new(&mut mh).range(0.001..=10_000.0).speed(0.1).suffix(" mH")).changed() {
                    *henry = mh * 1e-3;
                }
                ui.add(egui::DragValue::new(ohms).range(0.0..=1000.0).speed(0.05).suffix(" Ω"));
            });
        }
        ExtPart::Fuse { amps } => {
            ui.add(egui::DragValue::new(amps).range(0.05..=5.0).speed(0.01).suffix(" A Haltestrom"));
            small_label(ui, &format!("Löst bei {} A aus.", num(2.0 * *amps)));
        }
        ExtPart::FunctionGen { gen } => {
            ui.horizontal(|ui| {
                dlgkit::check(ui, &mut gen.on, "Ausgang ein");
                for w in Wave::ALL {
                    ui.selectable_value(&mut gen.wave, w, w.name());
                }
            });
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut gen.freq).range(0.01..=1e6).speed(1.0).suffix(" Hz"));
                ui.add(egui::DragValue::new(&mut gen.amp).range(0.0..=10.0).speed(0.01).prefix("Â ").suffix(" V"));
                ui.add(egui::DragValue::new(&mut gen.offset).range(-10.0..=10.0).speed(0.01).prefix("Offset ").suffix(" V"));
            });
            small_label(ui, "Rote Klemme OUT, schwarze COM (Masse). Innenwiderstand 50 Ω.");
        }
        ExtPart::Scope { scope } => {
            ui.horizontal(|ui| {
                ui.label("Zeit/Div");
                if ui.small_button("−").clicked() {
                    scope.time_div = step_125(scope.time_div, false).max(1e-6);
                }
                ui.label(time_text(scope.time_div));
                if ui.small_button("+").clicked() {
                    scope.time_div = step_125(scope.time_div, true).min(10.0);
                }
            });
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut scope.volts_div[0]).range(0.001..=50.0).speed(0.05).prefix("CH1 ").suffix(" V/Div"));
                ui.add(egui::DragValue::new(&mut scope.volts_div[1]).range(0.001..=50.0).speed(0.05).prefix("CH2 ").suffix(" V/Div"));
            });
            small_label(ui, "Gelbe Spitze CH1, blaue CH2, schwarze Klemme Masse.");
        }
    }
}

/// Colour of a seven-segment lamp in the side panel's preview.
pub fn seg_color(c: LedColor, lit: bool) -> Color32 {
    let (off, on) = c.rgb();
    if lit {
        c32(on)
    } else {
        c32([off[0] * 0.4, off[1] * 0.4, off[2] * 0.4])
    }
}
