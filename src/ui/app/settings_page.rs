//! The settings screen.

use super::header::Icon;
use super::{GrooveApp, Page};
use crate::ui::widgets::settings::{self, AccountAction, AccountStatus};

impl GrooveApp {
    pub(super) fn settings_page(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        if Self::header(ui, self.prefs.lang.texts().settings, p, &[Icon::Back]).is_some() {
            self.open(Page::Timer);
        }
        ui.add_space(20.0);
        let accounts = self.accounts();
        let action = egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                settings::settings_ui(
                    ui,
                    &mut self.pomodoro,
                    &mut self.prefs,
                    self.player.playing.as_ref(),
                    &accounts,
                    p,
                )
            })
            .inner;
        match action {
            Some(AccountAction::Connect(service)) => self.connect(ui.ctx(), service),
            Some(AccountAction::Disconnect(service)) => self.disconnect(service),
            None => {}
        }
    }

    /// The services that can be connected (the app has a client id for them), and the ones
    /// still connected.
    fn accounts(&self) -> Vec<AccountStatus> {
        self.records
            .connections
            .iter()
            .filter(|c| c.service.client_id().is_some() || c.account.is_some())
            .map(|c| AccountStatus {
                service: c.service,
                user: c.account.as_ref().map(|a| {
                    let user = a.tokens().user;
                    if user.is_empty() {
                        c.service.name().to_owned()
                    } else {
                        user
                    }
                }),
                waiting: c.login.is_some(),
            })
            .collect()
    }
}
