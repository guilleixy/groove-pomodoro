//! The settings screen: pomodoro durations, sound, language, layout and theme.

use egui::{Color32, Response, Sense, Stroke, Ui, vec2};

use crate::i18n::Lang;
use crate::player::{self, Playing};
use crate::pomodoro::{Pomodoro, Settings};
use crate::prefs::{Layout, Prefs};
use crate::sound::{Chime, SoundTheme};
use crate::theme::{self, Palette, Theme};

/// Below this width, each label goes above its controls instead of beside them.
const NARROW: f32 = 420.0;

/// The width of the labels when they're beside their controls.
const LABEL_WIDTH: f32 = 130.0;

const ROW_GAP: f32 = 14.0;

/// One setting: its label, and its controls beside it (wrapping onto more lines if they
/// don't fit) or, in a narrow window, below it.
fn row(ui: &mut Ui, wide: bool, label: &str, hint: Option<&str>, add: impl FnOnce(&mut Ui)) {
    let with_hint = |response: egui::Response| {
        if let Some(hint) = hint {
            response.on_hover_text(hint);
        }
    };
    if wide {
        ui.horizontal_top(|ui| {
            let height = ui.spacing().interact_size.y.max(28.0);
            ui.allocate_ui_with_layout(
                vec2(LABEL_WIDTH, height),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_width(LABEL_WIDTH);
                    with_hint(ui.add(egui::Label::new(label).wrap()));
                },
            );
            ui.vertical(|ui| ui.horizontal_wrapped(add));
        });
    } else {
        with_hint(ui.add(egui::Label::new(
            egui::RichText::new(label).font(theme::medium(15.0)),
        )));
        ui.horizontal_wrapped(add);
    }
    ui.add_space(ROW_GAP);
}

/// The Spotify account, where it can be connected.
pub struct SpotifyStatus {
    /// Who's logged in, if anyone.
    pub user: Option<String>,
    /// Waiting for the user to log in, in the browser.
    pub waiting: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpotifyAction {
    Connect,
    Disconnect,
}

/// Returns what the user asked to do with their Spotify account, if anything.
pub fn settings_ui(
    ui: &mut Ui,
    pomo: &mut Pomodoro,
    prefs: &mut Prefs,
    playing: Option<&Playing>,
    spotify: Option<&SpotifyStatus>,
    p: Palette,
) -> Option<SpotifyAction> {
    let t = prefs.lang.texts();
    let fresh = pomo.is_fresh() && !pomo.is_running();
    let before = pomo.settings.clone();
    let has_album = pomo.has_album();

    let wide = ui.available_width() >= NARROW;
    let controls_width = if wide {
        ui.available_width() - LABEL_WIDTH - ui.spacing().item_spacing.x
    } else {
        ui.available_width()
    };
    // Room for the value beside the slider.
    ui.spacing_mut().slider_width = (controls_width - 90.0).clamp(60.0, 180.0);

    let s = &mut pomo.settings;
    // With an album this is the target length of each block it's split into.
    row(ui, wide, t.focus_length, None, |ui| {
        ui.add(egui::Slider::new(&mut s.work_minutes, 1..=90).suffix(" min"));
    });
    row(ui, wide, t.break_length, None, |ui| {
        ui.add(egui::Slider::new(&mut s.short_break_minutes, 1..=30).suffix(" min"));
    });
    row(ui, wide, t.long_break_length, None, |ui| {
        ui.add(egui::Slider::new(&mut s.long_break_minutes, 1..=60).suffix(" min"));
    });
    row(ui, wide, t.rounds, None, |ui| {
        if has_album {
            // The album decides: one round per block.
            ui.label(t.album_length);
        } else {
            ui.add(egui::Slider::new(&mut s.rounds_before_long_break, 1..=8));
        }
    });
    row(ui, wide, t.auto_start, None, |ui| {
        ui.checkbox(&mut s.auto_start_next, "");
    });

    sound_rows(ui, wide, prefs);

    if cfg!(any(target_os = "windows", target_os = "macos")) {
        row(ui, wide, t.tray_timer, None, |ui| {
            ui.checkbox(&mut prefs.tray_timer, "");
        });
    }

    if player::SUPPORTED {
        row(ui, wide, t.player_sync, Some(t.player_sync_hint), |ui| {
            ui.checkbox(&mut prefs.player_sync, "")
                .on_hover_text(t.player_sync_hint);
            if prefs.player_sync {
                let status = playing.map_or_else(
                    || t.no_player.to_owned(),
                    |p| format!("{} · {}", p.app, p.title),
                );
                ui.add(egui::Label::new(egui::RichText::new(status).color(p.soft(0.6))).truncate());
            }
        });
    }
    let action = spotify.and_then(|status| spotify_rows(ui, wide, prefs, status, p));

    row(ui, wide, t.layout, None, |ui| {
        for layout in Layout::ALL {
            let button = ui.selectable_value(&mut prefs.layout, layout, t.layout_name(layout));
            if layout.cover_colors() {
                button.on_hover_text(t.cover_colors_hint);
            }
        }
    });

    row(ui, wide, t.theme, None, |ui| {
        for theme in Theme::ALL {
            let selected = prefs.theme == theme;
            if swatch(ui, theme.swatch(), selected, p.ink)
                .on_hover_text(t.theme_name(theme))
                .clicked()
            {
                prefs.theme = theme;
            }
        }
    });

    row(ui, wide, t.language, None, |ui| {
        for lang in Lang::ALL {
            ui.selectable_value(&mut prefs.lang, lang, lang.name());
        }
    });

    ui.add_space(4.0);
    ui.label(
        egui::RichText::new(format!("{} {}", pomo.total_completed(), t.completed))
            .color(p.soft(0.6)),
    );
    ui.horizontal_wrapped(|ui| {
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
    action
}

/// Connecting a Spotify account, and the user's own client id.
fn spotify_rows(
    ui: &mut Ui,
    wide: bool,
    prefs: &mut Prefs,
    status: &SpotifyStatus,
    p: Palette,
) -> Option<SpotifyAction> {
    let t = prefs.lang.texts();
    let mut action = None;
    row(ui, wide, t.spotify, Some(t.spotify_hint), |ui| {
        if let Some(user) = &status.user {
            ui.label(
                egui::RichText::new(format!("{} {user}", t.spotify_connected)).color(p.soft(0.7)),
            );
            if ui.button(t.spotify_disconnect).clicked() {
                action = Some(SpotifyAction::Disconnect);
            }
        } else if status.waiting {
            ui.add(egui::Spinner::new().color(p.ink));
            ui.label(egui::RichText::new(t.spotify_waiting).color(p.soft(0.7)));
        } else if ui
            .button(t.spotify_connect)
            .on_hover_text(t.spotify_hint)
            .clicked()
        {
            action = Some(SpotifyAction::Connect);
        }
    });
    if status.user.is_none() {
        row(
            ui,
            wide,
            t.spotify_client_id,
            Some(t.spotify_client_id_hint),
            |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut prefs.spotify_client_id)
                        .hint_text("abc123…")
                        .desired_width(ui.spacing().slider_width + 60.0),
                )
                .on_hover_text(t.spotify_client_id_hint);
            },
        );
    }
    action
}

/// The chime: on or off, its volume and its instrument (changing them plays it).
fn sound_rows(ui: &mut Ui, wide: bool, prefs: &mut Prefs) {
    let t = prefs.lang.texts();
    row(ui, wide, t.sound, Some(t.sound_hint), |ui| {
        ui.checkbox(&mut prefs.sound, "")
            .on_hover_text(t.sound_hint);
        if prefs.sound {
            let slider = ui
                .add(egui::Slider::new(&mut prefs.volume, 0..=100).suffix(" %"))
                .on_hover_text(t.sound_hint);
            if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
                prefs.play(Chime::BreakTime);
            }
        }
    });
    if prefs.sound {
        row(ui, wide, t.sound_theme, Some(t.sound_theme_hint), |ui| {
            for theme in SoundTheme::ALL {
                if ui
                    .selectable_value(&mut prefs.sound_theme, theme, t.sound_theme_name(theme))
                    .clicked()
                {
                    prefs.play(Chime::BreakTime);
                }
            }
        });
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

    // Centered in the ring: the middle dot at its center.
    let r = 7.0;
    for (i, color) in colors.into_iter().enumerate() {
        let c = rect.center() + vec2((i as f32 - 1.0) * 12.0, 0.0);
        painter.circle_filled(c, r, color);
        painter.circle_stroke(c, r, Stroke::new(1.0, ink.gamma_multiply(0.3)));
    }
    response
}
