//! The music services the user can connect an account of (Spotify, TIDAL), all alike: the
//! UI lists them in [`Service::ALL`] and talks to each through the [`Account`] port.

use std::sync::Arc;

use super::task::{Pending, spawn};
use crate::domain::playback::Remote;
use crate::domain::record::{Album, AlbumSummary, Track};

/// A music service with accounts. Adding one: a variant here, its module implementing
/// [`Account`], and its arms in the `match`es below.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Deserialize, serde::Serialize,
)]
pub enum Service {
    Spotify,
    Tidal,
}

impl Service {
    pub const ALL: [Self; 2] = [Self::Spotify, Self::Tidal];

    pub fn name(self) -> &'static str {
        match self {
            Self::Spotify => "Spotify",
            Self::Tidal => "TIDAL",
        }
    }

    /// The service a record's URI (`spotify:album:…`, `tidal:playlist:…`) belongs to.
    pub fn of_uri(uri: &str) -> Option<Self> {
        let scheme = uri.split(':').next()?;
        Self::ALL.into_iter().find(|s| s.scheme() == scheme)
    }

    fn scheme(self) -> &'static str {
        match self {
            Self::Spotify => "spotify",
            Self::Tidal => "tidal",
        }
    }
}

/// Logging in. The client id the app logs in with is built in (see `build.rs`): without one,
/// the service can't be connected.
#[cfg(not(target_arch = "wasm32"))]
impl Service {
    pub fn client_id(self) -> Option<&'static str> {
        match self {
            Self::Spotify => super::spotify::client_id(),
            Self::Tidal => super::tidal::client_id(),
        }
    }

    /// Opens the service's login page in the browser and waits for the user to come back.
    pub fn login(
        self,
        ctx: &egui::Context,
        client_id: &'static str,
    ) -> Pending<Arc<dyn Account>, Failure> {
        let ctx_in = ctx.clone();
        spawn(ctx, move || -> Result<Arc<dyn Account>, Failure> {
            Ok(match self {
                Self::Spotify => Arc::new(super::spotify::login(&ctx_in, client_id)?),
                Self::Tidal => Arc::new(super::tidal::login(&ctx_in, client_id)?),
            })
        })
    }

    /// The account logged in before with `tokens`, if they're still there.
    pub fn account(self, tokens: Tokens) -> Option<Arc<dyn Account>> {
        match self {
            Self::Spotify => super::spotify::Spotify::from_tokens(tokens)
                .map(|a| Arc::new(a) as Arc<dyn Account>),
            Self::Tidal => {
                super::tidal::Tidal::from_tokens(tokens).map(|a| Arc::new(a) as Arc<dyn Account>)
            }
        }
    }
}

/// The web can't log in to any service: logging in goes through a local address.
#[cfg(target_arch = "wasm32")]
#[expect(clippy::unused_self, reason = "same API as in the desktop app")]
impl Service {
    pub fn client_id(self) -> Option<&'static str> {
        None
    }

    pub fn login(
        self,
        ctx: &egui::Context,
        _client_id: &'static str,
    ) -> Pending<Arc<dyn Account>, Failure> {
        spawn(ctx, || {
            Err(Failure::Other("needs the desktop app".to_owned()))
        })
    }

    pub fn account(self, _tokens: Tokens) -> Option<Arc<dyn Account>> {
        None
    }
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
    /// The account's country, for services whose catalog depends on it (TIDAL).
    pub country: String,
}

/// What went wrong with a call to a service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The login is no longer valid: the user has to connect again.
    LoggedOut,
    Other(String),
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self::Other(message)
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::LoggedOut => write!(f, "logged out"),
            Self::Other(message) => write!(f, "{message}"),
        }
    }
}

/// A record found in a service, to play it there: the album or playlist to play it as (if
/// the service has it whole), and each song's URI (`None` for songs it doesn't have).
pub type Found = (Option<String>, Vec<Option<String>>);

/// A logged-in account. Its calls block: run them off the UI thread.
pub trait Account: Send + Sync {
    fn service(&self) -> Service;

    /// The tokens to keep for the next run (the service renews them).
    fn tokens(&self) -> Tokens;

    /// The user's playlists and saved albums.
    fn library(&self) -> Result<Vec<AlbumSummary>, Failure>;

    /// An album or playlist of this service, by its URI, with its songs.
    fn record(&self, uri: &str) -> Result<(AlbumSummary, Vec<Track>), Failure>;

    /// A player that plays this service's records on the user's devices, if it has one.
    fn remote(&self) -> Option<Box<dyn Remote>> {
        None
    }

    /// `album` (from anywhere) in this service, to play it through [`Self::remote`].
    fn find(&self, _album: &Album) -> Result<Option<Found>, Failure> {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::Service;

    #[test]
    fn records_belong_to_their_service() {
        assert_eq!(Service::of_uri("spotify:album:1"), Some(Service::Spotify));
        assert_eq!(Service::of_uri("tidal:playlist:0a-1"), Some(Service::Tidal));
        assert_eq!(Service::of_uri("deezer:album:302127"), None, "no account");
        assert_eq!(Service::of_uri("spotifyish:album:1"), None);
    }
}
