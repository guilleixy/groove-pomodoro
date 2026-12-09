//! The floating window, in the browser: the countdown on top of other tabs and windows (see
//! `platform::overlay`). And the tab's own timer, which keeps the countdown in its title going
//! while the tab is hidden.

use super::GrooveApp;
use crate::platform::overlay::{Overlay, OverlayView};

#[cfg(target_arch = "wasm32")]
thread_local! {
    /// What runs the app in the page, to reach it from the floating window.
    static RUNNER: std::cell::RefCell<Option<eframe::WebRunner>> =
        const { std::cell::RefCell::new(None) };
}

/// Runs `f` on the app, from outside its frames (the floating window's timer and button).
#[cfg(target_arch = "wasm32")]
fn with_app(f: impl FnOnce(&mut GrooveApp)) {
    RUNNER.with_borrow(|runner| {
        if let Some(mut app) = runner.as_ref().and_then(eframe::WebRunner::app_mut) {
            f(&mut app);
        }
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn with_app(_f: impl FnOnce(&mut GrooveApp)) {}

impl GrooveApp {
    /// Lets the floating window reach the app, and keeps the tab's title counting down. Call
    /// it once the app runs.
    #[cfg(target_arch = "wasm32")]
    pub fn attach(runner: &eframe::WebRunner) {
        use wasm_bindgen::JsCast as _;

        RUNNER.set(Some(runner.clone()));

        // A hidden tab stops drawing, so this ticks the app instead: the title shows the
        // time left from other tabs, and the phase ends (with its chime) on time.
        let tick = wasm_bindgen::closure::Closure::<dyn FnMut()>::new(|| {
            with_app(|app| {
                app.tick_timer(eframe::web::now_sec());
                app.title_changed();
                app.update_floating();
            });
        });
        if let Some(window) = web_sys::window() {
            window
                .set_interval_with_callback_and_timeout_and_arguments_0(
                    tick.as_ref().unchecked_ref(),
                    1000,
                )
                .ok();
        }
        // Runs as long as the page.
        tick.forget();
    }

    /// Whether the header offers the floating window.
    pub(super) fn can_float(&self) -> bool {
        Overlay::supported() && !self.overlay.is_open()
    }

    pub(super) fn open_floating(&self, ctx: &egui::Context) {
        let ctx = ctx.clone();
        self.overlay.open(
            |now| {
                with_app(|app| {
                    // Plays the chime too, if the phase ends while the tab is hidden.
                    app.tick_timer(now);
                    app.update_floating();
                });
            },
            move || {
                with_app(|app| {
                    app.pomodoro.toggle();
                    app.update_floating();
                });
                ctx.request_repaint();
            },
        );
    }

    pub(super) fn update_floating(&self) {
        if !self.overlay.is_open() {
            return;
        }
        let clock = self.pomodoro.remaining_text();
        let line = match (self.current_track(), &self.album) {
            (Some((i, _)), Some(album)) => format!("♪ {}", album.tracks[i].title),
            (None, Some(album)) => album.info.title.clone(),
            _ => String::new(),
        };
        let p = self.target_palette();
        let view = OverlayView {
            clock: &clock,
            phase: self.prefs.lang.texts().phase(self.pomodoro.phase()),
            line: &line,
            cover_url: self
                .album
                .as_ref()
                .map_or("", |a| a.info.cover_medium.as_str()),
            running: self.pomodoro.is_running(),
            bg: p.bg,
            ink: p.ink,
        };
        self.overlay.update(&view);
    }
}
