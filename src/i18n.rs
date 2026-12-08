//! User-facing text in every supported language.
//!
//! To add a language: add a variant to [`Lang`], a [`Texts`] constant for it, and list it in
//! [`Lang::ALL`], [`Lang::name`] and [`Lang::texts`].

use crate::pomodoro::Phase;
use crate::prefs::Layout;
use crate::sound::SoundTheme;
use crate::theme::Theme;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub enum Lang {
    Es,
    En,
}

impl Default for Lang {
    /// The system's language if we have it, English otherwise.
    fn default() -> Self {
        let locale = sys_locale::get_locale().unwrap_or_default().to_lowercase();
        if locale.starts_with("es") {
            Self::Es
        } else {
            Self::En
        }
    }
}

impl Lang {
    pub const ALL: [Self; 2] = [Self::Es, Self::En];

    /// The language's name, written in that language.
    pub fn name(self) -> &'static str {
        match self {
            Self::Es => "Español",
            Self::En => "English",
        }
    }

    pub fn texts(self) -> &'static Texts {
        match self {
            Self::Es => &ES,
            Self::En => &EN,
        }
    }
}

pub struct Texts {
    // Header titles (the display font looks best in capitals).
    pub focus: &'static str,
    pub short_break: &'static str,
    pub long_break: &'static str,
    pub album: &'static str,
    pub settings: &'static str,

    // Timer screen
    pub restart: &'static str,
    pub skip_phase: &'static str,
    pub pick_album: &'static str,
    pub album_over: &'static str,
    pub breathe: &'static str,
    pub open_in: &'static str,

    // Album screen
    pub search_hint: &'static str,
    pub no_results: &'static str,
    pub empty_album: &'static str,
    pub connection_error: &'static str,
    pub remove_album: &'static str,

    // Settings screen
    pub focus_length: &'static str,
    pub album_length: &'static str,
    pub break_length: &'static str,
    pub long_break_length: &'static str,
    pub rounds: &'static str,
    pub auto_start: &'static str,
    pub language: &'static str,
    pub tray_timer: &'static str,
    pub player_sync: &'static str,
    pub player_sync_hint: &'static str,
    pub sound: &'static str,
    pub sound_hint: &'static str,
    pub sound_theme: &'static str,
    pub sound_theme_hint: &'static str,
    /// In the order of [`SoundTheme::ALL`].
    pub sound_themes: [&'static str; 5],
    pub no_player: &'static str,
    pub layout: &'static str,
    pub layout_vinyl: &'static str,
    pub layout_minimal: &'static str,
    pub layout_chameleon: &'static str,
    pub layout_mosaic: &'static str,
    pub layout_cover: &'static str,
    /// The layouts with the album cover's colors.
    pub cover_colors_hint: &'static str,
    pub theme: &'static str,
    /// In the order of [`Theme::ALL`].
    pub themes: [&'static str; 6],
    pub completed: &'static str,
    pub reset_cycle: &'static str,
    pub defaults: &'static str,
}

impl Texts {
    pub fn layout_name(&self, layout: Layout) -> &'static str {
        match layout {
            Layout::Vinyl => self.layout_vinyl,
            Layout::Minimal => self.layout_minimal,
            Layout::Chameleon => self.layout_chameleon,
            Layout::Mosaic => self.layout_mosaic,
            Layout::Cover => self.layout_cover,
        }
    }

    pub fn sound_theme_name(&self, theme: SoundTheme) -> &'static str {
        let index = SoundTheme::ALL
            .iter()
            .position(|&t| t == theme)
            .unwrap_or(0);
        self.sound_themes[index]
    }

    pub fn theme_name(&self, theme: Theme) -> &'static str {
        let index = Theme::ALL.iter().position(|&t| t == theme).unwrap_or(0);
        self.themes[index]
    }

    pub fn phase(&self, phase: Phase) -> &'static str {
        match phase {
            Phase::Work => self.focus,
            Phase::ShortBreak => self.short_break,
            Phase::LongBreak => self.long_break,
        }
    }
}

const ES: Texts = Texts {
    focus: "ENFOQUE",
    short_break: "PAUSA",
    long_break: "PAUSA LARGA",
    album: "ÁLBUM",
    settings: "AJUSTES",

    restart: "reiniciar",
    skip_phase: "saltar fase",
    pick_album: "+ elige un álbum",
    album_over: "fin del álbum",
    breathe: "respira",
    open_in: "abrir en…",

    search_hint: "busca un álbum…",
    no_results: "nada por aquí",
    empty_album: "ese álbum está vacío",
    connection_error: "no se pudo conectar",
    remove_album: "quitar álbum",

    focus_length: "Enfoque",
    album_length: "= álbum",
    break_length: "Pausa",
    long_break_length: "Pausa larga",
    rounds: "Rondas",
    auto_start: "Encadenar",
    language: "Idioma",
    tray_timer: "En la barra",
    player_sync: "Reproductor",
    player_sync_hint: "Sincroniza el temporizador con el reproductor que esté sonando (Spotify, TIDAL, Apple Music, el navegador…): play, pausa, la canción y el punto exacto, en los dos sentidos.",
    sound: "Sonido",
    sound_hint: "Una campanilla al acabar cada fase. Suelta el control para oírla.",
    sound_theme: "Tono",
    sound_theme_hint: "El instrumento de la campanilla. Elige uno para oírlo.",
    sound_themes: ["Campana", "Cuenco", "Marimba", "Cristal", "Retro"],
    no_player: "no suena nada",
    layout: "Diseño",
    layout_vinyl: "Vinilo",
    layout_minimal: "Minimalista",
    layout_chameleon: "Camaleón",
    layout_mosaic: "Mosaico",
    layout_cover: "Portada",
    cover_colors_hint: "Todos los colores salen de la portada del álbum. Sin álbum, se usa el tema.",
    theme: "Tema",
    themes: ["Atardecer", "Océano", "Bosque", "Chicle", "Noche", "Mono"],
    completed: "pomodoros completados",
    reset_cycle: "Reiniciar ciclo",
    defaults: "Por defecto",
};

const EN: Texts = Texts {
    focus: "FOCUS",
    short_break: "BREAK",
    long_break: "LONG BREAK",
    album: "ALBUM",
    settings: "SETTINGS",

    restart: "restart",
    skip_phase: "skip phase",
    pick_album: "+ pick an album",
    album_over: "album finished",
    breathe: "breathe",
    open_in: "open in…",

    search_hint: "search an album…",
    no_results: "nothing here",
    empty_album: "that album is empty",
    connection_error: "couldn't connect",
    remove_album: "remove album",

    focus_length: "Focus",
    album_length: "= album",
    break_length: "Break",
    long_break_length: "Long break",
    rounds: "Rounds",
    auto_start: "Auto-start",
    language: "Language",
    tray_timer: "In the taskbar",
    player_sync: "Music player",
    player_sync_hint: "Syncs the timer with the player that's playing (Spotify, TIDAL, Apple Music, the browser…): play, pause, the song and the exact spot, both ways.",
    sound: "Sound",
    sound_hint: "A chime when each phase ends. Let go of the slider to hear it.",
    sound_theme: "Tone",
    sound_theme_hint: "The chime's instrument. Pick one to hear it.",
    sound_themes: ["Bell", "Bowl", "Marimba", "Glass", "Retro"],
    no_player: "nothing playing",
    layout: "Layout",
    layout_vinyl: "Vinyl",
    layout_minimal: "Minimal",
    layout_chameleon: "Chameleon",
    layout_mosaic: "Mosaic",
    layout_cover: "Cover",
    cover_colors_hint: "Every color comes from the album cover. Without an album, the theme is used.",
    theme: "Theme",
    themes: ["Sunset", "Ocean", "Forest", "Bubblegum", "Night", "Mono"],
    completed: "pomodoros completed",
    reset_cycle: "Reset cycle",
    defaults: "Defaults",
};
