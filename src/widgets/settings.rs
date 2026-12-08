//! The settings screen: pomodoro durations, language, layout and theme.

use egui::{Color32, Response, Sense, Stroke, vec2};

use crate::i18n::Lang;
use crate::player::{self, Playing};
use crate::pomodoro::{Pomodoro, Settings};
use crate::prefs::{Layout, Prefs};
use crate::theme::Theme;

fn layout_picker(ui: &mut egui::Ui, current: &mut Layout, t: &crate::i18n::Texts) {
    for layout in Layout::ALL {
        let button = ui.selectable_value(current, layout, t.layout_name(layout));
        if layout.cover_colors() {
            button.on_hover_text(t.cover_colors_hint);
        }
    }
}

pub fn settings_ui(
    ui: &mut egui::Ui,
    pomo: &mut Pomodoro,
    prefs: &mut Prefs,
    playing: Option<&Playing>,
) {
    let t = prefs.lang.texts();
    let ink = ui.visuals().text_color();
    let fresh = pomo.is_fresh() && !pomo.is_running();
    let before = pomo.settings.clone();
    let has_album = pomo.has_album();
    let s = &mut pomo.settings;

    egui::Grid::new("pomodoro_settings")
        .num_columns(2)
        .spacing([24.0, 16.0])
        .show(ui, |ui| {
            // With an album this is the target length of each block it's split into.
            ui.label(t.focus_length);
            ui.add(egui::Slider::new(&mut s.work_minutes, 1..=90).suffix(" min"));
            ui.end_row();

            ui.label(t.break_length);
            ui.add(egui::Slider::new(&mut s.short_break_minutes, 1..=30).suffix(" min"));
            ui.end_row();

            ui.label(t.long_break_length);
            ui.add(egui::Slider::new(&mut s.long_break_minutes, 1..=60).suffix(" min"));
            ui.end_row();

            ui.label(t.rounds);
            if has_album {
                // The album decides: one round per block.
                ui.label(t.album_length);
            } else {
                ui.add(egui::Slider::new(&mut s.rounds_before_long_break, 1..=8));
            }
            ui.end_row();

            ui.label(t.auto_start);
            ui.checkbox(&mut s.auto_start_next, "");
            ui.end_row();

            if cfg!(any(target_os = "windows", target_os = "macos")) {
                ui.label(t.tray_timer);
                ui.checkbox(&mut prefs.tray_timer, "");
                ui.end_row();
            }

            if player::SUPPORTED {
                ui.label(t.player_sync).on_hover_text(t.player_sync_hint);
                ui.horizontal(|ui| {
                    ui.checkbox(&mut prefs.player_sync, "")
                        .on_hover_text(t.player_sync_hint);
                    if prefs.player_sync {
                        let status = playing.map_or_else(
                            || t.no_player.to_owned(),
                            |p| format!("{} · {}", p.app, p.title),
                        );
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(status).color(ink.gamma_multiply(0.6)),
                            )
                            .truncate(),
                        );
                    }
                });
                ui.end_row();
            }

            ui.label(t.layout);
            ui.horizontal_wrapped(|ui| layout_picker(ui, &mut prefs.layout, t));
            ui.end_row();

            ui.label(t.theme);
            ui.horizontal_wrapped(|ui| {
                for theme in Theme::ALL {
                    let selected = prefs.theme == theme;
                    if swatch(ui, theme.swatch(), selected, ink)
                        .on_hover_text(t.theme_name(theme))
                        .clicked()
                    {
                        prefs.theme = theme;
                    }
                }
            });
            ui.end_row();

            ui.label(t.language);
            ui.horizontal(|ui| {
                for lang in Lang::ALL {
                    ui.selectable_value(&mut prefs.lang, lang, lang.name());
                }
            });
            ui.end_row();
        });

    ui.add_space(16.0);
    ui.label(
        egui::RichText::new(format!("{} {}", pomo.total_completed(), t.completed))
            .color(ink.gamma_multiply(0.6)),
    );
    ui.horizontal(|ui| {
        if ui.button(t.reset_cycle).clicked() {
            pomo.reset_cycle();
        }
        if ui.button(t.defaults).clicked() {
            pomo.settings = Settings::default();
        }
    });

    // If the current phase hasn't started yet, apply the new durations right away.
    if before != pomo.settings && fresh {
        pomo.reset();
    }
}

/// Three overlapping dots with a theme's colors; outlined when selected.
fn swatch(ui: &mut egui::Ui, colors: [Color32; 3], selected: bool, ink: Color32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(48.0, 26.0), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let painter = ui.painter();

    let ring = if selected {
        Some(1.8)
    } else if response.hovered() {
        Some(1.0)
    } else {
        None
    };
    if let Some(width) = ring {
        painter.rect_stroke(
            rect,
            13.0,
            Stroke::new(width, ink),
            egui::StrokeKind::Inside,
        );
    }

    let r = 7.0;
    for (i, color) in colors.into_iter().enumerate() {
        let c = rect.left_center() + vec2(11.0 + i as f32 * 12.0, 0.0);
        painter.circle_filled(c, r, color);
        painter.circle_stroke(c, r, Stroke::new(1.0, ink.gamma_multiply(0.3)));
    }
    response
}
