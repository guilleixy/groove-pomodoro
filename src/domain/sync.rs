//! Keeps the timer and the music player in step, both ways.
//!
//! - **App → player.** Starting or pausing the focus timer plays or pauses the player, and
//!   breaks pause it. When the album moves somewhere else (a song clicked, a phase skipped or
//!   restarted), the player is taken to that song: directly if it's reached through an API
//!   (Spotify), else with next / previous, then to the second.
//! - **Player → app.** Playing or pausing in the player starts or pauses the focus timer, and
//!   when the player changes song or position within the album, the timer follows.
//!
//! During breaks the player is left alone: whatever plays then doesn't move the timer.
//! Whoever acted last wins. After sending a command we let the player catch up for a moment
//! before believing what it says again, so it doesn't undo what the user just did.

use super::playback::{Command, PlayAt, Playing};
use crate::domain::pomodoro::{Phase, Pomodoro};
use crate::domain::record::{Album, Kind, simplify};

/// Seconds the player gets to catch up with a command.
const QUIET: f64 = 2.0;
/// A change of album position bigger than this (in seconds) is a jump, not time passing.
const JUMP: f64 = 2.0;
/// The timer follows the player when they're further apart than this (in seconds). Songs can
/// last a couple of seconds more or less in the player than in Deezer.
const DRIFT: f64 = 4.0;
/// How long to wait for a next / previous to change the song before pressing again.
const STEP_WAIT: f64 = 2.0;
/// The most next / previous presses to reach one song.
const MAX_PRESSES: u32 = 40;

#[derive(Default)]
pub struct Sync {
    /// The app as it was after the last update.
    last_app: Option<AppView>,
    /// The player as it was in the last update: which one, playing, song.
    last_player: Option<(String, bool, String)>,
    /// Don't believe the player before this time.
    quiet_until: f64,
    /// Taking the player to a song of the album.
    nav: Option<Nav>,
    /// The album the state above is about.
    album_id: Option<u64>,
}

/// What the player should be doing, according to the app.
#[derive(Clone, Copy)]
struct AppView {
    playing: bool,
    /// Seconds into the album, if there's one.
    position: Option<f64>,
    time: f64,
}

impl AppView {
    fn of(pomo: &Pomodoro, album: Option<&Album>, time: f64) -> Self {
        let position = pomo.album_position();
        let album_over = match (album, position) {
            (Some(album), Some(pos)) => album.track_at(pos).is_none(),
            _ => false,
        };
        Self {
            playing: pomo.is_running() && pomo.phase() == Phase::Work && !album_over,
            position,
            time,
        }
    }
}

/// Taking the player to a song of the album with next / previous presses.
struct Nav {
    track: usize,
    /// Seconds into that song.
    offset: f64,
    started: f64,
    presses_left: u32,
    /// When we last pressed, and the song playing then.
    pressed: Option<(f64, String)>,
}

impl Sync {
    /// True while the player is being taken somewhere: keep updating every frame.
    pub fn is_busy(&self) -> bool {
        self.nav.is_some()
    }

    /// Call once per frame, after the timer ticked. Changes the timer to follow the player and
    /// returns the commands that make the player follow the timer.
    pub fn update(
        &mut self,
        now: f64,
        pomo: &mut Pomodoro,
        album: Option<&Album>,
        player: Option<&Playing>,
    ) -> Vec<Command> {
        let album_id = album.map(|a| a.info.id);
        if album_id != self.album_id {
            // A new album restarts the cycle: that's not a jump to take the player to.
            *self = Self {
                album_id,
                ..Self::default()
            };
        }

        let mut commands = Vec::new();
        let Some(player) = player else {
            self.last_player = None;
            self.nav = None;
            self.last_app = Some(AppView::of(pomo, album, now));
            return commands;
        };
        let near = pomo.album_position().and_then(|p| album?.track_at(p));
        let current = album.and_then(|a| track_index(a, player, near.map(|t| t.0)));

        self.follow_app(now, pomo, album, player, current, &mut commands);
        self.navigate(now, album, player, current, &mut commands);
        self.follow_player(now, pomo, album, player, current);

        self.last_player = Some((player.id.clone(), player.playing, player.title.clone()));
        self.last_app = Some(AppView::of(pomo, album, now));
        commands
    }

    /// App → player: what changed in the app since the last update.
    fn follow_app(
        &mut self,
        now: f64,
        pomo: &Pomodoro,
        album: Option<&Album>,
        player: &Playing,
        current: Option<usize>,
        commands: &mut Vec<Command>,
    ) {
        let app = AppView::of(pomo, album, now);
        let Some(last) = self.last_app else {
            return;
        };
        if app.playing != last.playing {
            commands.push(if app.playing {
                Command::Play
            } else {
                Command::Pause
            });
            self.quiet_until = now + QUIET;
        }

        let (Some(album), Some(position)) = (album, app.position) else {
            return;
        };
        let jumped = last.position.is_some_and(|before| {
            let expected = before + if last.playing { now - last.time } else { 0.0 };
            (position - expected).abs() > JUMP
        });
        // When the focus starts, the player should be where the album is (it may have been
        // somewhere else during the break).
        let started = app.playing && !last.playing;
        let elsewhere = match (current, player.position) {
            (Some(i), Some(p)) => (album.track_start(i) + p - position).abs() > DRIFT,
            (Some(i), None) => album.track_at(position).is_some_and(|(t, _)| t != i),
            // Something else is playing: a player we can tell what to play gets the album.
            (None, _) => player.remote && can_play_remotely(album),
        };
        if jumped || (started && elsewhere) {
            self.nav = album.track_at(position).map(|(track, offset)| Nav {
                track,
                offset,
                started: now,
                presses_left: MAX_PRESSES,
                pressed: None,
            });
        }
    }

    /// Take the player to the song we want: in one go if it can be told what to play, else
    /// one step closer.
    fn navigate(
        &mut self,
        now: f64,
        album: Option<&Album>,
        player: &Playing,
        current: Option<usize>,
        commands: &mut Vec<Command>,
    ) {
        let Some(nav) = &mut self.nav else {
            return;
        };
        let direct = album
            .filter(|_| player.remote && current != Some(nav.track))
            .and_then(|a| play_at(a, nav.track, nav.offset));
        if let Some(at) = direct {
            // Playing from there also starts it.
            commands.retain(|c| *c != Command::Play);
            commands.push(Command::PlayAt(at));
            self.nav = None;
            self.quiet_until = now + QUIET;
            return;
        }
        match current {
            Some(i) if i == nav.track => {
                if player
                    .position
                    .is_some_and(|p| (p - nav.offset).abs() > JUMP)
                {
                    commands.push(Command::Seek(nav.offset));
                }
                self.nav = None;
                self.quiet_until = now + QUIET;
            }
            Some(i) => {
                // Press again once the last press changed the song, or seems to have done
                // nothing (a "previous" mid-song only goes back to its start).
                let ready = nav
                    .pressed
                    .as_ref()
                    .is_none_or(|(at, title)| *title != player.title || now - at > STEP_WAIT);
                if !ready {
                    return;
                }
                if nav.presses_left == 0 {
                    self.nav = None;
                    return;
                }
                nav.presses_left -= 1;
                nav.pressed = Some((now, player.title.clone()));
                commands.push(if i < nav.track {
                    Command::Next
                } else {
                    Command::Previous
                });
            }
            // The player isn't playing this album: nothing to press.
            None => {
                if now - nav.started > 2.0 * STEP_WAIT {
                    self.nav = None;
                }
            }
        }
    }

    /// Player → app: what the user did in the player.
    fn follow_player(
        &self,
        now: f64,
        pomo: &mut Pomodoro,
        album: Option<&Album>,
        player: &Playing,
        current: Option<usize>,
    ) {
        if self.nav.is_some() || now < self.quiet_until || pomo.phase() != Phase::Work {
            return;
        }
        // Following another player now isn't something the user did in it.
        let Some((_, was_playing, was_title)) = self
            .last_player
            .as_ref()
            .filter(|(id, ..)| *id == player.id)
        else {
            return;
        };
        if *was_playing != player.playing && pomo.is_running() != player.playing {
            pomo.toggle();
        }

        let (Some(album), Some(i)) = (album, current) else {
            return;
        };
        let target = match player.position {
            Some(p) => Some(album.track_start(i) + p.min(f64::from(album.tracks[i].duration))),
            // Without a position, follow it only when the song changes.
            None => (*was_title != player.title).then(|| album.track_start(i)),
        };
        if let (Some(target), Some(position)) = (target, pomo.album_position()) {
            if (target - position).abs() > DRIFT {
                pomo.seek_album(target);
            }
        }
    }
}

/// Whether a player reached through Spotify's API can play `album`.
fn can_play_remotely(album: &Album) -> bool {
    album.info.spotify.is_some() || album.tracks.iter().any(|t| t.spotify.is_some())
}

/// How to play `album` from `offset` seconds into its song `track` on Spotify: from the
/// Spotify album or playlist it matches, else as a queue of its songs Spotify has.
fn play_at(album: &Album, track: usize, offset: f64) -> Option<PlayAt> {
    let uri = album.tracks.get(track)?.spotify.clone();
    if let Some(context) = &album.info.spotify {
        return Some(PlayAt {
            context: Some(context.clone()),
            uris: Vec::new(),
            offset_uri: uri,
            index: track,
            position: offset,
        });
    }
    // Spotify takes a limited list: the rest of the record is plenty for a focus block.
    let uris: Vec<String> = album.tracks[track..]
        .iter()
        .filter_map(|t| t.spotify.clone())
        .take(100)
        .collect();
    let position = if uri.is_some() { offset } else { 0.0 };
    (!uris.is_empty()).then_some(PlayAt {
        context: None,
        uris,
        offset_uri: None,
        index: 0,
        position,
    })
}

/// The player to follow among `players`: one playing a song of `album`, then one that's
/// playing, then the one followed `last`, then the system's current one (the first).
pub fn choose<'a>(
    players: &'a [Playing],
    album: Option<&Album>,
    last: Option<&str>,
) -> Option<&'a Playing> {
    players
        .iter()
        .enumerate()
        .max_by_key(|&(i, p)| {
            let ours = album.is_some_and(|a| track_index(a, p, None).is_some());
            (
                ours,
                p.playing,
                last == Some(p.id.as_str()),
                std::cmp::Reverse(i),
            )
        })
        .map(|(_, p)| p)
}

/// The song of `album` that the player is playing, if it's one of them. Titles are compared
/// loosely ("Help! - Remastered 2009" is "Help!"); with repeated titles, the one nearest to
/// `near` wins.
fn track_index(album: &Album, player: &Playing, near: Option<usize>) -> Option<usize> {
    let near_index = near.unwrap_or(0);
    // The player says exactly which song it is.
    if let Some(uri) = &player.track_uri {
        let exact = album
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| t.spotify.as_ref() == Some(uri))
            .min_by_key(|(i, _)| i.abs_diff(near_index))
            .map(|(i, _)| i);
        if exact.is_some() {
            return exact;
        }
    }
    let title = simplify(&player.title);
    if title.is_empty() {
        return None;
    }
    // If the player says which album it is, it has to look like ours (a playlist mixes
    // songs from many albums: there, the artist has to).
    let player_album = simplify(&player.album);
    let our_album = simplify(&album.info.title);
    if album.info.kind == Kind::Album
        && !player_album.is_empty()
        && !our_album.is_empty()
        && !player_album.contains(&our_album)
        && !our_album.contains(&player_album)
    {
        return None;
    }

    let near = near_index;
    let artist = simplify(&player.artist);
    let same_artist = |track: &crate::domain::record::Track| {
        album.info.kind == Kind::Album || artist.is_empty() || {
            let theirs = simplify(&track.artist.name);
            theirs.is_empty() || artist.contains(&theirs) || theirs.contains(&artist)
        }
    };
    let nearest = |matches: &dyn Fn(&str) -> bool| {
        album
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, track)| matches(&simplify(&track.title)) && same_artist(track))
            .min_by_key(|(i, _)| i.abs_diff(near))
            .map(|(i, _)| i)
    };
    nearest(&|t| t == title).or_else(|| {
        nearest(&|t| t.len() >= 3 && title.len() >= 3 && (t.contains(&title) || title.contains(t)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::record::{AlbumSummary, Artist, Track};

    /// Three 100 s songs in blocks of about 150 s: the cut moves to the end of the first song,
    /// so the blocks are 0–100 and 100–300.
    fn setup() -> (Pomodoro, Album, Sync) {
        let album = Album {
            info: AlbumSummary {
                id: 7,
                title: "Rubber Soul (Remastered)".to_owned(),
                artist: Artist::default(),
                nb_tracks: 3,
                ..AlbumSummary::default()
            },
            tracks: ["Drive My Car", "Norwegian Wood", "You Won't See Me"]
                .iter()
                .map(|title| Track {
                    title: (*title).to_owned(),
                    duration: 100,
                    ..Track::default()
                })
                .collect(),
        };
        let mut pomo = Pomodoro::default();
        pomo.set_album_blocks(Some(album.split(150.0)));
        (pomo, album, Sync::default())
    }

    fn playing(title: &str, playing: bool, position: f64) -> Playing {
        Playing {
            id: "Spotify.exe".to_owned(),
            app: "Spotify".to_owned(),
            title: title.to_owned(),
            album: "Rubber Soul".to_owned(),
            playing,
            position: Some(position),
            ..Playing::default()
        }
    }

    #[test]
    fn matches_titles_loosely() {
        let (_, album, _) = setup();
        let find = |title: &str| track_index(&album, &playing(title, true, 0.0), None);
        assert_eq!(find("Norwegian Wood"), Some(1), "same title");
        assert_eq!(
            find("Norwegian Wood (This Bird Has Flown) - Remastered 2009"),
            Some(1),
            "with extras"
        );
        assert_eq!(find("you won't see me"), Some(2), "other case");
        assert_eq!(find("Yesterday"), None, "not on the album");

        let mut other_album = playing("Drive My Car", true, 0.0);
        other_album.album = "Live at the BBC".to_owned();
        assert_eq!(
            track_index(&album, &other_album, None),
            None,
            "same song from another album"
        );
    }

    #[test]
    fn app_play_and_pause_reach_the_player() {
        let (mut pomo, album, mut sync) = setup();
        let player = playing("Drive My Car", false, 0.0);
        let update = |sync: &mut Sync, pomo: &mut Pomodoro, t| {
            sync.update(t, pomo, Some(&album), Some(&player))
        };
        assert!(update(&mut sync, &mut pomo, 0.0).is_empty(), "nothing yet");

        pomo.toggle();
        assert_eq!(
            update(&mut sync, &mut pomo, 0.1),
            vec![Command::Play],
            "focus started"
        );
        // The player is slow to say it's playing: that's not the user pausing it.
        assert!(update(&mut sync, &mut pomo, 0.5).is_empty(), "no echo");
        assert!(pomo.is_running(), "still running");

        pomo.toggle();
        assert_eq!(
            update(&mut sync, &mut pomo, 0.6),
            vec![Command::Pause],
            "focus paused"
        );
    }

    #[test]
    fn player_play_and_pause_reach_the_app() {
        let (mut pomo, album, mut sync) = setup();
        sync.update(
            0.0,
            &mut pomo,
            Some(&album),
            Some(&playing("Drive My Car", false, 0.0)),
        );
        sync.update(
            1.0,
            &mut pomo,
            Some(&album),
            Some(&playing("Drive My Car", true, 0.0)),
        );
        assert!(pomo.is_running(), "playing in the player starts the focus");

        sync.update(
            2.0,
            &mut pomo,
            Some(&album),
            Some(&playing("Drive My Car", false, 1.0)),
        );
        assert!(!pomo.is_running(), "pausing it pauses the focus");
    }

    #[test]
    fn player_song_moves_the_timer() {
        let (mut pomo, album, mut sync) = setup();
        sync.update(
            0.0,
            &mut pomo,
            Some(&album),
            Some(&playing("Drive My Car", false, 0.0)),
        );
        sync.update(
            1.0,
            &mut pomo,
            Some(&album),
            Some(&playing("You Won't See Me", false, 30.0)),
        );
        assert_eq!(pomo.album_position(), Some(230.0), "third song, 30 s in");
        assert_eq!(pomo.cycle_dots().0, 1, "second block");
    }

    #[test]
    fn clicking_a_song_takes_the_player_there() {
        let (mut pomo, album, mut sync) = setup();
        let mut player = playing("Drive My Car", true, 10.0);
        sync.update(0.0, &mut pomo, Some(&album), Some(&player));

        pomo.seek_album(album.track_start(2) + 5.0);
        let commands = sync.update(0.1, &mut pomo, Some(&album), Some(&player));
        assert_eq!(commands, vec![Command::Next], "first step");
        assert!(sync.is_busy(), "on its way");
        assert!(
            sync.update(0.3, &mut pomo, Some(&album), Some(&player))
                .is_empty(),
            "waits for the song to change"
        );

        player = playing("Norwegian Wood", true, 0.0);
        let commands = sync.update(0.5, &mut pomo, Some(&album), Some(&player));
        assert_eq!(commands, vec![Command::Next], "second step");

        player = playing("You Won't See Me", true, 0.0);
        let commands = sync.update(0.7, &mut pomo, Some(&album), Some(&player));
        assert_eq!(commands, vec![Command::Seek(5.0)], "then to the second");
        assert!(!sync.is_busy(), "arrived");
        assert_eq!(
            pomo.album_position(),
            Some(205.0),
            "the timer stays where it was sent"
        );
    }

    /// The album as Spotify knows it, and Spotify reached through its API.
    fn on_spotify(album: &mut Album) -> Playing {
        album.info.spotify = Some("spotify:album:rubber".to_owned());
        for (i, t) in album.tracks.iter_mut().enumerate() {
            t.spotify = Some(format!("spotify:track:{i}"));
        }
        Playing {
            id: crate::platform::player::SPOTIFY_REMOTE.to_owned(),
            remote: true,
            ..playing("Yesterday", false, 0.0)
        }
    }

    #[test]
    fn spotify_jumps_straight_to_the_song() {
        let (mut pomo, mut album, mut sync) = setup();
        let mut player = on_spotify(&mut album);
        player.title = "Drive My Car".to_owned();
        player.track_uri = Some("spotify:track:0".to_owned());
        sync.update(0.0, &mut pomo, Some(&album), Some(&player));

        pomo.seek_album(album.track_start(2) + 5.0);
        let commands = sync.update(0.1, &mut pomo, Some(&album), Some(&player));
        assert_eq!(
            commands,
            vec![Command::PlayAt(PlayAt {
                context: Some("spotify:album:rubber".to_owned()),
                uris: Vec::new(),
                offset_uri: Some("spotify:track:2".to_owned()),
                index: 2,
                position: 5.0,
            })],
            "one command, no next / previous presses"
        );
        assert!(!sync.is_busy(), "done");
    }

    #[test]
    fn starting_the_focus_plays_the_album_on_spotify() {
        let (mut pomo, mut album, mut sync) = setup();
        // Something else is on: the album gets played from where the timer is.
        let player = on_spotify(&mut album);
        sync.update(0.0, &mut pomo, Some(&album), Some(&player));
        pomo.toggle();
        let commands = sync.update(0.1, &mut pomo, Some(&album), Some(&player));
        assert!(
            matches!(&commands[..], [Command::PlayAt(at)] if at.index == 0),
            "plays the album instead of resuming, got {commands:?}"
        );
    }

    #[test]
    fn a_record_spotify_only_has_songs_of_plays_as_a_queue() {
        let (_, mut album, _) = setup();
        album.tracks[1].spotify = Some("spotify:track:b".to_owned());
        album.tracks[2].spotify = Some("spotify:track:c".to_owned());
        let at = play_at(&album, 1, 30.0).expect("playable");
        assert_eq!(at.context, None);
        assert_eq!(at.uris, ["spotify:track:b", "spotify:track:c"]);
        assert_eq!(at.position, 30.0);
    }

    #[test]
    fn playlists_match_by_artist_not_album() {
        let (_, mut album, _) = setup();
        album.info.kind = Kind::Playlist;
        album.tracks[1].artist.name = "The Beatles".to_owned();
        let mut p = playing("Norwegian Wood", true, 0.0);
        p.album = "Another album".to_owned();
        p.artist = "The Beatles".to_owned();
        assert_eq!(
            track_index(&album, &p, None),
            Some(1),
            "same song, any album"
        );
        p.artist = "A cover band".to_owned();
        assert_eq!(
            track_index(&album, &p, None),
            None,
            "same title, another artist"
        );
    }

    #[test]
    fn follows_the_player_of_the_album() {
        let (_, album, _) = setup();
        let video = Playing {
            id: "chrome.exe".to_owned(),
            title: "Some video".to_owned(),
            playing: true,
            ..Playing::default()
        };
        let paused_album = playing("Norwegian Wood", false, 0.0);
        let players = [video.clone(), paused_album.clone()];
        assert_eq!(
            choose(&players, Some(&album), None).map(|p| p.id.as_str()),
            Some("Spotify.exe"),
            "the album wins over another player that plays"
        );
        assert_eq!(
            choose(&players, None, None).map(|p| p.id.as_str()),
            Some("chrome.exe"),
            "without an album, the one playing"
        );
        let both_paused = [
            Playing {
                playing: false,
                ..video
            },
            playing("Yesterday", false, 0.0),
        ];
        assert_eq!(
            choose(&both_paused, Some(&album), Some("Spotify.exe")).map(|p| p.id.as_str()),
            Some("Spotify.exe"),
            "else the one followed before"
        );
        assert_eq!(
            choose(&both_paused, Some(&album), None).map(|p| p.id.as_str()),
            Some("chrome.exe"),
            "else the system's current one"
        );
    }

    #[test]
    fn switching_players_is_not_a_play_or_pause() {
        let (mut pomo, album, mut sync) = setup();
        sync.update(
            0.0,
            &mut pomo,
            Some(&album),
            Some(&playing("Drive My Car", false, 0.0)),
        );
        let other = Playing {
            id: "TIDAL.exe".to_owned(),
            ..playing("Drive My Car", true, 0.0)
        };
        sync.update(1.0, &mut pomo, Some(&album), Some(&other));
        assert!(
            !pomo.is_running(),
            "another player playing doesn't start the focus"
        );
    }

    #[test]
    fn breaks_pause_the_player_and_leave_it_alone() {
        let (mut pomo, album, mut sync) = setup();
        let player = playing("Drive My Car", true, 0.0);
        pomo.toggle();
        pomo.tick(0.0);
        sync.update(0.0, &mut pomo, Some(&album), Some(&player));

        pomo.skip();
        let commands = sync.update(0.1, &mut pomo, Some(&album), Some(&player));
        assert_eq!(
            commands.first(),
            Some(&Command::Pause),
            "break pauses the music"
        );

        // Music during the break doesn't start the timer.
        let mut sync = Sync::default();
        sync.update(
            10.0,
            &mut pomo,
            Some(&album),
            Some(&playing("Yesterday", false, 0.0)),
        );
        sync.update(
            11.0,
            &mut pomo,
            Some(&album),
            Some(&playing("Yesterday", true, 0.0)),
        );
        assert!(!pomo.is_running(), "break untouched");
    }
}
