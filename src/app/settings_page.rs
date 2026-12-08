//! The settings screen.

use super::header::Icon;
use super::{GrooveApp, Page};
use crate::widgets::settings;

impl GrooveApp {
    pub(super) fn settings_page(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        if Self::header(ui, self.prefs.lang.texts().settings, p, &[Icon::Back]).is_some() {
            self.open(Page::Timer);
        }
        ui.add_space(20.0);
        // Spotify's Web API needs the desktop app (it logs in through a local address), and a
        // client id built in.
        #[cfg(not(target_arch = "wasm32"))]
        let spotify = (crate::spotify::client_id().is_some() || self.records.account.is_some())
            .then(|| self.spotify_status());
        #[cfg(target_arch = "wasm32")]
        let spotify = None;
        let action = egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                settings::settings_ui(
                    ui,
                    &mut self.pomodoro,
                    &mut self.prefs,
                    self.playing.as_ref(),
                    spotify.as_ref(),
                    p,
                )
            })
            .inner;
        #[cfg(not(target_arch = "wasm32"))]
        match action {
            Some(settings::SpotifyAction::Connect) => self.connect_spotify(ui.ctx()),
            Some(settings::SpotifyAction::Disconnect) => self.disconnect_spotify(),
            None => {}
        }
        #[cfg(target_arch = "wasm32")]
        let _: Option<settings::SpotifyAction> = action;
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn spotify_status(&self) -> settings::SpotifyStatus {
        settings::SpotifyStatus {
            user: self
                .records
                .account
                .as_ref()
                .map(|a| a.tokens().user)
                .filter(|u| !u.is_empty())
                .or_else(|| self.records.account.as_ref().map(|_| "Spotify".to_owned())),
            waiting: self.records.login.is_some(),
        }
    }
}
