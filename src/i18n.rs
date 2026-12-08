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
    pub tab_search: &'static str,
    pub tab_library: &'static str,
    pub tab_now: &'static str,
    pub albums: &'static str,
    pub playlists: &'static str,
    pub playlist: &'static str,
    pub songs: &'static str,
    pub groove_this: &'static str,
    pub groove_this_hint: &'static str,
    pub nothing_playing: &'static str,
    pub up_next: &'static str,
    pub refresh: &'static str,
    pub not_found_playing: &'static str,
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
    pub spotify_hint: &'static str,
    pub spotify_connect: &'static str,
    pub spotify_disconnect: &'static str,
    pub spotify_connected: &'static str,
    pub spotify_waiting: &'static str,
    pub tidal_hint: &'static str,
    /// Opening a TIDAL record without a TIDAL account.
    pub tidal_needed: &'static str,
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
    album: "MÚSICA",
    settings: "AJUSTES",

    restart: "reiniciar",
    skip_phase: "saltar fase",
    pick_album: "+ elige un álbum o una playlist",
    album_over: "fin del álbum",
    breathe: "respira",
    open_in: "abrir en…",

    tab_search: "Buscar",
    tab_library: "Tu biblioteca",
    tab_now: "Sonando",
    albums: "Álbumes",
    playlists: "Playlists",
    playlist: "Playlist",
    songs: "canciones",
    groove_this: "Hacer groove con esto",
    groove_this_hint: "Usa el álbum o la playlist que suena como disco del temporizador, desde la canción y el segundo en que va.",
    nothing_playing: "no suena nada",
    up_next: "A continuación",
    refresh: "actualizar",
    not_found_playing: "no encontré lo que suena",
    search_hint: "álbum, playlist o enlace…",
    no_results: "nada por aquí",
    empty_album: "ese álbum está vacío",
    connection_error: "no se pudo conectar",
    remove_album: "quitar disco",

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
    spotify_hint: "Con tu cuenta Premium, el temporizador pone cualquier álbum o playlist en la canción y el segundo exactos, en cualquier dispositivo, y ve tu cola. Tus playlists y álbumes guardados aparecen al elegir disco.",
    spotify_connect: "Conectar",
    spotify_disconnect: "Desconectar",
    spotify_connected: "Conectado:",
    spotify_waiting: "esperando al navegador…",
    tidal_hint: "Tus playlists y álbumes guardados de TIDAL aparecen al elegir disco, y se abren los enlaces de TIDAL que pegues. La app de TIDAL sigue al temporizador a través de los controles multimedia del sistema.",
    tidal_needed: "Conecta TIDAL en los ajustes para abrir sus playlists y álbumes.",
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
    album: "MUSIC",
    settings: "SETTINGS",

    restart: "restart",
    skip_phase: "skip phase",
    pick_album: "+ pick an album or a playlist",
    album_over: "album finished",
    breathe: "breathe",
    open_in: "open in…",

    tab_search: "Search",
    tab_library: "Your library",
    tab_now: "Playing",
    albums: "Albums",
    playlists: "Playlists",
    playlist: "Playlist",
    songs: "songs",
    groove_this: "Groove with this",
    groove_this_hint: "Makes the album or playlist that's playing the timer's record, from the song and second it's at.",
    nothing_playing: "nothing's playing",
    up_next: "Up next",
    refresh: "refresh",
    not_found_playing: "couldn't find what's playing",
    search_hint: "album, playlist or link…",
    no_results: "nothing here",
    empty_album: "that album is empty",
    connection_error: "couldn't connect",
    remove_album: "remove record",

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
    spotify_hint: "With your Premium account, the timer plays any album or playlist from the exact song and second, on any device, and sees your queue. Your playlists and saved albums show up when picking a record.",
    spotify_connect: "Connect",
    spotify_disconnect: "Disconnect",
    spotify_connected: "Connected:",
    spotify_waiting: "waiting for the browser…",
    tidal_hint: "Your TIDAL playlists and saved albums show up when picking a record, and pasted TIDAL links open. The TIDAL app follows the timer through the system's media controls.",
    tidal_needed: "Connect TIDAL in the settings to open its playlists and albums.",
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
