//! The app: state, the frame loop and the bits shared by every screen.

mod album_page;
mod colors;
mod floating;
mod header;
mod player_sync;
mod records;
mod settings_page;
mod timer_page;

use std::time::Duration;

use crate::domain::pomodoro::{Phase, Pomodoro};
use crate::domain::record::Album;
use crate::platform::overlay::Overlay;
use crate::platform::tray::{Tray, TrayView};
use crate::services::task::Pending;
use crate::ui::prefs::Prefs;
use crate::ui::theme;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Timer,
    Album,
    Settings,
}

#[derive(Default, serde::Deserialize, serde::Serialize)]
#[serde(default)] // if we add new fields, give them default values when deserializing old state
pub struct GrooveApp {
    pomodoro: Pomodoro,
    album: Option<Album>,
    /// The search, kept between runs.
    query: String,
    prefs: Prefs,

    #[serde(skip)]
    page: Page,
    #[serde(skip)]
    search: album_page::Search,
    #[serde(skip)]
    records: records::Records,
    #[serde(skip)]
    error: Option<String>,
    #[serde(skip)]
    window_title: String,
    #[serde(skip)]
    colors: colors::Colors,
    #[serde(skip)]
    tray: Tray,
    #[serde(skip)]
    overlay: Overlay,
    /// Current rotation of the background record, in radians.
    #[serde(skip)]
    disc_angle: f32,
    #[serde(skip)]
    player: player_sync::PlayerSync,
}

impl GrooveApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        // Lets `egui::Image` load album covers from URLs.
        egui_extras::install_image_loaders(&cc.egui_ctx);
        theme::install_fonts(&cc.egui_ctx);

        if let Some(storage) = cc.storage {
            eframe::get_value(storage, eframe::APP_KEY).unwrap_or_default()
        } else {
            Default::default()
        }
    }

    fn open(&mut self, page: Page) {
        self.page = page;
        self.search.focus = page == Page::Album;
    }

    fn poll_requests(&mut self, ctx: &egui::Context) {
        self.poll_records(ctx);
        let t = self.prefs.lang.texts();
        if let Some(result) = self.search.request.as_ref().and_then(Pending::poll) {
            self.search.request = None;
            match result {
                Ok(albums) => self.search.results = albums,
                Err(err) => self.error = Some(format!("{} ({err})", t.connection_error)),
            }
        }
    }

    /// The album track currently "playing", if we're in a work phase: (index, seconds into it).
    fn current_track(&self) -> Option<(usize, f64)> {
        if self.pomodoro.phase() != Phase::Work {
            return None;
        }
        self.album
            .as_ref()?
            .track_at(self.pomodoro.album_position()?)
    }

    /// Moves the timer on to `now` (egui's clock). Plays the chime and returns `true` when a
    /// phase ends.
    fn tick_timer(&mut self, now: f64) -> bool {
        let Some(finished) = self.pomodoro.tick(now) else {
            return false;
        };
        self.prefs
            .play(crate::platform::sound::Chime::after(finished));
        true
    }

    fn update_window_title(&mut self, ctx: &egui::Context) {
        if let Some(title) = self.title_changed() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
    }

    /// The countdown and the song, for the window's title, if they changed since last time.
    /// In the browser it also goes in the tab's title, which egui leaves alone.
    fn title_changed(&mut self) -> Option<String> {
        let mut title = self.pomodoro.remaining_text();
        if let (Some((i, _)), Some(album)) = (self.current_track(), &self.album) {
            title = format!("{title} · {}", album.tracks[i].title);
        }
        if title == self.window_title {
            return None;
        }
        #[cfg(target_arch = "wasm32")]
        if let Some(document) = web_sys::window().and_then(|w| w.document()) {
            document.set_title(&title);
        }
        self.window_title.clone_from(&title);
        Some(title)
    }

    /// Mirror the countdown in the menu bar / notification area.
    fn update_tray(&mut self, ctx: &egui::Context) {
        if !self.prefs.tray_timer {
            self.tray.update(ctx, None);
            return;
        }
        let t = self.prefs.lang.texts();
        let clock = self.pomodoro.remaining_text();
        let mut tooltip = format!("{clock} · {}", t.phase(self.pomodoro.phase()));
        if let (Some((i, _)), Some(album)) = (self.current_track(), &self.album) {
            tooltip = format!(
                "{tooltip}
♪ {}",
                album.tracks[i].title
            );
        }
        // The final colors, so the icon isn't redrawn on every step of a fade.
        let p = self.target_palette();
        let view = TrayView {
            clock: &clock,
            minutes: (self.pomodoro.remaining() / 60.0).ceil() as u32,
            tooltip: &tooltip,
            bg: p.bg,
            ink: p.ink,
        };
        self.tray.update(ctx, Some(&view));
    }
}

impl eframe::App for GrooveApp {
    /// Transparent, so the rounded corners of our frame show.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    /// Lets the floating window reach the app (see `GrooveApp::attach`).
    #[cfg(target_arch = "wasm32")]
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(&mut *self)
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, eframe::APP_KEY, self);
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_requests(ctx);
        // Split the album into focus blocks; only changes anything when the album or the
        // focus length changed.
        let blocks = self
            .album
            .as_ref()
            .map(|album| album.split(f64::from(self.pomodoro.settings.work_minutes.max(1)) * 60.0));
        self.pomodoro.set_album_blocks(blocks);

        if self.tick_timer(ctx.input(|i| i.time)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                egui::UserAttentionType::Informational,
            ));
        }
        self.sync_player(ctx);
        if self.pomodoro.is_running() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        self.spin_disc(ctx);

        // Space toggles the timer, unless the user is typing. Esc goes back.
        if ctx.memory(|m| m.focused().is_none()) {
            if ctx.input(|i| i.key_pressed(egui::Key::Space)) {
                self.pomodoro.toggle();
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.open(Page::Timer);
            }
        }

        self.update_cover(ctx);
        self.update_palette(ctx);
        let palette = self.palette();
        if self.colors.styled != Some(palette) {
            theme::apply(ctx, palette);
            self.colors.styled = Some(palette);
        }
        self.update_window_title(ctx);
        self.update_tray(ctx);
        self.update_floating();

        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        if !cfg!(target_arch = "wasm32") && !maximized {
            header::resize_edges(ctx);
        }

        // The window is transparent, so this rounded frame is what gives it its shape.
        // Smaller margins in a small window, to leave room for the content.
        let screen = ctx.screen_rect().size();
        let margin_x = if screen.x < 360.0 { 12 } else { 24 };
        let margin_y = if screen.y < 300.0 { 10 } else { 18 };
        let frame = egui::Frame::new()
            .fill(self.palette().bg)
            .corner_radius(if maximized { 0 } else { 14 })
            .inner_margin(egui::Margin::symmetric(margin_x, margin_y));
        egui::CentralPanel::default()
            .frame(frame)
            .show(ctx, |ui| match self.page {
                Page::Timer => self.timer_page(ui),
                Page::Album => self.album_page(ui),
                Page::Settings => self.settings_page(ui),
            });
    }
}
