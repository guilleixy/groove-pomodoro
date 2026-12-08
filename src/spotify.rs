//! Spotify, through its Web API: the user's playlists and saved albums, and playback on any of
//! their devices (play a record at an exact song and second, read and add to the queue).
//!
//! The user logs in in the browser (OAuth with PKCE, so no secret ships with the app) and
//! Spotify sends them back to a tiny server on [`REDIRECT_URI`]. Every call here blocks: run
//! them off the UI thread.
//!
//! The app's client id is built in from `GROOVE_SPOTIFY_CLIENT_ID`; without one, Spotify
//! doesn't show up in the settings. Since 2026 Spotify only lets an app in development mode
//! work for its owner (who needs Premium) and the users they list in its dashboard.
//! Controlling playback needs Premium too.

use std::io::{BufRead as _, BufReader, Write as _};
use std::net::TcpListener;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use serde_json::{Value, json};
use sha2::Digest as _;

use crate::music::{AlbumSummary, Artist, Kind, Pending, Track, id_of, simplify, url_encode};
use crate::player::PlayAt;

/// Where Spotify sends the user back after they log in. It has to be listed, exactly like
/// this, in the app's settings in the Spotify dashboard.
pub const REDIRECT_URI: &str = "http://127.0.0.1:43117/callback";
const REDIRECT_ADDR: &str = "127.0.0.1:43117";

/// The client id built into the app (from `GROOVE_SPOTIFY_CLIENT_ID`, see `build.rs`), if any.
pub fn client_id() -> Option<&'static str> {
    option_env!("GROOVE_SPOTIFY_CLIENT_ID")
        .map(str::trim)
        .filter(|id| !id.is_empty())
}

const API: &str = "https://api.spotify.com/v1";
const ACCOUNTS: &str = "https://accounts.spotify.com";

const SCOPES: &str = "user-read-playback-state user-modify-playback-state \
    user-read-currently-playing playlist-read-private playlist-read-collaborative \
    user-library-read";

/// How long the user has to log in in the browser.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(300);

/// What's kept between runs to stay logged in.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub struct Tokens {
    pub client_id: String,
    pub access: String,
    pub refresh: String,
    /// Unix time, in seconds, when `access` stops working.
    pub expires_at: u64,
    /// The account's name, to show it.
    pub user: String,
}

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

/// What Spotify is playing, on which device.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub device: String,
    pub playing: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub track_uri: Option<String>,
    /// The album or playlist it plays from.
    pub context_uri: Option<String>,
    /// Seconds.
    pub position: f64,
    pub duration: f64,
}

/// A song in the queue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueuedTrack {
    pub title: String,
    pub artist: String,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn random_text(len: usize) -> String {
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let mut bytes = vec![0_u8; len];
    if getrandom::fill(&mut bytes).is_err() {
        // Never seen in practice; a time-based fallback is still unique per login.
        let seed = now_secs().to_le_bytes();
        for (i, b) in bytes.iter_mut().enumerate() {
            *b = seed[i % 8].wrapping_mul(31).wrapping_add(i as u8);
        }
    }
    bytes
        .iter()
        .map(|b| char::from(CHARS[usize::from(*b) % CHARS.len()]))
        .collect()
}

/// The PKCE challenge of `verifier`: its SHA-256, in URL-safe base64 without padding.
fn challenge(verifier: &str) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(verifier))
}

fn form(pairs: &[(&str, &str)]) -> Vec<u8> {
    pairs
        .iter()
        .map(|(k, v)| format!("{k}={}", url_encode(v)))
        .collect::<Vec<_>>()
        .join("&")
        .into_bytes()
}

/// Asks Spotify for tokens with `pairs` (a login code or a refresh token).
fn token_request(pairs: &[(&str, &str)]) -> Result<Value> {
    let mut request = ehttp::Request::post(format!("{ACCOUNTS}/api/token"), form(pairs));
    request.headers.headers.retain(|(k, _)| k != "Content-Type");
    request
        .headers
        .insert("Content-Type", "application/x-www-form-urlencoded");
    let response = ehttp::fetch_blocking(&request).map_err(Error::Other)?;
    let body: Value = serde_json::from_slice(&response.bytes).unwrap_or(Value::Null);
    if !response.ok {
        let reason = body["error"].as_str().unwrap_or_default();
        return Err(if reason == "invalid_grant" {
            Error::LoggedOut
        } else {
            Error::Other(format!(
                "HTTP {} {}",
                response.status,
                body["error_description"].as_str().unwrap_or(reason)
            ))
        });
    }
    Ok(body)
}

/// Runs `job` on a thread of its own, for the UI to poll.
pub fn spawn<T: Send + 'static>(
    ctx: &egui::Context,
    job: impl FnOnce() -> Result<T> + Send + 'static,
) -> Pending<T> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        tx.send(job().map_err(|e| e.to_string())).ok();
        ctx.request_repaint();
    });
    Pending(rx)
}

/// Logs in: opens Spotify's login page in the browser and waits for the user to come back.
pub fn login(ctx: &egui::Context, client_id: &str) -> Pending<Spotify> {
    let (tx, rx) = channel();
    let (ctx, client_id) = (ctx.clone(), client_id.to_owned());
    std::thread::spawn(move || {
        let result = login_blocking(&ctx, &client_id);
        tx.send(result.map_err(|e| e.to_string())).ok();
        ctx.request_repaint();
    });
    Pending(rx)
}

fn login_blocking(ctx: &egui::Context, client_id: &str) -> Result<Spotify> {
    let listener = TcpListener::bind(REDIRECT_ADDR)
        .map_err(|e| Error::Other(format!("can't listen on {REDIRECT_ADDR}: {e}")))?;
    listener.set_nonblocking(true).ok();

    let verifier = random_text(64);
    let state = random_text(16);
    let url = format!(
        "{ACCOUNTS}/authorize?response_type=code&client_id={}&scope={}&redirect_uri={}\
         &state={state}&code_challenge_method=S256&code_challenge={}",
        url_encode(client_id),
        url_encode(SCOPES),
        url_encode(REDIRECT_URI),
        challenge(&verifier),
    );
    ctx.open_url(egui::OpenUrl::new_tab(url));
    ctx.request_repaint();

    let code = wait_for_code(&listener, &state)?;
    let body = token_request(&[
        ("grant_type", "authorization_code"),
        ("code", &code),
        ("redirect_uri", REDIRECT_URI),
        ("client_id", client_id),
        ("code_verifier", &verifier),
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

/// Serves the page Spotify sends the browser back to, and returns the login code in it.
fn wait_for_code(listener: &TcpListener, state: &str) -> Result<String> {
    let deadline = Instant::now() + LOGIN_TIMEOUT;
    loop {
        if Instant::now() > deadline {
            return Err(Error::Other("the login timed out".to_owned()));
        }
        let mut stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            Err(err) => return Err(Error::Other(err.to_string())),
        };
        stream.set_nonblocking(false).ok();
        stream.set_read_timeout(Some(Duration::from_secs(5))).ok();
        let mut line = String::new();
        BufReader::new(&stream).read_line(&mut line).ok();
        // `GET /callback?code=…&state=… HTTP/1.1`
        let Some(query) = line
            .split_whitespace()
            .nth(1)
            .and_then(|path| path.strip_prefix("/callback?"))
        else {
            // The browser asking for a favicon, say.
            respond(&mut stream, "404 Not Found", "");
            continue;
        };
        let param = |name: &str| {
            query
                .split('&')
                .filter_map(|pair| pair.split_once('='))
                .find(|(k, _)| *k == name)
                .map(|(_, v)| v.to_owned())
        };
        let ok = param("state").as_deref() == Some(state);
        let result = match (ok, param("code"), param("error")) {
            (true, Some(code), _) => Ok(code),
            (_, _, Some(error)) => Err(Error::Other(format!("Spotify said: {error}"))),
            _ => Err(Error::Other("unexpected answer from Spotify".to_owned())),
        };
        let page = if result.is_ok() {
            "<h2>Groove Pomodoro is connected to Spotify.</h2><p>You can close this tab.</p>"
        } else {
            "<h2>Groove Pomodoro couldn't connect to Spotify.</h2><p>Try again from the app.</p>"
        };
        respond(&mut stream, "200 OK", page);
        return result;
    }
}

fn respond(stream: &mut std::net::TcpStream, status: &str, body: &str) {
    let page = format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>Groove Pomodoro</title></head>\
         <body style=\"font-family:sans-serif;text-align:center;margin-top:20vh\">{body}</body></html>"
    );
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{page}",
        page.len()
    );
    stream.write_all(response.as_bytes()).ok();
}

impl Spotify {
    /// An account logged in before.
    pub fn from_tokens(tokens: Tokens) -> Option<Self> {
        (!tokens.refresh.is_empty()).then(|| Self {
            tokens: Arc::new(Mutex::new(tokens)),
        })
    }

    /// The tokens to keep for the next run.
    pub fn tokens(&self) -> Tokens {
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
        let tokens = self.tokens();
        if !force_refresh && now_secs() + 60 < tokens.expires_at {
            return Ok(tokens.access);
        }
        let body = token_request(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", &tokens.refresh),
            ("client_id", &tokens.client_id),
        ])?;
        self.store(&body);
        Ok(self.tokens().access)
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
    pub fn library(&self) -> Result<Vec<AlbumSummary>> {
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
    pub fn record(&self, uri: &str) -> Result<(AlbumSummary, Vec<Track>)> {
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
    pub fn find_album(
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
    pub fn find_tracks(&self, tracks: &[Track]) -> Result<Vec<Option<String>>> {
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
    pub fn state(&self) -> Result<Option<State>> {
        let Some(p) = self.call("GET", "/me/player?additional_types=track", None)? else {
            return Ok(None);
        };
        let item = &p["item"];
        if item.is_null() {
            return Ok(None);
        }
        Ok(Some(State {
            device: p["device"]["name"].as_str().unwrap_or_default().to_owned(),
            playing: p["is_playing"].as_bool().unwrap_or(false),
            title: item["name"].as_str().unwrap_or_default().to_owned(),
            artist: artists(item),
            album: item["album"]["name"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            track_uri: item["uri"].as_str().map(str::to_owned),
            context_uri: p["context"]["uri"].as_str().map(str::to_owned),
            position: p["progress_ms"].as_f64().unwrap_or(0.0) / 1000.0,
            duration: item["duration_ms"].as_f64().unwrap_or(0.0) / 1000.0,
        }))
    }

    /// The songs coming up next.
    pub fn queue(&self) -> Result<Vec<QueuedTrack>> {
        let q = self
            .call("GET", "/me/player/queue", None)?
            .unwrap_or_default();
        Ok(q["queue"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|t| QueuedTrack {
                title: t["name"].as_str().unwrap_or_default().to_owned(),
                artist: artists(t),
            })
            .collect())
    }

    /// Plays from `at`, on the active device (or, if none is active, the first one open).
    pub fn play_at(&self, at: &PlayAt) -> Result<()> {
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

    pub fn resume(&self) -> Result<()> {
        self.call("PUT", "/me/player/play", None).map(drop)
    }

    pub fn pause(&self) -> Result<()> {
        self.call("PUT", "/me/player/pause", None).map(drop)
    }

    pub fn next(&self) -> Result<()> {
        self.call("POST", "/me/player/next", None).map(drop)
    }

    pub fn previous(&self) -> Result<()> {
        self.call("POST", "/me/player/previous", None).map(drop)
    }

    /// Jumps to `secs` into the current song.
    pub fn seek(&self, secs: f64) -> Result<()> {
        self.call(
            "PUT",
            &format!("/me/player/seek?position_ms={}", (secs * 1000.0) as u64),
            None,
        )
        .map(drop)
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
    fn pkce_challenge() {
        // SHA-256, in URL-safe base64 without padding (worked out with Python's hashlib).
        assert_eq!(
            challenge("dBjftJeZ4CVP-mJ92K-1q7_1gCaJHGfvEMXVjmc-7r4"),
            "3laciL7bYyXXqSP4ZxwdrezGXkhENhU_SopX9alRysI"
        );
    }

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
