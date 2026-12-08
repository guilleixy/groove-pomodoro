//! The settings screen.

use super::header::Icon;
use super::{GrooveApp, Page};

impl GrooveApp {
    pub(super) fn settings_page(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        if Self::header(ui, self.prefs.lang.texts().settings, p, &[Icon::Back]).is_some() {
            self.open(Page::Timer);
        }
        ui.add_space(20.0);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                crate::widgets::settings::settings_ui(
                    ui,
                    &mut self.pomodoro,
                    &mut self.prefs,
                    self.playing.as_ref(),
                    p,
                );
            });
    }
}
