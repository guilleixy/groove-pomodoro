//! Spotify, through its Web API: the user's playlists and saved albums, and playback on any of
//! their devices (play a record at an exact song and second, read and add to the queue).
//!
//! The user logs in in the browser (see `oauth`). Every call here blocks: run them off the UI
//! thread.
//!
//! The app's client id is built in from `GROOVE_SPOTIFY_CLIENT_ID`; without one, Spotify
//! doesn't show up in the settings. Since 2026 Spotify only lets an app in development mode
//! work for its owner (who needs Premium) and the users they list in its dashboard.
//! Controlling playback needs Premium too.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::account::{Account, Failure, Found, Service, Tokens};
use crate::domain::links::url_encode;
use crate::domain::playback::{Command, PlayAt, Playing, Queued, Remote, RemoteError};
use crate::domain::record::{Album, AlbumSummary, Artist, Kind, Track, id_of, simplify};
use crate::services::oauth::{self, now_secs};

/// Spotify is asked for each song of a playlist from elsewhere: not for huge ones.
const MAX_SONGS_TO_FIND: usize = 150;

/// The [`Playing::id`] of Spotify reached through its Web API.
const REMOTE_ID: &str = "spotify-web-api";

/// The client id built into the app (from `GROOVE_SPOTIFY_CLIENT_ID`, see `build.rs`), if any.
pub fn client_id() -> Option<&'static str> {
    oauth::built_in(option_env!("GROOVE_SPOTIFY_CLIENT_ID"))
}

const API: &str = "https://api.spotify.com/v1";
const ACCOUNTS: &str = "https://accounts.spotify.com";

const SCOPES: &str = "user-read-playback-state user-modify-playback-state \
    user-read-currently-playing playlist-read-private playlist-read-collaborative \
    user-library-read";

/// A logged-in account. Clones share the tokens.
#[derive(Clone)]
pub struct Spotify {
    tokens: Arc<Mutex<Tokens>>,
}

/// What went wrong with a call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The login is no longer valid: log in again.
    LoggedOut,
    /// No device has Spotify open.
    NoDevice,
    /// Too many calls: wait this long.
    RateLimited(Duration),
    Other(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::LoggedOut => write!(f, "logged out of Spotify"),
            Self::NoDevice => write!(f, "Spotify isn't open on any device"),
            Self::RateLimited(wait) => write!(f, "too many calls, wait {} s", wait.as_secs()),
            Self::Other(message) => write!(f, "{message}"),
        }
    }
}

type Result<T> = std::result::Result<T, Error>;

/// Asks Spotify for tokens with `pairs` (a login code or a refresh token).
fn token_request(pairs: &[(&str, &str)]) -> Result<Value> {
    oauth::token_request(&format!("{ACCOUNTS}/api/token"), pairs).map_err(|err| match err {
        oauth::TokenError::InvalidGrant => Error::LoggedOut,
        oauth::TokenError::Other(message) => Error::Other(message),
    })
}

/// Logs in: opens Spotify's login page in the browser and waits for the user to come back.
pub(super) fn login(ctx: &egui::Context, client_id: &str) -> Result<Spotify> {
    let authorize = format!(
        "{ACCOUNTS}/authorize?response_type=code&client_id={}&scope={}",
        url_encode(client_id),
        url_encode(SCOPES),
    );
    let login = oauth::login(ctx, &authorize, "Spotify").map_err(Error::Other)?;
    let body = token_request(&[
        ("grant_type", "authorization_code"),
        ("code", &login.code),
        ("redirect_uri", oauth::REDIRECT_URI),
        ("client_id", client_id),
        ("code_verifier", &login.verifier),
    ])?;
    let spotify = Spotify {
        tokens: Arc::new(Mutex::new(Tokens {
            client_id: client_id.to_owned(),
            ..Tokens::default()
        })),
    };
    spotify.store(&body);
    let me = spotify.call("GET", "/me", None)?.unwrap_or_default();
    if let Ok(mut tokens) = spotify.tokens.lock() {
        tokens.user = me["display_name"]
            .as_str()
            .or(me["id"].as_str())
            .unwrap_or_default()
            .to_owned();
    }
    Ok(spotify)
}

impl Spotify {
    /// An account logged in before.
    pub fn from_tokens(tokens: Tokens) -> Option<Self> {
        (!tokens.refresh.is_empty()).then(|| Self {
            tokens: Arc::new(Mutex::new(tokens)),
        })
    }

    fn current_tokens(&self) -> Tokens {
        self.tokens.lock().map(|t| t.clone()).unwrap_or_default()
    }

    /// Keeps the tokens in a token response.
    fn store(&self, body: &Value) {
        let Ok(mut tokens) = self.tokens.lock() else {
            return;
        };
        if let Some(access) = body["access_token"].as_str() {
            access.clone_into(&mut tokens.access);
        }
        // A refresh may come without a new refresh token: then the old one still works.
        if let Some(refresh) = body["refresh_token"].as_str() {
            refresh.clone_into(&mut tokens.refresh);
        }
        tokens.expires_at = now_secs() + body["expires_in"].as_u64().unwrap_or(3600);
    }

    /// A working access token, refreshed if it's about to expire.
    fn access(&self, force_refresh: bool) -> Result<String> {
        let tokens = self.current_tokens();
        if !force_refresh && now_secs() + 60 < tokens.expires_at {
            return Ok(tokens.access);
        }
        let body = token_request(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", &tokens.refresh),
            ("client_id", &tokens.client_id),
        ])?;
        self.store(&body);
        Ok(self.current_tokens().access)
    }

    /// Calls the Web API: `path` is under `/v1` (or a full URL, as in `next` links). Returns
    /// the answer, or `None` if there's none (204).
    fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Option<Value>> {
        let url = if path.starts_with("https://") {
            path.to_owned()
        } else {
            format!("{API}{path}")
        };
        let mut retried = false;
        loop {
            let token = self.access(retried)?;
            let mut request = ehttp::Request::get(&url);
            method.clone_into(&mut request.method);
            request
                .headers
                .insert("Authorization", format!("Bearer {token}"));
            if let Some(body) = body {
                request.body = body.to_string().into_bytes();
                request.headers.insert("Content-Type", "application/json");
            } else if method != "GET" {
                // Spotify wants a length on empty PUTs and POSTs.
                request.headers.insert("Content-Length", "0");
            }
            let response = ehttp::fetch_blocking(&request).map_err(Error::Other)?;
            let answer: Value = serde_json::from_slice(&response.bytes).unwrap_or(Value::Null);
            match response.status {
                200..=299 => return Ok((!answer.is_null()).then_some(answer)),
                401 if !retried => retried = true,
                401 => return Err(Error::LoggedOut),
                404 if answer["error"]["reason"] == "NO_ACTIVE_DEVICE" => {
                    return Err(Error::NoDevice);
                }
                429 => {
                    let wait = response
                        .headers
                        .get("retry-after")
                        .and_then(|s| s.trim().parse().ok())
                        .unwrap_or(5);
                    return Err(Error::RateLimited(Duration::from_secs(wait)));
                }
                status => {
                    let message = answer["error"]["message"].as_str().unwrap_or_default();
                    return Err(Error::Other(format!("HTTP {status} {message}")));
                }
            }
        }
    }

    /// Every item of a paged list, following its `next` links (up to `max`).
    fn all(&self, path: &str, max: usize) -> Result<Vec<Value>> {
        let mut items = Vec::new();
        let mut next = Some(path.to_owned());
        while let Some(url) = next.take() {
            let page = self.call("GET", &url, None)?.unwrap_or_default();
            items.extend(page["items"].as_array().into_iter().flatten().cloned());
            if items.len() < max {
                next = page["next"].as_str().map(str::to_owned);
            }
        }
        items.truncate(max);
        Ok(items)
    }

    /// The user's playlists, and the albums they saved.
    fn load_library(&self) -> Result<Vec<AlbumSummary>> {
        let mut records: Vec<AlbumSummary> = self
            .all("/me/playlists?limit=50", 500)?
            .iter()
            .filter_map(|p| summary(p, Kind::Playlist))
            .collect();
        records.extend(
            self.all("/me/albums?limit=50", 500)?
                .iter()
                .filter_map(|saved| summary(&saved["album"], Kind::Album)),
        );
        Ok(records)
    }

    /// An album or playlist by its URI, with its tracks.
    fn load_record(&self, uri: &str) -> Result<(AlbumSummary, Vec<Track>)> {
        let (kind, id) = split_uri(uri)?;
        let path = match kind {
            Kind::Album => format!("/albums/{id}"),
            Kind::Playlist => format!("/playlists/{id}"),
        };
        let info = self.call("GET", &path, None)?.unwrap_or_default();
        let info = summary(&info, kind).ok_or_else(|| Error::Other("not found".to_owned()))?;
        let tracks = self.tracks(uri)?;
        Ok((info, tracks))
    }

    /// The tracks of an album or playlist. Spotify only lets an app read the tracks of
    /// playlists the user owns or collaborates on.
    pub fn tracks(&self, uri: &str) -> Result<Vec<Track>> {
        let (kind, id) = split_uri(uri)?;
        let items = match kind {
            Kind::Album => self.all(&format!("/albums/{id}/tracks?limit=50"), 1000)?,
            Kind::Playlist => self
                .all(&format!("/playlists/{id}/items?limit=50"), 1000)
                .map_err(|err| match err {
                    Error::Other(m) if m.starts_with("HTTP 403") => Error::Other(
                        "Spotify only lets apps read the songs of playlists you made".to_owned(),
                    ),
                    other => other,
                })?
                .iter()
                // In playlists each song is in `item` (`track` before 2026).
                .map(|i| match &i["item"] {
                    Value::Object(_) => i["item"].clone(),
                    _ => i["track"].clone(),
                })
                .collect(),
        };
        Ok(items.iter().filter_map(track).collect())
    }

    /// The Spotify album that matches `album` (by title and artist), with its track URIs
    /// in the order of `album`'s tracks.
    fn find_album(
        &self,
        title: &str,
        artist: &str,
        tracks: &[Track],
    ) -> Result<Option<(String, Vec<Option<String>>)>> {
        let q = url_encode(&format!("album:{title} artist:{artist}"));
        let found = self
            .call("GET", &format!("/search?type=album&limit=5&q={q}"), None)?
            .unwrap_or_default();
        let wanted = simplify(title);
        let Some(uri) = found["albums"]["items"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|a| {
                let name = simplify(a["name"].as_str().unwrap_or_default());
                name == wanted || name.contains(&wanted) || wanted.contains(&name)
            })
            .and_then(|a| a["uri"].as_str())
        else {
            return Ok(None);
        };
        let theirs = self.tracks(uri)?;
        Ok(Some((uri.to_owned(), match_tracks(tracks, &theirs))))
    }

    /// The Spotify URI of each track (by ISRC, else by title and artist), for records that
    /// Spotify can't play as a whole: they're played as a queue of these.
    fn find_tracks(&self, tracks: &[Track]) -> Result<Vec<Option<String>>> {
        let mut uris = Vec::with_capacity(tracks.len());
        for t in tracks {
            let q = if t.isrc.is_empty() {
                format!("track:{} artist:{}", t.title, t.artist.name)
            } else {
                format!("isrc:{}", t.isrc)
            };
            let found = self
                .call(
                    "GET",
                    &format!("/search?type=track&limit=1&q={}", url_encode(&q)),
                    None,
                )?
                .unwrap_or_default();
            uris.push(
                found["tracks"]["items"][0]["uri"]
                    .as_str()
                    .map(str::to_owned),
            );
            // Gently: this is one call per song.
            std::thread::sleep(Duration::from_millis(120));
        }
        Ok(uris)
    }

    /// What's playing, on which device (`None` if nothing is).
    fn now_playing(&self) -> Result<Option<Playing>> {
        let Some(p) = self.call("GET", "/me/player?additional_types=track", None)? else {
            return Ok(None);
        };
        let item = &p["item"];
        if item.is_null() {
            return Ok(None);
        }
        let device = p["device"]["name"].as_str().unwrap_or_default();
        Ok(Some(Playing {
            id: REMOTE_ID.to_owned(),
            app: format!("Spotify · {device}"),
            title: item["name"].as_str().unwrap_or_default().to_owned(),
            artist: artists(item),
            album: item["album"]["name"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            playing: p["is_playing"].as_bool().unwrap_or(false),
            position: Some(p["progress_ms"].as_f64().unwrap_or(0.0) / 1000.0),
            duration: item["duration_ms"]
                .as_f64()
                .map(|ms| ms / 1000.0)
                .filter(|&d| d > 0.0),
            track_uri: item["uri"].as_str().map(str::to_owned),
            context_uri: p["context"]["uri"].as_str().map(str::to_owned),
            remote: true,
        }))
    }

    /// The songs coming up next.
    fn up_next(&self) -> Result<Vec<Queued>> {
        let q = self
            .call("GET", "/me/player/queue", None)?
            .unwrap_or_default();
        Ok(q["queue"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|t| Queued {
                title: t["name"].as_str().unwrap_or_default().to_owned(),
                artist: artists(t),
            })
            .collect())
    }

    /// Plays from `at`, on the active device (or, if none is active, the first one open).
    fn play_at(&self, at: &PlayAt) -> Result<()> {
        let mut body = match &at.context {
            Some(context) => json!({ "context_uri": context }),
            None => json!({ "uris": at.uris }),
        };
        body["offset"] = match &at.offset_uri {
            Some(uri) => json!({ "uri": uri }),
            None => json!({ "position": at.index }),
        };
        body["position_ms"] = json!((at.position * 1000.0) as u64);
        match self.call("PUT", "/me/player/play", Some(&body)) {
            Err(Error::NoDevice) => {
                let device = self.first_device()?;
                self.call(
                    "PUT",
                    &format!("/me/player/play?device_id={}", url_encode(&device)),
                    Some(&body),
                )
                .map(drop)
            }
            other => other.map(drop),
        }
    }

    fn first_device(&self) -> Result<String> {
        let devices = self
            .call("GET", "/me/player/devices", None)?
            .unwrap_or_default();
        devices["devices"][0]["id"]
            .as_str()
            .map(str::to_owned)
            .ok_or(Error::NoDevice)
    }

    fn resume(&self) -> Result<()> {
        self.call("PUT", "/me/player/play", None).map(drop)
    }

    fn pause(&self) -> Result<()> {
        self.call("PUT", "/me/player/pause", None).map(drop)
    }

    fn next(&self) -> Result<()> {
        self.call("POST", "/me/player/next", None).map(drop)
    }

    fn previous(&self) -> Result<()> {
        self.call("POST", "/me/player/previous", None).map(drop)
    }

    /// Jumps to `secs` into the current song.
    fn seek(&self, secs: f64) -> Result<()> {
        self.call(
            "PUT",
            &format!("/me/player/seek?position_ms={}", (secs * 1000.0) as u64),
            None,
        )
        .map(drop)
    }
}

impl From<Error> for Failure {
    fn from(err: Error) -> Self {
        match err {
            Error::LoggedOut => Self::LoggedOut,
            other => Self::Other(other.to_string()),
        }
    }
}

impl Account for Spotify {
    fn service(&self) -> Service {
        Service::Spotify
    }

    fn tokens(&self) -> Tokens {
        self.current_tokens()
    }

    fn library(&self) -> std::result::Result<Vec<AlbumSummary>, Failure> {
        Ok(self.load_library()?)
    }

    fn record(&self, uri: &str) -> std::result::Result<(AlbumSummary, Vec<Track>), Failure> {
        Ok(self.load_record(uri)?)
    }

    fn remote(&self) -> Option<Box<dyn Remote>> {
        Some(Box::new(self.clone()))
    }

    /// The Spotify album that matches an album, or each song of a playlist (not for huge
    /// ones: that's a call per song). Nothing if it's known already.
    fn find(&self, album: &Album) -> std::result::Result<Option<Found>, Failure> {
        let known =
            album.info.spotify.is_some() || album.tracks.iter().all(|t| t.spotify.is_some());
        if known {
            return Ok(None);
        }
        let info = &album.info;
        Ok(match info.kind {
            Kind::Album => self
                .find_album(&info.title, &info.artist.name, &album.tracks)?
                .map(|(uri, songs)| (Some(uri), songs)),
            Kind::Playlist if album.tracks.len() <= MAX_SONGS_TO_FIND => {
                Some((None, self.find_tracks(&album.tracks)?))
            }
            Kind::Playlist => None,
        })
    }
}

impl From<Error> for RemoteError {
    fn from(err: Error) -> Self {
        match err {
            Error::LoggedOut => Self::LoggedOut,
            Error::RateLimited(wait) => Self::RateLimited(wait),
            other => Self::Other(other.to_string()),
        }
    }
}

impl Remote for Spotify {
    fn app(&self) -> &'static str {
        "Spotify"
    }

    fn id(&self) -> &'static str {
        REMOTE_ID
    }

    fn playing(&self) -> std::result::Result<Option<Playing>, RemoteError> {
        Ok(self.now_playing()?)
    }

    fn queue(&self) -> std::result::Result<Vec<Queued>, RemoteError> {
        Ok(self.up_next()?)
    }

    fn send(&self, command: &Command) -> std::result::Result<(), RemoteError> {
        Ok(match command {
            Command::Play => self.resume(),
            Command::Pause => self.pause(),
            Command::Next => self.next(),
            Command::Previous => self.previous(),
            Command::Seek(secs) => self.seek(*secs),
            Command::PlayAt(at) => self.play_at(at),
        }?)
    }
}

/// The kind and id of `spotify:album:…` or `spotify:playlist:…`.
fn split_uri(uri: &str) -> Result<(Kind, &str)> {
    match uri.split(':').collect::<Vec<_>>()[..] {
        ["spotify", "album", id] => Ok((Kind::Album, id)),
        ["spotify", "playlist", id] => Ok((Kind::Playlist, id)),
        _ => Err(Error::Other(format!(
            "not a Spotify album or playlist: {uri}"
        ))),
    }
}

/// An album or playlist from the Web API.
fn summary(v: &Value, kind: Kind) -> Option<AlbumSummary> {
    let uri = v["uri"].as_str()?.to_owned();
    // Images come largest first.
    let images: Vec<&str> = v["images"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| i["url"].as_str())
        .collect();
    let by = match kind {
        Kind::Album => artists(v),
        Kind::Playlist => v["owner"]["display_name"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
    };
    let count = match kind {
        Kind::Album => v["total_tracks"].as_u64(),
        // `items` since 2026, `tracks` before.
        Kind::Playlist => v["items"]["total"]
            .as_u64()
            .or(v["tracks"]["total"].as_u64()),
    };
    Some(AlbumSummary {
        id: id_of(&uri),
        title: v["name"].as_str().unwrap_or_default().to_owned(),
        artist: Artist { name: by },
        cover_medium: images.first().copied().unwrap_or_default().to_owned(),
        cover_small: images.last().copied().unwrap_or_default().to_owned(),
        nb_tracks: count.unwrap_or(0) as u32,
        kind,
        spotify: Some(uri.clone()),
        uri,
    })
}

/// A song from the Web API (`None` for podcast episodes and songs Spotify removed).
fn track(v: &Value) -> Option<Track> {
    if v["type"].as_str().is_some_and(|t| t != "track") {
        return None;
    }
    let uri = v["uri"].as_str()?;
    Some(Track {
        title: v["name"].as_str().unwrap_or_default().to_owned(),
        duration: (v["duration_ms"].as_u64().unwrap_or(0) / 1000) as u32,
        artist: Artist { name: artists(v) },
        isrc: v["external_ids"]["isrc"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        spotify: Some(uri.to_owned()),
    })
}

fn artists(v: &Value) -> String {
    v["artists"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a["name"].as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// For each of `ours`, the URI of the same song among `theirs`: at the same place if the
/// titles agree, else the first with that title.
fn match_tracks(ours: &[Track], theirs: &[Track]) -> Vec<Option<String>> {
    ours.iter()
        .enumerate()
        .map(|(i, t)| {
            let title = simplify(&t.title);
            theirs
                .get(i)
                .filter(|s| simplify(&s.title) == title)
                .or_else(|| theirs.iter().find(|s| simplify(&s.title) == title))
                .and_then(|s| s.spotify.clone())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_playlist_items_old_and_new() {
        let new = json!({"type": "track", "name": "Song", "uri": "spotify:track:1",
            "duration_ms": 200_500, "artists": [{"name": "A"}, {"name": "B"}]});
        let t = track(&new).expect("a track");
        assert_eq!(t.duration, 200);
        assert_eq!(t.artist.name, "A, B");
        assert_eq!(t.spotify.as_deref(), Some("spotify:track:1"));
        let episode = json!({"type": "episode", "name": "Pod", "uri": "spotify:episode:1"});
        assert!(track(&episode).is_none(), "episodes are left out");
    }

    #[test]
    fn matches_tracks_by_title() {
        let mk = |title: &str, uri: Option<&str>| Track {
            title: title.to_owned(),
            spotify: uri.map(str::to_owned),
            ..Track::default()
        };
        let ours = [
            mk("One More Time", None),
            mk("Aerodynamic", None),
            mk("Bonus", None),
        ];
        let theirs = [
            mk("One More Time - Remastered", Some("u1")),
            mk("Aerodynamic", Some("u2")),
        ];
        assert_eq!(
            match_tracks(&ours, &theirs),
            vec![Some("u1".to_owned()), Some("u2".to_owned()), None]
        );
    }

    #[test]
    fn summaries() {
        let playlist = json!({"uri": "spotify:playlist:x", "name": "Focus",
            "owner": {"display_name": "Me"}, "items": {"total": 12},
            "images": [{"url": "big"}, {"url": "small"}]});
        let s = summary(&playlist, Kind::Playlist).expect("a playlist");
        assert_eq!(s.artist.name, "Me");
        assert_eq!(s.nb_tracks, 12);
        assert_eq!(
            (s.cover_medium.as_str(), s.cover_small.as_str()),
            ("big", "small")
        );
        assert_eq!(s.spotify.as_deref(), Some("spotify:playlist:x"));
    }
}
