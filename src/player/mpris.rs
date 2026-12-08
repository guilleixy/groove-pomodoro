//! Linux: MPRIS, the D-Bus interface that Spotify, browsers and most Linux players offer.

use std::collections::HashMap;
use std::time::Duration;

use zbus::blocking::{Connection, Proxy, fdo::DBusProxy, proxy::Builder};
use zbus::proxy::CacheProperties;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};

use super::{Command, Playing, app_name};

const PREFIX: &str = "org.mpris.MediaPlayer2.";
const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
/// MPRIS times are in microseconds.
const MICROS: f64 = 1_000_000.0;

pub struct Backend {
    bus: Option<Connection>,
    /// The bus name of the player we're following.
    current: Option<String>,
    /// Its song's id, needed to set the position.
    track_id: Option<String>,
}

impl Backend {
    pub const POLL: Duration = Duration::from_millis(500);

    pub fn new() -> Self {
        let bus = Connection::session();
        if let Err(err) = &bus {
            log::warn!("No D-Bus session bus: {err}");
        }
        Self {
            bus: bus.ok(),
            current: None,
            track_id: None,
        }
    }

    fn proxy(&self, name: &str) -> Option<Proxy<'static>> {
        Builder::new(self.bus.as_ref()?)
            .destination(name.to_owned())
            .ok()?
            .path(PATH)
            .ok()?
            .interface(PLAYER)
            .ok()?
            // The position changes all the time without a signal: always ask.
            .cache_properties(CacheProperties::No)
            .build()
            .ok()
    }

    /// The players open right now.
    fn players(&self) -> Vec<String> {
        let names = self
            .bus
            .as_ref()
            .and_then(|bus| DBusProxy::new(bus).ok())
            .and_then(|dbus| dbus.list_names().ok())
            .unwrap_or_default();
        names
            .iter()
            .map(|name| name.as_str())
            .filter(|name| name.starts_with(PREFIX))
            .map(str::to_owned)
            .collect()
    }

    pub fn read(&mut self) -> Option<Playing> {
        // The one playing, or else the one we followed before, or else any paused one.
        let mut best: Option<(u8, String, Proxy<'static>)> = None;
        for name in self.players() {
            let Some(proxy) = self.proxy(&name) else {
                continue;
            };
            let status: String = proxy.get_property("PlaybackStatus").unwrap_or_default();
            let rank = match status.as_str() {
                "Playing" => 3,
                _ if self.current.as_deref() == Some(name.as_str()) => 2,
                "Paused" => 1,
                _ => continue,
            };
            if best.as_ref().is_none_or(|(r, ..)| rank > *r) {
                best = Some((rank, name, proxy));
            }
        }
        let (_, name, proxy) = best?;

        let status: String = proxy.get_property("PlaybackStatus").ok()?;
        let meta: HashMap<String, OwnedValue> = proxy.get_property("Metadata").ok()?;
        let text = |key: &str| meta.get(key).and_then(|v| text(v)).unwrap_or_default();
        let duration = meta
            .get("mpris:length")
            .and_then(|v| number(v))
            .filter(|&d| d > 0.0)
            .map(|d| d / MICROS);
        let position = proxy
            .get_property::<i64>("Position")
            .ok()
            .map(|p| p as f64 / MICROS);

        self.track_id = Some(text("mpris:trackid")).filter(|id| !id.is_empty());
        self.current = Some(name.clone());
        Some(Playing {
            app: app_name(&name),
            title: text("xesam:title"),
            artist: text("xesam:artist"),
            album: text("xesam:album"),
            playing: status == "Playing",
            position: duration.and(position),
            duration,
        })
    }

    pub fn send(&self, command: Command) {
        let Some(proxy) = self.current.as_deref().and_then(|name| self.proxy(name)) else {
            return;
        };
        let result = match command {
            Command::Play => proxy.call_method("Play", &()),
            Command::Pause => proxy.call_method("Pause", &()),
            Command::Next => proxy.call_method("Next", &()),
            Command::Previous => proxy.call_method("Previous", &()),
            Command::Seek(secs) => {
                let micros = (secs * MICROS) as i64;
                match self
                    .track_id
                    .as_deref()
                    .and_then(|id| ObjectPath::try_from(id).ok())
                {
                    Some(track) => proxy.call_method("SetPosition", &(track, micros)),
                    // Without a song id, move by the difference instead.
                    None => {
                        let now: i64 = proxy.get_property("Position").unwrap_or_default();
                        proxy.call_method("Seek", &(micros - now))
                    }
                }
            }
        };
        if let Err(err) = result {
            log::warn!("The player didn't take {command:?}: {err}");
        }
    }
}

/// A string, an object path, or a list of strings (artists) joined with commas.
fn text(value: &Value<'_>) -> Option<String> {
    match value {
        Value::Str(s) => Some(s.as_str().to_owned()),
        Value::ObjectPath(p) => Some(p.as_str().to_owned()),
        Value::Array(items) => Some(
            items
                .inner()
                .iter()
                .filter_map(text)
                .collect::<Vec<_>>()
                .join(", "),
        ),
        Value::Value(inner) => text(inner),
        _ => None,
    }
}

fn number(value: &Value<'_>) -> Option<f64> {
    match value {
        Value::I64(n) => Some(*n as f64),
        Value::U64(n) => Some(*n as f64),
        Value::I32(n) => Some(f64::from(*n)),
        Value::U32(n) => Some(f64::from(*n)),
        Value::F64(n) => Some(*n),
        Value::Value(inner) => number(inner),
        _ => None,
    }
}
