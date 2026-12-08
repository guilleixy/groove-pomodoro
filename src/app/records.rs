//! Getting a record to groove with, from anywhere: a search, a pasted link, the user's Spotify
//! or TIDAL library, or whatever the player is playing. And, with Spotify connected, finding the
//! record on Spotify so the player can be told to play it.

use super::{GrooveApp, Page};
use crate::music::{self, Album, AlbumSummary, Link, Pending, Track, simplify};
use crate::player::Playing;
#[cfg(not(target_arch = "wasm32"))]
use crate::spotify::{self, Spotify};
#[cfg(not(target_arch = "wasm32"))]
use crate::tidal::{self, Tidal};

/// Spotify is asked for each song of a playlist from elsewhere: not for huge ones.
#[cfg(not(target_arch = "wasm32"))]
const MAX_SONGS_TO_FIND: usize = 150;

/// The record on Spotify: the album or playlist to play it as, and each song's URI.
type Found = (Option<String>, Vec<Option<String>>);

/// Requests about records, in flight.
#[derive(Default)]
pub(super) struct Records {
    /// Playlists found by the current search (albums are in `GrooveApp::results`).
    pub playlists: Vec<AlbumSummary>,
    pub playlist_search: Option<Pending<Vec<AlbumSummary>>>,
    /// A pasted Deezer link, before its tracks load.
    link: Option<Pending<AlbumSummary>>,
    /// A Deezer record whose tracks are loading.
    deezer: Option<(AlbumSummary, Pending<Vec<Track>>)>,
    /// A Spotify record loading, with its tracks.
    #[cfg(not(target_arch = "wasm32"))]
    spotify: Option<Pending<(AlbumSummary, Vec<Track>)>>,
    /// A TIDAL record loading, with its tracks.
    #[cfg(not(target_arch = "wasm32"))]
    tidal: Option<Pending<(AlbumSummary, Vec<Track>)>>,
    /// Searching for the album that's playing.
    finding_playing: Option<Pending<Vec<AlbumSummary>>>,
    /// What the player was doing when the user asked to groove with it: the timer picks
    /// up from there once the record loads.
    adopt: Option<Playing>,
    /// Finding the loaded record (by its URI) on Spotify.
    found: Option<(String, Pending<Found>)>,

    #[cfg(not(target_arch = "wasm32"))]
    pub account: Option<Spotify>,
    #[cfg(not(target_arch = "wasm32"))]
    pub login: Option<Pending<Spotify>>,
    /// Whether the player sync has been given the current account.
    #[cfg(not(target_arch = "wasm32"))]
    account_sent: bool,
    /// The user's Spotify playlists and saved albums.
    pub library: Option<Vec<AlbumSummary>>,
    pub library_request: Option<Pending<Vec<AlbumSummary>>>,

    #[cfg(not(target_arch = "wasm32"))]
    pub tidal_account: Option<Tidal>,
    #[cfg(not(target_arch = "wasm32"))]
    pub tidal_login: Option<Pending<Tidal>>,
    /// The user's TIDAL playlists and saved albums.
    pub tidal_library: Option<Vec<AlbumSummary>>,
    pub tidal_library_request: Option<Pending<Vec<AlbumSummary>>>,
}

impl Records {
    pub fn busy(&self) -> bool {
        let spotify = {
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.spotify.is_some() || self.tidal.is_some()
            }
            #[cfg(target_arch = "wasm32")]
            {
                false
            }
        };
        spotify || self.link.is_some() || self.deezer.is_some() || self.finding_playing.is_some()
    }
}

impl GrooveApp {
    /// Load `info`'s tracks and make it the record.
    pub(super) fn pick(&mut self, ctx: &egui::Context, info: AlbumSummary) {
        self.error = None;
        if info.uri.starts_with("spotify:") {
            #[cfg(not(target_arch = "wasm32"))]
            self.load_spotify(ctx, info.uri);
            return;
        }
        if info.uri.starts_with("tidal:") {
            #[cfg(not(target_arch = "wasm32"))]
            self.load_tidal(ctx, info.uri);
            return;
        }
        let pending = music::deezer_tracks(ctx, &info);
        self.records.deezer = Some((info, pending));
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn load_spotify(&mut self, ctx: &egui::Context, uri: String) {
        let Some(account) = self.records.account.clone() else {
            self.error = Some(self.prefs.lang.texts().spotify_hint.to_owned());
            return;
        };
        self.records.spotify = Some(spotify::spawn(ctx, move || account.record(&uri)));
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn load_tidal(&mut self, ctx: &egui::Context, uri: String) {
        let Some(account) = self.records.tidal_account.clone() else {
            self.error = Some(self.prefs.lang.texts().tidal_needed.to_owned());
            return;
        };
        self.records.tidal = Some(spotify::spawn(ctx, move || account.record(&uri)));
    }

    /// Open what a pasted link points to.
    #[cfg_attr(
        target_arch = "wasm32",
        expect(
            clippy::needless_pass_by_value,
            reason = "Spotify links need the desktop app"
        )
    )]
    pub(super) fn open_link(&mut self, ctx: &egui::Context, link: Link) {
        self.error = None;
        match link {
            Link::Deezer(kind, id) => self.records.link = Some(music::deezer_record(ctx, kind, id)),
            #[cfg(not(target_arch = "wasm32"))]
            Link::Spotify(uri) => self.load_spotify(ctx, uri),
            #[cfg(target_arch = "wasm32")]
            Link::Spotify(_) => {
                self.error = Some(self.prefs.lang.texts().spotify_hint.to_owned());
            }
            #[cfg(not(target_arch = "wasm32"))]
            Link::Tidal(uri) => self.load_tidal(ctx, uri),
            #[cfg(target_arch = "wasm32")]
            Link::Tidal(_) => {
                self.error = Some(self.prefs.lang.texts().tidal_needed.to_owned());
            }
        }
    }

    /// Make whatever the player is playing the record, picking up where it is.
    pub(super) fn groove_playing(&mut self, ctx: &egui::Context) {
        let Some(playing) = self.playing.clone() else {
            return;
        };
        self.error = None;
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(context) = playing
            .context_uri
            .clone()
            .filter(|uri| uri.starts_with("spotify:album:") || uri.starts_with("spotify:playlist:"))
        {
            if self.records.account.is_some() {
                self.load_spotify(ctx, context);
                self.records.adopt = Some(playing);
                return;
            }
        }
        let query = format!("{} {}", playing.artist, playing.album);
        self.records.finding_playing = Some(music::search_albums(ctx, query.trim()));
        self.records.adopt = Some(playing);
    }

    /// Ask Spotify and TIDAL for the user's playlists and saved albums.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn load_library(&mut self, ctx: &egui::Context) {
        if let Some(account) = self.records.account.clone() {
            self.records.library_request = Some(spotify::spawn(ctx, move || account.library()));
        }
        self.load_tidal_library(ctx);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn load_tidal_library(&mut self, ctx: &egui::Context) {
        if let Some(account) = self.records.tidal_account.clone() {
            self.records.tidal_library_request =
                Some(spotify::spawn(ctx, move || account.library()));
        }
    }

    /// Check on every request about records.
    pub(super) fn poll_records(&mut self, ctx: &egui::Context) {
        let t = self.prefs.lang.texts();
        let failed = |err: String| Some(format!("{} ({err})", t.connection_error));

        if let Some(result) = self
            .records
            .playlist_search
            .as_ref()
            .and_then(Pending::poll)
        {
            self.records.playlist_search = None;
            self.records.playlists = result.unwrap_or_default();
        }
        if let Some(result) = self.records.link.as_ref().and_then(Pending::poll) {
            self.records.link = None;
            match result {
                Ok(info) => self.pick(ctx, info),
                Err(err) => self.error = failed(err),
            }
        }
        if let Some((info, pending)) = &self.records.deezer {
            if let Some(result) = pending.poll() {
                let info = info.clone();
                self.records.deezer = None;
                match result {
                    Ok(tracks) => self.set_record(ctx, info, tracks),
                    Err(err) => self.error = failed(err),
                }
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(result) = self.records.spotify.as_ref().and_then(Pending::poll) {
            self.records.spotify = None;
            match result {
                Ok((info, tracks)) => self.set_record(ctx, info, tracks),
                Err(err) => {
                    self.records.adopt = None;
                    self.error = failed(err);
                }
            }
        }
        if let Some(result) = self
            .records
            .finding_playing
            .as_ref()
            .and_then(Pending::poll)
        {
            self.records.finding_playing = None;
            let wanted = self
                .records
                .adopt
                .as_ref()
                .map(|p| simplify(&p.album))
                .unwrap_or_default();
            let found = result.ok().and_then(|albums| {
                albums.into_iter().find(|a| {
                    let title = simplify(&a.title);
                    !wanted.is_empty() && (title == wanted || title.contains(&wanted))
                })
            });
            if let Some(info) = found {
                self.pick(ctx, info);
            } else {
                self.records.adopt = None;
                self.error = Some(t.not_found_playing.to_owned());
            }
        }
        if let Some(result) = self
            .records
            .library_request
            .as_ref()
            .and_then(Pending::poll)
        {
            self.records.library_request = None;
            match result {
                Ok(records) => self.records.library = Some(records),
                Err(err) => self.error = failed(err),
            }
        }
        self.poll_found();
        #[cfg(not(target_arch = "wasm32"))]
        self.poll_account(ctx);
        #[cfg(not(target_arch = "wasm32"))]
        self.poll_tidal_account(ctx);
    }

    /// Make `info` with `tracks` the record, and go back to the timer.
    fn set_record(&mut self, ctx: &egui::Context, info: AlbumSummary, tracks: Vec<Track>) {
        let t = self.prefs.lang.texts();
        if tracks.is_empty() {
            self.records.adopt = None;
            self.error = Some(t.empty_album.to_owned());
            return;
        }
        let album = Album { info, tracks };
        // Split now (as the frame loop would), so the timer can be moved within it.
        let blocks = album.split(f64::from(self.pomodoro.settings.work_minutes.max(1)) * 60.0);
        self.pomodoro.set_album_blocks(Some(blocks));
        if let Some(playing) = self.records.adopt.take() {
            adopt(&mut self.pomodoro, &album, &playing);
        }
        self.album = Some(album);
        self.error = None;
        self.page = Page::Timer;
        #[cfg(not(target_arch = "wasm32"))]
        self.find_on_spotify(ctx);
        #[cfg(target_arch = "wasm32")]
        let _: &egui::Context = ctx;
    }

    /// With Spotify connected, find the record there, so the player can be told to play it.
    #[cfg(not(target_arch = "wasm32"))]
    fn find_on_spotify(&mut self, ctx: &egui::Context) {
        let Some(album) = &self.album else {
            return;
        };
        let known =
            album.info.spotify.is_some() || album.tracks.iter().all(|t| t.spotify.is_some());
        if known {
            return;
        }
        if let Some(account) = self.records.account.clone() {
            let (info, tracks) = (album.info.clone(), album.tracks.clone());
            let job = move || -> Result<Found, spotify::Error> {
                match info.kind {
                    music::Kind::Album => Ok(account
                        .find_album(&info.title, &info.artist.name, &tracks)?
                        .map(|(uri, songs)| (Some(uri), songs))
                        .unwrap_or_default()),
                    music::Kind::Playlist if tracks.len() <= MAX_SONGS_TO_FIND => {
                        Ok((None, account.find_tracks(&tracks)?))
                    }
                    music::Kind::Playlist => Ok((None, Vec::new())),
                }
            };
            self.records.found = Some((album.info.uri(), spotify::spawn(ctx, job)));
        }
    }

    fn poll_found(&mut self) {
        let Some((uri, pending)) = &self.records.found else {
            return;
        };
        let Some(result) = pending.poll() else {
            return;
        };
        let uri = uri.clone();
        self.records.found = None;
        let (Ok((context, songs)), Some(album)) = (result, self.album.as_mut()) else {
            return;
        };
        // The user may have picked another record meanwhile.
        if album.info.uri() != uri {
            return;
        }
        if context.is_some() {
            album.info.spotify = context;
        }
        for (track, song) in album.tracks.iter_mut().zip(songs) {
            if track.spotify.is_none() {
                track.spotify = song;
            }
        }
    }

    /// Start logging in to Spotify in the browser.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn connect_spotify(&mut self, ctx: &egui::Context) {
        if let Some(client_id) = spotify::client_id() {
            self.records.login = Some(spotify::login(ctx, client_id));
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn disconnect_spotify(&mut self) {
        self.records.account = None;
        self.records.login = None;
        self.records.library = None;
        self.records.account_sent = false;
        self.prefs.spotify = spotify::Tokens::default();
    }

    /// The login in progress, the account kept from the last run, and handing the account
    /// to the player sync; and keeping the tokens (Spotify renews them) to save them.
    #[cfg(not(target_arch = "wasm32"))]
    fn poll_account(&mut self, ctx: &egui::Context) {
        if let Some(result) = self.records.login.as_ref().and_then(Pending::poll) {
            self.records.login = None;
            match result {
                Ok(account) => {
                    self.records.account = Some(account);
                    self.records.account_sent = false;
                    self.load_library(ctx);
                    self.find_on_spotify(ctx);
                }
                Err(err) => self.error = Some(err),
            }
        }
        if self.records.account.is_none() && self.records.login.is_none() {
            self.records.account = Spotify::from_tokens(self.prefs.spotify.clone());
            self.records.account_sent = false;
        }
        if let Some(account) = &self.records.account {
            let tokens = account.tokens();
            if tokens != self.prefs.spotify {
                self.prefs.spotify = tokens;
            }
        }
        if !self.records.account_sent {
            if let Some(link) = &self.player {
                link.set_spotify(self.records.account.clone());
                self.records.account_sent = true;
            }
        }
    }
}

impl GrooveApp {
    /// Start logging in to TIDAL in the browser.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn connect_tidal(&mut self, ctx: &egui::Context) {
        if let Some(client_id) = tidal::client_id() {
            self.records.tidal_login = Some(tidal::login(ctx, client_id));
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn disconnect_tidal(&mut self) {
        self.records.tidal_account = None;
        self.records.tidal_login = None;
        self.records.tidal_library = None;
        self.prefs.tidal = tidal::Tokens::default();
    }

    /// TIDAL records and the library loading, the login in progress and the account kept
    /// from the last run; and keeping the tokens (TIDAL renews them) to save them.
    #[cfg(not(target_arch = "wasm32"))]
    fn poll_tidal_account(&mut self, ctx: &egui::Context) {
        let t = self.prefs.lang.texts();
        // A login TIDAL no longer takes: connect again from the settings.
        let logged_out = |err: &str| err == tidal::Error::LoggedOut.to_string();
        if let Some(result) = self.records.tidal.as_ref().and_then(Pending::poll) {
            self.records.tidal = None;
            match result {
                Ok((info, tracks)) => self.set_record(ctx, info, tracks),
                Err(err) => {
                    if logged_out(&err) {
                        self.disconnect_tidal();
                    }
                    self.error = Some(format!("{} (TIDAL: {err})", t.connection_error));
                }
            }
        }
        if let Some(result) = self
            .records
            .tidal_library_request
            .as_ref()
            .and_then(Pending::poll)
        {
            self.records.tidal_library_request = None;
            match result {
                Ok(records) => self.records.tidal_library = Some(records),
                Err(err) => {
                    if logged_out(&err) {
                        self.disconnect_tidal();
                    }
                    self.error = Some(format!("{} (TIDAL: {err})", t.connection_error));
                }
            }
        }
        if let Some(result) = self.records.tidal_login.as_ref().and_then(Pending::poll) {
            self.records.tidal_login = None;
            match result {
                Ok(account) => {
                    self.records.tidal_account = Some(account);
                    self.load_tidal_library(ctx);
                }
                Err(err) => self.error = Some(err),
            }
        }
        if self.records.tidal_account.is_none() && self.records.tidal_login.is_none() {
            self.records.tidal_account = Tidal::from_tokens(self.prefs.tidal.clone());
        }
        if let Some(account) = &self.records.tidal_account {
            let tokens = account.tokens();
            if tokens != self.prefs.tidal {
                self.prefs.tidal = tokens;
            }
        }
    }
}

/// Move the timer to where `playing` is in `album`, and run it if the music is playing.
fn adopt(pomo: &mut crate::pomodoro::Pomodoro, album: &Album, playing: &Playing) {
    let by_uri = playing.track_uri.as_ref().and_then(|uri| {
        album
            .tracks
            .iter()
            .position(|t| t.spotify.as_ref() == Some(uri))
    });
    let title = simplify(&playing.title);
    let index = by_uri.or_else(|| {
        album
            .tracks
            .iter()
            .position(|t| simplify(&t.title) == title)
    });
    if let Some(i) = index {
        pomo.seek_album(album.track_start(i) + playing.position.unwrap_or(0.0));
    }
    if playing.playing && !pomo.is_running() {
        pomo.toggle();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pomodoro::Pomodoro;

    #[test]
    fn grooving_with_what_plays_picks_up_where_it_is() {
        let tracks = ["Intro", "Song", "Outro"]
            .iter()
            .map(|title| Track {
                title: (*title).to_owned(),
                duration: 100,
                ..Track::default()
            })
            .collect();
        let album = Album {
            info: AlbumSummary::default(),
            tracks,
        };
        let mut pomo = Pomodoro::default();
        pomo.set_album_blocks(Some(album.split(1500.0)));
        let playing = Playing {
            title: "Song (Live)".to_owned(),
            playing: true,
            position: Some(42.0),
            ..Playing::default()
        };
        adopt(&mut pomo, &album, &playing);
        assert_eq!(pomo.album_position(), Some(142.0), "second song, 42 s in");
        assert!(pomo.is_running(), "the music plays, so the timer runs");
    }
}
