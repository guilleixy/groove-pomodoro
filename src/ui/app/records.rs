//! Getting a record to groove with, from anywhere: a search, a pasted link, the user's
//! libraries in the connected services, or whatever the player is playing. And finding the
//! record in a service that can play it on the user's devices (Spotify).

use std::sync::Arc;

use super::{GrooveApp, Page};
use crate::domain::links::Link;
use crate::domain::playback::Playing;
use crate::domain::record::{Album, AlbumSummary, Track, simplify};
use crate::services::account::{Account, Failure, Found, Service};
use crate::services::deezer;
use crate::services::task::{Pending, spawn};

/// A record with its tracks.
type Loaded = (AlbumSummary, Vec<Track>);

/// A music service the user can connect, and its account if it is.
pub(super) struct Connection {
    pub service: Service,
    pub account: Option<Arc<dyn Account>>,
    pub login: Option<Pending<Arc<dyn Account>, Failure>>,
    /// The user's playlists and saved albums.
    pub library: Option<Vec<AlbumSummary>>,
    pub library_request: Option<Pending<Vec<AlbumSummary>, Failure>>,
    /// Whether the login kept from the last run was looked for.
    restored: bool,
}

impl Connection {
    fn new(service: Service) -> Self {
        Self {
            service,
            account: None,
            login: None,
            library: None,
            library_request: None,
            restored: false,
        }
    }
}

/// Requests about records, in flight, and the connected services.
pub(super) struct Records {
    /// A pasted Deezer link, before its tracks load.
    link: Option<Pending<AlbumSummary>>,
    /// A Deezer record whose tracks are loading.
    deezer: Option<(AlbumSummary, Pending<Vec<Track>>)>,
    /// A record of a connected service loading, with its tracks.
    loading: Option<(Service, Pending<Loaded, Failure>)>,
    /// Searching for the album that's playing.
    finding_playing: Option<Pending<Vec<AlbumSummary>>>,
    /// What the player was doing when the user asked to groove with it: the timer picks
    /// up from there once the record loads.
    adopt: Option<Playing>,
    /// Finding the loaded record (by its URI) in the service that plays it.
    found: Option<(String, Pending<Option<Found>, Failure>)>,
    /// One per service, in the order of [`Service::ALL`].
    pub connections: Vec<Connection>,
    /// Whether the player sync was handed a service's player (or none), and whose.
    remote_sent: bool,
    remote_service: Option<Service>,
}

impl Default for Records {
    fn default() -> Self {
        Self {
            link: None,
            deezer: None,
            loading: None,
            finding_playing: None,
            adopt: None,
            found: None,
            connections: Service::ALL.into_iter().map(Connection::new).collect(),
            remote_sent: false,
            remote_service: None,
        }
    }
}

impl Records {
    pub fn busy(&self) -> bool {
        self.link.is_some()
            || self.deezer.is_some()
            || self.loading.is_some()
            || self.finding_playing.is_some()
    }

    /// Whether any library is loading.
    pub fn loading_library(&self) -> bool {
        self.connections.iter().any(|c| c.library_request.is_some())
    }

    /// Whether any service is connected.
    pub fn connected(&self) -> bool {
        self.connections.iter().any(|c| c.account.is_some())
    }

    fn connection(&mut self, service: Service) -> Option<&mut Connection> {
        self.connections.iter_mut().find(|c| c.service == service)
    }

    fn account(&self, service: Service) -> Option<Arc<dyn Account>> {
        self.connections
            .iter()
            .find(|c| c.service == service)?
            .account
            .clone()
    }

    /// The connected account whose service can play records on the user's devices.
    fn player_account(&self) -> Option<Arc<dyn Account>> {
        self.connections
            .iter()
            .filter_map(|c| c.account.clone())
            .find(|a| a.remote().is_some())
    }
}

impl GrooveApp {
    /// Load `info`'s tracks and make it the record.
    pub(super) fn pick(&mut self, ctx: &egui::Context, info: AlbumSummary) {
        self.error = None;
        if let Some(service) = Service::of_uri(&info.uri) {
            self.load_from(ctx, service, info.uri);
            return;
        }
        let pending = deezer::tracks(ctx, &info);
        self.records.deezer = Some((info, pending));
    }

    /// Load the record `uri` of `service`, which has to be connected.
    fn load_from(&mut self, ctx: &egui::Context, service: Service, uri: String) {
        let Some(account) = self.records.account(service) else {
            self.records.adopt = None;
            self.error = Some(
                self.prefs
                    .lang
                    .texts()
                    .connect_needed
                    .replace("%s", service.name()),
            );
            return;
        };
        self.records.loading = Some((service, spawn(ctx, move || account.record(&uri))));
    }

    /// Open what a pasted link points to.
    pub(super) fn open_link(&mut self, ctx: &egui::Context, link: Link) {
        self.error = None;
        match link {
            Link::Deezer(kind, id) => self.records.link = Some(deezer::record(ctx, kind, id)),
            Link::Uri(uri) => {
                if let Some(service) = Service::of_uri(&uri) {
                    self.load_from(ctx, service, uri);
                }
            }
        }
    }

    /// Make whatever the player is playing the record, picking up where it is: the album or
    /// playlist it plays from if its service is connected, else the album found by name.
    pub(super) fn groove_playing(&mut self, ctx: &egui::Context) {
        let Some(playing) = self.player.playing.clone() else {
            return;
        };
        self.error = None;
        let context = playing.context_uri.clone().and_then(|uri| {
            let record = matches!(uri.split(':').nth(1), Some("album" | "playlist"));
            let service = Service::of_uri(&uri)?;
            (record && self.records.account(service).is_some()).then_some((service, uri))
        });
        if let Some((service, uri)) = context {
            self.load_from(ctx, service, uri);
        } else {
            let query = format!("{} {}", playing.artist, playing.album);
            self.records.finding_playing = Some(deezer::search_albums(ctx, query.trim()));
        }
        self.records.adopt = Some(playing);
    }

    /// Ask every connected service for the user's playlists and saved albums.
    pub(super) fn load_library(&mut self, ctx: &egui::Context) {
        for connection in &mut self.records.connections {
            if let Some(account) = connection.account.clone() {
                connection.library_request = Some(spawn(ctx, move || account.library()));
            }
        }
    }

    /// Check on every request about records.
    pub(super) fn poll_records(&mut self, ctx: &egui::Context) {
        let t = self.prefs.lang.texts();
        let failed = |err: &dyn std::fmt::Display| Some(format!("{} ({err})", t.connection_error));

        if let Some(result) = self.records.link.as_ref().and_then(Pending::poll) {
            self.records.link = None;
            match result {
                Ok(info) => self.pick(ctx, info),
                Err(err) => self.error = failed(&err),
            }
        }
        if let Some((info, pending)) = &self.records.deezer {
            if let Some(result) = pending.poll() {
                let info = info.clone();
                self.records.deezer = None;
                match result {
                    Ok(tracks) => self.set_record(ctx, info, tracks),
                    Err(err) => self.error = failed(&err),
                }
            }
        }
        if let Some((service, pending)) = &self.records.loading {
            if let Some(result) = pending.poll() {
                let service = *service;
                self.records.loading = None;
                match result {
                    Ok((info, tracks)) => self.set_record(ctx, info, tracks),
                    Err(err) => {
                        self.records.adopt = None;
                        self.failed_in(service, &err);
                    }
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
        let mut failures = Vec::new();
        for connection in &mut self.records.connections {
            if let Some(result) = connection.library_request.as_ref().and_then(Pending::poll) {
                connection.library_request = None;
                match result {
                    Ok(records) => connection.library = Some(records),
                    Err(err) => failures.push((connection.service, err)),
                }
            }
        }
        for (service, err) in failures {
            self.failed_in(service, &err);
        }
        self.poll_found();
        self.poll_accounts(ctx);
    }

    /// Show what went wrong with `service`; if it logged the user out, disconnect it.
    fn failed_in(&mut self, service: Service, err: &Failure) {
        if *err == Failure::LoggedOut {
            self.disconnect(service);
        }
        let t = self.prefs.lang.texts();
        self.error = Some(format!(
            "{} ({}: {err})",
            t.connection_error,
            service.name()
        ));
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
        self.find_to_play(ctx);
    }

    /// Find the record in the connected service that can play it on the user's devices.
    fn find_to_play(&mut self, ctx: &egui::Context) {
        let (Some(album), Some(account)) = (&self.album, self.records.player_account()) else {
            return;
        };
        let album_for_job = album.clone();
        let job = spawn(ctx, move || account.find(&album_for_job));
        self.records.found = Some((album.info.uri(), job));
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
        let (Ok(Some((context, songs))), Some(album)) = (result, self.album.as_mut()) else {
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

    /// Start logging in to `service` in the browser.
    pub(super) fn connect(&mut self, ctx: &egui::Context, service: Service) {
        if let (Some(client_id), Some(connection)) =
            (service.client_id(), self.records.connection(service))
        {
            connection.login = Some(service.login(ctx, client_id));
        }
    }

    pub(super) fn disconnect(&mut self, service: Service) {
        if let Some(connection) = self.records.connection(service) {
            *connection = Connection {
                restored: true,
                ..Connection::new(service)
            };
        }
        self.prefs.accounts.remove(&service);
    }

    /// The logins in progress and the ones kept from the last run; keeping the tokens (the
    /// services renew them) to save them; and handing the player sync the player of the
    /// service that has one.
    fn poll_accounts(&mut self, ctx: &egui::Context) {
        let mut logged_in = false;
        let mut failed = None;
        for connection in &mut self.records.connections {
            let service = connection.service;
            if let Some(result) = connection.login.as_ref().and_then(Pending::poll) {
                connection.login = None;
                match result {
                    Ok(account) => {
                        connection.account = Some(account);
                        logged_in = true;
                    }
                    Err(err) => failed = Some(err.to_string()),
                }
            }
            if !connection.restored && connection.login.is_none() {
                connection.restored = true;
                connection.account = self
                    .prefs
                    .accounts
                    .get(&service)
                    .and_then(|tokens| service.account(tokens.clone()));
            }
            if let Some(account) = &connection.account {
                let tokens = account.tokens();
                if self.prefs.accounts.get(&service) != Some(&tokens) {
                    self.prefs.accounts.insert(service, tokens);
                }
            }
        }
        if let Some(err) = failed {
            self.error = Some(err);
        }
        if logged_in {
            self.load_library(ctx);
            self.find_to_play(ctx);
        }

        let player = self.records.player_account();
        let service = player.as_ref().map(|a| a.service());
        if !self.records.remote_sent || self.records.remote_service != service {
            if let Some(link) = &self.player.link {
                link.set_remote(player.and_then(|a| a.remote()));
                self.records.remote_sent = true;
                self.records.remote_service = service;
            }
        }
    }
}

/// Move the timer to where `playing` is in `album`, and run it if the music is playing.
fn adopt(pomo: &mut crate::domain::pomodoro::Pomodoro, album: &Album, playing: &Playing) {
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
    use crate::domain::pomodoro::Pomodoro;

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
