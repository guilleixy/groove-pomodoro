//! The app: state, the frame loop and the bits shared by every screen.

mod album_page;
mod header;
mod settings_page;
mod timer_page;

use std::time::Duration;

use crate::chameleon::{self, Backdrop, CoverColors};
use crate::music::{Album, AlbumSummary, Pending, Track};
use crate::player::{self, Link, Playing};
use crate::pomodoro::{Phase, Pomodoro};
use crate::prefs::Prefs;
use crate::theme::{self, Palette};
use crate::tray::{Tray, TrayView};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Timer,
    Album,
    Settings,
}

/// How long the colors take to change (album, theme or phase), in seconds.
const FADE: f64 = 0.5;

/// The colors of the album cover, for the Chameleon theme and the Mosaic and Cover layouts.
#[derive(Default)]
struct Cover {
    /// The cover they come from.
    url: String,
    request: Option<Pending<CoverColors>>,
    colors: Option<CoverColors>,
    /// The colors over the backdrop and how strongly it shows (see `CoverColors::backdrop`), and
    /// the palette and backdrop they were worked out for.
    backdrop: Option<(Palette, Backdrop, Palette, f32)>,
}

/// A change of colors on its way.
#[derive(Clone, Copy)]
struct Fade {
    from: Palette,
    to: Palette,
    start: f64,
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
    /// The palette egui is styled with.
    #[serde(skip)]
    styled: Option<Palette>,
    /// The palette on screen, fading towards `target_palette`.
    #[serde(skip)]
    shown: Option<Palette>,
    #[serde(skip)]
    fade: Option<Fade>,
    #[serde(skip)]
    cover: Cover,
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

    /// The colors on screen.
    fn palette(&self) -> Palette {
        self.shown.unwrap_or_else(|| self.target_palette())
    }

    /// The colors of the theme (or the album cover) and phase, before any backdrop.
    fn base_palette(&self) -> Palette {
        let phase = self.pomodoro.phase();
        match (&self.cover.colors, &self.album) {
            (Some(colors), Some(_)) if self.prefs.layout.cover_colors() => {
                Palette::from_scheme(&colors.scheme, phase)
            }
            _ => Palette::new(self.prefs.theme, phase),
        }
    }

    /// The colors to show: the base ones, adjusted to the backdrop if there's one.
    fn target_palette(&self) -> Palette {
        let base = self.base_palette();
        match (self.prefs.layout.backdrop(), self.cover.backdrop) {
            (Some(backdrop), Some((made_for, b, palette, _)))
                if (made_for, b) == (base, backdrop) =>
            {
                palette
            }
            _ => base,
        }
    }

    /// How strongly the backdrop shows, from 0 to 1.
    fn backdrop_strength(&self) -> f32 {
        self.cover
            .backdrop
            .map_or(0.0, |(_, _, _, strength)| strength)
    }

    /// Fade the colors on screen towards the target ones.
    fn update_palette(&mut self, ctx: &egui::Context) {
        if let (Some(backdrop), Some(colors), Some(_)) = (
            self.prefs.layout.backdrop(),
            &self.cover.colors,
            &self.album,
        ) {
            let base = self.base_palette();
            if self.cover.backdrop.map(|(p, b, _, _)| (p, b)) != Some((base, backdrop)) {
                let phase = self.pomodoro.phase();
                let (palette, strength) = colors.backdrop(base, backdrop, phase);
                self.cover.backdrop = Some((base, backdrop, palette, strength));
            }
        }

        let target = self.target_palette();
        let now = ctx.input(|i| i.time);
        if self.fade.map(|f| f.to) != Some(target) {
            let from = self.shown.unwrap_or(target);
            self.fade = Some(Fade {
                from,
                to: target,
                start: now,
            });
        }
        if let Some(fade) = self.fade {
            let t = ((now - fade.start) / FADE).clamp(0.0, 1.0) as f32;
            // Ease in and out.
            let eased = t * t * (3.0 - 2.0 * t);
            self.shown = Some(fade.from.lerp(fade.to, eased));
            if t < 1.0 {
                ctx.request_repaint();
            }
        }
    }

    /// Get the colors of the album's cover, if the theme or the layout use them.
    fn update_cover(&mut self, ctx: &egui::Context) {
        if !self.prefs.layout.cover_colors() {
            return;
        }
        let url = self
            .album
            .as_ref()
            .map_or("", |album| album.info.cover_medium.as_str());
        if url != self.cover.url {
            self.cover = Cover {
                url: url.to_owned(),
                request: (!url.is_empty())
                    .then(|| chameleon::fetch(ctx, &chameleon::large_cover(url))),
                ..Cover::default()
            };
        }
        if let Some(result) = self.cover.request.as_ref().and_then(Pending::poll) {
            self.cover.request = None;
            match result {
                Ok(colors) => self.cover.colors = Some(colors),
                // The theme's colors stay.
                Err(err) => log::warn!("Can't read the album cover's colors: {err}"),
            }
        }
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
        let players = link.players();
        let last = self.playing.as_ref().map(|p| p.id.as_str());
        let chosen = player::choose(&players, self.album.as_ref(), last).cloned();
        self.playing = chosen;
        let commands = self.sync.update(
            ctx.input(|i| i.time),
            &mut self.pomodoro,
            self.album.as_ref(),
            self.playing.as_ref(),
        );
        if let Some(playing) = &self.playing {
            for command in commands {
                link.send(&playing.id, command);
            }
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

        if let Some(finished) = self.pomodoro.tick(ctx.input(|i| i.time)) {
            self.prefs.play(crate::sound::Chime::after(finished));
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
        if self.styled != Some(palette) {
            theme::apply(ctx, palette);
            self.styled = Some(palette);
        }
        self.update_window_title(ctx);
        self.update_tray(ctx);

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
