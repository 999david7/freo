//! Leiterplatte ▸ Breadboard: a solderless breadboard in 3D. Parts are plugged into its
//! holes, jumper wires are drawn from hole to hole, and the circuit runs live: LEDs glow
//! with their current, buttons are pressed by clicking them, the multimeter and the lab
//! supply show their readings and test probes measure between any two holes.

use super::camera::Camera;
use super::icons::Icon;
use super::render::{FrameData, ModelBuffers, Style};
use super::ribbon::{group, large, small, stack, theme::*};
use super::*;
use crate::kernel::math::V3;
use crate::pcb::breadboard::*;
use crate::pcb::breadboard3d::{self as b3, SceneOpts};
use crate::pcb::circuit::Mode;
use crate::pcb::devices::{BoardKind, LedColor};
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub enum BbTool {
    Select,
    /// part to plug and its quarter turns
    Place(PartKind, u8),
    Wire,
    Probe,
}

/// State of the breadboard view (not saved; the breadboard itself is in the project).
pub struct BbUi {
    pub cam: Camera,
    pub fitted: bool,
    pub tool: BbTool,
    /// holes picked so far for the part or wire being placed
    pub pending: Vec<Hole>,
    pub sel: Option<u64>,
    pub stim: Stimulus,
    pub state: SimState,
    pub running: bool,
    pub(super) last: Option<std::time::Instant>,
    pub sol: Option<Solution>,
    pub probes: [Option<Hole>; 2],
    pub hover: Option<Hole>,
    pub wire_color: WireColor,
    pub r_text: String,
    pub led: LedColor,
    pub c_text: String,
    pub elko: bool,
    pub diode: DiodeType,
    pub pot_text: String,
    pub cells: u8,
    pub supply: (f64, f64),
    pub board: BoardKind,
    scene: Option<(u64, Arc<ModelBuffers>, Vec<b3::Target>, Vec<(u64, V3)>, Vec<f32>)>,
    counter: u64,
    /// button held down with the mouse
    pub(super) held: Option<u64>,
    /// palette entries of the extended parts (with their edited settings) and the chosen one
    pub ext_palette: Vec<crate::pcb::bb_parts::ExtPart>,
    pub ext_sel: usize,
    /// simulated seconds per real second
    pub speed: f64,
    /// fraction of the wanted simulated time the last frame managed
    pub lag: f64,
    /// oscilloscope whose window is open
    pub scope_open: Option<u64>,
    /// breadboard before a slider drag in the panel (one undo step per drag)
    edit_before: Option<Breadboard>,
    add_pin: String,
}

impl Default for BbUi {
    fn default() -> Self {
        BbUi {
            cam: Camera::default(),
            fitted: false,
            tool: BbTool::Select,
            pending: vec![],
            sel: None,
            stim: Stimulus::default(),
            state: SimState::default(),
            running: true,
            last: None,
            sol: None,
            probes: [None, None],
            hover: None,
            wire_color: WireColor::Red,
            r_text: "220".into(),
            led: LedColor::Red,
            c_text: "100µ".into(),
            elko: true,
            diode: DiodeType::N4148,
            pot_text: "10k".into(),
            cells: 2,
            supply: (5.0, 0.5),
            board: BoardKind::ArduinoNano,
            scene: None,
            counter: 0,
            held: None,
            ext_palette: crate::pcb::bb_parts::catalogue(),
            ext_sel: 0,
            speed: 1.0,
            lag: 1.0,
            scope_open: None,
            edit_before: None,
            add_pin: String::new(),
        }
    }
}

fn c32(c: [f32; 3]) -> Color32 {
    Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8)
}

fn panel_section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(8.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    ui.painter().text(pos2(r.left() + 2.0, r.center().y), Align2::LEFT_CENTER, title, FontId::proportional(14.0), TEXT);
    ui.painter().line_segment([pos2(r.left(), r.bottom()), pos2(r.right(), r.bottom())], Stroke::new(1.0_f32, SEP));
    ui.add_space(3.0);
}

const MODES: [&str; 6] = ["Eingang", "Eingang mit Pull-up", "Ausgang HIGH", "Ausgang LOW", "Blinken 500 ms", "Folgt Eingang"];

fn mode_index(m: &Mode) -> usize {
    match m {
        Mode::Input => 0,
        Mode::Pullup => 1,
        Mode::High => 2,
        Mode::Low => 3,
        Mode::Blink(_) => 4,
        Mode::Follow { .. } => 5,
    }
}

impl App {
    fn bb(&self) -> &Breadboard {
        &self.pcb.project.breadboard
    }

    /// The part the palette would plug now.
    fn bb_palette_kind(&self, which: usize) -> Option<PartKind> {
        let u = &self.pcb.bb;
        Some(match which {
            0 => PartKind::Resistor { ohms: parse_ohms(&u.r_text).filter(|r| *r > 0.0)?, watts: 0.25 },
            1 => PartKind::Led { color: u.led },
            2 => PartKind::Diode { model: u.diode },
            3 => PartKind::Capacitor { farads: parse_farads(&u.c_text).filter(|c| *c > 0.0)?, electrolytic: u.elko, volts: if u.elko { 16.0 } else { 50.0 } },
            4 => PartKind::Button,
            5 => PartKind::Switch { on: false },
            6 => PartKind::Potentiometer { ohms: parse_ohms(&u.pot_text).filter(|r| *r > 0.0)?, pos: 0.5 },
            7 => PartKind::Battery9V,
            8 => PartKind::BatteryAA { cells: u.cells.clamp(1, 8) },
            9 => PartKind::LabSupply { volts: u.supply.0, amps: u.supply.1, on: true },
            10 => PartKind::Multimeter { mode: MeterMode::Volt },
            _ => PartKind::Board { kind: u.board, usb: true, programs: vec![] },
        })
    }

    fn bb_set_tool(&mut self, t: BbTool) {
        self.pcb.bb.tool = t;
        self.pcb.bb.pending.clear();
    }

    pub(super) fn bb_escape(&mut self) {
        if !self.pcb.bb.pending.is_empty() {
            self.pcb.bb.pending.clear();
        } else if self.pcb.bb.tool != BbTool::Select {
            self.pcb.bb.tool = BbTool::Select;
        } else {
            self.pcb.bb.sel = None;
            self.pcb.bb.probes = [None, None];
        }
    }

    pub(super) fn bb_delete_sel(&mut self) {
        if let Some(id) = self.pcb.bb.sel.take() {
            self.pcb_push();
            self.pcb.project.breadboard.remove(id);
            self.pcb.bb.stim.pressed.remove(&id);
        }
    }

    pub(super) fn bb_rotate(&mut self) {
        if let BbTool::Place(_, r) = &mut self.pcb.bb.tool {
            *r = (*r + 1) % 4;
            return;
        }
        // a fixed part: turn it about its first pin
        let Some(id) = self.pcb.bb.sel else { return };
        let Some(p) = self.bb().part(id).cloned() else { return };
        if !p.kind.fixed() {
            return;
        }
        for r in 1..4 {
            if let Ok(f) = self.bb().footprint(&p.kind, p.pins[0], r) {
                let mut test = self.bb().clone();
                if test.move_part(id, f.clone()).is_ok() && f != p.pins {
                    self.pcb_push();
                    let _ = self.pcb.project.breadboard.move_part(id, f);
                    return;
                }
            }
        }
        self.say("Das Bauteil lässt sich hier nicht drehen – Löcher belegt oder Rand erreicht.", MsgKind::Warning);
    }

    pub(super) fn bb_shortcuts(&mut self, ctx: &egui::Context) {
        let pressed = |k: egui::Key| ctx.input(|i| i.key_pressed(k));
        if pressed(egui::Key::Escape) {
            self.bb_escape();
        }
        if pressed(egui::Key::R) {
            self.bb_rotate();
        }
        if pressed(egui::Key::Delete) || pressed(egui::Key::Backspace) {
            self.bb_delete_sel();
        }
        if pressed(egui::Key::W) {
            self.bb_set_tool(BbTool::Wire);
        }
        if pressed(egui::Key::M) {
            self.bb_set_tool(BbTool::Probe);
        }
        if pressed(egui::Key::Space) {
            self.pcb.bb.running = !self.pcb.bb.running;
        }
    }

    fn bb_scene(&mut self) -> (Arc<ModelBuffers>, Vec<b3::Target>, Vec<(u64, V3)>, Vec<f32>) {
        let u = &self.pcb.bb;
        let bb = &self.pcb.project.breadboard;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        format!("{bb:?}").hash(&mut h);
        u.sel.hash(&mut h);
        let mut pressed: Vec<u64> = u.stim.pressed.iter().copied().collect();
        pressed.sort();
        pressed.hash(&mut h);
        u.probes.hash(&mut h);
        if let Some(s) = &u.sol {
            for p in &bb.parts {
                if let Some(st) = s.part(p.id) {
                    ((st.glow * 50.0) as i32).hash(&mut h);
                    st.damaged.hash(&mut h);
                    for l in &st.lamps {
                        l.0.hash(&mut h);
                        ((l.1 * 20.0) as i32).hash(&mut h);
                    }
                }
            }
            for (id, d) in &s.ext.devs {
                id.hash(&mut h);
                d.latch.hash(&mut h);
                ((d.angle * 10.0) as i32).hash(&mut h);
            }
        }
        let key = h.finish();
        if let Some((k, b, t, bodies, glass)) = &u.scene {
            if *k == key {
                return (b.clone(), t.clone(), bodies.clone(), glass.clone());
            }
        }
        let sc = b3::scene(bb, &SceneOpts { sol: u.sol.as_ref(), selected: u.sel, pressed: &u.stim.pressed, probes: u.probes });
        let u = &mut self.pcb.bb;
        u.counter += 1;
        let buf = Arc::new(ModelBuffers { generation: (1u64 << 61) + u.counter, solid: sc.solid, edges: vec![], bodies: Default::default(), dirty: None });
        self.pcb.bb.scene = Some((key, buf.clone(), sc.targets.clone(), sc.bodies.clone(), sc.glass.clone()));
        (buf, sc.targets, sc.bodies, sc.glass)
    }

    fn bb_hole_at(&self, local: (f32, f32), size: (f32, f32)) -> Option<Hole> {
        let (o, d) = self.pcb.bb.cam.ray(local, size);
        if d.y.abs() < 1e-9 {
            return None;
        }
        let t = (HEIGHT - o.y) / d.y;
        if t < 0.0 {
            return None;
        }
        let p = o + d * t;
        let bb = self.bb();
        bb.holes().into_iter().map(|h| (h, (b3::hole_world(bb.size, h) - p).length())).filter(|x| x.1 < 1.6).min_by(|a, b| a.1.partial_cmp(&b.1).unwrap()).map(|x| x.0)
    }

    fn bb_fit(&mut self, aspect: f32) {
        let bb = self.bb().clone();
        let sc_lo = b3::world(bb.size, -10.0, -10.0, 0.0);
        let mut lo = sc_lo;
        let mut hi = b3::world(bb.size, bb.size.length() + 10.0, WIDTH + 10.0, 25.0);
        for (_, c, d) in b3::lead_bodies(&bb) {
            lo = lo.min(c - d * 0.5);
            hi = hi.max(c + d * 0.5);
        }
        let mut b = crate::kernel::math::BBox::default();
        b.add(lo);
        b.add(hi);
        let cam = &mut self.pcb.bb.cam;
        cam.rot = glam::DQuat::from_axis_angle(V3::X, -52f64.to_radians());
        cam.fit(&b, aspect);
        cam.scale *= 0.8;
        self.pcb.bb.fitted = true;
    }

    pub(super) fn bb_view(&mut self, top: bool) {
        let cam = &mut self.pcb.bb.cam;
        cam.rot = if top { glam::DQuat::from_axis_angle(V3::X, -std::f64::consts::FRAC_PI_2) } else { glam::DQuat::from_axis_angle(V3::Y, 25f64.to_radians()) * glam::DQuat::from_axis_angle(V3::X, -45f64.to_radians()) };
    }

    /// A click on a hole with the current tool.
    fn bb_click_hole(&mut self, h: Hole) {
        let tool = self.pcb.bb.tool.clone();
        match tool {
            BbTool::Select => {
                self.pcb.bb.sel = None;
                // a hole shows its strip; nothing else to do
            }
            BbTool::Probe => {
                let u = &mut self.pcb.bb;
                if u.probes[0].is_none() || u.probes[1].is_some() {
                    u.probes = [Some(h), None];
                } else {
                    u.probes[1] = Some(h);
                }
            }
            BbTool::Wire => {
                if let Some(a) = self.pcb.bb.pending.first().copied() {
                    let mut test = self.bb().clone();
                    match test.add_wire(a, h, self.pcb.bb.wire_color) {
                        Ok(_) => {
                            self.pcb_push();
                            self.pcb.project.breadboard = test;
                            self.pcb.bb.pending.clear();
                        }
                        Err(e) => self.say(e, MsgKind::Warning),
                    }
                } else if self.bb().occupied().contains_key(&h) {
                    self.say(format!("Loch {h} ist schon belegt."), MsgKind::Warning);
                } else {
                    self.pcb.bb.pending = vec![h];
                }
            }
            BbTool::Place(kind, rot) => {
                let n = kind.pin_names().len();
                let pins = if kind.fixed() {
                    match self.bb().footprint(&kind, h, rot) {
                        Ok(f) => Some(f),
                        Err(e) => {
                            self.say(e, MsgKind::Warning);
                            return;
                        }
                    }
                } else {
                    let mut p = self.pcb.bb.pending.clone();
                    p.push(h);
                    if p.len() < n {
                        if self.bb().occupied().contains_key(&h) {
                            self.say(format!("Loch {h} ist schon belegt."), MsgKind::Warning);
                        } else {
                            self.pcb.bb.pending = p;
                        }
                        None
                    } else {
                        Some(p)
                    }
                };
                if let Some(pins) = pins {
                    let mut test = self.bb().clone();
                    match test.add_part(kind, pins) {
                        Ok(id) => {
                            self.pcb_push();
                            self.pcb.project.breadboard = test;
                            self.pcb.bb.pending.clear();
                            self.pcb.bb.sel = Some(id);
                        }
                        Err(e) => {
                            self.pcb.bb.pending.clear();
                            self.say(e, MsgKind::Warning);
                        }
                    }
                }
            }
        }
    }

    pub(super) fn bb_viewport(&mut self, ui: &mut egui::Ui) {
        let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        super::ui::no_hand(ui.ctx(), resp.id);
        self.viewport_size = (rect.width().max(1.0), rect.height().max(1.0));
        let size = self.viewport_size;
        self.bb_simulate(ui.ctx());
        if !self.pcb.bb.fitted || self.pcb.fit || self.fit_pending {
            self.bb_fit(size.0 / size.1);
            self.pcb.fit = false;
            self.fit_pending = false;
        }
        let local = |p: Pos2| (p.x - rect.min.x, p.y - rect.min.y);
        let pointer = ui.input(|i| i.pointer.clone());
        // targets and hover
        let (model, targets, bodies, glass) = self.bb_scene();
        let proj = self.pcb.bb.cam.projector(size);
        let to_screen = |p: V3| proj.project(p).map(|s| pos2(rect.min.x + s.0, rect.min.y + s.1));
        let hp = resp.hover_pos();
        let hover_target = hp.and_then(|h| targets.iter().filter_map(|t| to_screen(t.at).map(|s| (t.id, s.distance(h)))).filter(|x| x.1 < 16.0).min_by(|a, b| a.1.partial_cmp(&b.1).unwrap()).map(|x| x.0));
        self.pcb.bb.hover = hp.and_then(|h| self.bb_hole_at(local(h), size));
        let selecting = self.pcb.bb.tool == BbTool::Select;
        // hold a button down with the mouse
        let target_button = hover_target.filter(|id| matches!(self.bb().part(*id).map(|p| &p.kind), Some(PartKind::Button)));
        if selecting && pointer.primary_pressed() && resp.hovered() {
            if let Some(b) = target_button {
                self.pcb.bb.held = Some(b);
                self.pcb.bb.stim.pressed.insert(b);
            }
        }
        if !pointer.primary_down() {
            if let Some(b) = self.pcb.bb.held.take() {
                self.pcb.bb.stim.pressed.remove(&b);
            }
        }
        // navigation
        let cam = &mut self.pcb.bb.cam;
        cam.depth = 4000.0;
        // while a push button is held down with the mouse, the left button does not turn the view
        navinput::read(ui, &resp, navinput::View::Space { left: self.pcb.bb.held.is_none() }, true).apply(cam, rect);
        // clicks
        if resp.clicked() {
            let tool = self.pcb.bb.tool.clone();
            match (tool, hover_target, self.pcb.bb.hover) {
                (BbTool::Select, Some(id), _) => {
                    self.pcb.bb.sel = Some(id);
                    if let Some(PartKind::Ext(crate::pcb::bb_parts::ExtPart::Scope { .. })) = self.bb().part(id).map(|p| &p.kind) {
                        self.pcb.bb.scope_open = Some(id);
                    }
                    if let Some(PartKind::Switch { .. }) = self.bb().part(id).map(|p| &p.kind) {
                        self.pcb_push();
                        if let Some(PartKind::Switch { on }) = self.pcb.project.breadboard.part_mut(id).map(|p| &mut p.kind) {
                            *on = !*on;
                        }
                    }
                }
                (_, _, Some(h)) => self.bb_click_hole(h),
                (BbTool::Select, None, None) => self.pcb.bb.sel = None,
                _ => {}
            }
        }
        if resp.secondary_clicked() {
            self.bb_escape();
        }
        // ---- frame
        let cam = self.pcb.bb.cam;
        let frame = FrameData {
            mvp: cam.proj(size.0 / size.1) * cam.view(),
            view: cam.view(),
            model,
            color: [1.0, 1.0, 1.0],
            opacity: 1.0,
            style: Style::Shaded,
            section: None,
            hl_tris: Arc::new(vec![]),
            hl_color: [0.0; 4],
            hover_tris: Arc::new(vec![]),
            overlay: Arc::new(vec![]),
            lines: vec![],
            glass,
            depth_bias: 0.0004,
        };
        let painter = ui.painter_at(rect);
        super::ui::graphics_background_bg(&painter, rect, self.creo.bg);
        if let Some(rend) = &self.renderer {
            let rend = rend.clone();
            let frame = Arc::new(frame);
            let cb = eframe::egui_glow::CallbackFn::new(move |_info, p| {
                rend.lock().unwrap().paint(p.gl(), &frame);
            });
            painter.add(egui::PaintCallback { rect, callback: Arc::new(cb) });
        }
        self.bb_overlays(&painter, rect, &to_screen, hover_target, &bodies);
        self.bb_ext_overlays(&painter, rect, &to_screen);
        self.bb_scope_window(ui.ctx());
    }

    fn bb_overlays(&self, painter: &egui::Painter, rect: Rect, to_screen: &dyn Fn(V3) -> Option<Pos2>, hover_target: Option<u64>, bodies: &[(u64, V3)]) {
        let u = &self.pcb.bb;
        let bb = self.bb();
        let size = bb.size;
        let px_per_mm = rect.height() / (2.0 * u.cam.scale as f32);
        // printed numbers and letters once they are big enough to read
        if px_per_mm > 2.6 {
            let fs = (px_per_mm * 1.5).clamp(8.0, 15.0);
            for (t, p) in b3::labels(bb) {
                if let Some(s) = to_screen(p) {
                    let col = match t.as_str() {
                        "+" => Color32::from_rgb(200, 30, 26),
                        "−" => Color32::from_rgb(30, 60, 200),
                        _ => Color32::from_rgb(120, 120, 116),
                    };
                    painter.text(s, Align2::CENTER_CENTER, t, FontId::proportional(fs), col);
                }
            }
        }
        let sol = u.sol.as_ref();
        // the strip under the cursor and its voltage
        if let Some(h) = u.hover {
            if hover_target.is_none() || u.tool != BbTool::Select {
                for x in bb.strip_holes(h) {
                    if let Some(s) = to_screen(b3::hole_world(size, x)) {
                        painter.circle_stroke(s, (px_per_mm * 0.9).max(2.5), Stroke::new(1.2_f32, Color32::from_rgb(40, 170, 230)));
                    }
                }
                if let Some(s) = to_screen(b3::hole_world(size, h)) {
                    painter.circle_filled(s, (px_per_mm * 0.9).max(3.0), Color32::from_rgba_unmultiplied(255, 200, 30, 200));
                    let mut text = h.name();
                    if let Some(name) = bb.occupied().get(&h) {
                        text.push_str(&format!(" · {name}"));
                    }
                    if let Some(v) = sol.and_then(|s| s.voltage(h)) {
                        text.push_str(&format!(" · {}", fmt_v(v)));
                    }
                    label_box(painter, s + vec2(12.0, -14.0), &text, Color32::from_rgb(30, 30, 34));
                }
            }
        }
        // what is being placed
        if let (Some(h), BbTool::Place(kind, rot)) = (u.hover, &u.tool) {
            if kind.fixed() {
                let ok = bb.footprint(kind, h, *rot);
                if let Ok(f) = &ok {
                    let free = { bb.clone().add_part(kind.clone(), f.clone()).is_ok() };
                    for x in f {
                        if let Some(s) = to_screen(b3::hole_world(size, *x)) {
                            painter.circle_filled(s, (px_per_mm * 0.8).max(2.5), if free { Color32::from_rgba_unmultiplied(40, 200, 80, 200) } else { Color32::from_rgba_unmultiplied(230, 40, 30, 200) });
                        }
                    }
                }
            }
        }
        if let (Some(first), Some(h)) = (u.pending.last(), u.hover) {
            if let (Some(a), Some(b)) = (to_screen(b3::hole_world(size, *first)), to_screen(b3::hole_world(size, h))) {
                let col = if u.tool == BbTool::Wire { c32(u.wire_color.rgb()) } else { Color32::from_rgb(255, 170, 0) };
                painter.line_segment([a, b], Stroke::new(3.0_f32, col));
            }
        }
        for h in &u.pending {
            if let Some(s) = to_screen(b3::hole_world(size, *h)) {
                painter.circle_stroke(s, 6.0, Stroke::new(2.0_f32, Color32::from_rgb(255, 150, 0)));
            }
        }
        // instrument displays
        for (id, c) in bodies {
            let Some(p) = bb.part(*id) else { continue };
            let Some(st) = sol.and_then(|s| s.part(*id)) else { continue };
            let Some(reading) = &st.reading else { continue };
            let at = match p.kind {
                PartKind::Multimeter { .. } => *c + V3::new(0.0, 8.7, -46.0),
                PartKind::LabSupply { .. } => {
                    let toward = if c.z < 0.0 { 1.0 } else { -1.0 };
                    *c + V3::new(-15.0, 11.5, toward * 35.5)
                }
                _ => continue,
            };
            if let Some(s) = to_screen(at) {
                let fs = (px_per_mm * 5.0).clamp(11.0, 26.0);
                let galley = painter.layout_no_wrap(reading.clone(), FontId::monospace(fs), Color32::from_rgb(20, 24, 18));
                let r = Rect::from_center_size(s, galley.size() + vec2(12.0, 6.0));
                let bg = if matches!(p.kind, PartKind::Multimeter { .. }) { Color32::from_rgb(170, 186, 160) } else { Color32::from_rgb(20, 40, 24) };
                let fg = if matches!(p.kind, PartKind::Multimeter { .. }) { Color32::from_rgb(20, 24, 18) } else { Color32::from_rgb(90, 255, 120) };
                painter.rect_filled(r, 3.0, bg);
                painter.text(r.center(), Align2::CENTER_CENTER, reading, FontId::monospace(fs), fg);
            }
        }
        // probes
        let mut y = rect.top() + 10.0;
        let line = |y: &mut f32, text: &str, col: Color32| {
            label_box(painter, pos2(rect.left() + 12.0, *y), text, col);
            *y += 22.0;
        };
        line(&mut y, &format!("Breadboard · {} · {}", size.label(), if u.running { "Simulation läuft" } else { "Simulation angehalten" }), Color32::from_rgb(30, 30, 34));
        if let [Some(r), b] = u.probes {
            let text = match (b, sol) {
                (Some(b), Some(s)) => match s.between(r, b) {
                    Some(v) => format!("Messspitzen rot {r} · schwarz {b}: {}", fmt_v(v)),
                    None => format!("Messspitzen rot {r} · schwarz {b}: offen (keine Verbindung zur Quelle)"),
                },
                (None, Some(s)) => match s.voltage(r) {
                    Some(v) => format!("Messspitze rot {r} gegen Masse: {} – schwarze Spitze setzen", fmt_v(v)),
                    None => format!("Messspitze rot {r}: offen"),
                },
                _ => String::new(),
            };
            line(&mut y, &text, Color32::from_rgb(170, 20, 16));
        }
        if let Some(s) = sol {
            for w in s.warnings.iter().take(6) {
                line(&mut y, &format!("⚠ {w}"), Color32::from_rgb(200, 40, 20));
            }
        }
        let hint = match &u.tool {
            BbTool::Select => "Klick auf ein Bauteil wählt es · Taster gedrückt halten · Schiebeschalter umschalten · Ziehen dreht die Ansicht",
            BbTool::Wire => {
                if u.pending.is_empty() {
                    "Draht: erstes Loch anklicken"
                } else {
                    "Draht: zweites Loch anklicken (Esc bricht ab)"
                }
            }
            BbTool::Probe => "Messspitzen: rote Spitze, dann schwarze Spitze in ein Loch stecken",
            BbTool::Place(k, _) if k.fixed() => "Bauteil: Loch für Pin 1 anklicken (R dreht)",
            BbTool::Place(k, _) if k.leads() => "Anschlussleitungen: Loch für Plus/rot, dann für Minus/schwarz anklicken",
            BbTool::Place(..) => "Bauteil: Loch für das erste Bein, dann für das zweite Bein anklicken",
        };
        label_box(painter, pos2(rect.left() + 12.0, rect.bottom() - 30.0), hint, Color32::from_rgb(60, 64, 70));
        if let Some(id) = hover_target.filter(|_| u.tool == BbTool::Select) {
            if let (Some(p), Some(hp)) = (bb.part(id), painter.ctx().pointer_hover_pos()) {
                let st = sol.and_then(|s| s.part(id)).map(|s| s.status.clone()).unwrap_or_default();
                label_box(painter, hp + vec2(14.0, 8.0), &format!("{} · {} · {}", p.label, p.kind.name(), st), Color32::from_rgb(30, 30, 34));
            } else if let (Some(w), Some(hp)) = (bb.wires.iter().find(|w| w.id == id), painter.ctx().pointer_hover_pos()) {
                label_box(painter, hp + vec2(14.0, 8.0), &format!("Draht {} · {} → {} · {}", w.id, w.a, w.b, w.color.name()), Color32::from_rgb(30, 30, 34));
            }
        }
    }

    pub(super) fn bb_ribbon(&mut self, ui: &mut egui::Ui) {
        let tool = self.pcb.bb.tool.clone();
        group(ui, "Bestücken", |ui| {
            if large(ui, Icon::SkSelect, "Auswählen", true, tool == BbTool::Select).on_hover_text("Bauteile wählen, Taster drücken, Schalter umlegen (Esc)").clicked() {
                self.bb_set_tool(BbTool::Select);
            }
            if large(ui, Icon::PcbWire, "Draht\nziehen", true, tool == BbTool::Wire).on_hover_text("Drahtbrücke von Loch zu Loch stecken (W)").clicked() {
                self.bb_set_tool(BbTool::Wire);
            }
            if large(ui, Icon::PcbErc, "Mess-\nspitzen", true, tool == BbTool::Probe).on_hover_text("Spannung zwischen zwei Löchern messen (M)").clicked() {
                self.bb_set_tool(BbTool::Probe);
            }
            stack(ui, |ui| {
                if small(ui, Icon::PcbFlip, "Drehen", true, false).on_hover_text("Bauteil um 90° drehen (R)").clicked() {
                    self.bb_rotate();
                }
                if small(ui, Icon::Delete, "Löschen", self.pcb.bb.sel.is_some(), false).on_hover_text("Gewähltes Bauteil oder Draht entfernen (Entf)").clicked() {
                    self.bb_delete_sel();
                }
            });
        });
        group(ui, "Simulation", |ui| {
            let running = self.pcb.bb.running;
            if large(ui, Icon::PcbErc, if running { "Läuft\n(anhalten)" } else { "Starten" }, true, running).on_hover_text("Schaltung live simulieren: LEDs leuchten, Kondensatoren laden (Leertaste)").clicked() {
                self.pcb.bb.running = !running;
            }
            stack(ui, |ui| {
                if small(ui, Icon::PcbUpdate, "Zurücksetzen", true, false).on_hover_text("Kondensatoren entladen, Zeit auf 0").clicked() {
                    self.pcb.bb.state = SimState::default();
                    self.pcb.bb.stim.time = 0.0;
                }
            });
        });
        group(ui, "Steckbrett", |ui| {
            let mut pick: Option<Breadboard> = None;
            ui.menu_button("Beispiel-\nschaltungen", |ui| {
                for ex in crate::pcb::bb_examples::examples() {
                    if ui.button(ex.title).on_hover_text(ex.description).clicked() {
                        pick = Some((ex.build)());
                        ui.close_menu();
                    }
                }
            })
            .response
            .on_hover_text("Fertige Schaltungen zum Ausprobieren: LED, NE555-Blinker, Transistor, MOSFET, Spannungsregler, Op-Amp, Logik, Relais, RC-Filter, 7-Segment, Zener");
            if let Some(bb) = pick {
                self.pcb_push();
                self.pcb.project.breadboard = bb;
                self.pcb.bb.state = SimState::default();
                self.pcb.bb.stim.time = 0.0;
                self.pcb.bb.fitted = false;
            }
            stack(ui, |ui| {
                if small(ui, Icon::PcbKicad, "Speichern …", !self.bb().is_empty(), false).on_hover_text("Steckbrett als .breadboard.json speichern").clicked() {
                    self.bb_save_file();
                }
                if small(ui, Icon::PcbKicad, "Öffnen …", true, false).on_hover_text("Steckbrett aus einer .breadboard.json laden").clicked() {
                    self.bb_open_file();
                }
                if small(ui, Icon::Delete, "Leeren", !self.bb().is_empty(), false).on_hover_text("Alle Bauteile und Drähte abziehen").clicked() {
                    self.pcb_push();
                    let size = self.bb().size;
                    self.pcb.project.breadboard = Breadboard::new(size);
                    self.pcb.bb.sel = None;
                }
            });
        });
        group(ui, "Ansicht", |ui| {
            stack(ui, |ui| {
                if small(ui, Icon::ViewTop, "Von oben", true, false).clicked() {
                    self.bb_view(true);
                }
                if small(ui, Icon::SavedViews, "Schräg", true, false).clicked() {
                    self.bb_view(false);
                }
                if small(ui, Icon::Refit, "Einpassen", true, false).clicked() {
                    self.pcb.bb.fitted = false;
                }
            });
        });
    }

    fn bb_save_file(&mut self) {
        let (dir, name) = (self.pcb.dir.clone().unwrap_or_else(|| self.work_dir()), format!("{}.breadboard.json", self.pcb.project.name));
        self.pick(super::creo::PickMode::Save, "Steckbrett speichern", "Steckbrett (.json)", &["json"], Some(dir), &name, |app, path| app.bb_save_to(path));
    }

    fn bb_save_to(&mut self, path: std::path::PathBuf) {
        match std::fs::write(&path, self.bb().to_json()) {
            Ok(_) => self.say(format!("Steckbrett gespeichert: {}", path.display()), MsgKind::Success),
            Err(e) => self.say(format!("Speichern fehlgeschlagen: {e}"), MsgKind::Error),
        }
    }

    fn bb_open_file(&mut self) {
        let dir = self.pcb.dir.clone().unwrap_or_else(|| self.work_dir());
        self.pick(super::creo::PickMode::Open, "Steckbrett öffnen", "Steckbrett (.json)", &["json"], Some(dir), "", |app, path| app.bb_open_from(path));
    }

    fn bb_open_from(&mut self, path: std::path::PathBuf) {
        match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|s| Breadboard::from_json(&s)) {
            Ok(b) => {
                self.pcb_push();
                self.pcb.project.breadboard = b;
                self.pcb.bb.sel = None;
                self.pcb.bb.fitted = false;
            }
            Err(e) => self.say(format!("Steckbrett konnte nicht geladen werden: {e}"), MsgKind::Error),
        }
    }

    pub(super) fn bb_panel(&mut self, ui: &mut egui::Ui) {
        let before = self.bb().clone();
        panel_section(ui, "Steckbrett");
        ui.horizontal(|ui| {
            let mut size = self.pcb.project.breadboard.size;
            for s in [BoardSize::Full, BoardSize::Half] {
                ui.selectable_value(&mut size, s, if s == BoardSize::Full { "830 Kontakte" } else { "400 Kontakte" });
            }
            if size != self.bb().size {
                let fits = self.bb().parts.iter().flat_map(|p| p.pins.iter()).chain(self.bb().wires.iter().flat_map(|w| [&w.a, &w.b])).all(|h| Breadboard::new(size).valid(*h));
                if fits {
                    self.pcb.project.breadboard.size = size;
                    self.pcb.bb.fitted = false;
                } else {
                    self.say("Nicht alle Bauteile passen auf das kleinere Steckbrett.", MsgKind::Warning);
                }
            }
        });
        dlgkit::check(ui, &mut self.pcb.project.breadboard.split_rails, "Versorgungsschienen in der Mitte geteilt");
        ui.label(egui::RichText::new("Reihen a–e und f–j je Spalte verbunden · Mittelkanal 7,62 mm · Raster 2,54 mm").size(11.5).color(Color32::from_rgb(110, 116, 124)));

        panel_section(ui, "Bauteile stecken");
        let names = ["Widerstand", "LED", "Diode", "Kondensator", "Taster", "Schiebeschalter", "Potentiometer", "9-V-Batterie", "AA-Batteriehalter", "Labornetzteil", "Multimeter", "Mikrocontroller"];
        for (k, name) in names.iter().enumerate() {
            let kind = self.bb_palette_kind(k);
            let active = matches!((&self.pcb.bb.tool, &kind), (BbTool::Place(a, _), Some(b)) if std::mem::discriminant(a) == std::mem::discriminant(b));
            ui.horizontal(|ui| {
                let resp = ui.add_sized(vec2(118.0, 22.0), egui::Button::new(*name).selected(active));
                match k {
                    0 => {
                        ui.add_sized(vec2(64.0, 20.0), egui::TextEdit::singleline(&mut self.pcb.bb.r_text).hint_text("220"));
                        ui.label("Ω");
                    }
                    1 => {
                        dlgkit::list("bb_led").selected_text(self.pcb.bb.led.name()).width(70.0).show_ui(ui, |ui| {
                            for c in LedColor::ALL {
                                ui.selectable_value(&mut self.pcb.bb.led, c, c.name());
                            }
                        });
                    }
                    2 => {
                        ui.selectable_value(&mut self.pcb.bb.diode, DiodeType::N4148, "1N4148");
                        ui.selectable_value(&mut self.pcb.bb.diode, DiodeType::N4007, "1N4007");
                    }
                    3 => {
                        ui.add_sized(vec2(56.0, 20.0), egui::TextEdit::singleline(&mut self.pcb.bb.c_text).hint_text("100n"));
                        dlgkit::check(ui, &mut self.pcb.bb.elko, "Elko");
                    }
                    6 => {
                        ui.add_sized(vec2(64.0, 20.0), egui::TextEdit::singleline(&mut self.pcb.bb.pot_text).hint_text("10k"));
                        ui.label("Ω");
                    }
                    8 => {
                        ui.add(egui::DragValue::new(&mut self.pcb.bb.cells).range(1..=8).suffix(" × AA"));
                    }
                    9 => {
                        ui.add(egui::DragValue::new(&mut self.pcb.bb.supply.0).range(0.0..=30.0).speed(0.1).suffix(" V"));
                        ui.add(egui::DragValue::new(&mut self.pcb.bb.supply.1).range(0.01..=5.0).speed(0.01).suffix(" A"));
                    }
                    11 => {
                        dlgkit::list("bb_board").selected_text(self.pcb.bb.board.name()).width(110.0).show_ui(ui, |ui| {
                            for b in BOARDS {
                                ui.selectable_value(&mut self.pcb.bb.board, b, b.name());
                            }
                        });
                    }
                    _ => {}
                }
                if resp.clicked() {
                    match kind {
                        Some(k) => self.bb_set_tool(BbTool::Place(k, 0)),
                        None => self.say("Ungültiger Wert – z. B. 220, 4k7, 100n, 10µ.", MsgKind::Warning),
                    }
                }
            });
        }
        self.bb_ext_palette(ui);
        // keep the tool's part in step with edited values
        if let BbTool::Place(cur, rot) = self.pcb.bb.tool.clone() {
            for k in 0..12 {
                if let Some(nk) = self.bb_palette_kind(k) {
                    if std::mem::discriminant(&nk) == std::mem::discriminant(&cur) && nk != cur {
                        self.pcb.bb.tool = BbTool::Place(nk, rot);
                    }
                }
            }
        }

        panel_section(ui, "Verkabeln und Messen");
        ui.horizontal_wrapped(|ui| {
            for c in WireColor::ALL {
                let (r, resp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
                ui.painter().rect_filled(r.shrink(2.0), 3.0, c32(c.rgb()));
                if self.pcb.bb.wire_color == c {
                    ui.painter().rect_stroke(r, 3.0, Stroke::new(2.0_f32, Color32::from_rgb(255, 160, 0)), egui::StrokeKind::Inside);
                }
                if resp.on_hover_text(c.name()).clicked() {
                    self.pcb.bb.wire_color = c;
                    self.bb_set_tool(BbTool::Wire);
                }
            }
        });
        ui.horizontal(|ui| {
            if ui.selectable_label(self.pcb.bb.tool == BbTool::Wire, "Draht ziehen (W)").clicked() {
                self.bb_set_tool(BbTool::Wire);
            }
            if ui.selectable_label(self.pcb.bb.tool == BbTool::Probe, "Messspitzen (M)").clicked() {
                self.bb_set_tool(BbTool::Probe);
            }
        });

        if let Some(id) = self.pcb.bb.sel {
            self.bb_properties(ui, id);
        }

        panel_section(ui, "Simulation");
        ui.horizontal(|ui| {
            let running = self.pcb.bb.running;
            if ui.button(if running { "⏸ Anhalten" } else { "▶ Starten" }).clicked() {
                self.pcb.bb.running = !running;
            }
            if ui.button("Zurücksetzen").clicked() {
                self.pcb.bb.state = SimState::default();
                self.pcb.bb.stim.time = 0.0;
            }
            ui.label(format!("t = {}", crate::pcb::bb_parts::time_text(self.pcb.bb.state.time.max(self.pcb.bb.stim.time))));
        });
        self.bb_ext_sim_panel(ui);
        if let Some(sol) = self.pcb.bb.sol.clone() {
            for w in &sol.warnings {
                ui.label(egui::RichText::new(format!("⚠ {w}")).color(Color32::from_rgb(200, 40, 20)).size(12.5));
            }
            let parts = self.bb().parts.clone();
            let mut pick = None;
            for p in &parts {
                let st = sol.part(p.id).map(|s| s.status.clone()).unwrap_or_default();
                let sel = self.pcb.bb.sel == Some(p.id);
                let resp = ui.add(egui::Button::new(egui::RichText::new(format!("{} · {}", p.label, st)).size(12.5)).frame(false).selected(sel));
                if resp.on_hover_text(p.kind.name()).clicked() {
                    pick = Some(p.id);
                }
            }
            if let Some(id) = pick {
                self.pcb.bb.sel = Some(id);
            }
            if parts.is_empty() {
                ui.label("Noch keine Bauteile – links eins wählen und ins Steckbrett klicken, oder „Beispielschaltung“.");
            }
        }

        // one undo step per edit (a slider drag counts as one)
        if *self.bb() != before && self.pcb.bb.edit_before.is_none() {
            self.pcb.bb.edit_before = Some(before);
        }
        if self.pcb.bb.edit_before.is_some() && !ui.ctx().input(|i| i.pointer.any_down()) {
            let b = self.pcb.bb.edit_before.take().unwrap();
            if b != *self.bb() {
                let mut snap = self.pcb.project.clone();
                snap.breadboard = b;
                self.pcb_push_snapshot(snap);
            }
        }
    }

    fn bb_properties(&mut self, ui: &mut egui::Ui, id: u64) {
        if let Some(w) = self.bb().wires.iter().find(|w| w.id == id).cloned() {
            panel_section(ui, &format!("Draht {}", w.id));
            ui.label(format!("{} → {}", w.a, w.b));
            ui.horizontal_wrapped(|ui| {
                for c in WireColor::ALL {
                    let (r, resp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
                    ui.painter().rect_filled(r.shrink(2.0), 3.0, c32(c.rgb()));
                    if resp.clicked() {
                        if let Some(x) = self.pcb.project.breadboard.wires.iter_mut().find(|x| x.id == id) {
                            x.color = c;
                        }
                    }
                }
            });
            if ui.button("Draht abziehen").clicked() {
                self.bb_delete_sel();
            }
            return;
        }
        let Some(p) = self.bb().part(id).cloned() else {
            self.pcb.bb.sel = None;
            return;
        };
        panel_section(ui, &format!("{} · {}", p.label, p.kind.name()));
        let pins: Vec<String> = p.kind.pin_names().iter().zip(&p.pins).map(|(n, h)| format!("{n}: {h}")).collect();
        if pins.len() <= 5 {
            ui.label(pins.join(" · "));
        } else if matches!(p.kind, PartKind::Ext(_)) {
            ui.label(egui::RichText::new(format!("Pin 1 in {} · Pin {} in {}", p.pins[0], p.pins.len(), p.pins[p.pins.len() - 1])).size(12.0));
        }
        let bb = &mut self.pcb.project.breadboard;
        let Some(part) = bb.part_mut(id) else { return };
        match &mut part.kind {
            PartKind::Resistor { ohms, watts } => {
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(ohms).range(0.1..=1e8).speed(10.0).suffix(" Ω"));
                    ui.add(egui::DragValue::new(watts).range(0.0625..=10.0).speed(0.01).suffix(" W"));
                });
            }
            PartKind::Led { color } => {
                ui.horizontal(|ui| {
                    for c in LedColor::ALL {
                        ui.selectable_value(color, c, c.name());
                    }
                });
                let (vf, _) = led_rating(*color);
                ui.label(format!("Flussspannung {} bei 20 mA · Anode A ist das lange Bein", fmt_v(vf)));
            }
            PartKind::Diode { model } => {
                ui.horizontal(|ui| {
                    ui.selectable_value(model, DiodeType::N4148, "1N4148");
                    ui.selectable_value(model, DiodeType::N4007, "1N4007");
                });
                ui.label("Kathode K am Ring");
            }
            PartKind::Capacitor { farads, electrolytic, volts } => {
                let mut uf = *farads * 1e6;
                ui.horizontal(|ui| {
                    if ui.add(egui::DragValue::new(&mut uf).range(1e-6..=10000.0).speed(0.1).suffix(" µF")).changed() {
                        *farads = uf * 1e-6;
                    }
                    ui.add(egui::DragValue::new(volts).range(1.0..=630.0).suffix(" V"));
                    dlgkit::check(ui, electrolytic, "Elko (gepolt)");
                });
            }
            PartKind::Button => {
                ui.label("Im Modus „Auswählen“ mit der Maus gedrückt halten. Pins 1–2 und 3–4 sind immer verbunden.");
            }
            PartKind::Switch { on } => {
                dlgkit::check(ui, on, "Ein (C mit 2 verbunden)");
            }
            PartKind::Potentiometer { ohms, pos } => {
                ui.add(egui::DragValue::new(ohms).range(10.0..=1e7).speed(100.0).suffix(" Ω"));
                ui.add(egui::Slider::new(pos, 0.0..=1.0).text("Schleifer"));
            }
            PartKind::Battery9V | PartKind::BatteryAA { .. } => {
                ui.label("Rote Leitung: Plus, schwarze Leitung: Minus.");
            }
            PartKind::LabSupply { volts, amps, on } => {
                ui.horizontal(|ui| {
                    dlgkit::check(ui, on, "Ausgang ein");
                    ui.add(egui::DragValue::new(volts).range(0.0..=30.0).speed(0.05).suffix(" V"));
                    ui.add(egui::DragValue::new(amps).range(0.01..=5.0).speed(0.01).suffix(" A"));
                });
                ui.label("Konstantspannung, bei Erreichen der Strombegrenzung Konstantstrom (CC).");
            }
            PartKind::Multimeter { mode } => {
                ui.horizontal(|ui| {
                    for m in [MeterMode::Volt, MeterMode::Ampere, MeterMode::Ohm] {
                        ui.selectable_value(mode, m, m.name());
                    }
                });
                ui.label("Rote Spitze an V/Ω/A, schwarze an COM. Strom nur in Reihe messen!");
            }
            PartKind::Board { kind, usb, programs } => {
                dlgkit::check(ui, usb, "USB-Kabel eingesteckt");
                ui.label(egui::RichText::new(kind.description()).size(11.5));
                let mut remove = None;
                for (k, pr) in programs.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(&pr.pin).monospace());
                        let mut idx = mode_index(&pr.mode);
                        dlgkit::list(("bb_mode", id, k)).selected_text(MODES[idx]).width(130.0).show_ui(ui, |ui| {
                            for (i, m) in MODES.iter().enumerate() {
                                ui.selectable_value(&mut idx, i, *m);
                            }
                        });
                        if idx != mode_index(&pr.mode) {
                            pr.mode = match idx {
                                0 => Mode::Input,
                                1 => Mode::Pullup,
                                2 => Mode::High,
                                3 => Mode::Low,
                                4 => Mode::Blink(500),
                                _ => Mode::Follow { input: String::new(), invert: false },
                            };
                        }
                        if let Mode::Follow { input, invert } = &mut pr.mode {
                            ui.add_sized(vec2(50.0, 20.0), egui::TextEdit::singleline(input).hint_text("D2"));
                            dlgkit::check(ui, invert, "invertiert");
                        }
                        if let Mode::Blink(ms) = &mut pr.mode {
                            ui.add(egui::DragValue::new(ms).range(10..=10000).suffix(" ms"));
                        }
                        if ui.small_button("✕").clicked() {
                            remove = Some(k);
                        }
                    });
                }
                if let Some(k) = remove {
                    programs.remove(k);
                }
                let k = *kind;
                let add = &mut self.pcb.bb.add_pin;
                ui.horizontal(|ui| {
                    ui.add_sized(vec2(60.0, 20.0), egui::TextEdit::singleline(add).hint_text("D13"));
                    if ui.button("Pin programmieren").clicked() {
                        let pin = add.trim().to_uppercase();
                        if k.is_gpio(&pin) && !programs.iter().any(|p| p.pin == pin) {
                            programs.push(PinProgram { pin, mode: Mode::High });
                            add.clear();
                        }
                    }
                });
            }
            PartKind::Ext(e) => {
                ui.label(egui::RichText::new(e.description()).size(11.5));
                super::breadboard_ext::ext_props(ui, e, id);
            }
        }
        if p.broken {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Defekt durch Überlastung").color(Color32::from_rgb(200, 40, 20)).strong());
                if ui.button("Ersetzen").on_hover_text("Ein neues Bauteil derselben Sorte einstecken").clicked() {
                    self.pcb.project.breadboard.repair(id);
                }
            });
        }
        if matches!(p.kind, PartKind::Ext(crate::pcb::bb_parts::ExtPart::Scope { .. })) && ui.button("Bildschirm öffnen").clicked() {
            self.pcb.bb.scope_open = Some(id);
        }
        if let Some(st) = self.pcb.bb.sol.as_ref().and_then(|s| s.part(id)) {
            ui.label(egui::RichText::new(&st.status).color(if st.damaged { Color32::from_rgb(200, 40, 20) } else { TEXT }));
        }
        ui.horizontal(|ui| {
            if p.kind.fixed() && ui.button("Drehen (R)").clicked() {
                self.bb_rotate();
            }
            if ui.button("Abziehen (Entf)").clicked() {
                self.bb_delete_sel();
            }
        });
    }
}

fn label_box(painter: &egui::Painter, at: Pos2, text: &str, col: Color32) {
    let galley = painter.layout_no_wrap(text.to_string(), FontId::proportional(13.0), col);
    let r = Rect::from_min_size(at, galley.size() + vec2(10.0, 6.0));
    painter.rect_filled(r, 3.0, Color32::from_rgba_unmultiplied(255, 255, 255, 225));
    painter.galley(at + vec2(5.0, 3.0), galley, col);
}
