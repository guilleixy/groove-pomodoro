//! TIDAL, through its API (`openapi.tidal.com/v2`): the user's playlists and saved albums,
//! and any album or playlist a pasted link points to, with their songs.
//!
//! TIDAL's API can't control playback: the TIDAL app is synced through the system's media
//! controls, like any other player (see `player`). Its songs are matched by title.
//!
//! The user logs in in the browser (see `oauth`). The app's client id is built in from
//! `GROOVE_TIDAL_CLIENT_ID`; without one, TIDAL doesn't show up in the settings. Every call
//! here blocks: run them off the UI thread.

use std::collections::HashMap;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};

use serde_json::Value;

use crate::music::{AlbumSummary, Artist, Kind, Pending, Track, id_of, url_encode};
use crate::oauth::{self, now_secs};

const API: &str = "https://openapi.tidal.com/v2";
const AUTHORIZE: &str = "https://login.tidal.com/authorize";
const TOKEN: &str = "https://auth.tidal.com/v1/oauth2/token";
const SCOPES: &str = "user.read collection.read playlists.read";

/// Cover sizes to pick, in pixels: one for the record, one for lists.
const COVER_BIG: u64 = 640;
const COVER_SMALL: u64 = 160;
/// TIDAL takes this many ids at once in a filter.
const BATCH: usize = 20;

/// The client id built into the app (from `GROOVE_TIDAL_CLIENT_ID`, see `build.rs`), if any.
pub fn client_id() -> Option<&'static str> {
    oauth::built_in(option_env!("GROOVE_TIDAL_CLIENT_ID"))
}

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
    /// The account's country: TIDAL's catalog depends on it.
    pub country: String,
}

/// A logged-in account. Clones share the tokens.
#[derive(Clone)]
pub struct Tidal {
    tokens: Arc<Mutex<Tokens>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The login is no longer valid: log in again.
    LoggedOut,
    Other(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::LoggedOut => write!(f, "logged out of TIDAL"),
            Self::Other(message) => write!(f, "{message}"),
        }
    }
}

type Result<T> = std::result::Result<T, Error>;

fn token_request(pairs: &[(&str, &str)]) -> Result<Value> {
    oauth::token_request(TOKEN, pairs).map_err(|err| match err {
        oauth::TokenError::InvalidGrant => Error::LoggedOut,
        oauth::TokenError::Other(message) => Error::Other(message),
    })
}

/// Logs in: opens TIDAL's login page in the browser and waits for the user to come back.
pub fn login(ctx: &egui::Context, client_id: &str) -> Pending<Tidal> {
    let (tx, rx) = channel();
    let (ctx, client_id) = (ctx.clone(), client_id.to_owned());
    std::thread::spawn(move || {
        let result = login_blocking(&ctx, &client_id);
        tx.send(result.map_err(|e| e.to_string())).ok();
        ctx.request_repaint();
    });
    Pending(rx)
}

fn login_blocking(ctx: &egui::Context, client_id: &str) -> Result<Tidal> {
    let authorize = format!(
        "{AUTHORIZE}?response_type=code&client_id={}&scope={}",
        url_encode(client_id),
        url_encode(SCOPES),
    );
    let login = oauth::login(ctx, &authorize, "TIDAL").map_err(Error::Other)?;
    let body = token_request(&[
        ("grant_type", "authorization_code"),
        ("code", &login.code),
        ("redirect_uri", oauth::REDIRECT_URI),
        ("client_id", client_id),
        ("code_verifier", &login.verifier),
    ])?;
    let tidal = Tidal {
        tokens: Arc::new(Mutex::new(Tokens {
            client_id: client_id.to_owned(),
            ..Tokens::default()
        })),
    };
    tidal.store(&body);
    let me = tidal.call("/users/me")?;
    let me = &me["data"]["attributes"];
    if let Ok(mut tokens) = tidal.tokens.lock() {
        tokens.user = me["username"]
            .as_str()
            .or(me["firstName"].as_str())
            .unwrap_or_default()
            .to_owned();
        tokens.country = me["country"].as_str().unwrap_or("US").to_owned();
    }
    Ok(tidal)
}

/// The resources a response includes, by type and id.
type Included = HashMap<(String, String), Value>;

fn add_included(included: &mut Included, page: &Value) {
    for resource in page["included"].as_array().into_iter().flatten() {
        if let (Some(kind), Some(id)) = (resource["type"].as_str(), resource["id"].as_str()) {
            included.insert((kind.to_owned(), id.to_owned()), resource.clone());
        }
    }
}

/// The resources that `resource`'s relationship `name` points to, among `included`.
fn related<'a>(resource: &Value, name: &str, included: &'a Included) -> Vec<&'a Value> {
    resource["relationships"][name]["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let key = (r["type"].as_str()?.to_owned(), r["id"].as_str()?.to_owned());
            included.get(&key)
        })
        .collect()
}

impl Tidal {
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

    fn country(&self) -> String {
        let country = self.tokens().country;
        if country.is_empty() {
            "US".to_owned()
        } else {
            country
        }
    }

    fn store(&self, body: &Value) {
        let Ok(mut tokens) = self.tokens.lock() else {
            return;
        };
        if let Some(access) = body["access_token"].as_str() {
            access.clone_into(&mut tokens.access);
        }
        if let Some(refresh) = body["refresh_token"].as_str() {
            refresh.clone_into(&mut tokens.refresh);
        }
        tokens.expires_at = now_secs() + body["expires_in"].as_u64().unwrap_or(3600);
    }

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

    /// GETs `path`, under `/v2` (or a full URL).
    fn call(&self, path: &str) -> Result<Value> {
        let url = if path.starts_with("https://") {
            path.to_owned()
        } else {
            format!("{API}{path}")
        };
        let mut retried = false;
        loop {
            let token = self.access(retried)?;
            let mut request = ehttp::Request::get(&url);
            request
                .headers
                .insert("Authorization", format!("Bearer {token}"));
            request.headers.insert("Accept", "application/vnd.api+json");
            let response = ehttp::fetch_blocking(&request).map_err(Error::Other)?;
            let answer: Value = serde_json::from_slice(&response.bytes).unwrap_or(Value::Null);
            match response.status {
                200..=299 => return Ok(answer),
                401 if !retried => retried = true,
                401 => return Err(Error::LoggedOut),
                status => {
                    let message = answer["errors"][0]["detail"].as_str().unwrap_or_default();
                    return Err(Error::Other(format!("HTTP {status} {message}")));
                }
            }
        }
    }

    /// Every item of a paged relationship (up to `max`), following its `next` links, and
    /// the resources the pages include. The `next` links may leave out the includes asked
    /// for: `include` is asked for again on each page.
    fn all(&self, path: &str, include: &str, max: usize) -> Result<(Vec<Value>, Included)> {
        let mut items = Vec::new();
        let mut included = Included::new();
        let mut next = Some(path.to_owned());
        while let Some(url) = next.take() {
            let url = with_include(&url, include);
            let page = self.call(&url)?;
            items.extend(page["data"].as_array().into_iter().flatten().cloned());
            add_included(&mut included, &page);
            if items.len() < max {
                next = page["links"]["next"].as_str().map(str::to_owned);
            }
        }
        items.truncate(max);
        Ok((items, included))
    }

    /// The user's playlists (theirs and the ones they saved), and the albums they saved.
    pub fn library(&self) -> Result<Vec<AlbumSummary>> {
        let country = url_encode(&self.country());
        let (refs, mut included) = self.all(
            "/userCollectionPlaylists/me/relationships/items",
            "items",
            500,
        )?;
        let mut playlists: Vec<String> = ids(&refs, "playlists");
        // The user's own playlists may not be in their collection.
        if let Ok((own, more)) = self.all(
            &format!("/playlists?filter%5Bowners.id%5D=me&countryCode={country}"),
            "",
            500,
        ) {
            for resource in &own {
                if let Some(id) = resource["id"].as_str() {
                    included.insert(("playlists".to_owned(), id.to_owned()), resource.clone());
                    if !playlists.iter().any(|p| p == id) {
                        playlists.push(id.to_owned());
                    }
                }
            }
            included.extend(more);
        }
        let (refs, more) = self.all(
            "/userCollectionAlbums/me/relationships/items",
            "items,items.artists",
            500,
        )?;
        included.extend(more);
        let albums = ids(&refs, "albums");

        // Covers, best effort: a record without one still works.
        for (kind, list) in [("playlists", &playlists), ("albums", &albums)] {
            for chunk in list.chunks(BATCH) {
                let path = format!(
                    "/{kind}?countryCode={country}&filter%5Bid%5D={}&include=coverArt",
                    chunk.join(",")
                );
                if let Ok(page) = self.call(&path) {
                    add_included(&mut included, &page);
                    for resource in page["data"].as_array().into_iter().flatten() {
                        if let Some(id) = resource["id"].as_str() {
                            included.insert((kind.to_owned(), id.to_owned()), resource.clone());
                        }
                    }
                }
            }
        }

        let mut records: Vec<AlbumSummary> = playlists
            .iter()
            .filter_map(|id| included.get(&("playlists".to_owned(), id.clone())))
            .filter_map(|p| summary(p, Kind::Playlist, &included))
            .collect();
        records.extend(
            albums
                .iter()
                .filter_map(|id| included.get(&("albums".to_owned(), id.clone())))
                .filter_map(|a| summary(a, Kind::Album, &included)),
        );
        Ok(records)
    }

    /// An album or playlist by its URI (`tidal:album:…`, `tidal:playlist:…`), with its songs.
    pub fn record(&self, uri: &str) -> Result<(AlbumSummary, Vec<Track>)> {
        let (kind, id) = split_uri(uri)?;
        let country = url_encode(&self.country());
        let base = match kind {
            Kind::Album => format!("/albums/{id}"),
            Kind::Playlist => format!("/playlists/{id}"),
        };
        let include = match kind {
            Kind::Album => "artists,coverArt",
            Kind::Playlist => "coverArt",
        };
        let page = self.call(&format!("{base}?countryCode={country}&include={include}"))?;
        let mut included = Included::new();
        add_included(&mut included, &page);
        let info = summary(&page["data"], kind, &included)
            .ok_or_else(|| Error::Other("not found".to_owned()))?;

        let (refs, included) = self.all(
            &format!("{base}/relationships/items?countryCode={country}"),
            "items,items.artists",
            1000,
        )?;
        let tracks = refs
            .iter()
            .filter(|r| r["type"] == "tracks")
            .filter_map(|r| {
                let key = ("tracks".to_owned(), r["id"].as_str()?.to_owned());
                included.get(&key)
            })
            .map(|t| track(t, &included))
            .collect();
        Ok((info, tracks))
    }
}

/// `url` asking to include `include` (replacing the includes it asks for, if any).
fn with_include(url: &str, include: &str) -> String {
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    let mut params: Vec<&str> = query
        .split('&')
        .filter(|p| !p.is_empty() && !p.starts_with("include="))
        .collect();
    let include = format!("include={include}");
    if include.len() > "include=".len() {
        params.push(&include);
    }
    if params.is_empty() {
        path.to_owned()
    } else {
        format!("{path}?{}", params.join("&"))
    }
}

/// The ids of the resources of type `kind` among `refs`.
fn ids(refs: &[Value], kind: &str) -> Vec<String> {
    refs.iter()
        .filter(|r| r["type"] == kind)
        .filter_map(|r| r["id"].as_str().map(str::to_owned))
        .collect()
}

/// The kind and id of `tidal:album:…` or `tidal:playlist:…`.
fn split_uri(uri: &str) -> Result<(Kind, &str)> {
    match uri.split(':').collect::<Vec<_>>()[..] {
        ["tidal", "album", id] => Ok((Kind::Album, id)),
        ["tidal", "playlist", id] => Ok((Kind::Playlist, id)),
        _ => Err(Error::Other(format!(
            "not a TIDAL album or playlist: {uri}"
        ))),
    }
}

/// The names of the artists of `resource`, among `included`.
fn artists(resource: &Value, included: &Included) -> String {
    related(resource, "artists", included)
        .iter()
        .filter_map(|a| a["attributes"]["name"].as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// The cover of `resource` closest to `size` pixels wide, if it's among `included`.
fn cover(resource: &Value, included: &Included, size: u64) -> String {
    let files: Vec<&Value> = related(resource, "coverArt", included)
        .into_iter()
        .flat_map(|art| art["attributes"]["files"].as_array().into_iter().flatten())
        .collect();
    files
        .iter()
        .min_by_key(|f| f["meta"]["width"].as_u64().unwrap_or(0).abs_diff(size))
        .and_then(|f| f["href"].as_str())
        .unwrap_or_default()
        .to_owned()
}

/// An album or playlist resource.
fn summary(resource: &Value, kind: Kind, included: &Included) -> Option<AlbumSummary> {
    let id = resource["id"].as_str()?;
    let attributes = &resource["attributes"];
    let (uri, title) = match kind {
        Kind::Album => (format!("tidal:album:{id}"), &attributes["title"]),
        Kind::Playlist => (format!("tidal:playlist:{id}"), &attributes["name"]),
    };
    Some(AlbumSummary {
        id: id_of(&uri),
        title: title.as_str().unwrap_or_default().to_owned(),
        artist: Artist {
            name: match kind {
                Kind::Album => artists(resource, included),
                Kind::Playlist => String::new(),
            },
        },
        cover_medium: cover(resource, included, COVER_BIG),
        cover_small: cover(resource, included, COVER_SMALL),
        nb_tracks: attributes["numberOfItems"].as_u64().unwrap_or(0) as u32,
        kind,
        uri,
        spotify: None,
    })
}

/// A track resource.
fn track(resource: &Value, included: &Included) -> Track {
    let attributes = &resource["attributes"];
    let title = attributes["title"].as_str().unwrap_or_default();
    let title = match attributes["version"].as_str().filter(|v| !v.is_empty()) {
        Some(version) => format!("{title} ({version})"),
        None => title.to_owned(),
    };
    Track {
        title,
        duration: attributes["duration"].as_str().map_or(0, iso_duration),
        artist: Artist {
            name: artists(resource, included),
        },
        isrc: attributes["isrc"].as_str().unwrap_or_default().to_owned(),
        spotify: None,
    }
}

/// Whole seconds in an ISO 8601 duration such as `PT3M25S` or `PT1H2M3.5S`.
fn iso_duration(text: &str) -> u32 {
    let Some(time) = text.split_once('T').map(|(_, t)| t) else {
        return 0;
    };
    let mut secs = 0.0;
    let mut number = String::new();
    for c in time.chars() {
        if c.is_ascii_digit() || c == '.' {
            number.push(c);
            continue;
        }
        let value: f64 = number.parse().unwrap_or(0.0);
        number.clear();
        secs += value
            * match c {
                'H' => 3600.0,
                'M' => 60.0,
                'S' => 1.0,
                _ => 0.0,
            };
    }
    secs.round() as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn durations() {
        assert_eq!(iso_duration("PT3M25S"), 205);
        assert_eq!(iso_duration("PT1H2M3.6S"), 3724);
        assert_eq!(iso_duration("PT45S"), 45);
        assert_eq!(iso_duration("nonsense"), 0);
    }

    #[test]
    fn asks_for_includes_on_every_page() {
        assert_eq!(
            with_include(
                "/playlists/x/relationships/items?countryCode=ES&include=items&page%5Bcursor%5D=abc",
                "items,items.artists"
            ),
            "/playlists/x/relationships/items?countryCode=ES&page%5Bcursor%5D=abc&include=items,items.artists"
        );
        assert_eq!(with_include("/playlists?a=1", ""), "/playlists?a=1");
    }

    #[test]
    fn reads_records_and_tracks() {
        let page = json!({
            "data": {"id": "abc-1", "type": "playlists",
                "attributes": {"name": "Focus", "numberOfItems": 2},
                "relationships": {"coverArt": {"data": [{"id": "art", "type": "artworks"}]}}},
            "included": [
                {"id": "art", "type": "artworks", "attributes": {"files": [
                    {"href": "big", "meta": {"width": 640}},
                    {"href": "small", "meta": {"width": 160}}]}},
                {"id": "9", "type": "artists", "attributes": {"name": "Someone"}}
            ]
        });
        let mut included = Included::new();
        add_included(&mut included, &page);
        let s = summary(&page["data"], Kind::Playlist, &included).expect("a playlist");
        assert_eq!(s.uri, "tidal:playlist:abc-1");
        assert_eq!(
            (s.cover_medium.as_str(), s.cover_small.as_str()),
            ("big", "small")
        );
        assert_eq!(s.nb_tracks, 2);

        let t = json!({"id": "1", "type": "tracks",
            "attributes": {"title": "Song", "version": "Live", "duration": "PT2M", "isrc": "X1"},
            "relationships": {"artists": {"data": [{"id": "9", "type": "artists"}]}}});
        let t = track(&t, &included);
        assert_eq!(t.title, "Song (Live)");
        assert_eq!(t.duration, 120);
        assert_eq!(t.artist.name, "Someone");
        assert_eq!(t.isrc, "X1");
    }
}
