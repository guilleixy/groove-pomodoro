//! App-wide preferences, picked in the settings screen and saved between runs.

use crate::i18n::Lang;
use crate::sound::{Chime, SoundTheme};
use crate::theme::Theme;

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
    pub fn backdrop(self) -> Option<crate::chameleon::Backdrop> {
        match self {
            Self::Mosaic => Some(crate::chameleon::Backdrop::Mosaic),
            Self::Cover => Some(crate::chameleon::Backdrop::Cover),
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
    /// The client id of the user's own Spotify app, if they made one (see `spotify`).
    pub spotify_client_id: String,
    /// The Spotify login, kept to stay logged in. (Stored with the rest of the app's state,
    /// in the user's own app data folder.)
    #[cfg(not(target_arch = "wasm32"))]
    pub spotify: crate::spotify::Tokens,
}

impl Prefs {
    /// The Spotify client id to log in with: the user's own, else the built-in one.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn spotify_client_id(&self) -> Option<String> {
        let own = self.spotify_client_id.trim();
        if own.is_empty() {
            crate::spotify::BUILT_IN_CLIENT_ID
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_owned)
        } else {
            Some(own.to_owned())
        }
    }

    /// Play `chime` with the chosen sound and volume (nothing if the sound is off).
    pub fn play(&self, chime: Chime) {
        if self.sound {
            // Squared, to follow how loudness is heard.
            let volume = (f32::from(self.volume.min(100)) / 100.0).powi(2);
            crate::sound::play(self.sound_theme, chime, volume);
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
            spotify_client_id: String::new(),
            #[cfg(not(target_arch = "wasm32"))]
            spotify: crate::spotify::Tokens::default(),
        }
    }
}
