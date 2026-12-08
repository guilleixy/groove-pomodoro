//! Linux: MPRIS, the D-Bus interface that Spotify, browsers and most Linux players offer.

use std::collections::HashMap;
use std::time::Duration;

use zbus::MatchRule;
use zbus::blocking::{Connection, MessageIterator, Proxy, fdo::DBusProxy, proxy::Builder};
use zbus::proxy::CacheProperties;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};

use super::{Command, Playing, Wake, app_name};

const PREFIX: &str = "org.mpris.MediaPlayer2.";
const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
/// MPRIS times are in microseconds.
const MICROS: f64 = 1_000_000.0;

pub struct Backend {
    bus: Option<Connection>,
    /// Each player's song id (by bus name), needed to set the position.
    track_ids: HashMap<String, String>,
}

impl Backend {
    /// Players tell us when they change: this is only a fallback (and to keep reading the
    /// position of a player that doesn't report it often).
    pub const POLL: Duration = Duration::from_millis(1000);

    pub fn new(wake: Wake) -> Self {
        let bus = Connection::session();
        match &bus {
            Ok(bus) => listen(bus.clone(), wake),
            Err(err) => log::warn!("No D-Bus session bus: {err}"),
        }
        Self {
            bus: bus.ok(),
            track_ids: HashMap::new(),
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

    /// The bus names of the players open right now.
    fn names(&self) -> Vec<String> {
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

    /// Every open player that has something loaded.
    pub fn read(&mut self) -> Vec<Playing> {
        self.track_ids.clear();
        let mut players = Vec::new();
        for name in self.names() {
            if let Some((playing, track_id)) = self.read_one(&name) {
                if let Some(id) = track_id {
                    self.track_ids.insert(name, id);
                }
                players.push(playing);
            }
        }
        players
    }

    fn read_one(&self, name: &str) -> Option<(Playing, Option<String>)> {
        let proxy = self.proxy(name)?;
        let status: String = proxy.get_property("PlaybackStatus").ok()?;
        if status == "Stopped" {
            return None;
        }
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
        let track_id = Some(text("mpris:trackid")).filter(|id| !id.is_empty());
        let playing = Playing {
            id: name.to_owned(),
            app: app_name(name),
            title: text("xesam:title"),
            artist: text("xesam:artist"),
            album: text("xesam:album"),
            playing: status == "Playing",
            position: duration.and(position),
            duration,
            ..Playing::default()
        };
        Some((playing, track_id))
    }

    pub fn send(&self, id: &str, command: &Command) {
        let Some(proxy) = self.proxy(id) else {
            return;
        };
        let result = match command {
            Command::Play => proxy.call_method("Play", &()),
            Command::Pause => proxy.call_method("Pause", &()),
            Command::Next => proxy.call_method("Next", &()),
            Command::Previous => proxy.call_method("Previous", &()),
            // Only players reached through an API can be told what to play.
            Command::PlayAt(_) => return,
            Command::Seek(secs) => {
                let micros = (secs * MICROS) as i64;
                match self
                    .track_ids
                    .get(id)
                    .and_then(|track| ObjectPath::try_from(track.as_str()).ok())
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

/// Wakes the sync thread up whenever a player says something changed (its properties, or a
/// seek), from a thread of its own that ends once nobody listens anymore.
fn listen(bus: Connection, wake: Wake) {
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .path(PATH)
        .map(zbus::match_rule::Builder::build);
    let messages = rule.and_then(|rule| MessageIterator::for_match_rule(rule, &bus, Some(64)));
    let messages = match messages {
        Ok(messages) => messages,
        Err(err) => {
            log::warn!("Can't listen to the players' changes: {err}");
            return;
        }
    };
    let spawned = std::thread::Builder::new()
        .name("player events".to_owned())
        .spawn(move || {
            for _ in messages {
                if !wake() {
                    return;
                }
            }
        });
    if let Err(err) = spawned {
        log::warn!("Can't listen to the players' changes: {err}");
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
