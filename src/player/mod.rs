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
//! A background thread asks the player what's playing a few times a second and sends it our
//! commands. [`Sync`] decides what to do with that each frame.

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

pub use sync::Sync;

/// Whether this platform can sync with a player at all.
pub const SUPPORTED: bool = cfg!(any(
    target_os = "windows",
    target_os = "macos",
    target_os = "linux"
));

/// Something to tell the player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Play,
    Pause,
    Next,
    Previous,
    /// Jump to this second of the current song.
    Seek(f64),
}

/// What the player is doing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Playing {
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

    /// What's playing right now, or `None` if no player is open.
    pub fn now(&self) -> Option<Playing> {
        self.0.now()
    }

    pub fn send(&self, command: Command) {
        self.0.send(command);
    }
}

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

        pub fn now(&self) -> Option<Playing> {
            None
        }

        pub fn send(&self, _command: Command) {}
    }
}

#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
mod native {
    use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use super::{Backend, Command, Playing};

    /// What the player said, and when.
    type Shared = Arc<Mutex<Option<(Playing, Instant)>>>;

    pub struct Native {
        shared: Shared,
        commands: Sender<Command>,
    }

    impl Native {
        pub fn start(ctx: &egui::Context) -> Self {
            let shared = Shared::default();
            let (commands, rx) = channel();
            let (thread_shared, ctx) = (Arc::clone(&shared), ctx.clone());
            let spawned = std::thread::Builder::new()
                .name("player sync".to_owned())
                .spawn(move || run(&rx, &thread_shared, &ctx));
            if let Err(err) = spawned {
                log::warn!("Can't start the player sync: {err}");
            }
            Self { shared, commands }
        }

        /// What's playing, with the position moved on to now.
        pub fn now(&self) -> Option<Playing> {
            let (mut playing, read_at) = self.shared.lock().ok()?.clone()?;
            if playing.playing {
                let elapsed = read_at.elapsed().as_secs_f64();
                playing.position = playing.position.map(|p| {
                    let p = p + elapsed;
                    playing.duration.map_or(p, |d| p.min(d))
                });
            }
            Some(playing)
        }

        pub fn send(&self, command: Command) {
            self.commands.send(command).ok();
        }
    }

    /// The background thread: polls the player until the [`Native`] is dropped.
    fn run(commands: &Receiver<Command>, shared: &Shared, ctx: &egui::Context) {
        let mut backend = Backend::new();
        let mut last: Option<Playing> = None;
        loop {
            match commands.recv_timeout(Backend::POLL) {
                Ok(command) => {
                    backend.send(command);
                    // Send whatever else is queued, then give the player a moment to react
                    // before reading it again.
                    while let Ok(command) = commands.try_recv() {
                        backend.send(command);
                    }
                    std::thread::sleep(Duration::from_millis(150));
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }

            let now = backend.read();
            if let Ok(mut shared) = shared.lock() {
                *shared = now.clone().map(|p| (p, Instant::now()));
            }
            // Wake the app up if something changed that it didn't see coming.
            if changed(last.as_ref(), now.as_ref(), Backend::POLL) {
                ctx.request_repaint();
            }
            last = now;
        }
    }

    /// True unless `now` is just `before` a poll later.
    fn changed(before: Option<&Playing>, now: Option<&Playing>, poll: Duration) -> bool {
        match (before, now) {
            (None, None) => false,
            (Some(a), Some(b)) => {
                let expected = a
                    .position
                    .map(|p| if a.playing { p + poll.as_secs_f64() } else { p });
                let jumped = match (expected, b.position) {
                    (Some(e), Some(p)) => (e - p).abs() > 1.5,
                    (e, p) => e.is_some() != p.is_some(),
                };
                a.app != b.app || a.title != b.title || a.playing != b.playing || jumped
            }
            _ => true,
        }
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
