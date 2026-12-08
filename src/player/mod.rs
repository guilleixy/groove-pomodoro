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
    }
}

#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
mod native {
    use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use super::{Backend, Command, Playing, Wake};

    /// What the players said, and when.
    type Shared = Arc<Mutex<(Vec<Playing>, Instant)>>;

    /// A message for the background thread.
    enum Msg {
        /// Send a command to the player with this id.
        Command(String, Command),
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
            let shared = Arc::new(Mutex::new((Vec::new(), Instant::now())));
            let (tx, rx) = channel();
            let wake_tx = Mutex::new(tx.clone());
            let wake: Wake =
                Arc::new(move || wake_tx.lock().is_ok_and(|tx| tx.send(Msg::Wake).is_ok()));
            let (thread_shared, ctx) = (Arc::clone(&shared), ctx.clone());
            let spawned = std::thread::Builder::new()
                .name("player sync".to_owned())
                .spawn(move || run(&rx, &thread_shared, &ctx, wake));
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
            let (players, read_at) = &*shared;
            let elapsed = read_at.elapsed().as_secs_f64();
            players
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
    }

    impl Drop for Native {
        fn drop(&mut self) {
            self.tx.send(Msg::Stop).ok();
        }
    }

    /// The background thread: reads the players until the [`Native`] is dropped.
    fn run(rx: &Receiver<Msg>, shared: &Shared, ctx: &egui::Context, wake: Wake) {
        let mut backend = Backend::new(wake);
        let mut last: Vec<Playing> = Vec::new();
        loop {
            match rx.recv_timeout(Backend::POLL) {
                Ok(first) => {
                    let Some(sent) = handle(&backend, std::iter::once(first).chain(rx.try_iter()))
                    else {
                        return;
                    };
                    // After a command, give the player a moment to react before reading it.
                    // Events come in bursts (the song, then its length…): wait for the rest.
                    std::thread::sleep(Duration::from_millis(if sent { 150 } else { 40 }));
                    if handle(&backend, rx.try_iter()).is_none() {
                        return;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }

            let now = backend.read();
            if let Ok(mut shared) = shared.lock() {
                *shared = (now.clone(), Instant::now());
            }
            // Wake the app up if something changed that it didn't see coming.
            if changed(&last, &now, Backend::POLL) {
                ctx.request_repaint();
            }
            last = now;
        }
    }

    /// Carries out `messages`: whether any was a command, or `None` to stop.
    fn handle(backend: &Backend, messages: impl Iterator<Item = Msg>) -> Option<bool> {
        let mut sent = false;
        for msg in messages {
            match msg {
                Msg::Command(id, command) => {
                    backend.send(&id, command);
                    sent = true;
                }
                Msg::Wake => {}
                Msg::Stop => return None,
            }
        }
        Some(sent)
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
