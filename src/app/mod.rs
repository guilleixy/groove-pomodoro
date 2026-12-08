//! The app: state, the frame loop and the bits shared by every screen.

mod album_page;
mod header;
mod settings_page;
mod timer_page;

use std::time::Duration;

use crate::music::{Album, AlbumSummary, Pending, Track};
use crate::player::{self, Link, Playing};
use crate::pomodoro::{Phase, Pomodoro};
use crate::prefs::Prefs;
use crate::theme::{self, Palette, Theme};
use crate::tray::{Tray, TrayView};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Timer,
    Album,
    Settings,
}

/// We derive Deserialize/Serialize so we can persist app state on shutdown.
#[derive(Default, serde::Deserialize, serde::Serialize)]
#[serde(default)] // if we add new fields, give them default values when deserializing old state
pub struct GrooveApp {
    pomodoro: Pomodoro,
    album: Option<Album>,
    query: String,
    prefs: Prefs,

    #[serde(skip)]
    page: Page,
    #[serde(skip)]
    focus_search: bool,
    #[serde(skip)]
    results: Vec<AlbumSummary>,
    /// When the pending search should run (debounced typing).
    #[serde(skip)]
    search_due: Option<f64>,
    /// The query of the latest search, to skip repeating it.
    #[serde(skip)]
    last_search: String,
    #[serde(skip)]
    search_request: Option<Pending<Vec<AlbumSummary>>>,
    #[serde(skip)]
    album_request: Option<(AlbumSummary, Pending<Vec<Track>>)>,
    #[serde(skip)]
    error: Option<String>,
    #[serde(skip)]
    window_title: String,
    #[serde(skip)]
    styled: Option<(Phase, Theme)>,
    #[serde(skip)]
    tray: Tray,
    /// Current rotation of the background record, in radians.
    #[serde(skip)]
    disc_angle: f32,
    /// The connection to the music player, while syncing with it.
    #[serde(skip)]
    player: Option<Link>,
    /// What the player was doing in the last frame.
    #[serde(skip)]
    playing: Option<Playing>,
    #[serde(skip)]
    sync: player::Sync,
}

impl GrooveApp {
    /// Called once before the first frame.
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

    fn palette(&self) -> Palette {
        Palette::new(self.prefs.theme, self.pomodoro.phase())
    }

    fn open(&mut self, page: Page) {
        self.page = page;
        self.focus_search = page == Page::Album;
    }

    fn poll_requests(&mut self) {
        let t = self.prefs.lang.texts();
        if let Some(result) = self.search_request.as_ref().and_then(Pending::poll) {
            self.search_request = None;
            match result {
                Ok(albums) => {
                    self.error = albums.is_empty().then(|| t.no_results.to_owned());
                    self.results = albums;
                }
                Err(err) => self.error = Some(format!("{} ({err})", t.connection_error)),
            }
        }

        if let Some((info, pending)) = &self.album_request {
            if let Some(result) = pending.poll() {
                match result {
                    Ok(tracks) if !tracks.is_empty() => {
                        let album = Album {
                            info: info.clone(),
                            tracks,
                        };
                        self.album = Some(album);
                        self.error = None;
                        self.page = Page::Timer;
                    }
                    Ok(_) => self.error = Some(t.empty_album.to_owned()),
                    Err(err) => self.error = Some(format!("{} ({err})", t.connection_error)),
                }
                self.album_request = None;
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

    /// Keep the music player and the timer in step (see `player::Sync`).
    fn sync_player(&mut self, ctx: &egui::Context) {
        if !self.prefs.player_sync || !player::SUPPORTED {
            self.player = None;
            self.playing = None;
            self.sync = player::Sync::default();
            return;
        }
        let link = self.player.get_or_insert_with(|| Link::start(ctx));
        self.playing = link.now();
        let commands = self.sync.update(
            ctx.input(|i| i.time),
            &mut self.pomodoro,
            self.album.as_ref(),
            self.playing.as_ref(),
        );
        for command in commands {
            link.send(command);
        }
        if self.sync.is_busy() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
    }

    fn update_window_title(&mut self, ctx: &egui::Context) {
        let mut title = self.pomodoro.remaining_text();
        if let (Some((i, _)), Some(album)) = (self.current_track(), &self.album) {
            title = format!("{title} · {}", album.tracks[i].title);
        }
        if title != self.window_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.window_title = title;
        }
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
        let p = self.palette();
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

    /// Called by the framework to save state before shutdown.
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, eframe::APP_KEY, self);
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_requests();
        // Split the album into focus blocks; only changes anything when the album or the
        // focus length changed.
        let blocks = self
            .album
            .as_ref()
            .map(|album| album.split(f64::from(self.pomodoro.settings.work_minutes.max(1)) * 60.0));
        self.pomodoro.set_album_blocks(blocks);

        if self.pomodoro.tick(ctx.input(|i| i.time)).is_some() {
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

        let styled = (self.pomodoro.phase(), self.prefs.theme);
        if self.styled != Some(styled) {
            theme::apply(ctx, self.palette());
            self.styled = Some(styled);
        }
        self.update_window_title(ctx);
        self.update_tray(ctx);

        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        if !cfg!(target_arch = "wasm32") && !maximized {
            header::resize_edges(ctx);
        }

        // The window is transparent, so this rounded frame is what gives it its shape.
        let frame = egui::Frame::new()
            .fill(self.palette().bg)
            .corner_radius(if maximized { 0 } else { 14 })
            .inner_margin(egui::Margin::symmetric(24, 18));
        egui::CentralPanel::default()
            .frame(frame)
            .show(ctx, |ui| match self.page {
                Page::Timer => self.timer_page(ui),
                Page::Album => self.album_page(ui),
                Page::Settings => self.settings_page(ui),
            });
    }
}
