//! Links to records: reading the ones the user pastes, and making the ones to open a record
//! in each music service.

use super::record::{AlbumSummary, Kind};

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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn encodes_queries() {
        assert_eq!(
            url_encode("daft punk & co"),
            "daft%20punk%20%26%20co",
            "encoding"
        );
    }
}
