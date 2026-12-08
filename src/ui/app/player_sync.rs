//! Keeping the music player and the timer in step.

use std::time::Duration;

use super::GrooveApp;
use crate::domain::playback::Playing;
use crate::domain::sync;
use crate::platform::player::{self, Link};

/// The connection to the music player, while syncing with it.
#[derive(Default)]
pub(super) struct PlayerSync {
    pub link: Option<Link>,
    /// What the player was doing in the last frame.
    pub playing: Option<Playing>,
    sync: sync::Sync,
}

impl GrooveApp {
    /// Keep the music player and the timer in step (see `player::Sync`).
    pub(super) fn sync_player(&mut self, ctx: &egui::Context) {
        if !self.prefs.player_sync || !player::SUPPORTED {
            self.player = PlayerSync::default();
            return;
        }
        let link = self.player.link.get_or_insert_with(|| Link::start(ctx));
        let players = link.players();
        let last = self.player.playing.as_ref().map(|p| p.id.as_str());
        let chosen = sync::choose(&players, self.album.as_ref(), last).cloned();
        self.player.playing = chosen;
        let commands = self.player.sync.update(
            ctx.input(|i| i.time),
            &mut self.pomodoro,
            self.album.as_ref(),
            self.player.playing.as_ref(),
        );
        if let Some(playing) = &self.player.playing {
            for command in commands {
                link.send(&playing.id, command);
            }
        }
        if self.player.sync.is_busy() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
    }
}
