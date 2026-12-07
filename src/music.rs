//! Album search and track lists, using the public Deezer API (no key needed).

use std::sync::mpsc::{Receiver, TryRecvError, channel};

const API: &str = "https://api.deezer.com";

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub struct Artist {
    pub name: String,
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub struct AlbumSummary {
    pub id: u64,
    pub title: String,
    pub artist: Artist,
    #[serde(default)]
    pub cover_medium: String,
    #[serde(default)]
    pub cover_small: String,
    #[serde(default)]
    pub nb_tracks: u32,
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub struct Track {
    pub title: String,
    /// Seconds.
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
pub struct Pending<T>(Receiver<Result<T, String>>);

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
struct Page<T> {
    #[serde(default = "Vec::new")]
    data: Vec<T>,
    error: Option<ApiError>,
}

fn fetch_list<T>(ctx: &egui::Context, url: String) -> Pending<Vec<T>>
where
    T: serde::de::DeserializeOwned + Send + 'static,
{
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    ehttp::fetch(ehttp::Request::get(url), move |response| {
        let result = response.and_then(|r| {
            if !r.ok {
                return Err(format!("HTTP {} {}", r.status, r.status_text));
            }
            let page: Page<T> = serde_json::from_slice(&r.bytes).map_err(|e| e.to_string())?;
            match page.error {
                Some(err) => Err(err.message),
                None => Ok(page.data),
            }
        });
        tx.send(result).ok();
        ctx.request_repaint();
    });
    Pending(rx)
}

pub fn search_albums(ctx: &egui::Context, query: &str) -> Pending<Vec<AlbumSummary>> {
    fetch_list(
        ctx,
        format!("{API}/search/album?q={}&limit=25", url_encode(query)),
    )
}

pub fn album_tracks(ctx: &egui::Context, album_id: u64) -> Pending<Vec<Track>> {
    fetch_list(ctx, format!("{API}/album/{album_id}/tracks?limit=500"))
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
    fn encodes_queries() {
        assert_eq!(
            url_encode("daft punk & co"),
            "daft%20punk%20%26%20co",
            "encoding"
        );
    }
}
