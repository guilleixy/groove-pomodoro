//! The minimal, custom-painted pieces of the main screen.

use std::f32::consts::TAU;

use egui::epaint::Vertex;
use egui::{
    Align2, Color32, FontId, Mesh, Pos2, Rect, Response, Sense, Shape, Stroke, Vec2, pos2, vec2,
};

use crate::domain::record::Album;

/// Big clock text. Every digit gets the same cell width so the text doesn't wobble as it counts.
pub fn clock(ui: &mut egui::Ui, text: &str, font: &FontId, color: Color32) -> Rect {
    let (digit_w, colon_w, height) = ui.fonts(|f| {
        let digit_w = ('0'..='9')
            .map(|c| f.glyph_width(font, c))
            .fold(0.0, f32::max);
        (digit_w, f.glyph_width(font, ':'), f.row_height(font))
    });
    let cell = |c: char| if c.is_ascii_digit() { digit_w } else { colon_w };
    let width: f32 = text.chars().map(cell).sum();

    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let mut x = rect.left();
    for c in text.chars() {
        let w = cell(c);
        ui.painter().text(
            pos2(x + w / 2.0, rect.center().y),
            Align2::CENTER_CENTER,
            c,
            font.clone(),
            color,
        );
        x += w;
    }
    rect
}

/// Round play/pause button.
pub fn play_button(
    ui: &egui::Ui,
    rect: Rect,
    running: bool,
    ink: Color32,
    bg: Color32,
) -> Response {
    let response = ui
        .interact(rect, ui.id().with("play"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let grow = ui.ctx().animate_bool(response.id, response.hovered());
    let radius = rect.width() / 2.0 * (0.94 + 0.06 * grow);
    let c = rect.center();
    let painter = ui.painter();
    painter.circle_filled(c, radius, ink);

    let s = radius * 0.32;
    if running {
        let bar = vec2(s * 0.42, s * 2.0);
        for dx in [-s * 0.42, s * 0.42] {
            painter.rect_filled(Rect::from_center_size(c + vec2(dx, 0.0), bar), 2.0, bg);
        }
    } else {
        // Triangle, nudged right so it looks optically centered.
        let o = c + vec2(s * 0.2, 0.0);
        painter.add(egui::Shape::convex_polygon(
            vec![
                o + vec2(-s * 0.8, -s),
                o + vec2(s, 0.0),
                o + vec2(-s * 0.8, s),
            ],
            bg,
            Stroke::NONE,
        ));
    }
    response
}

/// A frameless icon/text button placed at `rect`.
pub fn ghost_button(ui: &egui::Ui, rect: Rect, text: &str, size: f32, color: Color32) -> Response {
    let response = ui
        .interact(rect, ui.id().with(text), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let alpha = if response.hovered() { 1.0 } else { 0.65 };
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(size),
        color.gamma_multiply(alpha),
    );
    response
}

/// Small dots showing the rounds done in this cycle.
pub fn cycle_dots(ui: &mut egui::Ui, filled: u32, total: u32, color: Color32) {
    let r = 3.5;
    let gap = 8.0;
    let width = total as f32 * 2.0 * r + total.saturating_sub(1) as f32 * gap;
    let (rect, _) = ui.allocate_exact_size(vec2(width, 2.0 * r), Sense::hover());
    for i in 0..total {
        let c = Pos2::new(
            rect.left() + r + i as f32 * (2.0 * r + gap),
            rect.center().y,
        );
        if i < filled {
            ui.painter().circle_filled(c, r, color);
        } else {
            ui.painter()
                .circle_stroke(c, r, Stroke::new(1.2, color.gamma_multiply(0.5)));
        }
    }
}

/// The album as a bar split into one segment per song, filled up to `elapsed`, with a tick
/// at each of `cuts` (album seconds where a focus block ends and a break comes).
/// Returns the index of a clicked song, if any.
pub fn track_bar(
    ui: &mut egui::Ui,
    album: &Album,
    elapsed: f64,
    cuts: &[f64],
    width: f32,
    color: Color32,
    interactive: bool,
) -> Option<usize> {
    let height = 18.0; // taller than drawn, so it's easy to hover/click
    let bar_h = 5.0;
    let gap = 3.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());

    let total = album.duration_secs().max(1.0);
    let usable = width - gap * album.tracks.len().saturating_sub(1) as f32;
    let mut x = rect.left();
    let mut start = 0.0;
    let mut clicked = None;
    // Where each cut is drawn: in the gap between songs, or inside a song if it falls mid-song.
    let mut cut_xs = Vec::with_capacity(cuts.len());

    for (i, track) in album.tracks.iter().enumerate() {
        let dur = f64::from(track.duration);
        let w = (usable * (dur / total) as f32).max(1.0);
        let seg = Rect::from_min_size(pos2(x, rect.center().y - bar_h / 2.0), vec2(w, bar_h));
        let hit = Rect::from_min_max(pos2(x, rect.top()), pos2(x + w, rect.bottom()));

        let sense = if interactive {
            Sense::click()
        } else {
            Sense::hover()
        };
        let response = ui.interact(hit, ui.id().with(("track", i)), sense);
        let hovered = response.hovered();

        let painter = ui.painter();
        let base = color.gamma_multiply(if hovered { 0.45 } else { 0.25 });
        painter.rect_filled(seg, 2.5, base);
        let done = ((elapsed - start) / dur.max(1.0)).clamp(0.0, 1.0) as f32;
        if done > 0.0 {
            let mut filled = seg;
            filled.set_width(w * done);
            painter.rect_filled(filled, 2.5, color);
        }

        let response = response.on_hover_text(format!(
            "{}. {}  ·  {}",
            i + 1,
            track.title,
            format_secs(dur)
        ));
        if response.clicked() {
            clicked = Some(i);
        }

        for &cut in cuts {
            if i > 0 && (cut - start).abs() < 0.5 {
                cut_xs.push(x - gap / 2.0);
            } else if cut > start + 0.5 && cut < start + dur {
                cut_xs.push(x + w * ((cut - start) / dur) as f32);
            }
        }

        x += w + gap;
        start += dur;
    }

    for cut_x in cut_xs {
        ui.painter().line_segment(
            [
                pos2(cut_x, rect.center().y - 4.5),
                pos2(cut_x, rect.center().y + 4.5),
            ],
            Stroke::new(1.0, color.gamma_multiply(0.55)),
        );
    }
    clicked
}

/// Square album cover, or a placeholder.
pub fn cover(ui: &mut egui::Ui, url: &str, size: f32, color: Color32) {
    if url.is_empty() {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
        ui.painter()
            .rect_filled(rect, 6.0, color.gamma_multiply(0.15));
    } else {
        ui.add(
            egui::Image::new(url)
                .fit_to_exact_size(Vec2::splat(size))
                .corner_radius(6.0),
        );
    }
}

/// The custom window controls that replace the OS title bar.
#[derive(Clone, Copy, Hash, PartialEq, Eq)]
pub enum WindowButton {
    Minimize,
    Maximize,
    Close,
}

/// A window control, drawn with lines so it stays crisp at any scale.
pub fn window_button(
    ui: &egui::Ui,
    rect: Rect,
    kind: WindowButton,
    maximized: bool,
    color: Color32,
) -> Response {
    let response = ui.interact(rect, ui.id().with(kind), Sense::click());
    let painter = ui.painter();
    if response.hovered() {
        painter.circle_filled(
            rect.center(),
            rect.height() / 2.0,
            color.gamma_multiply(0.15),
        );
    }

    let c = rect.center();
    let s = 4.5;
    let stroke = Stroke::new(1.5, color);
    match kind {
        WindowButton::Minimize => {
            painter.line_segment([c - vec2(s, 0.0), c + vec2(s, 0.0)], stroke);
        }
        WindowButton::Maximize if maximized => {
            // Two overlapping squares: "restore".
            let small = Vec2::splat(s * 1.6);
            let back = Rect::from_center_size(c + vec2(1.5, -1.5), small);
            let front = Rect::from_center_size(c - vec2(1.5, -1.5), small);
            painter.rect_stroke(back, 1.5, stroke, egui::StrokeKind::Middle);
            painter.rect_filled(front, 1.5, ui.visuals().panel_fill);
            painter.rect_stroke(front, 1.5, stroke, egui::StrokeKind::Middle);
        }
        WindowButton::Maximize => {
            let square = Rect::from_center_size(c, Vec2::splat(s * 2.0));
            painter.rect_stroke(square, 1.5, stroke, egui::StrokeKind::Middle);
        }
        WindowButton::Close => {
            painter.line_segment([c + vec2(-s, -s), c + vec2(s, s)], stroke);
            painter.line_segment([c + vec2(-s, s), c + vec2(s, -s)], stroke);
        }
    }
    response
}

/// Arrow pointing left, drawn with lines (the fonts have no "←").
pub fn back_button(ui: &egui::Ui, rect: Rect, color: Color32) -> Response {
    let response = ui
        .interact(rect, ui.id().with("back"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let alpha = if response.hovered() { 1.0 } else { 0.65 };
    let stroke = Stroke::new(1.8, color.gamma_multiply(alpha));
    let c = rect.center();
    let s = 7.0;
    let tip = c - vec2(s, 0.0);
    let painter = ui.painter();
    painter.line_segment([tip, c + vec2(s, 0.0)], stroke);
    painter.line_segment([tip, tip + vec2(s * 0.7, -s * 0.7)], stroke);
    painter.line_segment([tip, tip + vec2(s * 0.7, s * 0.7)], stroke);
    response
}

/// A window with a smaller one in its corner: opens the floating window.
pub fn floating_button(ui: &egui::Ui, rect: Rect, color: Color32) -> Response {
    let response = ui
        .interact(rect, ui.id().with("floating"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let alpha = if response.hovered() { 1.0 } else { 0.65 };
    let color = color.gamma_multiply(alpha);
    let outer = Rect::from_center_size(rect.center(), vec2(16.0, 12.0));
    let inner = Rect::from_min_max(outer.center() + vec2(1.0, 0.5), outer.max - vec2(2.0, 2.0));
    let painter = ui.painter();
    painter.rect_stroke(
        outer,
        2.0,
        Stroke::new(1.6, color),
        egui::StrokeKind::Inside,
    );
    painter.rect_filled(inner, 1.0, color);
    response
}

/// Radius of a record's label (the album cover), as a fraction of the record's radius.
pub const VINYL_LABEL: f32 = 0.34;

/// A vinyl record rotated by `angle`, to sit behind the clock.
/// The label is the album cover (once loaded), cut into a circle.
pub fn vinyl(
    ctx: &egui::Context,
    c: Pos2,
    r: f32,
    angle: f32,
    cover_url: &str,
    p: crate::ui::theme::Palette,
    strength: f32,
) -> Shape {
    let disc = p.disc.gamma_multiply(strength);
    let groove = p.bg.gamma_multiply(0.18);
    let mut shapes = vec![Shape::circle_filled(c, r, disc)];

    for f in [0.94, 0.86, 0.79, 0.72, 0.64, 0.56, 0.49] {
        shapes.push(Shape::circle_stroke(c, r * f, Stroke::new(1.0, groove)));
    }

    // Label: the album cover mapped onto a disc, so it turns with the record.
    let label_r = r * VINYL_LABEL;
    let texture = ctx
        .try_load_texture(
            cover_url,
            egui::TextureOptions::LINEAR,
            egui::SizeHint::default(),
        )
        .ok()
        .and_then(|poll| poll.texture_id());
    match texture {
        Some(id) => {
            let tint = Color32::WHITE.gamma_multiply((strength * 1.4).min(1.0));
            let mut mesh = Mesh::with_texture(id);
            let n = 72_u32;
            mesh.vertices.push(Vertex {
                pos: c,
                uv: pos2(0.5, 0.5),
                color: tint,
            });
            for i in 0..=n {
                let a = TAU * i as f32 / n as f32;
                mesh.vertices.push(Vertex {
                    pos: c + label_r * Vec2::angled(a + angle),
                    uv: pos2(0.5, 0.5) + 0.5 * Vec2::angled(a),
                    color: tint,
                });
            }
            for i in 0..n {
                mesh.add_triangle(0, i + 1, i + 2);
            }
            shapes.push(Shape::mesh(mesh));
        }
        None => shapes.push(Shape::circle_filled(
            c,
            label_r,
            p.accent.gamma_multiply(strength * 1.6),
        )),
    }
    // Smooth the label's edge and add the spindle hole.
    shapes.push(Shape::circle_stroke(c, label_r, Stroke::new(2.0, disc)));
    shapes.push(Shape::circle_filled(c, r * 0.025, p.bg));

    Shape::Vec(shapes)
}

/// `m:ss`
fn format_secs(secs: f64) -> String {
    let secs = secs.max(0.0) as u64;
    format!("{}:{:02}", secs / 60, secs % 60)
}
