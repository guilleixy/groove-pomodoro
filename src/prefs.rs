//! App-wide preferences, picked in the settings screen and saved between runs.

use crate::i18n::Lang;
use crate::theme::Theme;

/// What the timer screen looks like.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub enum Layout {
    /// A record spinning at the bottom of the window.
    #[default]
    Vinyl,
    /// Just the clock and the controls.
    Minimal,
}

impl Layout {
    pub const ALL: [Self; 2] = [Self::Vinyl, Self::Minimal];
}

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub struct Prefs {
    pub lang: Lang,
    pub theme: Theme,
    pub layout: Layout,
    /// Show the countdown in the menu bar (macOS) / notification area (Windows).
    pub tray_timer: bool,
    /// Keep the music player in step with the timer (see `player`).
    pub player_sync: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            lang: Lang::default(),
            theme: Theme::default(),
            layout: Layout::default(),
            tray_timer: true,
            player_sync: true,
        }
    }
}
