//! Sync with the music player playing on this computer (Spotify, TIDAL, Apple Music, a
//! browser…), through the system's media controls instead of each service's API: no accounts,
//! and it works with any player.
//!
//! - **Windows:** the System Media Transport Controls (the media flyout of the volume keys).
//! - **Linux:** MPRIS, over D-Bus.
//! - **macOS:** scripts (`osascript`) that ask Spotify and Music. macOS doesn't let other apps read or control
//!   its *Now Playing* anymore, so other players can't be synced there.
//! - **Web:** nothing (a page can't see other apps).
//!
//! A background thread reads every open player and sends them our commands. It reads them
//! as soon as one says something changed (Windows and Linux players tell, through events),
//! and a few times a second anyway. Each frame, [`choose`] picks the player to follow (the
//! one playing our album, if any) and [`Sync`] decides what to do with it.

mod sync;

#[cfg(target_os = "macos")]
mod applescript;
#[cfg(target_os = "linux")]
mod mpris;
#[cfg(target_os = "windows")]
mod smtc;

#[cfg(target_os = "macos")]
use applescript::Backend;
#[cfg(target_os = "linux")]
use mpris::Backend;
#[cfg(target_os = "windows")]
use smtc::Backend;

pub use sync::{Sync, choose};

/// Whether this platform can sync with a player at all.
pub const SUPPORTED: bool = cfg!(any(
    target_os = "windows",
    target_os = "macos",
    target_os = "linux"
));

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Play,
    Pause,
    Next,
    Previous,
    /// Jump to this second of the current song.
    Seek(f64),
    /// Play a record from one of its songs (only players with [`Playing::remote`]).
    PlayAt(PlayAt),
}

/// Where to start playing a record.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayAt {
    /// The album or playlist to play from, or `None` to play `uris` as a queue.
    pub context: Option<String>,
    pub uris: Vec<String>,
    /// The song to start from, if known: safer than `index` when the context's songs don't
    /// line up with the record's.
    pub offset_uri: Option<String>,
    /// The song, counted from the start of the context (or of `uris`).
    pub index: usize,
    /// Seconds into it.
    pub position: f64,
}

/// The [`Playing::id`] of Spotify when it's reached through its Web API.
#[cfg_attr(
    all(target_arch = "wasm32", not(test)),
    expect(dead_code, reason = "the web has no Spotify Web API link")
)]
pub const SPOTIFY_REMOTE: &str = "spotify-web-api";

/// A song coming up in the player's queue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Queued {
    pub title: String,
    pub artist: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Playing {
    /// Which player it is, to send it commands (unique among the open players).
    pub id: String,
    /// The player, as shown to the user ("Spotify").
    pub app: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub playing: bool,
    /// Seconds into the song, if the player says.
    pub position: Option<f64>,
    /// Length of the song in seconds, if the player says.
    pub duration: Option<f64>,
    /// The song's Spotify URI, and the album or playlist it plays from.
    pub track_uri: Option<String>,
    pub context_uri: Option<String>,
    /// Controlled through the service's API rather than the system's media controls: it
    /// can be told to play any record from any song ([`Command::PlayAt`]).
    pub remote: bool,
}

/// What a player is called, from the id the system gives it: `Spotify.exe`,
/// `AppleInc.AppleMusicWin_…!App`, `org.mpris.MediaPlayer2.spotify`…
#[cfg(any(target_os = "windows", target_os = "linux", test))]
fn app_name(id: &str) -> String {
    const KNOWN: [(&str, &str); 12] = [
        ("spotify", "Spotify"),
        ("tidal", "TIDAL"),
        ("applemusic", "Apple Music"),
        ("itunes", "iTunes"),
        ("deezer", "Deezer"),
        ("youtube", "YouTube Music"),
        ("qobuz", "Qobuz"),
        ("amazon", "Amazon Music"),
        ("chrome", "Chrome"),
        ("msedge", "Edge"),
        ("firefox", "Firefox"),
        ("vlc", "VLC"),
    ];
    let lower = id.to_lowercase();
    if let Some((_, name)) = KNOWN.iter().find(|(key, _)| lower.contains(key)) {
        return (*name).to_owned();
    }
    // `org.mpris.MediaPlayer2.rhythmbox`, `foo.exe`, `Vendor.App_hash!App`: keep the name part.
    let name = lower
        .trim_start_matches("org.mpris.mediaplayer2.")
        .split(['!', '_'])
        .next()
        .unwrap_or_default()
        .trim_end_matches(".exe");
    let name = name.rsplit('.').next().unwrap_or(name);
    let mut chars = name.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// The connection to the player: a background thread that keeps asking it what's playing and
/// sends it our commands. Dropping it stops the thread.
pub struct Link(native::Native);

impl Link {
    pub fn start(ctx: &egui::Context) -> Self {
        Self(native::Native::start(ctx))
    }

    /// Every open player, with what it's playing right now. The one the system considers
    /// current (the one the media keys control) comes first.
    pub fn players(&self) -> Vec<Playing> {
        self.0.players()
    }

    /// Send `command` to the player with this [`Playing::id`].
    pub fn send(&self, id: &str, command: Command) {
        self.0.send(id, command);
    }

    /// Reach Spotify through its Web API (on every device) instead of the media controls.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_spotify(&self, spotify: Option<crate::services::spotify::Spotify>) {
        self.0.set_spotify(spotify);
    }

    /// What Spotify plays next, if it's reached through its Web API.
    pub fn queue(&self) -> Vec<Queued> {
        self.0.queue()
    }

    /// The last thing that went wrong with Spotify's Web API.
    pub fn spotify_error(&self) -> Option<String> {
        self.0.spotify_error()
    }
}

/// Tells the background thread that a player changed, so it reads them right away. Returns
/// false once nobody listens anymore (the [`Link`] was dropped).
#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
type Wake = std::sync::Arc<dyn Fn() -> bool + Send + std::marker::Sync>;

/// No player to talk to on this platform.
#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
mod native {
    use super::{Command, Playing};

    pub struct Native;

    #[expect(clippy::unused_self, reason = "same API as on the other platforms")]
    impl Native {
        pub fn start(_ctx: &egui::Context) -> Self {
            Self
        }

        pub fn players(&self) -> Vec<Playing> {
            Vec::new()
        }

        pub fn send(&self, _id: &str, _command: Command) {}

        #[cfg(not(target_arch = "wasm32"))]
        pub fn set_spotify(&self, _spotify: Option<crate::services::spotify::Spotify>) {}

        pub fn queue(&self) -> Vec<super::Queued> {
            Vec::new()
        }

        pub fn spotify_error(&self) -> Option<String> {
            None
        }
    }
}

#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
mod native {
    use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use super::{Backend, Command, Playing, Queued, SPOTIFY_REMOTE, Wake};
    use crate::services::spotify::{self, Spotify};

    /// Spotify's state is read at most this often (its Web API has no events).
    const SPOTIFY_EVERY: Duration = Duration::from_millis(900);
    /// And its queue, which changes less.
    const QUEUE_EVERY: Duration = Duration::from_secs(5);

    /// What the background thread found out, and when.
    struct Found {
        players: Vec<Playing>,
        read_at: Instant,
        queue: Vec<Queued>,
        spotify_error: Option<String>,
    }

    type Shared = Arc<Mutex<Found>>;

    enum Msg {
        /// Send a command to the player with this id.
        Command(String, Command),
        Spotify(Option<Spotify>),
        /// A player changed: read them now.
        Wake,
        Stop,
    }

    pub struct Native {
        shared: Shared,
        tx: Sender<Msg>,
    }

    impl Native {
        pub fn start(ctx: &egui::Context) -> Self {
            let shared = Arc::new(Mutex::new(Found {
                players: Vec::new(),
                read_at: Instant::now(),
                queue: Vec::new(),
                spotify_error: None,
            }));
            let (tx, rx) = channel();
            let wake_tx = Mutex::new(tx.clone());
            let wake: Wake =
                Arc::new(move || wake_tx.lock().is_ok_and(|tx| tx.send(Msg::Wake).is_ok()));
            let (thread_shared, ctx) = (Arc::clone(&shared), ctx.clone());
            let spawned = std::thread::Builder::new()
                .name("player sync".to_owned())
                .spawn(move || Worker::new(wake).run(&rx, &thread_shared, &ctx));
            if let Err(err) = spawned {
                log::warn!("Can't start the player sync: {err}");
            }
            Self { shared, tx }
        }

        /// Every player, with the positions moved on to now.
        pub fn players(&self) -> Vec<Playing> {
            let Ok(shared) = self.shared.lock() else {
                return Vec::new();
            };
            let elapsed = shared.read_at.elapsed().as_secs_f64();
            shared
                .players
                .iter()
                .cloned()
                .map(|mut p| {
                    if p.playing {
                        p.position = p.position.map(|pos| {
                            let pos = pos + elapsed;
                            p.duration.map_or(pos, |d| pos.min(d))
                        });
                    }
                    p
                })
                .collect()
        }

        pub fn send(&self, id: &str, command: Command) {
            self.tx.send(Msg::Command(id.to_owned(), command)).ok();
        }

        pub fn set_spotify(&self, spotify: Option<Spotify>) {
            self.tx.send(Msg::Spotify(spotify)).ok();
        }

        pub fn queue(&self) -> Vec<Queued> {
            self.shared
                .lock()
                .map(|s| s.queue.clone())
                .unwrap_or_default()
        }

        pub fn spotify_error(&self) -> Option<String> {
            self.shared.lock().ok()?.spotify_error.clone()
        }
    }

    impl Drop for Native {
        fn drop(&mut self) {
            self.tx.send(Msg::Stop).ok();
        }
    }

    /// The background thread's state.
    struct Worker {
        backend: Backend,
        spotify: Option<Spotify>,
        /// Spotify's state as last read, and when.
        spotify_state: Option<(spotify::State, Instant)>,
        /// Don't call Spotify before this (it asked us to slow down).
        spotify_pause: Option<Instant>,
        queue: Vec<Queued>,
        queue_read: Option<Instant>,
        spotify_error: Option<String>,
    }

    impl Worker {
        fn new(wake: Wake) -> Self {
            Self {
                backend: Backend::new(wake),
                spotify: None,
                spotify_state: None,
                spotify_pause: None,
                queue: Vec::new(),
                queue_read: None,
                spotify_error: None,
            }
        }

        /// Reads the players until the [`Native`] is dropped.
        fn run(mut self, rx: &Receiver<Msg>, shared: &Shared, ctx: &egui::Context) {
            let mut last: Vec<Playing> = Vec::new();
            loop {
                match rx.recv_timeout(Backend::POLL) {
                    Ok(first) => {
                        let Some(sent) = self.handle(std::iter::once(first).chain(rx.try_iter()))
                        else {
                            return;
                        };
                        // After a command, give the player a moment to react before reading
                        // it. Events come in bursts (the song, then its length…): wait for
                        // the rest.
                        std::thread::sleep(Duration::from_millis(if sent { 150 } else { 40 }));
                        if self.handle(rx.try_iter()).is_none() {
                            return;
                        }
                        if sent {
                            // Read Spotify again now, to see the command's effect.
                            self.spotify_state = None;
                            self.queue_read = None;
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }

                let now = self.read();
                if let Ok(mut shared) = shared.lock() {
                    shared.players.clone_from(&now);
                    shared.read_at = Instant::now();
                    shared.queue.clone_from(&self.queue);
                    shared.spotify_error.clone_from(&self.spotify_error);
                }
                // Wake the app up if something changed that it didn't see coming.
                if changed(&last, &now, Backend::POLL) {
                    ctx.request_repaint();
                }
                last = now;
            }
        }

        /// Carries out `messages`: whether any was a command, or `None` to stop.
        fn handle(&mut self, messages: impl Iterator<Item = Msg>) -> Option<bool> {
            let mut sent = false;
            for msg in messages {
                match msg {
                    Msg::Command(id, command) => {
                        if id == SPOTIFY_REMOTE {
                            self.send_spotify(&command);
                        } else {
                            self.backend.send(&id, &command);
                        }
                        sent = true;
                    }
                    Msg::Spotify(spotify) => {
                        self.spotify = spotify;
                        self.spotify_state = None;
                        self.queue.clear();
                        self.spotify_error = None;
                    }
                    Msg::Wake => {}
                    Msg::Stop => return None,
                }
            }
            Some(sent)
        }

        fn send_spotify(&mut self, command: &Command) {
            let Some(spotify) = &self.spotify else {
                return;
            };
            let result = match command {
                Command::Play => spotify.resume(),
                Command::Pause => spotify.pause(),
                Command::Next => spotify.next(),
                Command::Previous => spotify.previous(),
                Command::Seek(secs) => spotify.seek(*secs),
                Command::PlayAt(at) => spotify.play_at(at),
            };
            if let Err(err) = result {
                log::warn!("Spotify didn't take {command:?}: {err}");
                self.note(&err);
            }
        }

        /// Remembers what went wrong, and backs off if Spotify asked to.
        fn note(&mut self, err: &spotify::Error) {
            match err {
                spotify::Error::RateLimited(wait) => {
                    self.spotify_pause = Some(Instant::now() + *wait);
                }
                spotify::Error::LoggedOut => self.spotify = None,
                _ => {}
            }
            self.spotify_error = Some(err.to_string());
        }

        /// Every player. With Spotify reached through its Web API, that stands for the
        /// Spotify app the media controls see.
        fn read(&mut self) -> Vec<Playing> {
            let mut players = self.backend.read();
            if let Some(state) = self.read_spotify() {
                players.retain(|p| p.app != "Spotify");
                players.insert(
                    0,
                    Playing {
                        id: SPOTIFY_REMOTE.to_owned(),
                        app: format!("Spotify · {}", state.device),
                        title: state.title,
                        artist: state.artist,
                        album: state.album,
                        playing: state.playing,
                        position: Some(state.position),
                        duration: Some(state.duration).filter(|&d| d > 0.0),
                        track_uri: state.track_uri,
                        context_uri: state.context_uri,
                        remote: true,
                    },
                );
            }
            players
        }

        /// Spotify's state, moved on to now (read again when due).
        fn read_spotify(&mut self) -> Option<spotify::State> {
            let spotify = self.spotify.clone()?;
            let paused = self
                .spotify_pause
                .is_some_and(|until| Instant::now() < until);
            let due = self
                .spotify_state
                .as_ref()
                .is_none_or(|(_, at)| at.elapsed() >= SPOTIFY_EVERY);
            if due && !paused {
                match spotify.state() {
                    Ok(Some(state)) => {
                        self.spotify_state = Some((state, Instant::now()));
                        self.spotify_error = None;
                    }
                    Ok(None) => self.spotify_state = None,
                    Err(err) => self.note(&err),
                }
                if self.queue_read.is_none_or(|at| at.elapsed() >= QUEUE_EVERY) {
                    self.queue_read = Some(Instant::now());
                    match spotify.queue() {
                        Ok(queue) => {
                            self.queue = queue
                                .into_iter()
                                .map(|q| Queued {
                                    title: q.title,
                                    artist: q.artist,
                                })
                                .collect();
                        }
                        Err(err) => self.note(&err),
                    }
                }
            }
            let (state, at) = self.spotify_state.as_ref()?;
            let mut state = state.clone();
            if state.playing {
                state.position = (state.position + at.elapsed().as_secs_f64()).min(state.duration);
            }
            Some(state)
        }
    }

    /// True unless `now` is just `before` a poll later.
    fn changed(before: &[Playing], now: &[Playing], poll: Duration) -> bool {
        before.len() != now.len()
            || before.iter().zip(now).any(|(a, b)| {
                let expected = a
                    .position
                    .map(|p| if a.playing { p + poll.as_secs_f64() } else { p });
                let jumped = match (expected, b.position) {
                    (Some(e), Some(p)) => (e - p).abs() > 1.5,
                    (e, p) => e.is_some() != p.is_some(),
                };
                a.id != b.id || a.title != b.title || a.playing != b.playing || jumped
            })
    }
}

#[cfg(test)]
mod tests {
    use super::app_name;

    #[test]
    fn player_names() {
        assert_eq!(app_name("Spotify.exe"), "Spotify", "Spotify on Windows");
        assert_eq!(
            app_name("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App"),
            "Apple Music",
            "Apple Music on Windows"
        );
        assert_eq!(
            app_name("org.mpris.MediaPlayer2.spotify"),
            "Spotify",
            "MPRIS"
        );
        assert_eq!(
            app_name("org.mpris.MediaPlayer2.rhythmbox"),
            "Rhythmbox",
            "unknown MPRIS player"
        );
        assert_eq!(app_name("foobar2000.exe"), "Foobar2000", "unknown exe");
    }
}
