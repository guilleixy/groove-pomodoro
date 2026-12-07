//! Searching Deezer for an album and picking one.

use egui::{Color32, vec2};

use super::header::Icon;
use super::{GrooveApp, Page};
use crate::music::{self, AlbumSummary};
use crate::theme::{self, Palette};
use crate::widgets::groove;
use crate::widgets::search_bar::{SearchInput, search_bar};

/// Seconds to wait after the last keystroke before searching.
const SEARCH_DEBOUNCE: f64 = 0.35;
/// Shorter queries don't search.
const MIN_QUERY_CHARS: usize = 2;

impl GrooveApp {
    pub(super) fn album_page(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        if Self::header(ui, self.prefs.lang.texts().album, p, &[Icon::Back]).is_some() {
            self.open(Page::Timer);
        }
        ui.add_space(20.0);

        let hint = self.prefs.lang.texts().search_hint;
        let input = search_bar(
            ui,
            &mut self.query,
            hint,
            std::mem::take(&mut self.focus_search),
        );
        self.debounce_search(ui.ctx(), &input);
        ui.add_space(12.0);

        if self.search_request.is_some() || self.album_request.is_some() {
            ui.add(egui::Spinner::new().color(p.ink));
        }
        if let Some(err) = &self.error {
            ui.label(egui::RichText::new(err).color(p.soft(0.7)));
        }

        let mut clicked = None;
        let mut remove = false;
        let current_id = self.album.as_ref().map(|a| a.info.id);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for result in &self.results {
                    if album_row(ui, result, current_id == Some(result.id), p).clicked() {
                        clicked = Some(result.clone());
                    }
                }
                if current_id.is_some() && self.results.is_empty() {
                    ui.add_space(8.0);
                    remove = ui
                        .add(egui::Button::new(self.prefs.lang.texts().remove_album).frame(false))
                        .clicked();
                }
            });

        if remove {
            self.album = None;
            self.page = Page::Timer;
        }
        if let Some(info) = clicked {
            let pending = music::album_tracks(ui.ctx(), info.id);
            self.album_request = Some((info, pending));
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
        if query.chars().count() < MIN_QUERY_CHARS {
            // Too short to be useful: clear instead of searching.
            self.results.clear();
            self.search_request = None;
        } else {
            // Replacing the pending request drops any older, now stale, answer.
            self.search_request = Some(music::search_albums(ctx, query));
        }
    }
}

fn album_row(
    ui: &mut egui::Ui,
    album: &AlbumSummary,
    selected: bool,
    p: Palette,
) -> egui::Response {
    // The selected album gets a soft background and a dot on the right (drawn: the fonts
    // have no "●").
    let fill = if selected {
        p.soft(0.12)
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
                        egui::Label::new(
                            egui::RichText::new(&album.artist.name).color(p.soft(0.6)),
                        )
                        .truncate(),
                    );
                });
            });
        })
        .response
        .interact(egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.hovered() {
        ui.painter().rect_filled(response.rect, 10.0, p.soft(0.08));
    }
    if selected {
        let dot = response.rect.right_center() - vec2(14.0, 0.0);
        ui.painter().circle_filled(dot, 4.0, p.ink);
    }
    response
}
