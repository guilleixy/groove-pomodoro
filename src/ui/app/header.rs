//! The top row of every screen, which doubles as the window's title bar on desktop.

use egui::{Align2, Id, Rect, ResizeDirection, Sense, Vec2, ViewportCommand, pos2, vec2};

use super::GrooveApp;
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::groove::{self, WindowButton};

/// Width of the invisible border that resizes the window (we draw our own title bar).
const RESIZE_EDGE: f32 = 6.0;

pub(super) enum Icon {
    Glyph(&'static str),
    Back,
    /// Opens the floating window; shows the text on hover.
    Floating(&'static str),
}

impl GrooveApp {
    /// Top row: a title on the left, ghost buttons on the right (first one rightmost).
    /// On desktop it doubles as the window's title bar: drag to move, double-click to maximize,
    /// and the minimize / maximize / close buttons sit at the far right.
    pub(super) fn header(
        ui: &mut egui::Ui,
        title: &str,
        p: Palette,
        buttons: &[Icon],
    ) -> Option<usize> {
        let row = Rect::from_min_size(ui.max_rect().min, vec2(ui.max_rect().width(), 28.0));
        let native = !cfg!(target_arch = "wasm32");

        if native {
            // Everything above the bottom of the header row drags the window, except the thin
            // strip at the very top that resizes it.
            let screen = ui.ctx().screen_rect();
            let drag_zone = Rect::from_min_max(
                pos2(screen.left() + RESIZE_EDGE, screen.top() + RESIZE_EDGE),
                pos2(screen.right() - RESIZE_EDGE, row.bottom() + 6.0),
            );
            let drag = ui.interact(drag_zone, Id::new("title_bar"), Sense::click_and_drag());
            if drag.double_clicked() {
                let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
                ui.ctx()
                    .send_viewport_cmd(ViewportCommand::Maximized(!maximized));
            } else if drag.drag_started_by(egui::PointerButton::Primary) {
                ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
            }
        }

        let mut right = row.right();
        if native {
            right -= Self::window_controls(ui, row, p);
        }

        // Shrink the title if it would run into the buttons in a narrow window.
        let room = right - buttons.len() as f32 * 36.0 - 8.0 - row.left();
        let natural = ui.fonts(|f| {
            f.layout_no_wrap(title.to_owned(), theme::display(11.0), p.ink)
                .size()
                .x
        });
        let size = 11.0 * (room / natural).clamp(0.6, 1.0);
        // In a narrow window the title is cut short (with "…"), or left out if even that
        // doesn't fit, rather than running under the buttons.
        if room >= 24.0 {
            let mut job = egui::text::LayoutJob::simple_singleline(
                title.to_owned(),
                theme::display(size),
                p.ink,
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(room);
            let galley = ui.fonts(|f| f.layout_job(job));
            let pos = Align2::LEFT_CENTER
                .align_size_within_rect(galley.size(), row)
                .min;
            ui.painter().galley(pos, galley, p.ink);
        }

        let mut clicked = None;
        for (i, icon) in buttons.iter().enumerate() {
            let rect = Rect::from_center_size(
                pos2(right - 14.0 - i as f32 * 36.0, row.center().y),
                vec2(30.0, 28.0),
            );
            let response = match icon {
                Icon::Glyph(glyph) => groove::ghost_button(ui, rect, glyph, 18.0, p.ink),
                Icon::Back => groove::back_button(ui, rect, p.ink),
                Icon::Floating(hint) => {
                    groove::floating_button(ui, rect, p.ink).on_hover_text(*hint)
                }
            };
            if response.clicked() {
                clicked = Some(i);
            }
        }
        ui.advance_cursor_after_rect(row);
        clicked
    }

    /// Minimize / maximize / close at the right end of `row`. Returns the width used.
    fn window_controls(ui: &egui::Ui, row: Rect, p: Palette) -> f32 {
        let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        let size = 26.0;
        let gap = 4.0;
        let kinds = [
            WindowButton::Close,
            WindowButton::Maximize,
            WindowButton::Minimize,
        ];
        for (i, kind) in kinds.into_iter().enumerate() {
            let x = row.right() - size / 2.0 - i as f32 * (size + gap);
            let rect = Rect::from_center_size(pos2(x, row.center().y), Vec2::splat(size));
            if groove::window_button(ui, rect, kind, maximized, p.ink).clicked() {
                let cmd = match kind {
                    WindowButton::Minimize => ViewportCommand::Minimized(true),
                    WindowButton::Maximize => ViewportCommand::Maximized(!maximized),
                    WindowButton::Close => ViewportCommand::Close,
                };
                ui.ctx().send_viewport_cmd(cmd);
            }
        }
        kinds.len() as f32 * (size + gap) + 16.0
    }
}

/// Lets the user resize the undecorated window by dragging its edges.
pub(super) fn resize_edges(ctx: &egui::Context) {
    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let screen = ctx.screen_rect();
    let near = |a: f32, b: f32| (a - b).abs() <= RESIZE_EDGE;
    let (n, s) = (near(pos.y, screen.top()), near(pos.y, screen.bottom()));
    let (w, e) = (near(pos.x, screen.left()), near(pos.x, screen.right()));

    let (dir, cursor) = match (n, s, w, e) {
        (true, _, true, _) => (ResizeDirection::NorthWest, egui::CursorIcon::ResizeNwSe),
        (_, true, _, true) => (ResizeDirection::SouthEast, egui::CursorIcon::ResizeNwSe),
        (true, _, _, true) => (ResizeDirection::NorthEast, egui::CursorIcon::ResizeNeSw),
        (_, true, true, _) => (ResizeDirection::SouthWest, egui::CursorIcon::ResizeNeSw),
        (true, ..) => (ResizeDirection::North, egui::CursorIcon::ResizeVertical),
        (_, true, ..) => (ResizeDirection::South, egui::CursorIcon::ResizeVertical),
        (.., true, _) => (ResizeDirection::West, egui::CursorIcon::ResizeHorizontal),
        (.., true) => (ResizeDirection::East, egui::CursorIcon::ResizeHorizontal),
        _ => return,
    };
    ctx.set_cursor_icon(cursor);
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
    }
}
