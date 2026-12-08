//! The settings screen.

use super::header::Icon;
use super::{GrooveApp, Page};
#[cfg(not(target_arch = "wasm32"))]
use crate::ui::widgets::settings::Service;
use crate::ui::widgets::settings::{self, AccountAction};

impl GrooveApp {
    pub(super) fn settings_page(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        if Self::header(ui, self.prefs.lang.texts().settings, p, &[Icon::Back]).is_some() {
            self.open(Page::Timer);
        }
        ui.add_space(20.0);
        // The services' APIs need the desktop app (it logs in through a local address).
        #[cfg(not(target_arch = "wasm32"))]
        let accounts = self.accounts();
        #[cfg(target_arch = "wasm32")]
        let accounts = Vec::new();
        let action = egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                settings::settings_ui(
                    ui,
                    &mut self.pomodoro,
                    &mut self.prefs,
                    self.playing.as_ref(),
                    &accounts,
                    p,
                )
            })
            .inner;
        #[cfg(not(target_arch = "wasm32"))]
        match action {
            Some(AccountAction::Connect(Service::Spotify)) => self.connect_spotify(ui.ctx()),
            Some(AccountAction::Disconnect(Service::Spotify)) => self.disconnect_spotify(),
            Some(AccountAction::Connect(Service::Tidal)) => self.connect_tidal(ui.ctx()),
            Some(AccountAction::Disconnect(Service::Tidal)) => self.disconnect_tidal(),
            None => {}
        }
        #[cfg(target_arch = "wasm32")]
        let _: Option<AccountAction> = action;
    }

    /// The accounts the app can connect to: those it has a client id for.
    #[cfg(not(target_arch = "wasm32"))]
    fn accounts(&self) -> Vec<settings::AccountStatus> {
        let named = |user: Option<String>, service: &str| {
            user.map(|u| if u.is_empty() { service.to_owned() } else { u })
        };
        let mut accounts = Vec::new();
        if crate::services::spotify::client_id().is_some() || self.records.account.is_some() {
            accounts.push(settings::AccountStatus {
                service: Service::Spotify,
                user: named(
                    self.records.account.as_ref().map(|a| a.tokens().user),
                    "Spotify",
                ),
                waiting: self.records.login.is_some(),
            });
        }
        if crate::services::tidal::client_id().is_some() || self.records.tidal_account.is_some() {
            accounts.push(settings::AccountStatus {
                service: Service::Tidal,
                user: named(
                    self.records.tidal_account.as_ref().map(|a| a.tokens().user),
                    "TIDAL",
                ),
                waiting: self.records.tidal_login.is_some(),
            });
        }
        accounts
    }
}
