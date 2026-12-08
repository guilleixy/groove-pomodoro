//! The public Deezer API (no key needed): searching albums, and reading albums and public
//! playlists with their songs.

use std::sync::mpsc::channel;

use super::http::get;
use super::task::Pending;
use crate::domain::links::url_encode;
use crate::domain::record::{AlbumSummary, Artist, Kind, Track, null_as_default};

const API: &str = "https://api.deezer.com";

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

/// The tracks of a Deezer record (its `uri` says whether it's an album or a playlist).
pub fn tracks(ctx: &egui::Context, info: &AlbumSummary) -> Pending<Vec<Track>> {
    match info.kind {
        Kind::Album => fetch_list(ctx, &format!("{API}/album/{}/tracks?limit=500", info.id)),
        Kind::Playlist => fetch_list(
            ctx,
            &format!("{API}/playlist/{}/tracks?limit=1000", info.id),
        ),
    }
}

/// A Deezer album or public playlist by its id, as a pasted link names it.
pub fn record(ctx: &egui::Context, kind: Kind, id: u64) -> Pending<AlbumSummary> {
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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn reads_deezer_playlists() {
        let body = br#"{"data": [{"id": 9, "title": "Focus", "picture_medium": "m",
            "picture_small": "s", "nb_tracks": 40, "user": {"name": "Deezer"}}]}"#;
        let list: Vec<DeezerPlaylist> = parse_list(body).expect("parses");
        let p = AlbumSummary::from(list.into_iter().next().expect("one"));
        assert_eq!(p.kind, Kind::Playlist);
        assert_eq!(p.uri(), "deezer:playlist:9");
        assert_eq!(p.artist.name, "Deezer", "the creator stands for the artist");
    }
}
