//! Picking a record: searching albums and public playlists (or pasting a link), the user's
//! Spotify and TIDAL libraries, or whatever is playing now.

use egui::{Color32, vec2};

use super::header::Icon;
use super::{GrooveApp, Page};
use crate::music::{self, AlbumSummary, Kind};
use crate::theme::{self, Palette};
use crate::widgets::groove;
use crate::widgets::search_bar::{SearchInput, search_bar};

/// Seconds to wait after the last keystroke before searching.
const SEARCH_DEBOUNCE: f64 = 0.35;
const MIN_QUERY_CHARS: usize = 2;
/// How many songs of the queue to show.
const QUEUE_SHOWN: usize = 8;

/// The parts of the music screen.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Tab {
    #[default]
    Search,
    Library,
    Playing,
}

impl GrooveApp {
    pub(super) fn album_page(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        let t = self.prefs.lang.texts();
        if Self::header(ui, t.album, p, &[Icon::Back]).is_some() {
            self.open(Page::Timer);
        }
        ui.add_space(12.0);

        #[cfg(not(target_arch = "wasm32"))]
        let has_library = self.records.account.is_some() || self.records.tidal_account.is_some();
        #[cfg(target_arch = "wasm32")]
        let has_library = false;
        if !has_library && self.music_tab == Tab::Library {
            self.music_tab = Tab::Search;
        }
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.music_tab, Tab::Search, t.tab_search);
            if has_library {
                let library = ui.selectable_value(&mut self.music_tab, Tab::Library, t.tab_library);
                #[cfg(not(target_arch = "wasm32"))]
                if library.clicked()
                    && self.records.library.is_none()
                    && self.records.tidal_library.is_none()
                    && self.records.library_request.is_none()
                    && self.records.tidal_library_request.is_none()
                {
                    self.load_library(ui.ctx());
                }
                #[cfg(target_arch = "wasm32")]
                let _: egui::Response = library;
            }
            if crate::player::SUPPORTED && self.prefs.player_sync {
                ui.selectable_value(&mut self.music_tab, Tab::Playing, t.tab_now);
            }
        });
        ui.add_space(10.0);

        let mut clicked = None;
        match self.music_tab {
            Tab::Search => clicked = self.search_tab(ui, p),
            Tab::Library => clicked = self.library_tab(ui, p),
            Tab::Playing => self.playing_tab(ui, p),
        }
        if let Some(info) = clicked {
            self.pick(ui.ctx(), info);
        }
    }

    /// A spinner while something loads, and the last error.
    fn status(&self, ui: &mut egui::Ui, p: Palette) {
        if self.search_request.is_some()
            || self.records.library_request.is_some()
            || self.records.playlist_search.is_some()
            || self.records.tidal_library_request.is_some()
            || self.records.busy()
        {
            ui.add(egui::Spinner::new().color(p.ink));
        }
        if let Some(err) = &self.error {
            ui.label(egui::RichText::new(err).color(p.soft(0.7)));
        }
    }

    fn search_tab(&mut self, ui: &mut egui::Ui, p: Palette) -> Option<AlbumSummary> {
        let t = self.prefs.lang.texts();
        let input = search_bar(
            ui,
            &mut self.query,
            t.search_hint,
            std::mem::take(&mut self.focus_search),
        );
        self.debounce_search(ui.ctx(), &input);
        ui.add_space(12.0);
        self.status(ui, p);

        let searched = self.query.trim().chars().count() >= MIN_QUERY_CHARS
            && music::parse_link(&self.query).is_none();
        let waiting = self.search_request.is_some() || self.records.playlist_search.is_some();
        if searched
            && !waiting
            && self.search_due.is_none()
            && self.results.is_empty()
            && self.records.playlists.is_empty()
            && self.error.is_none()
        {
            ui.label(egui::RichText::new(t.no_results).color(p.soft(0.7)));
        }

        let mut clicked = None;
        let mut remove = false;
        let current = self.album.as_ref().map(|a| a.info.uri());
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let sections = [
                    (t.albums, &self.results),
                    (t.playlists, &self.records.playlists),
                ];
                let both = sections.iter().all(|(_, list)| !list.is_empty());
                for (title, list) in sections {
                    if both && !list.is_empty() {
                        section_title(ui, title, p);
                    }
                    clicked = clicked
                        .take()
                        .or(record_list(ui, list, current.as_deref(), p, t));
                }
                if current.is_some() && self.results.is_empty() && self.records.playlists.is_empty()
                {
                    ui.add_space(8.0);
                    remove = ui
                        .add(egui::Button::new(t.remove_album).frame(false))
                        .clicked();
                }
            });
        if remove {
            self.album = None;
            self.page = Page::Timer;
        }
        clicked
    }

    #[cfg_attr(
        target_arch = "wasm32",
        expect(clippy::needless_pass_by_ref_mut, reason = "no library on the web")
    )]
    fn library_tab(&mut self, ui: &mut egui::Ui, p: Palette) -> Option<AlbumSummary> {
        let t = self.prefs.lang.texts();
        if ui
            .add(egui::Button::new(egui::RichText::new(t.refresh).color(p.soft(0.7))).frame(false))
            .clicked()
        {
            #[cfg(not(target_arch = "wasm32"))]
            self.load_library(ui.ctx());
        }
        self.status(ui, p);
        let current = self.album.as_ref().map(|a| a.info.uri());
        let libraries = [
            ("Spotify", &self.records.library),
            ("TIDAL", &self.records.tidal_library),
        ];
        let both = libraries.iter().all(|(_, l)| l.is_some());
        let mut clicked = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (service, library) in libraries {
                    let Some(library) = library else {
                        continue;
                    };
                    let (playlists, albums): (Vec<_>, Vec<_>) = library
                        .iter()
                        .cloned()
                        .partition(|r| r.kind == Kind::Playlist);
                    for (title, list) in [(t.playlists, &playlists), (t.albums, &albums)] {
                        if !list.is_empty() {
                            let title = if both {
                                format!("{service} · {title}")
                            } else {
                                title.to_owned()
                            };
                            section_title(ui, &title, p);
                            clicked =
                                clicked
                                    .take()
                                    .or(record_list(ui, list, current.as_deref(), p, t));
                        }
                    }
                }
            });
        clicked
    }

    /// What the player is playing, to groove with it in one click, and what comes next.
    fn playing_tab(&mut self, ui: &mut egui::Ui, p: Palette) {
        let t = self.prefs.lang.texts();
        let Some(playing) = self.playing.clone() else {
            ui.label(egui::RichText::new(t.nothing_playing).color(p.soft(0.7)));
            return;
        };
        ui.label(egui::RichText::new(&playing.app).color(p.soft(0.6)));
        ui.add(
            egui::Label::new(egui::RichText::new(&playing.title).font(theme::medium(18.0)))
                .truncate(),
        );
        let from = [playing.artist.as_str(), playing.album.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        ui.add(egui::Label::new(egui::RichText::new(from).color(p.soft(0.6))).truncate());
        ui.add_space(8.0);
        if ui
            .button(t.groove_this)
            .on_hover_text(t.groove_this_hint)
            .clicked()
        {
            self.groove_playing(ui.ctx());
        }
        self.status(ui, p);

        let queue = self.player.as_ref().map(|l| l.queue()).unwrap_or_default();
        if !queue.is_empty() {
            ui.add_space(12.0);
            section_title(ui, t.up_next, p);
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for song in queue.iter().take(QUEUE_SHOWN) {
                        ui.add(
                            egui::Label::new(format!("{} · {}", song.title, song.artist))
                                .truncate(),
                        );
                    }
                });
        }
        if let Some(err) = self.player.as_ref().and_then(|l| l.spotify_error()) {
            ui.label(egui::RichText::new(format!("Spotify: {err}")).color(p.soft(0.6)));
        }
    }

    /// Search as the user types, once they pause for [`SEARCH_DEBOUNCE`] seconds
    /// (or right away on Enter).
    fn debounce_search(&mut self, ctx: &egui::Context, input: &SearchInput) {
        let now = ctx.input(|i| i.time);
        if input.submitted {
            self.search_due = Some(now);
        } else if input.changed {
            self.search_due = Some(now + SEARCH_DEBOUNCE);
        }

        let Some(due) = self.search_due else { return };
        if now < due {
            ctx.request_repaint_after_secs((due - now) as f32);
            return;
        }
        self.search_due = None;

        let query = self.query.trim();
        // Typing back to the same text doesn't search again; Enter always does (e.g. to retry).
        if query == self.last_search && !input.submitted {
            return;
        }
        self.last_search = query.to_owned();
        self.error = None;
        if let Some(link) = music::parse_link(query) {
            self.results.clear();
            self.records.playlists.clear();
            self.open_link(ctx, link);
        } else if query.chars().count() < MIN_QUERY_CHARS {
            self.results.clear();
            self.records.playlists.clear();
            self.search_request = None;
            self.records.playlist_search = None;
        } else {
            // Replacing the pending requests drops any older, now stale, answers.
            self.search_request = Some(music::search_albums(ctx, query));
            self.records.playlist_search = Some(music::search_playlists(ctx, query));
        }
    }
}

fn section_title(ui: &mut egui::Ui, title: &str, p: Palette) {
    ui.add_space(6.0);
    ui.label(
        egui::RichText::new(title)
            .font(theme::medium(14.0))
            .color(p.soft(0.7)),
    );
}

/// The records of `list`, the one with the URI `current` marked. Returns the one clicked.
fn record_list(
    ui: &mut egui::Ui,
    list: &[AlbumSummary],
    current: Option<&str>,
    p: Palette,
    t: &crate::i18n::Texts,
) -> Option<AlbumSummary> {
    let mut clicked = None;
    for record in list {
        if album_row(ui, record, current == Some(record.uri().as_str()), p, t).clicked() {
            clicked = Some(record.clone());
        }
    }
    clicked
}

fn album_row(
    ui: &mut egui::Ui,
    album: &AlbumSummary,
    selected: bool,
    p: Palette,
    t: &crate::i18n::Texts,
) -> egui::Response {
    let byline = match album.kind {
        Kind::Album => album.artist.name.clone(),
        Kind::Playlist => [
            t.playlist.to_owned(),
            album.artist.name.clone(),
            format!("{} {}", album.nb_tracks, t.songs),
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · "),
    };
    // The selected album gets a soft background and a dot on the right (drawn: the fonts
    // have no "●").
    let fill = if selected {
        p.tint(0.12)
    } else {
        Color32::TRANSPARENT
    };
    let response = egui::Frame::new()
        .inner_margin(egui::Margin {
            left: 6,
            right: 26,
            top: 6,
            bottom: 6,
        })
        .corner_radius(10)
        .fill(fill)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                groove::cover(ui, &album.cover_small, 44.0, p.ink);
                ui.vertical(|ui| {
                    ui.add_space(2.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&album.title).font(theme::medium(16.0)),
                        )
                        .truncate(),
                    );
                    ui.add(
                        egui::Label::new(egui::RichText::new(byline).color(p.soft(0.6))).truncate(),
                    );
                });
            });
        })
        .response
        .interact(egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.hovered() {
        ui.painter().rect_filled(response.rect, 10.0, p.tint(0.08));
    }
    if selected {
        let dot = response.rect.right_center() - vec2(14.0, 0.0);
        ui.painter().circle_filled(dot, 4.0, p.ink);
    }
    response
}
