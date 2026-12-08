//! App-wide preferences, picked in the settings screen and saved between runs.

use crate::platform::sound::{Chime, SoundTheme};
use crate::ui::i18n::Lang;
use crate::ui::theme::Theme;

/// What the timer screen looks like.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub enum Layout {
    /// A record spinning at the bottom of the window.
    #[default]
    Vinyl,
    /// Just the clock and the controls.
    Minimal,
    /// The record, with every color taken from the album cover (see `chameleon`).
    Chameleon,
    /// The album cover as flat tiles of its own colors, behind the clock.
    Mosaic,
    /// The album cover itself, behind the clock.
    Cover,
}

impl Layout {
    pub const ALL: [Self; 5] = [
        Self::Vinyl,
        Self::Minimal,
        Self::Chameleon,
        Self::Mosaic,
        Self::Cover,
    ];

    /// Whether the colors come from the album cover instead of the theme.
    pub fn cover_colors(self) -> bool {
        matches!(self, Self::Chameleon | Self::Mosaic | Self::Cover)
    }

    /// Whether the record spins at the bottom of the window.
    pub fn record(self) -> bool {
        matches!(self, Self::Vinyl | Self::Chameleon)
    }

    /// Whether the album cover fills the background.
    pub fn backdrop(self) -> Option<crate::ui::chameleon::Backdrop> {
        match self {
            Self::Mosaic => Some(crate::ui::chameleon::Backdrop::Mosaic),
            Self::Cover => Some(crate::ui::chameleon::Backdrop::Cover),
            Self::Vinyl | Self::Minimal | Self::Chameleon => None,
        }
    }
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
    /// Play a chime when a phase ends (see `sound`).
    pub sound: bool,
    /// How loud the chime is, from 0 to 100.
    pub volume: u8,
    /// The instrument the chime is played on.
    pub sound_theme: SoundTheme,
    /// The Spotify and TIDAL logins, kept to stay logged in. (Stored with the rest of the
    /// app's state, in the user's own app data folder.)
    #[cfg(not(target_arch = "wasm32"))]
    pub spotify: crate::services::spotify::Tokens,
    #[cfg(not(target_arch = "wasm32"))]
    pub tidal: crate::services::tidal::Tokens,
}

impl Prefs {
    /// Play `chime` with the chosen sound and volume (nothing if the sound is off).
    pub fn play(&self, chime: Chime) {
        if self.sound {
            // Squared, to follow how loudness is heard.
            let volume = (f32::from(self.volume.min(100)) / 100.0).powi(2);
            crate::platform::sound::play(self.sound_theme, chime, volume);
        }
    }
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            lang: Lang::default(),
            theme: Theme::default(),
            layout: Layout::default(),
            tray_timer: true,
            player_sync: true,
            sound: true,
            volume: 70,
            sound_theme: SoundTheme::default(),
            #[cfg(not(target_arch = "wasm32"))]
            spotify: crate::services::spotify::Tokens::default(),
            #[cfg(not(target_arch = "wasm32"))]
            tidal: crate::services::tidal::Tokens::default(),
        }
    }
}
