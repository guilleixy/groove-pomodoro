//! Albums and playlists to groove with, and their track lists.
//!
//! Search uses the public Deezer API (no key needed), which also reads any public playlist.
//! Records from Spotify and TIDAL (see `spotify`, `tidal`) use the same types.
//!
//! The desktop app uses plain HTTP requests. Browsers block those (Deezer's API sends no CORS
//! headers), so the web version asks for JSONP instead: a `<script>` whose response calls one of
//! our functions with the data.

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use serde::{Deserialize, Deserializer};

const API: &str = "https://api.deezer.com";

/// Deezer sometimes sends `null` instead of a value (e.g. albums without a cover):
/// read it as the default (empty string, 0).
///
/// A plain value must keep working too: the saved app state (RON) stores these fields as
/// plain values, and RON doesn't read a plain value as an `Option`.
fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum ValueOrNull<T> {
        Value(T),
        Null(Option<T>),
    }
    Ok(match ValueOrNull::<T>::deserialize(deserializer)? {
        ValueOrNull::Value(value) => value,
        ValueOrNull::Null(value) => value.unwrap_or_default(),
    })
}

#[derive(Clone, Debug, Default, serde::Deserialize, serde::Serialize)]
pub struct Artist {
    #[serde(default, deserialize_with = "null_as_default")]
    pub name: String,
}

/// Whether a record is an album or a playlist.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub enum Kind {
    #[default]
    Album,
    Playlist,
}

/// An album or a playlist, without its tracks. (Named for albums, which came first: the saved
/// app state uses these names.)
#[derive(Clone, Debug, Default, serde::Deserialize, serde::Serialize)]
pub struct AlbumSummary {
    /// Deezer's id, or for records from elsewhere a number made from `uri`.
    pub id: u64,
    #[serde(default, deserialize_with = "null_as_default")]
    pub title: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub artist: Artist,
    #[serde(default, deserialize_with = "null_as_default")]
    pub cover_medium: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub cover_small: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub nb_tracks: u32,
    #[serde(default)]
    pub kind: Kind,
    /// Where it comes from, as `service:kind:id` (`deezer:album:302127`,
    /// `spotify:playlist:37i9dQZF1DXcBWIGoYBM5M`). Empty in states saved before there were
    /// other sources: those are Deezer albums.
    #[serde(default)]
    pub uri: String,
    /// The Spotify album or playlist to play it as, once known.
    #[serde(default)]
    pub spotify: Option<String>,
}

impl AlbumSummary {
    /// [`Self::uri`], also for states saved before it existed.
    pub fn uri(&self) -> String {
        if self.uri.is_empty() {
            format!("deezer:album:{}", self.id)
        } else {
            self.uri.clone()
        }
    }
}

#[derive(Clone, Debug, Default, serde::Deserialize, serde::Serialize)]
pub struct Track {
    #[serde(default, deserialize_with = "null_as_default")]
    pub title: String,
    /// Seconds.
    #[serde(default, deserialize_with = "null_as_default")]
    pub duration: u32,
    #[serde(default, deserialize_with = "null_as_default")]
    pub artist: Artist,
    /// The recording's code, the same in every service (Deezer gives it; Spotify doesn't
    /// in its track lists).
    #[serde(default, deserialize_with = "null_as_default")]
    pub isrc: String,
    /// The track's Spotify URI, once known.
    #[serde(default)]
    pub spotify: Option<String>,
}

/// An album or a playlist with its full track list.
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub struct Album {
    pub info: AlbumSummary,
    pub tracks: Vec<Track>,
}

impl Album {
    pub fn duration_secs(&self) -> f64 {
        self.tracks.iter().map(|t| f64::from(t.duration)).sum()
    }

    /// Second (from the album start) at which track `index` starts.
    pub fn track_start(&self, index: usize) -> f64 {
        self.tracks
            .iter()
            .take(index)
            .map(|t| f64::from(t.duration))
            .sum()
    }

    /// Split the album into focus blocks of about `block_secs` each: as many blocks as the
    /// rounded division gives (at least one), with each cut moved to the nearest end of a song
    /// so a break doesn't stop one halfway. A cut only falls mid-song if no song ends near it.
    /// Returns (start, end) seconds of each block.
    pub fn split(&self, block_secs: f64) -> Vec<(f64, f64)> {
        let total = self.duration_secs();
        let count = (total / block_secs.max(1.0)).round().max(1.0) as usize;
        let ideal_len = total / count as f64;
        let song_ends: Vec<f64> = (1..self.tracks.len())
            .map(|i| self.track_start(i))
            .collect();

        let mut blocks = Vec::with_capacity(count);
        let mut start = 0.0;
        for k in 1..count {
            let ideal = ideal_len * k as f64;
            // Snap to a song end within a third of a block, keeping blocks in order.
            let snapped = song_ends
                .iter()
                .copied()
                .filter(|&end| end > start && end < total)
                .filter(|&end| (end - ideal).abs() <= ideal_len / 3.0)
                .min_by(|a, b| (a - ideal).abs().total_cmp(&(b - ideal).abs()));
            let cut = snapped.unwrap_or(ideal);
            blocks.push((start, cut));
            start = cut;
        }
        blocks.push((start, total));
        blocks
    }

    /// The track playing `elapsed` seconds into the album, and how far into it we are.
    pub fn track_at(&self, elapsed: f64) -> Option<(usize, f64)> {
        let mut start = 0.0;
        for (i, track) in self.tracks.iter().enumerate() {
            let end = start + f64::from(track.duration);
            if elapsed < end {
                return Some((i, elapsed - start));
            }
            start = end;
        }
        None
    }
}

/// A request in flight. Poll it every frame.
pub struct Pending<T>(pub(crate) Receiver<Result<T, String>>);

impl<T> Pending<T> {
    /// `None` while still waiting.
    pub fn poll(&self) -> Option<Result<T, String>> {
        match self.0.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("request dropped".to_owned())),
        }
    }
}

#[derive(serde::Deserialize)]
struct ApiError {
    message: String,
}

/// Deezer's list responses: `{"data": [...]}` or `{"error": {...}}`.
#[derive(serde::Deserialize)]
struct Page {
    #[serde(default)]
    data: Vec<serde_json::Value>,
    error: Option<ApiError>,
}

/// Reads a list response. An item that doesn't fit `T` is skipped, so one odd album doesn't
/// break a whole search.
fn parse_list<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<Vec<T>, String> {
    let page: Page = serde_json::from_slice(body).map_err(|e| e.to_string())?;
    if let Some(err) = page.error {
        return Err(err.message);
    }
    Ok(page
        .data
        .into_iter()
        .filter_map(|item| serde_json::from_value(item).ok())
        .collect())
}

fn fetch_list<T>(ctx: &egui::Context, url: &str) -> Pending<Vec<T>>
where
    T: serde::de::DeserializeOwned + Send + 'static,
{
    fetch_list_as(ctx, url, |item: T| item)
}

/// A list read as `T`, each item turned into a `U`.
fn fetch_list_as<T, U>(
    ctx: &egui::Context,
    url: &str,
    convert: impl Fn(T) -> U + Send + 'static,
) -> Pending<Vec<U>>
where
    T: serde::de::DeserializeOwned,
    U: Send + 'static,
{
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    get(url, move |body| {
        let list = body.and_then(|b| parse_list::<T>(&b));
        tx.send(list.map(|items| items.into_iter().map(&convert).collect()))
            .ok();
        ctx.request_repaint();
    });
    Pending(rx)
}

/// GETs `url` and calls `on_done` with the response body.
#[cfg(not(target_arch = "wasm32"))]
fn get(url: &str, on_done: impl FnOnce(Result<Vec<u8>, String>) + Send + 'static) {
    ehttp::fetch(ehttp::Request::get(url), move |response| {
        on_done(response.and_then(|r| {
            if r.ok {
                Ok(r.bytes)
            } else {
                Err(format!("HTTP {} {}", r.status, r.status_text))
            }
        }));
    });
}

/// GETs `url` with JSONP and calls `on_done` with the response body.
#[cfg(target_arch = "wasm32")]
fn get(url: &str, on_done: impl FnOnce(Result<Vec<u8>, String>) + 'static) {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicU32, Ordering};

    use wasm_bindgen::{JsCast as _, JsValue, closure::Closure};

    static NEXT_ID: AtomicU32 = AtomicU32::new(0);
    let callback = format!("__groove_jsonp_{}", NEXT_ID.fetch_add(1, Ordering::Relaxed));

    let Some(window) = web_sys::window() else {
        return on_done(Err("no window".to_owned()));
    };
    let script = window
        .document()
        .and_then(|d| d.create_element("script").ok())
        .and_then(|e| e.dyn_into::<web_sys::HtmlScriptElement>().ok());
    let Some(script) = script else {
        return on_done(Err("can't create a script element".to_owned()));
    };

    // Called once: by the JSONP callback or by the script's error handler, whichever comes first.
    let finish = {
        let on_done = Rc::new(RefCell::new(Some(on_done)));
        let (window, script, callback) = (window.clone(), script.clone(), callback.clone());
        move |result: Result<Vec<u8>, String>| {
            script.remove();
            js_sys::Reflect::delete_property(&window, &JsValue::from_str(&callback)).ok();
            if let Some(on_done) = on_done.borrow_mut().take() {
                on_done(result);
            }
        }
    };
    let finish = Rc::new(finish);

    let on_data = {
        let finish = Rc::clone(&finish);
        Closure::once_into_js(move |data: JsValue| {
            let body = js_sys::JSON::stringify(&data)
                .ok()
                .and_then(|s| s.as_string())
                .map(String::into_bytes)
                .ok_or_else(|| "unreadable response".to_owned());
            finish(body);
        })
    };
    let on_error = Closure::once_into_js(move || finish(Err("network error".to_owned())));

    js_sys::Reflect::set(&window, &JsValue::from_str(&callback), &on_data).ok();
    script.set_onerror(Some(on_error.unchecked_ref()));
    script.set_src(&format!("{url}&output=jsonp&callback={callback}"));
    if let Some(body) = window.document().and_then(|d| d.body()) {
        body.append_child(&script).ok();
    }
}

/// A Deezer playlist as listed by its search.
#[derive(serde::Deserialize)]
struct DeezerPlaylist {
    id: u64,
    #[serde(default, deserialize_with = "null_as_default")]
    title: String,
    #[serde(default, deserialize_with = "null_as_default")]
    picture_medium: String,
    #[serde(default, deserialize_with = "null_as_default")]
    picture_small: String,
    #[serde(default, deserialize_with = "null_as_default")]
    nb_tracks: u32,
    /// Who made it: `user` in searches, `creator` on the playlist itself.
    #[serde(default, alias = "creator", deserialize_with = "null_as_default")]
    user: Artist,
}

impl From<DeezerPlaylist> for AlbumSummary {
    fn from(p: DeezerPlaylist) -> Self {
        Self {
            id: p.id,
            title: p.title,
            artist: p.user,
            cover_medium: p.picture_medium,
            cover_small: p.picture_small,
            nb_tracks: p.nb_tracks,
            kind: Kind::Playlist,
            uri: format!("deezer:playlist:{}", p.id),
            spotify: None,
        }
    }
}

pub fn search_albums(ctx: &egui::Context, query: &str) -> Pending<Vec<AlbumSummary>> {
    fetch_list(
        ctx,
        &format!("{API}/search/album?q={}&limit=25", url_encode(query)),
    )
}

/// Public playlists whose title matches `query`.
pub fn search_playlists(ctx: &egui::Context, query: &str) -> Pending<Vec<AlbumSummary>> {
    fetch_list_as(
        ctx,
        &format!("{API}/search/playlist?q={}&limit=10", url_encode(query)),
        |p: DeezerPlaylist| AlbumSummary::from(p),
    )
}

/// The tracks of a Deezer record (its `uri` says whether it's an album or a playlist).
pub fn deezer_tracks(ctx: &egui::Context, info: &AlbumSummary) -> Pending<Vec<Track>> {
    match info.kind {
        Kind::Album => fetch_list(ctx, &format!("{API}/album/{}/tracks?limit=500", info.id)),
        Kind::Playlist => fetch_list(
            ctx,
            &format!("{API}/playlist/{}/tracks?limit=1000", info.id),
        ),
    }
}

/// A Deezer album or public playlist by its id, as a pasted link names it.
pub fn deezer_record(ctx: &egui::Context, kind: Kind, id: u64) -> Pending<AlbumSummary> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    let url = match kind {
        Kind::Album => format!("{API}/album/{id}?"),
        Kind::Playlist => format!("{API}/playlist/{id}?"),
    };
    get(&url, move |body| {
        let result = body.and_then(|body| {
            let value: serde_json::Value =
                serde_json::from_slice(&body).map_err(|e| e.to_string())?;
            if let Some(message) = value.pointer("/error/message").and_then(|m| m.as_str()) {
                return Err(message.to_owned());
            }
            match kind {
                Kind::Album => serde_json::from_value::<AlbumSummary>(value),
                Kind::Playlist => {
                    serde_json::from_value::<DeezerPlaylist>(value).map(AlbumSummary::from)
                }
            }
            .map_err(|e| e.to_string())
        });
        tx.send(result).ok();
        ctx.request_repaint();
    });
    Pending(rx)
}

/// What a pasted link (or URI) points to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    Deezer(Kind, u64),
    /// A Spotify album or playlist URI.
    Spotify(String),
    /// A TIDAL album or playlist, as `tidal:album:…` or `tidal:playlist:…`.
    Tidal(String),
}

/// Reads a Deezer, Spotify or TIDAL link to an album or playlist:
/// `https://www.deezer.com/en/album/302127`, `https://open.spotify.com/intl-es/playlist/37i9dQ…?si=…`,
/// `spotify:album:…`, `https://tidal.com/browse/playlist/0a1b…`, `https://listen.tidal.com/album/1234`.
pub fn parse_link(text: &str) -> Option<Link> {
    let text = text.trim();
    // `tidal://playlist/…`: the app's own links have no host.
    let text = match text.strip_prefix("tidal://") {
        Some(rest) => format!("tidal.com/{rest}"),
        None => text.to_owned(),
    };
    let text = text.as_str();
    if let Some(rest) = text.strip_prefix("spotify:") {
        let (kind, id) = rest.split_once(':')?;
        return matches!(kind, "album" | "playlist")
            .then(|| Link::Spotify(format!("spotify:{kind}:{id}")));
    }
    let path = text
        .split_once("://")
        .map_or(text, |(_, rest)| rest)
        .split(['?', '#'])
        .next()?;
    let mut parts = path.split('/').filter(|p| !p.is_empty());
    let host = parts.next()?;
    let parts: Vec<&str> = parts.collect();
    let pos = parts
        .iter()
        .position(|p| matches!(*p, "album" | "playlist"))?;
    let (kind, id) = (parts[pos], *parts.get(pos + 1)?);
    if host.ends_with("deezer.com") {
        let kind = if kind == "album" {
            Kind::Album
        } else {
            Kind::Playlist
        };
        return Some(Link::Deezer(kind, id.parse().ok()?));
    }
    if host.ends_with("spotify.com") && id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Some(Link::Spotify(format!("spotify:{kind}:{id}")));
    }
    let tidal_id = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if host.ends_with("tidal.com") && tidal_id {
        return Some(Link::Tidal(format!("tidal:{kind}:{id}")));
    }
    None
}

/// A number standing for `uri`, for records that have no Deezer id.
#[cfg(not(target_arch = "wasm32"))]
pub fn id_of(uri: &str) -> u64 {
    // FNV-1a: stable between runs, unlike the standard library's hasher.
    uri.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}

/// Where to play `album` in each music service: its search page (the record itself in the
/// service it comes from, or on Spotify once it's found there).
pub fn service_links(album: &AlbumSummary) -> [(&'static str, String); 5] {
    let q = url_encode(&format!("{} {}", album.artist.name, album.title));
    let spotify = album
        .spotify
        .as_deref()
        .or(album
            .uri
            .starts_with("spotify:")
            .then_some(album.uri.as_str()))
        .and_then(|uri| {
            let mut parts = uri.split(':').skip(1);
            Some(format!(
                "https://open.spotify.com/{}/{}",
                parts.next()?,
                parts.next()?
            ))
        });
    let tidal = album.uri.strip_prefix("tidal:").and_then(|rest| {
        let (kind, id) = rest.split_once(':')?;
        Some(format!("https://tidal.com/browse/{kind}/{id}"))
    });
    [
        (
            "Spotify",
            spotify.unwrap_or_else(|| format!("https://open.spotify.com/search/{q}")),
        ),
        (
            "Apple Music",
            format!("https://music.apple.com/search?term={q}"),
        ),
        (
            "TIDAL",
            tidal.unwrap_or_else(|| format!("https://listen.tidal.com/search?q={q}")),
        ),
        (
            "YouTube Music",
            format!("https://music.youtube.com/search?q={q}"),
        ),
        ("Deezer", deezer_link(album)),
    ]
}

/// A title to compare: lowercase letters and digits only, and nothing from a " - " or a
/// bracket on ("Song (2011 Remaster)", "Song - Live" are "song").
pub fn simplify(title: &str) -> String {
    let base = title.split(" - ").next().unwrap_or(title);
    let base = base.split(['(', '[']).next().unwrap_or(base);
    base.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The record on Deezer: itself if it comes from there, else a search.
fn deezer_link(album: &AlbumSummary) -> String {
    let uri = album.uri();
    match uri.strip_prefix("deezer:") {
        Some(rest) => format!("https://www.deezer.com/{}", rest.replacen(':', "/", 1)),
        None => format!(
            "https://www.deezer.com/search/{}",
            url_encode(&format!("{} {}", album.artist.name, album.title))
        ),
    }
}

pub fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `m:ss`
pub fn format_secs(secs: f64) -> String {
    let secs = secs.max(0.0) as u64;
    format!("{}:{:02}", secs / 60, secs % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn album() -> Album {
        let track = |title: &str, duration| Track {
            title: title.to_owned(),
            duration,
            ..Track::default()
        };
        Album {
            info: AlbumSummary {
                id: 1,
                title: "Test".to_owned(),
                artist: Artist {
                    name: "Someone".to_owned(),
                },
                cover_medium: String::new(),
                nb_tracks: 3,
                ..AlbumSummary::default()
            },
            tracks: vec![track("a", 100), track("b", 200), track("c", 50)],
        }
    }

    #[test]
    fn track_lookup() {
        let a = album();
        assert!((a.duration_secs() - 350.0).abs() < 1e-9, "total duration");
        assert_eq!(a.track_at(0.0).map(|t| t.0), Some(0), "first track");
        assert_eq!(a.track_at(150.0), Some((1, 50.0)), "middle of 2nd track");
        assert_eq!(a.track_at(350.0), None, "album finished");
        assert!(
            (a.track_start(2) - 300.0).abs() < 1e-9,
            "start of 3rd track"
        );
    }

    fn album_of(minutes: &[u32]) -> Album {
        let mut a = album();
        a.tracks = minutes
            .iter()
            .map(|&m| Track {
                duration: m * 60,
                ..Track::default()
            })
            .collect();
        a
    }

    #[test]
    fn splits_into_rounded_blocks() {
        let fifty = album_of(&[10; 5]);
        assert_eq!(fifty.split(25.0 * 60.0).len(), 2, "50 min / 25 = 2 blocks");
        let thirty_five = album_of(&[7; 5]);
        assert_eq!(
            thirty_five.split(25.0 * 60.0).len(),
            1,
            "35 / 25 rounds to 1"
        );
        assert_eq!(
            thirty_five.split(25.0 * 60.0),
            vec![(0.0, 35.0 * 60.0)],
            "a single block is the whole album"
        );
    }

    #[test]
    fn cuts_at_the_end_of_a_song() {
        // Ideal cut at 25 min; songs end at 20 and 28 min -> cut at 28.
        let a = album_of(&[20, 8, 22]);
        assert_eq!(
            a.split(25.0 * 60.0),
            vec![(0.0, 28.0 * 60.0), (28.0 * 60.0, 50.0 * 60.0)],
            "snapped to the nearest song end"
        );
        // One long song: no song end nearby, so cut in the middle.
        let one = album_of(&[50]);
        assert_eq!(one.split(25.0 * 60.0)[0].1, 25.0 * 60.0, "mid-song cut");
    }

    #[test]
    fn tolerates_nulls_and_odd_items() {
        let body = br#"{"data": [
            {"id": 1, "title": "Rubber Soul", "artist": {"name": "The Beatles"},
             "cover_medium": null, "cover_small": null, "nb_tracks": 14},
            {"title": "no id: skipped"},
            {"id": 2, "title": null, "artist": null}
        ]}"#;
        let albums: Vec<AlbumSummary> = parse_list(body).expect("parses");
        assert_eq!(albums.len(), 2, "the item without an id is skipped");
        assert_eq!(albums[0].cover_medium, "", "null cover is empty");
        assert_eq!(albums[1].artist.name, "", "null artist is empty");

        let error = parse_list::<Track>(br#"{"error": {"message": "Quota limit exceeded"}}"#);
        assert_eq!(
            error.err().as_deref(),
            Some("Quota limit exceeded"),
            "API error"
        );
    }

    #[test]
    fn saved_albums_load_again() {
        // The app state is saved as RON: an album must survive a save and load.
        let saved = ron::to_string(&album()).expect("serializes");
        let loaded: Album = ron::from_str(&saved).expect("loads the saved album");
        assert_eq!(loaded.info.title, "Test", "title");
        assert_eq!(loaded.info.artist.name, "Someone", "artist");
        assert_eq!(loaded.tracks.len(), 3, "tracks");
        assert_eq!(loaded.tracks[1].duration, 200, "durations");
    }

    #[test]
    fn states_saved_before_playlists_load() {
        // An album as version 0.4.0 saved it.
        let old = r#"(info:(id:302127,title:"Discovery",artist:(name:"Daft Punk"),cover_medium:"",cover_small:"",nb_tracks:2),tracks:[(title:"One More Time",duration:320),(title:"Aerodynamic",duration:212)])"#;
        let album: Album = ron::from_str(old).expect("loads");
        assert_eq!(album.info.kind, Kind::Album, "an album");
        assert_eq!(album.info.uri(), "deezer:album:302127", "from Deezer");
        assert_eq!(album.tracks[1].duration, 212, "tracks");
    }

    #[test]
    fn reads_links() {
        assert_eq!(
            parse_link("https://www.deezer.com/en/album/302127"),
            Some(Link::Deezer(Kind::Album, 302_127))
        );
        assert_eq!(
            parse_link("deezer.com/playlist/3155776842?utm_source=x"),
            Some(Link::Deezer(Kind::Playlist, 3_155_776_842))
        );
        assert_eq!(
            parse_link("https://open.spotify.com/intl-es/playlist/37i9dQZF1DXcBWIGoYBM5M?si=abc"),
            Some(Link::Spotify(
                "spotify:playlist:37i9dQZF1DXcBWIGoYBM5M".to_owned()
            ))
        );
        assert_eq!(
            parse_link("spotify:album:2noRn2Aes5aoNVsU6iWThc"),
            Some(Link::Spotify(
                "spotify:album:2noRn2Aes5aoNVsU6iWThc".to_owned()
            ))
        );
        assert_eq!(
            parse_link("https://tidal.com/browse/playlist/0a1b2c3d-4e5f-6789-abcd-ef0123456789?u"),
            Some(Link::Tidal(
                "tidal:playlist:0a1b2c3d-4e5f-6789-abcd-ef0123456789".to_owned()
            ))
        );
        assert_eq!(
            parse_link("https://listen.tidal.com/album/77646169"),
            Some(Link::Tidal("tidal:album:77646169".to_owned()))
        );
        assert_eq!(
            parse_link("tidal://album/77646169"),
            Some(Link::Tidal("tidal:album:77646169".to_owned()))
        );
        assert_eq!(parse_link("daft punk"), None, "a search");
        assert_eq!(
            parse_link("https://example.com/album/1"),
            None,
            "another site"
        );
    }

    #[test]
    fn reads_deezer_playlists() {
        let body = br#"{"data": [{"id": 9, "title": "Focus", "picture_medium": "m",
            "picture_small": "s", "nb_tracks": 40, "user": {"name": "Deezer"}}]}"#;
        let list: Vec<DeezerPlaylist> = parse_list(body).expect("parses");
        let p = AlbumSummary::from(list.into_iter().next().expect("one"));
        assert_eq!(p.kind, Kind::Playlist);
        assert_eq!(p.uri(), "deezer:playlist:9");
        assert_eq!(p.artist.name, "Deezer", "the creator stands for the artist");
    }

    #[test]
    fn encodes_queries() {
        assert_eq!(
            url_encode("daft punk & co"),
            "daft%20punk%20%26%20co",
            "encoding"
        );
    }
}
