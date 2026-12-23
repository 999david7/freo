//! Switching between the full-window tools (Slicer, CNC, Leiterplatte, Formenbau,
//! 2D-Konstruktion) and the ordinary tabs, in one place.
//!
//! Rules:
//! - Opening a tool remembers the tab it was opened from; "schließen" goes back there.
//!   Switching straight from one tool to another keeps the original tab.
//! - Leaving a tool, by "schließen" or by clicking any other tab, always cleans up the same way.
//! - The tool being left always gives its camera back before the next one takes it, so the
//!   3D views of the model, the slicer, the CNC and the mould never get mixed up. Coming back to
//!   a tool (or to the model) shows it exactly as it was left.
//! - Slicing and toolpath jobs go on while another tool is shown; "schließen" stops them.

use super::*;

impl App {
    /// Tabs that belong to a full-window tool rather than to the model.
    pub fn is_tool_tab(t: Tab) -> bool {
        matches!(t, Tab::Print | Tab::Cnc | Tab::Pcb | Tab::Mould | Tab::Draft2d)
    }

    /// Switches to a tool's tab. Returns false (and says why) when it cannot open now.
    pub fn enter_tool(&mut self, t: Tab) -> bool {
        if self.sketch.is_some() || self.editor.is_some() {
            self.say("Erst die Skizze bzw. das Feature abschließen oder abbrechen, dann das Werkzeug wechseln.", MsgKind::Warning);
            return false;
        }
        if !Self::is_tool_tab(self.tab) && self.tab != Tab::Context {
            self.tool_return = Some(self.tab);
        }
        self.tab = t;
        // the tool being left lets go now, before the new one takes the camera
        self.leave_tools();
        true
    }

    /// Where "schließen" leads: the tab the tool was opened from, if it still exists.
    pub fn tool_back_tab(&mut self, default: Tab) -> Tab {
        let back = self.tool_return.take();
        let tabs = self.tab_list();
        match back {
            Some(t) if tabs.iter().any(|(x, _)| *x == t) => t,
            _ if tabs.iter().any(|(x, _)| *x == default) => default,
            _ => tabs[0].0,
        }
    }

    /// Closes every tool whose tab is not the current one. Runs every frame before the tools'
    /// own ticks, so a tab click and a direct tool-to-tool switch behave the same.
    pub fn leave_tools(&mut self) {
        if self.tab != Tab::Print && self.print.open {
            self.print.open = false;
            self.print.lay_flat_pick = false;
            self.print.paint_tool = None;
        }
        if self.tab != Tab::Cnc && self.cnc.open {
            self.cnc.open = false;
            self.cnc.playing = false;
        }
        if self.creo.home {
            // the part is gone: nobody waits for these any more
            self.print_cancel();
            self.cnc_cancel();
        }
        if self.tab != Tab::Mould && self.mould.open {
            self.mould.open = false;
            self.mould.playing = false;
        }
        if self.tab != Tab::Pcb && self.pcb.open {
            self.pcb.ribbon_guard = (0, None);
            self.pcb.open = false;
            self.pcb.route = None;
            self.pcb.tool = crate::app::pcb::PTool::Select;
        }
        if self.tab != Tab::Draft2d && self.d2.open {
            // the drawing stays loaded, only its ribbon goes away
            self.d2.open = false;
            self.d2.ribbon_guard = (0, None);
            self.d2.s.cancel();
            self.d2.hot_grips.clear();
        }
        if !Self::is_tool_tab(self.tab) {
            self.tool_return = None;
        }
        self.hand_over_view();
    }

    /// The camera kept for a tool with a 3D view of its own.
    fn tool_camera(&mut self, t: Tab) -> Option<&mut Camera> {
        match t {
            Tab::Print => Some(&mut self.print.camera),
            Tab::Cnc => Some(&mut self.cnc.camera),
            Tab::Mould => Some(&mut self.mould.camera),
            _ => None,
        }
    }

    fn swap_tool_camera(&mut self, t: Tab) {
        let mut cam = self.camera;
        if let Some(c) = self.tool_camera(t) {
            std::mem::swap(c, &mut cam);
        }
        self.camera = cam;
    }

    /// Gives `camera` to whoever is shown now: the model or one of the tools.
    fn hand_over_view(&mut self) {
        let now = Self::is_tool_tab(self.tab).then_some(self.tab);
        if now == self.view_owner {
            return;
        }
        if let Some(old) = self.view_owner {
            self.swap_tool_camera(old);
        }
        match (self.view_owner, now) {
            // a fit the model still waits for is kept until the model is shown again
            (None, Some(_)) => self.model_fit = std::mem::take(&mut self.fit_pending),
            // (a fit asked for just now comes from a model opened inside the tool)
            (Some(_), None) => self.fit_pending |= std::mem::take(&mut self.model_fit),
            _ => {}
        }
        if let Some(new) = now {
            self.swap_tool_camera(new);
            let first = match new {
                Tab::Print => !std::mem::replace(&mut self.print.cam_init, true),
                Tab::Cnc => !std::mem::replace(&mut self.cnc.cam_init, true),
                _ => false,
            };
            self.fit_pending |= first;
        }
        self.view_owner = now;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(app: &mut App) {
        let ctx = eframe::egui::Context::default();
        app.leave_tools();
        app.print_tick(&ctx);
        app.cnc_tick(&ctx);
        app.mould_tick(&ctx);
        app.pcb_tick();
        app.d2_tick();
    }

    /// "schließen" goes back to the tab the tool was opened from, also across a tool-to-tool switch.
    #[test]
    fn close_returns_to_where_the_tool_was_opened() {
        let mut app = App::new(None);
        app.leave_home();
        app.tab = Tab::View;
        app.cnc_open();
        frame(&mut app);
        app.print_open();
        frame(&mut app);
        assert!(app.print.open && !app.cnc.open);
        app.print_close();
        frame(&mut app);
        assert_eq!(app.tab, Tab::View);
        assert!(!app.print.open && !app.cnc.open);
    }

    /// Switching straight from CNC to the slicer and back hands every camera back to its owner.
    #[test]
    fn cameras_survive_direct_switches() {
        let mut app = App::new(None);
        app.leave_home();
        app.tab = Tab::Tools;
        app.camera.scale = 123.0;
        app.cnc_open();
        frame(&mut app);
        app.camera.scale = 456.0; // the CNC view
        app.print_open();
        frame(&mut app);
        app.camera.scale = 789.0; // the slicer view
        app.cnc_open();
        frame(&mut app);
        assert_eq!(app.camera.scale, 456.0);
        app.cnc_close();
        frame(&mut app);
        assert_eq!(app.tab, Tab::Tools);
        assert_eq!(app.camera.scale, 123.0);
        app.print_open();
        frame(&mut app);
        assert_eq!(app.camera.scale, 789.0);
    }

    /// Clicking another tab leaves the tool exactly like "schließen".
    #[test]
    fn tab_click_leaves_the_tool() {
        let mut app = App::new(None);
        app.leave_home();
        app.tab = Tab::Tools;
        app.pcb_open();
        frame(&mut app);
        app.tab = Tab::Model;
        frame(&mut app);
        assert!(!app.pcb.open);
        assert_eq!(app.tool_return, None);
    }

    /// A model opened from inside the slicer is fitted, and the slicer's own view is not lost.
    #[test]
    fn a_model_opened_from_a_tool_is_fitted() {
        let mut app = App::new(None);
        app.leave_home();
        app.fit_pending = false;
        app.print_open();
        app.fit_pending = false; // drawn once
        app.camera.scale = 789.0;
        app.new_part_named("NEU");
        frame(&mut app);
        assert!(!app.print.open && app.fit_pending);
        app.print_open();
        assert_eq!(app.camera.scale, 789.0);
        assert!(!app.fit_pending, "the slicer keeps its view");
        app.print_close();
        assert!(app.fit_pending, "the model still waits for its fit");
    }

    /// Formenbau and the Leiterplatte leave the model's view alone and keep their own.
    #[test]
    fn mould_and_board_keep_their_views() {
        let mut app = App::new(None);
        app.leave_home();
        app.fit_pending = false;
        app.camera.scale = 123.0;
        app.mould_open();
        app.camera.scale = 55.0;
        app.pcb_open();
        assert_eq!(app.camera.scale, 123.0);
        app.pcb.fit = false;
        app.mould_open();
        assert_eq!(app.camera.scale, 55.0);
        app.mould_close();
        assert_eq!(app.camera.scale, 123.0);
        assert!(!app.fit_pending);
        app.pcb_open();
        assert!(!app.pcb.fit, "the board is not fitted again");
    }

    /// The tool's state is complete in the very pass in which it was opened.
    #[test]
    fn opening_a_tool_is_complete_at_once() {
        let mut app = App::new(None);
        app.leave_home();
        app.camera.scale = 123.0;
        app.cnc_open();
        assert!(app.cnc.open && app.view_owner == Some(Tab::Cnc));
        assert_ne!(app.camera.scale, 123.0);
    }
}
