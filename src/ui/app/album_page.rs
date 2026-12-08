//! Picking a record: searching albums (or pasting a link to an album or playlist), the user's
//! libraries in the connected services, or whatever is playing now.

use egui::{Color32, vec2};

use super::header::Icon;
use super::{GrooveApp, Page};
use crate::domain::links;
use crate::domain::record::{AlbumSummary, Kind};
use crate::services::deezer;
use crate::services::task::Pending;
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::groove;
use crate::ui::widgets::search_bar::{SearchInput, search_bar};

/// Seconds to wait after the last keystroke before searching.
const SEARCH_DEBOUNCE: f64 = 0.35;
const MIN_QUERY_CHARS: usize = 2;
/// How many songs of the queue to show.
const QUEUE_SHOWN: usize = 8;

/// Searching albums, as the user types.
#[derive(Default)]
pub(super) struct Search {
    /// Whether to focus the search box (when the screen opens).
    pub focus: bool,
    pub results: Vec<AlbumSummary>,
    /// When the pending search should run (debounced typing).
    due: Option<f64>,
    /// The query of the latest search, to skip repeating it.
    last: String,
    pub request: Option<Pending<Vec<AlbumSummary>>>,
    tab: Tab,
}

/// The parts of the music screen.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Tab {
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

        let has_library = self.records.connected();
        if !has_library && self.search.tab == Tab::Library {
            self.search.tab = Tab::Search;
        }
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.search.tab, Tab::Search, t.tab_search);
            if has_library {
                let library =
                    ui.selectable_value(&mut self.search.tab, Tab::Library, t.tab_library);
                let loaded = self
                    .records
                    .connections
                    .iter()
                    .any(|c| c.library.is_some() || c.library_request.is_some());
                if library.clicked() && !loaded {
                    self.load_library(ui.ctx());
                }
            }
            if crate::platform::player::SUPPORTED && self.prefs.player_sync {
                ui.selectable_value(&mut self.search.tab, Tab::Playing, t.tab_now);
            }
        });
        ui.add_space(10.0);

        let mut clicked = None;
        match self.search.tab {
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
        if self.search.request.is_some() || self.records.loading_library() || self.records.busy() {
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
            std::mem::take(&mut self.search.focus),
        );
        self.debounce_search(ui.ctx(), &input);
        ui.add_space(12.0);
        self.status(ui, p);

        let searched = self.query.trim().chars().count() >= MIN_QUERY_CHARS
            && links::parse_link(&self.query).is_none();
        if searched
            && self.search.request.is_none()
            && self.search.due.is_none()
            && self.search.results.is_empty()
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
                clicked = record_list(ui, &self.search.results, current.as_deref(), p, t);
                if current.is_some() && self.search.results.is_empty() {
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

    fn library_tab(&mut self, ui: &mut egui::Ui, p: Palette) -> Option<AlbumSummary> {
        let t = self.prefs.lang.texts();
        if ui
            .add(egui::Button::new(egui::RichText::new(t.refresh).color(p.soft(0.7))).frame(false))
            .clicked()
        {
            self.load_library(ui.ctx());
        }
        self.status(ui, p);
        let current = self.album.as_ref().map(|a| a.info.uri());
        let libraries: Vec<_> = self
            .records
            .connections
            .iter()
            .filter_map(|c| Some((c.service.name(), c.library.as_ref()?)))
            .collect();
        let several = libraries.len() > 1;
        let mut clicked = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (service, library) in libraries {
                    let (playlists, albums): (Vec<_>, Vec<_>) = library
                        .iter()
                        .cloned()
                        .partition(|r| r.kind == Kind::Playlist);
                    for (title, list) in [(t.playlists, &playlists), (t.albums, &albums)] {
                        if !list.is_empty() {
                            let title = if several {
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
        let Some(playing) = self.player.playing.clone() else {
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

        let queue = self
            .player
            .link
            .as_ref()
            .map(|l| l.queue())
            .unwrap_or_default();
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
        if let Some(err) = self.player.link.as_ref().and_then(|l| l.remote_error()) {
            ui.label(egui::RichText::new(err).color(p.soft(0.6)));
        }
    }

    /// Search as the user types, once they pause for [`SEARCH_DEBOUNCE`] seconds
    /// (or right away on Enter).
    fn debounce_search(&mut self, ctx: &egui::Context, input: &SearchInput) {
        let now = ctx.input(|i| i.time);
        if input.submitted {
            self.search.due = Some(now);
        } else if input.changed {
            self.search.due = Some(now + SEARCH_DEBOUNCE);
        }

        let Some(due) = self.search.due else { return };
        if now < due {
            ctx.request_repaint_after_secs((due - now) as f32);
            return;
        }
        self.search.due = None;

        let query = self.query.trim();
        // Typing back to the same text doesn't search again; Enter always does (e.g. to retry).
        if query == self.search.last && !input.submitted {
            return;
        }
        self.search.last = query.to_owned();
        self.error = None;
        if let Some(link) = links::parse_link(query) {
            self.search.results.clear();
            self.open_link(ctx, link);
        } else if query.chars().count() < MIN_QUERY_CHARS {
            self.search.results.clear();
            self.search.request = None;
        } else {
            // Replacing the pending request drops any older, now stale, answer.
            self.search.request = Some(deezer::search_albums(ctx, query));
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
    t: &crate::ui::i18n::Texts,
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
    t: &crate::ui::i18n::Texts,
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
