//! Small feedback animations: hover fades, buttons that give a little when pressed, ticks that
//! draw themselves. They only change how a widget is painted, never its size or place, and
//! ask for new frames only while something moves (an idle window stays idle).

use eframe::egui::{self, vec2, Color32, Pos2, Rect, Response, Stroke};

/// Appearing is quick so the interface never feels late; letting go is a little softer.
const IN: f32 = 0.06;
const OUT: f32 = 0.15;
const TOGGLE: f32 = 0.13;
/// How much an icon shrinks while its button is held down.
const SINK: f32 = 0.12;

fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

/// Colour between `a` (t = 0) and `b` (t = 1); both opaque.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// 0 … 1: how far the hover look of a widget has faded in.
pub fn hover(resp: &Response, enabled: bool) -> f32 {
    if !enabled {
        return 0.0;
    }
    let on = resp.hovered();
    resp.ctx.animate_bool_with_time(resp.id.with("anim_hover"), on, if on { IN } else { OUT })
}

/// 0 … 1: how far a button is pressed; it comes back softly after the click.
pub fn press(resp: &Response, enabled: bool) -> f32 {
    if !enabled {
        return 0.0;
    }
    // a quick tap can go down and up within one frame: the click itself counts as well
    let on = resp.is_pointer_button_down_on() || resp.clicked();
    resp.ctx.animate_bool_with_time(resp.id.with("anim_press"), on, if on { IN } else { OUT })
}

/// The rectangle of an icon, slightly smaller while its button is pressed (`t` from `press`).
pub fn sink(r: Rect, t: f32) -> Rect {
    Rect::from_center_size(r.center(), r.size() * (1.0 - SINK * t))
}

/// 0 … 1 for something switched on or off (tick, radio dot, tab, tree arrow). Appears finished
/// the first time it is shown. `id` should name the thing, not only its place in the window.
pub fn toggle(ctx: &egui::Context, id: egui::Id, on: bool) -> f32 {
    ease(ctx.animate_bool_with_time(id.with("anim_toggle"), on, TOGGLE))
}

/// Hover background of rows and flat buttons.
pub fn hover_fill(p: &egui::Painter, r: Rect, radius: f32, resp: &Response, enabled: bool, col: Color32) {
    let t = hover(resp, enabled);
    if t > 0.0 {
        p.rect_filled(r, radius, col.gamma_multiply(t));
    }
}

/// 0 … 1 over `secs` after `key` changed; 1 (at rest) for the first key seen.
pub fn since_change(ctx: &egui::Context, id: egui::Id, key: u64, secs: f32) -> f32 {
    let now = ctx.input(|i| i.time);
    let start = ctx.data_mut(|d| {
        let s = d.get_temp_mut_or_insert_with(id, || (key, f64::NEG_INFINITY));
        if s.0 != key {
            *s = (key, now);
        }
        s.1
    });
    let t = ((now - start) / secs as f64).clamp(0.0, 1.0) as f32;
    if t < 1.0 {
        ctx.request_repaint();
    }
    t
}

/// The tick of a check box, drawn along its stroke up to `t`.
pub fn tick(p: &egui::Painter, b: Rect, t: f32, col: Color32) {
    if t <= 0.0 {
        return;
    }
    let (a, m, e) = (b.left_center() + vec2(3.0, 0.0), b.center_bottom() + vec2(-1.0, -3.5), b.right_top() + vec2(-3.0, 3.0));
    const BEND: f32 = 0.35;
    let pts = if t < BEND { vec![a, a.lerp(m, t / BEND)] } else { vec![a, m, m.lerp(e, (t - BEND) / (1.0 - BEND))] };
    p.add(egui::Shape::line(pts, Stroke::new(1.8_f32, col)));
}

/// Arrow of a tree row: ▸ at t = 0 turns into ▾ at t = 1.
pub fn chevron(p: &egui::Painter, c: Pos2, t: f32, col: Color32) {
    let rot = egui::emath::Rot2::from_angle(t * std::f32::consts::FRAC_PI_2);
    let pts = [vec2(-2.0, -4.0), vec2(3.0, 0.0), vec2(-2.0, 4.0)].iter().map(|v| c + rot * *v).collect();
    p.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, Event, Modifiers, PointerButton, RawInput, Sense};

    fn frame(ctx: &egui::Context, time: f64, events: Vec<Event>, f: &mut dyn FnMut(&Response)) {
        let input = RawInput { time: Some(time), events, screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(200.0, 200.0))), ..Default::default() };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let r = ui.interact(Rect::from_min_size(pos2(20.0, 20.0), vec2(60.0, 30.0)), egui::Id::new("b"), Sense::click());
                f(&r);
            });
        });
    }

    /// A pressed button sinks, comes back, and ends exactly where it started.
    #[test]
    fn a_press_comes_back_to_rest() {
        let ctx = egui::Context::default();
        let at = pos2(40.0, 30.0);
        let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        let (mut h, mut d, mut peak) = (0.0, 0.0, 0.0f32);
        for k in 0..120 {
            let ev = match k {
                0 | 5 => vec![Event::PointerMoved(at)],
                10 => vec![button(true)],
                16 => vec![button(false)],
                60 => vec![Event::PointerGone],
                _ => vec![],
            };
            frame(&ctx, k as f64 / 60.0, ev, &mut |r| {
                h = hover(r, true);
                d = press(r, true);
                assert_eq!((hover(r, false), press(r, false)), (0.0, 0.0), "a disabled button does not react");
            });
            peak = peak.max(d);
            if k == 50 {
                assert_eq!((h, d), (1.0, 0.0), "hovered and released");
            }
        }
        assert_eq!(peak, 1.0);
        assert_eq!((h, d), (0.0, 0.0));
        let r = Rect::from_min_size(Pos2::ZERO, vec2(32.0, 32.0));
        assert_eq!(sink(r, 0.0), r);
    }

    /// The first key is at rest; a new one runs from 0 to 1.
    #[test]
    fn a_change_is_shown_once() {
        let ctx = egui::Context::default();
        let id = egui::Id::new("msg");
        let mut at = |time: f64, key: u64| {
            let mut t = 0.0;
            frame(&ctx, time, vec![], &mut |r| t = since_change(&r.ctx, id, key, 0.5));
            t
        };
        assert_eq!(at(0.0, 1), 1.0);
        assert_eq!(at(1.0, 2), 0.0);
        assert!((at(1.25, 2) - 0.5).abs() < 1e-3);
        assert_eq!(at(1.6, 2), 1.0);
    }
}
