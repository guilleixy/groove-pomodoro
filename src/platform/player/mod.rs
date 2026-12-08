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
//! and a few times a second anyway. Each frame, `domain::sync::choose` picks the player to follow (the
//! one playing our album, if any) and `domain::sync::Sync` decides what to do with it.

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

use crate::domain::playback::{Command, Playing, Queued, Remote};

/// Whether this platform can sync with a player at all.
pub const SUPPORTED: bool = cfg!(any(
    target_os = "windows",
    target_os = "macos",
    target_os = "linux"
));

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

    /// Reach a player through a service's API (Spotify, on every device) instead of the
    /// media controls.
    #[cfg_attr(
        target_arch = "wasm32",
        expect(dead_code, reason = "the web reaches no service's player")
    )]
    pub fn set_remote(&self, remote: Option<Box<dyn Remote>>) {
        self.0.set_remote(remote);
    }

    /// What the remote player plays next.
    pub fn queue(&self) -> Vec<Queued> {
        self.0.queue()
    }

    /// The last thing that went wrong with the remote player, with its name.
    pub fn remote_error(&self) -> Option<String> {
        self.0.remote_error()
    }
}

/// Tells the background thread that a player changed, so it reads them right away. Returns
/// false once nobody listens anymore (the [`Link`] was dropped).
#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
type Wake = std::sync::Arc<dyn Fn() -> bool + Send + std::marker::Sync>;

/// No player to talk to on this platform.
#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
mod native {
    use super::{Command, Playing, Queued, Remote};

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

        pub fn set_remote(&self, _remote: Option<Box<dyn Remote>>) {}

        pub fn queue(&self) -> Vec<Queued> {
            Vec::new()
        }

        pub fn remote_error(&self) -> Option<String> {
            None
        }
    }
}

#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
mod native {
    use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use super::{Backend, Command, Playing, Queued, Remote, Wake};
    use crate::domain::playback::RemoteError;

    /// The remote player is read at most this often (services' APIs have no events).
    const REMOTE_EVERY: Duration = Duration::from_millis(900);
    /// And its queue, which changes less.
    const QUEUE_EVERY: Duration = Duration::from_secs(5);

    /// What the background thread found out, and when.
    struct Found {
        players: Vec<Playing>,
        read_at: Instant,
        queue: Vec<Queued>,
        remote_error: Option<String>,
    }

    type Shared = Arc<Mutex<Found>>;

    enum Msg {
        /// Send a command to the player with this id.
        Command(String, Command),
        Remote(Option<Box<dyn Remote>>),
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
                remote_error: None,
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
                .map(|p| moved_on(p, elapsed))
                .collect()
        }

        pub fn send(&self, id: &str, command: Command) {
            self.tx.send(Msg::Command(id.to_owned(), command)).ok();
        }

        pub fn set_remote(&self, remote: Option<Box<dyn Remote>>) {
            self.tx.send(Msg::Remote(remote)).ok();
        }

        pub fn queue(&self) -> Vec<Queued> {
            self.shared
                .lock()
                .map(|s| s.queue.clone())
                .unwrap_or_default()
        }

        pub fn remote_error(&self) -> Option<String> {
            self.shared.lock().ok()?.remote_error.clone()
        }
    }

    impl Drop for Native {
        fn drop(&mut self) {
            self.tx.send(Msg::Stop).ok();
        }
    }

    /// `player` as it is `elapsed` seconds after it was read.
    fn moved_on(mut player: Playing, elapsed: f64) -> Playing {
        if player.playing {
            player.position = player.position.map(|pos| {
                let pos = pos + elapsed;
                player.duration.map_or(pos, |d| pos.min(d))
            });
        }
        player
    }

    /// The background thread's state.
    struct Worker {
        backend: Backend,
        remote: Option<Box<dyn Remote>>,
        /// What the remote player played when last read, and when.
        remote_read: Option<(Option<Playing>, Instant)>,
        /// Don't call the remote player before this (it asked us to slow down).
        remote_pause: Option<Instant>,
        queue: Vec<Queued>,
        queue_read: Option<Instant>,
        remote_error: Option<String>,
    }

    impl Worker {
        fn new(wake: Wake) -> Self {
            Self {
                backend: Backend::new(wake),
                remote: None,
                remote_read: None,
                remote_pause: None,
                queue: Vec::new(),
                queue_read: None,
                remote_error: None,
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
                            // Read the remote player again now, to see the command's effect.
                            self.remote_read = None;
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
                    shared.remote_error.clone_from(&self.remote_error);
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
                        match &self.remote {
                            Some(remote) if remote.id() == id => {
                                let result = remote.send(&command);
                                if let Err(err) = result {
                                    log::warn!("{} didn't take {command:?}: {err}", remote.app());
                                    self.note(&err);
                                }
                            }
                            _ => self.backend.send(&id, &command),
                        }
                        sent = true;
                    }
                    Msg::Remote(remote) => {
                        self.remote = remote;
                        self.remote_read = None;
                        self.queue.clear();
                        self.remote_error = None;
                    }
                    Msg::Wake => {}
                    Msg::Stop => return None,
                }
            }
            Some(sent)
        }

        /// Remembers what went wrong, and backs off if the remote player asked to.
        fn note(&mut self, err: &RemoteError) {
            let app = self.remote.as_ref().map_or("", |r| r.app());
            self.remote_error = Some(format!("{app}: {err}"));
            match err {
                RemoteError::RateLimited(wait) => {
                    self.remote_pause = Some(Instant::now() + *wait);
                }
                RemoteError::LoggedOut => self.remote = None,
                RemoteError::Other(_) => {}
            }
        }

        /// Every player. The remote player stands for its app as the media controls see it.
        fn read(&mut self) -> Vec<Playing> {
            let mut players = self.backend.read();
            if let Some(remote) = self.read_remote() {
                if let Some(app) = self.remote.as_ref().map(|r| r.app()) {
                    players.retain(|p| p.app != app);
                }
                players.insert(0, remote);
            }
            players
        }

        /// What the remote player plays, moved on to now (read again when due).
        fn read_remote(&mut self) -> Option<Playing> {
            let paused = self
                .remote_pause
                .is_some_and(|until| Instant::now() < until);
            let due = self
                .remote_read
                .as_ref()
                .is_none_or(|(_, at)| at.elapsed() >= REMOTE_EVERY);
            if due && !paused {
                let remote = self.remote.as_ref()?;
                match remote.playing() {
                    Ok(playing) => {
                        self.remote_read = Some((playing, Instant::now()));
                        self.remote_error = None;
                    }
                    Err(err) => self.note(&err),
                }
                if self.queue_read.is_none_or(|at| at.elapsed() >= QUEUE_EVERY) {
                    self.queue_read = Some(Instant::now());
                    match self.remote.as_ref().map(|r| r.queue()) {
                        Some(Ok(queue)) => self.queue = queue,
                        Some(Err(err)) => self.note(&err),
                        None => {}
                    }
                }
            }
            self.remote.as_ref()?;
            let (playing, at) = self.remote_read.as_ref()?;
            Some(moved_on(playing.clone()?, at.elapsed().as_secs_f64()))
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
