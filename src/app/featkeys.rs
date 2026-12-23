//! The keys inside an open feature (Profil, Drehen, Bohrung …): the switches of its dashboard
//! without the mouse. The keys themselves are in keymap.rs, group "Im geöffneten KE".

use super::keymap::Act;
use super::*;
use eframe::egui;

/// The dashboard switch with this icon has a key.
pub fn act_of_icon(icon: icons::Icon) -> Option<Act> {
    use icons::Icon;
    match icon {
        Icon::RemoveMaterial => Some(Act::InRemove),
        Icon::Thicken => Some(Act::InThin),
        Icon::FillSurf => Some(Act::InSurface),
        Icon::Flip => Some(Act::InFlip),
        _ => None,
    }
}

fn focus_id() -> egui::Id {
    egui::Id::new("feature_value_focus")
}

/// "Hauptmaß eingeben" was pressed: the first value field of the dashboard takes the keyboard.
pub fn take_value_focus(ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| d.remove_temp::<bool>(focus_id())).is_some()
}

/// Puts the keyboard into a value field with everything selected, so that typing replaces it.
pub fn focus_value(ctx: &egui::Context, r: &egui::Response, chars: usize) {
    use egui::text::{CCursor, CCursorRange};
    r.request_focus();
    let mut st = egui::TextEdit::load_state(ctx, r.id).unwrap_or_default();
    st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(chars))));
    st.store(ctx, r.id);
}

fn onoff(what: &str, on: bool) -> Option<String> {
    Some(format!("{what}: {}", if on { "ein" } else { "aus" }))
}

fn flip(b: &mut bool) -> bool {
    *b = !*b;
    *b
}

/// Works the switch `a` of a feature and says what it is now; None when the feature has no such
/// switch.
fn switch(a: Act, k: &mut FeatureKind) -> Option<String> {
    use FeatureKind as F;
    let depth = |t: DepthType| Some(format!("Tiefe: {}", t.label()));
    match (a, k) {
        (Act::InFlip, F::Extrude(ExtrudeDef { flip: f, .. }) | F::Revolve(RevolveDef { flip: f, .. }) | F::Blend(BlendDef { flip: f, .. }))
        | (Act::InFlip, F::Hole(HoleDef { flip: f, .. }) | F::Rib(RibDef { flip: f, .. }) | F::Draft(DraftDef { flip: f, .. })) => {
            flip(f);
            Some("Richtung umgekehrt".into())
        }
        (Act::InFlip, F::Shell(d)) => Some(if flip(&mut d.outward) { "Dicke nach außen" } else { "Dicke nach innen" }.into()),
        (Act::InFlip, F::Thread(d)) => {
            flip(&mut d.flip);
            Some("Gewinde beginnt am anderen Ende".into())
        }
        (Act::InRemove, F::Extrude(ExtrudeDef { remove: r, .. }) | F::Revolve(RevolveDef { remove: r, .. }) | F::Sweep(SweepDef { remove: r, .. }))
        | (Act::InRemove, F::Blend(BlendDef { remove: r, .. }) | F::Helix(HelixDef { remove: r, .. })) => onoff("Material entfernen", flip(r)),
        (Act::InThin, F::Extrude(d)) => onoff("Dünn", flip(&mut d.thin)),
        (Act::InThin, F::Revolve(d)) if !d.surface => onoff("Dünn", flip(&mut d.thin)),
        (Act::InSurface, F::Extrude(ExtrudeDef { surface: s, .. }) | F::Revolve(RevolveDef { surface: s, .. }))
        | (Act::InSurface, F::Sweep(SweepDef { surface: s, .. }) | F::Blend(BlendDef { surface: s, .. })) => onoff("Als Fläche", flip(s)),
        (Act::InDepth | Act::InSymmetric | Act::InThrough, F::Extrude(d)) => {
            d.depth_type = next_depth(a, d.depth_type);
            depth(d.depth_type)
        }
        (Act::InDepth | Act::InSymmetric | Act::InThrough, F::Hole(d)) => {
            d.set_depth_kind(next_depth(a, d.depth_kind()));
            depth(d.depth_kind())
        }
        (Act::InDepth | Act::InSymmetric, F::Revolve(d)) => {
            d.to_ref = None;
            d.to_point = None;
            onoff("Symmetrisch", flip(&mut d.symmetric))
        }
        (Act::InTurn90 | Act::InTurn180 | Act::InTurn360, k @ F::Revolve(_)) => {
            let angle = match a {
                Act::InTurn90 => 90.0,
                Act::InTurn180 => 180.0,
                _ => 360.0,
            };
            viewport::turn_to(k, angle);
            Some(format!("Winkel: {angle}°"))
        }
        _ => None,
    }
}

/// Symmetrisch and Durch alle go back to Variabel when pressed again; Tiefenart wechseln walks
/// through the kinds that need no reference.
fn next_depth(a: Act, now: DepthType) -> DepthType {
    use DepthType::*;
    match a {
        Act::InSymmetric if now != Symmetric => Symmetric,
        Act::InThrough if now != ThroughAll => ThroughAll,
        Act::InDepth => match now {
            Blind => Symmetric,
            Symmetric => ToNext,
            ToNext => ThroughAll,
            _ => Blind,
        },
        _ => Blind,
    }
}

impl App {
    /// Carries out a key of the open feature.
    pub(super) fn feature_switch(&mut self, ctx: &egui::Context, a: Act) {
        let Some(ed) = &self.editor else { return };
        if self.sketch.is_some() || self.sketch_dlg.is_some() || ed.paused {
            return;
        }
        let (id, mut kind) = (ed.feature.id, ed.feature.kind.clone());
        let revolve = matches!(kind, FeatureKind::Revolve(_));
        match a {
            Act::InValue if !Self::uses_dialog(&kind) => {
                ctx.data_mut(|d| d.insert_temp(focus_id(), true));
                return;
            }
            Act::InPreview => {
                if let Some(e) = &mut self.editor {
                    e.preview = !e.preview;
                    e.verify = false;
                }
                return;
            }
            Act::InAxis if revolve => return self.set_pick_target(Some(PickTarget::RevolveAxis)),
            Act::InSketch if kind.has_sketch() => {
                return if kind.sketch_plane().is_some() { self.begin_sketch(Slot::Main) } else { self.open_sketch_dialog() };
            }
            _ => {}
        }
        match switch(a, &mut kind) {
            Some(now) => {
                if revolve && !matches!(a, Act::InFlip | Act::InRemove | Act::InThin | Act::InSurface) {
                    // the dashboard remembers "Bis ausgewählt" until a reference is picked
                    ctx.data_mut(|d| d.insert_temp(egui::Id::new(("rev_to_sel", id)), false));
                }
                self.update_editor(|f| f.kind = kind);
                self.say(now, MsgKind::Info);
            }
            None => {
                let t = format!("„{}“ gibt es bei „{}“ nicht.", a.def().name, kind.type_name());
                self.say(t, MsgKind::Info);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Event, Key, Modifiers, RawInput};

    fn press(app: &mut App, ctx: &egui::Context, key: Key) {
        let mut raw =
            RawInput { events: vec![Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }], focused: true, ..Default::default() };
        app.input_hook(ctx, &mut raw);
        assert!(raw.events.is_empty(), "{key:?} is passed on");
        app.run_acts(ctx);
        app.input.held = Default::default();
    }

    fn open(kind: FeatureKind) -> (App, egui::Context) {
        let mut app = App::new(None);
        app.creo.home = false;
        app.tab = Tab::Model;
        app.data = demo::bracket();
        app.regenerate(false);
        app.start_feature(kind);
        assert!(app.editor.is_some() && app.sketch.is_none());
        (app, egui::Context::default())
    }

    fn kind(app: &App) -> &FeatureKind {
        &app.editor.as_ref().unwrap().feature.kind
    }

    #[test]
    fn keys_of_profil() {
        let (mut app, ctx) = open(FeatureKind::new_extrude());
        for k in [Key::U, Key::E, Key::D, Key::F, Key::A] {
            press(&mut app, &ctx, k);
        }
        let FeatureKind::Extrude(d) = kind(&app) else { panic!("another feature was started") };
        assert!(d.flip && d.remove && d.thin && d.surface && d.depth_type == DepthType::ThroughAll);
        for (k, want) in [(Key::A, DepthType::Blind), (Key::M, DepthType::Symmetric), (Key::T, DepthType::ToNext), (Key::T, DepthType::ThroughAll), (Key::T, DepthType::Blind)] {
            press(&mut app, &ctx, k);
            assert!(matches!(kind(&app), FeatureKind::Extrude(d) if d.depth_type == want), "{k:?}");
        }
        // again: back as it was
        press(&mut app, &ctx, Key::E);
        assert!(matches!(kind(&app), FeatureKind::Extrude(d) if !d.remove));
        press(&mut app, &ctx, Key::V);
        assert!(!app.editor.as_ref().unwrap().preview);
        // no sketch plane yet: S asks for it
        press(&mut app, &ctx, Key::S);
        assert!(app.sketch_dlg.is_some());
    }

    #[test]
    fn keys_of_drehen() {
        let (mut app, ctx) = open(FeatureKind::new_revolve());
        app.set_pick_target(None);
        for (k, want) in [(Key::Num1, 90.0), (Key::Num2, 180.0), (Key::Num4, 360.0)] {
            press(&mut app, &ctx, k);
            assert!(matches!(kind(&app), FeatureKind::Revolve(d) if d.angle == Dim::v(want)), "{k:?}");
        }
        for k in [Key::U, Key::E, Key::D, Key::M] {
            press(&mut app, &ctx, k);
        }
        assert!(matches!(kind(&app), FeatureKind::Revolve(d) if d.flip && d.remove && d.thin && d.symmetric));
        press(&mut app, &ctx, Key::X);
        assert_eq!(app.editor.as_ref().unwrap().pick, Some(PickTarget::RevolveAxis));
    }

    #[test]
    fn a_switch_the_feature_lacks_changes_nothing() {
        let (mut app, ctx) = open(FeatureKind::new_shell());
        let before = kind(&app).clone();
        press(&mut app, &ctx, Key::E);
        assert!(*kind(&app) == before && app.messages.last().unwrap().text.contains("gibt es bei"));
        press(&mut app, &ctx, Key::U);
        assert!(matches!(kind(&app), FeatureKind::Shell(d) if d.outward));
        // a hole goes through everything and back
        let (mut app, ctx) = open(FeatureKind::new_hole());
        press(&mut app, &ctx, Key::A);
        assert!(matches!(kind(&app), FeatureKind::Hole(d) if d.through_all));
        press(&mut app, &ctx, Key::A);
        assert!(matches!(kind(&app), FeatureKind::Hole(d) if !d.through_all));
    }

    /// W puts the keyboard into the depth; what is typed replaces it and the letters stay there.
    #[test]
    fn the_value_is_typed_after_its_key() {
        let (mut app, ctx) = open(FeatureKind::new_extrude());
        let frame = |app: &mut App, events: Vec<Event>| {
            let mut raw = RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 300.0))), events, focused: true, ..Default::default() };
            app.input_hook(&ctx, &mut raw);
            let _ = ctx.run(raw, |ctx| {
                app.run_acts(ctx);
                egui::CentralPanel::default().show(ctx, |ui| app.feature_ribbon(ui));
            });
        };
        let key = |key| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        frame(&mut app, vec![]);
        frame(&mut app, vec![key(Key::W), Event::Text("w".into())]);
        assert!(ctx.wants_keyboard_input());
        frame(&mut app, vec![Event::Text("37".into())]);
        frame(&mut app, vec![key(Key::E), Event::Text("+1".into())]);
        let FeatureKind::Extrude(d) = kind(&app) else { panic!() };
        assert_eq!((d.depth.0.as_str(), d.remove), ("37+1", false));
    }
}
