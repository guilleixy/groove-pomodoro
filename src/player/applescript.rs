//! macOS: scripts (run with `osascript`) that ask Spotify and Music.
//!
//! macOS has a system-wide *Now Playing*, but since macOS 15.4 only Apple's own apps may read
//! or control it. Spotify and Music can still be scripted. The first time, macOS asks the user
//! to let Groove Pomodoro control them.

use std::process::Command as Process;
use std::time::Duration;

use super::{Command, Playing};

/// A player we can script.
struct App {
    /// Its process name, which is also its name in scripts.
    name: &'static str,
    /// What the user sees.
    display: &'static str,
    /// Script that gives the song's length in milliseconds (Spotify already uses them,
    /// Music uses seconds).
    duration_ms: &'static str,
}

const APPS: [App; 2] = [
    App {
        name: "Spotify",
        display: "Spotify",
        duration_ms: "(duration of t)",
    },
    App {
        name: "Music",
        display: "Apple Music",
        duration_ms: "(round ((duration of t) * 1000))",
    },
];

pub struct Backend {
    /// The app we read last, which gets our commands.
    current: Option<&'static App>,
}

impl Backend {
    /// Each read runs `osascript`, which isn't free: not too often.
    pub const POLL: Duration = Duration::from_millis(1000);

    pub fn new() -> Self {
        Self { current: None }
    }

    pub fn read(&mut self) -> Option<Playing> {
        // The one playing, or else the one we followed before, or else any paused one.
        let mut best: Option<(u8, &'static App, Playing)> = None;
        for app in &APPS {
            // Only ask apps that are open: a `tell` would open them.
            if !is_running(app.name) {
                continue;
            }
            let Some(playing) = read_app(app) else {
                continue;
            };
            let rank = if playing.playing {
                3
            } else if self.current.is_some_and(|c| c.name == app.name) {
                2
            } else {
                1
            };
            if best.as_ref().is_none_or(|(r, ..)| rank > *r) {
                best = Some((rank, app, playing));
            }
        }
        let (_, app, playing) = best?;
        self.current = Some(app);
        Some(playing)
    }

    pub fn send(&self, command: Command) {
        let Some(app) = self.current else {
            return;
        };
        let action = match command {
            Command::Play => "play".to_owned(),
            Command::Pause => "pause".to_owned(),
            Command::Next => "next track".to_owned(),
            Command::Previous => "previous track".to_owned(),
            Command::Seek(secs) => format!("set player position to {secs:.2}"),
        };
        if osascript(&format!("tell application \"{}\" to {action}", app.name)).is_none() {
            log::warn!("{} didn't take {command:?}", app.display);
        }
    }
}

fn is_running(process: &str) -> bool {
    Process::new("pgrep")
        .args(["-xq", process])
        .status()
        .is_ok_and(|s| s.success())
}

/// Asks the app what's playing. Times come in whole milliseconds, so the user's locale (which
/// may use a decimal comma) doesn't matter.
fn read_app(app: &App) -> Option<Playing> {
    let script = format!(
        r#"tell application "{name}"
            set s to player state as string
            if s is "stopped" then return s
            set t to current track
            return s & linefeed & (name of t) & linefeed & (artist of t) & linefeed & (album of t) & linefeed & ((round (player position * 1000)) as string) & linefeed & ({duration} as string)
        end tell"#,
        name = app.name,
        duration = app.duration_ms,
    );
    let out = osascript(&script)?;
    let mut lines = out.lines();
    let state = lines.next()?.trim();
    if state == "stopped" {
        return None;
    }
    let mut next = || lines.next().unwrap_or_default().to_owned();
    let (title, artist, album) = (next(), next(), next());
    let ms = |s: String| s.trim().parse::<f64>().ok().map(|ms| ms / 1000.0);
    let position = ms(next());
    let duration = ms(next()).filter(|&d| d > 0.0);
    Some(Playing {
        app: app.display.to_owned(),
        title,
        artist,
        album,
        playing: state == "playing",
        position: duration.and(position),
        duration,
    })
}

/// Runs a script with `osascript` and returns what it printed.
fn osascript(script: &str) -> Option<String> {
    let out = Process::new("osascript")
        .args(["-e", script])
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}
