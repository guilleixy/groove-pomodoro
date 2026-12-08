//! Windows: the System Media Transport Controls, which every modern player (Spotify, TIDAL,
//! Apple Music, browsers…) reports to, and which can control them.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};

use super::{Command, Playing, app_name};

/// Windows times are in 100 ns ticks.
const TICKS_PER_SEC: f64 = 10_000_000.0;
/// Seconds from 1601-01-01 (where Windows dates start) to 1970-01-01.
const EPOCH_1601: u64 = 11_644_473_600;

pub struct Backend {
    manager: Option<Manager>,
}

impl Backend {
    pub const POLL: Duration = Duration::from_millis(500);

    pub fn new() -> Self {
        let manager = Manager::RequestAsync().and_then(|op| op.get());
        if let Err(err) = &manager {
            log::warn!("No media controls: {err}");
        }
        Self {
            manager: manager.ok(),
        }
    }

    /// The player Windows considers current (the one the media keys control).
    fn session(&self) -> Option<Session> {
        self.manager.as_ref()?.GetCurrentSession().ok()
    }

    #[expect(
        clippy::needless_pass_by_ref_mut,
        reason = "same API as the other backends"
    )]
    pub fn read(&mut self) -> Option<Playing> {
        read(&self.session()?).ok()
    }

    pub fn send(&self, command: Command) {
        let Some(session) = self.session() else {
            return;
        };
        let op = match command {
            Command::Play => session.TryPlayAsync(),
            Command::Pause => session.TryPauseAsync(),
            Command::Next => session.TrySkipNextAsync(),
            Command::Previous => session.TrySkipPreviousAsync(),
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

fn read(session: &Session) -> windows::core::Result<Playing> {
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
        app: app_name(&session.SourceAppUserModelId()?.to_string_lossy()),
        title: props.Title()?.to_string_lossy(),
        artist: props.Artist()?.to_string_lossy(),
        album: props.AlbumTitle()?.to_string_lossy(),
        playing,
        position,
        duration,
    })
}

/// Now, in Windows ticks since 1601.
fn now_ticks() -> i64 {
    let unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    ((unix.as_secs() + EPOCH_1601) * 10_000_000 + u64::from(unix.subsec_nanos() / 100)) as i64
}
