//! Records (albums and playlists) and their songs, wherever they come from, and how an album
//! is split into focus blocks.

use serde::{Deserialize, Deserializer};

/// Deezer sometimes sends `null` instead of a value (e.g. albums without a cover):
/// read it as the default (empty string, 0).
///
/// A plain value must keep working too: the saved app state (RON) stores these fields as
/// plain values, and RON doesn't read a plain value as an `Option`.
pub(crate) fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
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

/// A number standing for `uri`, for records that have no Deezer id.
#[cfg(not(target_arch = "wasm32"))]
pub fn id_of(uri: &str) -> u64 {
    // FNV-1a: stable between runs, unlike the standard library's hasher.
    uri.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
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
}
