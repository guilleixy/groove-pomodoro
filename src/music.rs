//! Album search and track lists, using the public Deezer API (no key needed).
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

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub struct AlbumSummary {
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
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub struct Track {
    #[serde(default, deserialize_with = "null_as_default")]
    pub title: String,
    /// Seconds.
    #[serde(default, deserialize_with = "null_as_default")]
    pub duration: u32,
}

/// An album with its full track list.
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
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    get(url, move |body| {
        tx.send(body.and_then(|b| parse_list(&b))).ok();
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

pub fn search_albums(ctx: &egui::Context, query: &str) -> Pending<Vec<AlbumSummary>> {
    fetch_list(
        ctx,
        &format!("{API}/search/album?q={}&limit=25", url_encode(query)),
    )
}

pub fn album_tracks(ctx: &egui::Context, album_id: u64) -> Pending<Vec<Track>> {
    fetch_list(ctx, &format!("{API}/album/{album_id}/tracks?limit=500"))
}

/// Where to play `album` in each music service: its search page (the album itself on Deezer,
/// where it comes from).
pub fn service_links(album: &AlbumSummary) -> [(&'static str, String); 5] {
    let q = url_encode(&format!("{} {}", album.artist.name, album.title));
    [
        ("Spotify", format!("https://open.spotify.com/search/{q}")),
        (
            "Apple Music",
            format!("https://music.apple.com/search?term={q}"),
        ),
        ("TIDAL", format!("https://listen.tidal.com/search?q={q}")),
        (
            "YouTube Music",
            format!("https://music.youtube.com/search?q={q}"),
        ),
        (
            "Deezer",
            format!("https://www.deezer.com/album/{}", album.id),
        ),
    ]
}

fn url_encode(s: &str) -> String {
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
        };
        Album {
            info: AlbumSummary {
                id: 1,
                title: "Test".to_owned(),
                artist: Artist {
                    name: "Someone".to_owned(),
                },
                cover_medium: String::new(),
                cover_small: String::new(),
                nb_tracks: 3,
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
                title: String::new(),
                duration: m * 60,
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
    fn encodes_queries() {
        assert_eq!(
            url_encode("daft punk & co"),
            "daft%20punk%20%26%20co",
            "encoding"
        );
    }
}
