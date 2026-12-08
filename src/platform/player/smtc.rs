//! Windows: the System Media Transport Controls, which every modern player (Spotify, TIDAL,
//! Apple Music, browsers…) reports to, and which can control them.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};

use super::{Command, Playing, Wake, app_name};

/// Windows times are in 100 ns ticks.
const TICKS_PER_SEC: f64 = 10_000_000.0;
/// Seconds from 1601-01-01 (where Windows dates start) to 1970-01-01.
const EPOCH_1601: u64 = 11_644_473_600;

pub struct Backend {
    manager: Option<Manager>,
    wake: Wake,
    /// Our handlers for the manager's events (a player opened or closed, another one became
    /// current), to remove them when we're done.
    manager_tokens: [Option<i64>; 2],
    /// Set when players opened or closed: listen to them again.
    stale: Arc<AtomicBool>,
    /// The players we listen to, and our handlers for their events.
    watched: Vec<Watched>,
    /// The open players as of the last read, by id: they get the commands.
    open: Vec<(String, Session)>,
}

/// An open player whose changes we listen to.
struct Watched {
    id: String,
    session: Session,
    /// Tokens of our handlers: playback state, song, and position.
    tokens: [Option<i64>; 3],
}

/// An event handler that wakes the sync thread up.
fn waker<S, A>(wake: &Wake) -> TypedEventHandler<S, A>
where
    S: windows::core::RuntimeType + 'static,
    A: windows::core::RuntimeType + 'static,
{
    let wake = Arc::clone(wake);
    TypedEventHandler::new(move |_, _| {
        wake();
        Ok(())
    })
}

impl Backend {
    /// Players tell us when they change: this is only a fallback (and to keep reading the
    /// position of a player that doesn't report it often).
    pub const POLL: Duration = Duration::from_millis(1000);

    pub fn new(wake: Wake) -> Self {
        let manager = Manager::RequestAsync().and_then(|op| op.get());
        if let Err(err) = &manager {
            log::warn!("No media controls: {err}");
        }
        let manager = manager.ok();
        let stale = Arc::new(AtomicBool::new(true));
        let mut manager_tokens = [None, None];
        if let Some(m) = &manager {
            let (flag, wake_too) = (Arc::clone(&stale), Arc::clone(&wake));
            let opened_or_closed = TypedEventHandler::new(move |_, _| {
                flag.store(true, Ordering::Relaxed);
                wake_too();
                Ok(())
            });
            manager_tokens = [
                m.SessionsChanged(&opened_or_closed).ok(),
                m.CurrentSessionChanged(&waker(&wake)).ok(),
            ];
        }
        Self {
            manager,
            wake,
            manager_tokens,
            stale,
            watched: Vec::new(),
            open: Vec::new(),
        }
    }

    /// Every open player, the system's current one first.
    pub fn read(&mut self) -> Vec<Playing> {
        let Some(manager) = &self.manager else {
            return Vec::new();
        };
        let sessions: Vec<Session> = manager
            .GetSessions()
            .map(|list| list.into_iter().collect())
            .unwrap_or_default();
        let current = manager
            .GetCurrentSession()
            .and_then(|s| s.SourceAppUserModelId())
            .map(|id| id.to_string_lossy())
            .ok();

        // A player's id, numbered if it has more than one session open.
        let mut seen: Vec<String> = Vec::new();
        let open: Vec<(String, String, Session)> = sessions
            .into_iter()
            .filter_map(|session| {
                let app = session.SourceAppUserModelId().ok()?.to_string_lossy();
                let n = seen.iter().filter(|s| **s == app).count();
                seen.push(app.clone());
                let id = if n == 0 {
                    app.clone()
                } else {
                    format!("{app}#{n}")
                };
                Some((id, app, session))
            })
            .collect();
        self.watch(&open);

        let players = open
            .iter()
            .filter_map(|(id, app, session)| read(session, id, app).ok())
            .collect();
        self.open = open
            .into_iter()
            .map(|(id, _, session)| (id, session))
            .collect();
        let mut players: Vec<Playing> = players;
        if let Some(i) = players.iter().position(|p| Some(&p.id) == current.as_ref()) {
            players[..=i].rotate_right(1);
        }
        players
    }

    /// Listen to the changes of the `open` players, unless we already do.
    fn watch(&mut self, open: &[(String, String, Session)]) {
        let same = self.watched.len() == open.len()
            && self.watched.iter().zip(open).all(|(w, o)| w.id == o.0);
        if same && !self.stale.swap(false, Ordering::Relaxed) {
            return;
        }
        self.unwatch();
        self.watched = open
            .iter()
            .map(|(id, _, session)| Watched {
                id: id.clone(),
                session: session.clone(),
                tokens: [
                    session.PlaybackInfoChanged(&waker(&self.wake)).ok(),
                    session.MediaPropertiesChanged(&waker(&self.wake)).ok(),
                    session.TimelinePropertiesChanged(&waker(&self.wake)).ok(),
                ],
            })
            .collect();
    }

    fn unwatch(&mut self) {
        for w in self.watched.drain(..) {
            let [playback, media, timeline] = w.tokens;
            // A player that closed can't be told anymore: nothing to do about it.
            if let Some(t) = playback {
                w.session.RemovePlaybackInfoChanged(t).ok();
            }
            if let Some(t) = media {
                w.session.RemoveMediaPropertiesChanged(t).ok();
            }
            if let Some(t) = timeline {
                w.session.RemoveTimelinePropertiesChanged(t).ok();
            }
        }
    }

    pub fn send(&self, id: &str, command: &Command) {
        let Some((_, session)) = self.open.iter().find(|(open_id, _)| open_id == id) else {
            return;
        };
        let op = match command {
            Command::Play => session.TryPlayAsync(),
            Command::Pause => session.TryPauseAsync(),
            Command::Next => session.TrySkipNextAsync(),
            Command::Previous => session.TrySkipPreviousAsync(),
            // Only players reached through an API can be told what to play.
            Command::PlayAt(_) => return,
            Command::Seek(secs) => {
                let start = session
                    .GetTimelineProperties()
                    .and_then(|t| t.StartTime())
                    .map_or(0, |t| t.Duration);
                session.TryChangePlaybackPositionAsync(start + (secs * TICKS_PER_SEC) as i64)
            }
        };
        if let Err(err) = op.and_then(|op| op.get()) {
            log::warn!("The player didn't take {command:?}: {err}");
        }
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        self.unwatch();
        if let Some(manager) = &self.manager {
            let [sessions, current] = self.manager_tokens;
            if let Some(t) = sessions {
                manager.RemoveSessionsChanged(t).ok();
            }
            if let Some(t) = current {
                manager.RemoveCurrentSessionChanged(t).ok();
            }
        }
    }
}

fn read(session: &Session, id: &str, app: &str) -> windows::core::Result<Playing> {
    let props = session.TryGetMediaPropertiesAsync()?.get()?;
    let playing = session.GetPlaybackInfo()?.PlaybackStatus()? == Status::Playing;

    let timeline = session.GetTimelineProperties()?;
    let start = timeline.StartTime()?.Duration;
    let end = timeline.EndTime()?.Duration;
    let (position, duration) = if end > start {
        let mut position = (timeline.Position()?.Duration - start) as f64 / TICKS_PER_SEC;
        // Players only update the position now and then (Spotify on seeks and song changes):
        // add the time since, if playing.
        let updated = timeline.LastUpdatedTime()?.UniversalTime;
        let since = (now_ticks() - updated) as f64 / TICKS_PER_SEC;
        if playing && updated > 0 && (0.0..86_400.0).contains(&since) {
            position += since;
        }
        let duration = (end - start) as f64 / TICKS_PER_SEC;
        (Some(position.clamp(0.0, duration)), Some(duration))
    } else {
        (None, None)
    };

    Ok(Playing {
        id: id.to_owned(),
        app: app_name(app),
        title: props.Title()?.to_string_lossy(),
        artist: props.Artist()?.to_string_lossy(),
        album: props.AlbumTitle()?.to_string_lossy(),
        playing,
        position,
        duration,
        ..Playing::default()
    })
}

/// Now, in Windows ticks since 1601.
fn now_ticks() -> i64 {
    let unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    ((unix.as_secs() + EPOCH_1601) * 10_000_000 + u64::from(unix.subsec_nanos() / 100)) as i64
}
