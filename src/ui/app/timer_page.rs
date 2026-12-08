//! The main screen: clock, controls, the song playing and the background record.

use egui::{Id, Rect, Vec2, vec2};

use super::header::Icon;
use super::{GrooveApp, Page};
use crate::domain::links;
use crate::domain::pomodoro::Phase;
use crate::ui::chameleon::{self, Backdrop};
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::groove;

/// Size the Mosaic layout's tiles aim for, the space between them and their rounding.
const TILE: f32 = 26.0;
const TILE_GAP: f32 = 2.0;
const TILE_RADIUS: f32 = 4.0;

/// Corner rounding of the window (see `GrooveApp::update`).
const WINDOW_RADIUS: u8 = 14;

/// Revolutions per minute of the background record (a real LP spins at 33⅓).
const DISC_RPM: f32 = 5.0;

/// How much of the "now playing" block fits on screen.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Detail {
    /// Nothing: only the clock and the controls fit.
    None,
    /// Only the song title.
    Title,
    /// Title and the album bar.
    TitleBar,
    /// Title, artist and the album bar.
    Full,
}

impl GrooveApp {
    /// Turn the background record while the focus countdown runs, easing in and out.
    pub(super) fn spin_disc(&mut self, ctx: &egui::Context) {
        let spinning = self.page == Page::Timer
            && self.prefs.layout.record()
            && self.pomodoro.is_running()
            && self.current_track().is_some();
        let speed = ctx.animate_bool_with_time(Id::new("disc_speed"), spinning, 1.2);
        if speed > 0.0 {
            let dt = ctx.input(|i| i.stable_dt).min(0.1);
            let step = speed * DISC_RPM / 60.0 * std::f32::consts::TAU * dt;
            self.disc_angle = (self.disc_angle + step) % std::f32::consts::TAU;
            ctx.request_repaint();
        }
    }

    /// The Mosaic and Cover layouts: the album cover behind everything, as strong as the text
    /// lets it be.
    fn paint_backdrop(&self, ui: &egui::Ui, p: Palette, backdrop: Backdrop) {
        let (Some(album), Some(colors)) = (&self.album, &self.colors.cover.colors) else {
            return;
        };
        let strength = self.backdrop_strength();
        let window = ui.clip_rect();
        let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        let radius = if maximized { 0 } else { WINDOW_RADIUS };
        // The cover fills the window, cropped to its shape: this is the part that shows.
        let side = window.width().max(window.height());
        let shown = Rect::from_center_size(window.center(), Vec2::splat(side));
        let uv_of = |pos: egui::Pos2| ((pos - shown.min) / side).to_pos2();

        match backdrop {
            Backdrop::Mosaic => {
                let cols = (window.width() / TILE).round().max(4.0);
                let size = window.width() / cols;
                let rows = (window.height() / size).round().max(1.0);
                let size = vec2(size, window.height() / rows);
                for row in 0..rows as usize {
                    for col in 0..cols as usize {
                        let cell = Rect::from_min_size(
                            window.min + vec2(col as f32 * size.x, row as f32 * size.y),
                            size,
                        );
                        let (a, b) = (uv_of(cell.min), uv_of(cell.max));
                        let color = colors.tile(a.x, a.y, b.x, b.y);
                        ui.painter().rect_filled(
                            cell.shrink(TILE_GAP / 2.0),
                            TILE_RADIUS,
                            chameleon::mix(p.bg, color, strength),
                        );
                    }
                }
            }
            Backdrop::Cover => {
                let url = chameleon::large_cover(&album.info.cover_medium);
                let texture = ui
                    .ctx()
                    .try_load_texture(
                        &url,
                        egui::TextureOptions::LINEAR,
                        egui::SizeHint::default(),
                    )
                    .ok()
                    .and_then(|poll| poll.texture_id());
                let Some(texture) = texture else {
                    return;
                };
                let uv = Rect::from_min_max(uv_of(window.min), uv_of(window.max));
                let image = egui::epaint::RectShape::filled(window, radius, egui::Color32::WHITE)
                    .with_texture(texture, uv);
                ui.painter().add(image);
                // The theme's background over it, leaving `strength` of the cover.
                ui.painter()
                    .rect_filled(window, radius, p.bg.gamma_multiply(1.0 - strength));
            }
        }
    }

    pub(super) fn timer_page(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        if let Some(backdrop) = self.prefs.layout.backdrop() {
            self.paint_backdrop(ui, p, backdrop);
        }
        let t = self.prefs.lang.texts();
        let mut buttons = vec![Icon::Glyph("⚙"), Icon::Glyph("♫")];
        if self.can_float() {
            buttons.push(Icon::Floating(t.floating_window));
        }
        match Self::header(ui, t.phase(self.pomodoro.phase()), p, &buttons) {
            Some(0) => self.open(Page::Settings),
            Some(1) => self.open(Page::Album),
            Some(2) => self.open_floating(ui.ctx()),
            _ => {}
        }

        let width = ui.available_width();
        let track = self.current_track();
        let window = ui.clip_rect();

        // The record goes first so everything else is drawn on top of it. It sits at the bottom
        // of the window, cut off so only a bit more than half of it shows.
        let mut content_bottom = ui.max_rect().bottom();
        if let (Some(album), true) = (&self.album, self.prefs.layout.record()) {
            let strength = if self.pomodoro.phase() == Phase::Work {
                0.25
            } else {
                0.1
            };
            let radius = window.width().min(window.height()) * 0.5;
            let center = egui::pos2(window.center().x, window.bottom() - radius * 0.15);
            let disc = groove::vinyl(
                ui.ctx(),
                center,
                radius,
                self.disc_angle,
                &album.info.cover_medium,
                p,
                strength,
            );
            ui.painter().add(disc);
            // Keep the text off the cover in the middle of the record, if there's room.
            content_bottom = center.y - radius * groove::VINYL_LABEL - 12.0;
        }

        // Size everything to fit, then center it vertically in the free space.
        let spacing = ui.spacing().item_spacing.y;
        let full_height = ui.max_rect().bottom() - ui.cursor().top();
        // The shorter the window, the less we show.
        let (detail, play_size) = match full_height {
            h if h < 170.0 => (Detail::None, 40.0),
            h if h < 210.0 => (Detail::Title, 44.0),
            h if h < 300.0 => (Detail::TitleBar, 52.0),
            h if h < 420.0 => (Detail::Full, 60.0),
            _ => (Detail::Full, 76.0),
        };
        let font = theme::display((width * 0.16).clamp(28.0, 84.0).min(full_height * 0.18));
        let clock_h = ui.fonts(|f| f.row_height(&font));
        let now_playing_h = match (self.album.is_some(), detail) {
            (_, Detail::None) => 0.0,
            (false, _) | (true, Detail::Title) => 30.0,
            (true, Detail::TitleBar) => 70.0,
            (true, Detail::Full) => 156.0,
        };
        let fixed = clock_h + 6.0 + 7.0 + play_size + now_playing_h + 5.0 * spacing;

        let mut area = content_bottom - ui.cursor().top();
        if area < fixed + 16.0 {
            // Too tight: let the text overlap the record rather than leave the window.
            area = full_height;
        }
        let gap = ((area - fixed) * 0.2).clamp(4.0, 44.0);
        let top_pad = ((area - fixed - 2.0 * gap) / 2.0).max(0.0);

        ui.vertical_centered(|ui| {
            ui.add_space(top_pad);
            groove::clock(ui, &self.pomodoro.remaining_text(), &font, p.ink);
            ui.add_space(6.0 - spacing);
            let (filled, total) = self.pomodoro.cycle_dots();
            groove::cycle_dots(ui, filled, total, p.ink);
            ui.add_space(gap);

            let (row, _) =
                ui.allocate_exact_size(vec2(width.min(220.0), play_size), egui::Sense::hover());
            let play = Rect::from_center_size(row.center(), Vec2::splat(play_size));
            if groove::play_button(ui, play, self.pomodoro.is_running(), p.ink, p.bg).clicked() {
                self.pomodoro.toggle();
            }
            let side_dx = play_size / 2.0 + 42.0;
            let side =
                |dx: f32| Rect::from_center_size(row.center() + vec2(dx, 0.0), vec2(36.0, 36.0));
            if groove::ghost_button(ui, side(-side_dx), "↺", 20.0, p.ink)
                .on_hover_text(self.prefs.lang.texts().restart)
                .clicked()
            {
                self.pomodoro.reset();
            }
            if groove::ghost_button(ui, side(side_dx), "⏭", 20.0, p.ink)
                .on_hover_text(self.prefs.lang.texts().skip_phase)
                .clicked()
            {
                self.pomodoro.skip();
            }

            if detail != Detail::None {
                ui.add_space(gap);
                self.now_playing(ui, p, track, width, detail);
            }
        });
    }

    fn now_playing(
        &mut self,
        ui: &mut egui::Ui,
        p: Palette,
        track: Option<(usize, f64)>,
        width: f32,
        detail: Detail,
    ) {
        let Some(album) = &self.album else {
            if ui
                .add(egui::Button::new(self.prefs.lang.texts().pick_album).frame(false))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                self.open(Page::Album);
            }
            return;
        };

        let in_work = self.pomodoro.phase() == Phase::Work;
        let (title, subtitle) = match track {
            Some((i, _)) => (
                album.tracks[i].title.as_str(),
                album.info.artist.name.as_str(),
            ),
            None if in_work => (
                album.info.title.as_str(),
                self.prefs.lang.texts().album_over,
            ),
            None => (self.prefs.lang.texts().breathe, album.info.title.as_str()),
        };
        let title_size = if detail == Detail::Full { 20.0 } else { 17.0 };
        ui.add(
            egui::Label::new(egui::RichText::new(title).font(theme::medium(title_size))).truncate(),
        );
        if detail == Detail::Full {
            ui.label(egui::RichText::new(subtitle).color(p.soft(0.6)));
            ui.add_space(6.0);
        }
        if detail == Detail::Title {
            return;
        }

        let bar_w = (width - 48.0).min(340.0);
        let position = self.pomodoro.album_position().unwrap_or(0.0);
        let cuts = self.pomodoro.album_cuts();
        if let Some(i) = groove::track_bar(ui, album, position, &cuts, bar_w, p.ink, in_work) {
            let start = album.track_start(i);
            self.pomodoro.seek_album(start);
        }

        if detail == Detail::Full {
            // Play the album in a music service (then the player sync takes it from there).
            let t = self.prefs.lang.texts();
            let button =
                egui::Button::new(egui::RichText::new(t.open_in).color(p.soft(0.6))).frame(false);
            egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
                for (name, url) in links::service_links(&album.info) {
                    if ui.button(name).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    }
                }
            });
        }
    }
}
