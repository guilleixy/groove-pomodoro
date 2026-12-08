//! The colors on screen: the theme's or the album cover's, fading from one to the next.

use super::GrooveApp;
use crate::services::task::Pending;
use crate::ui::chameleon::{self, Backdrop, CoverColors};
use crate::ui::theme::Palette;

/// How long the colors take to change (album, theme or phase), in seconds.
const FADE: f64 = 0.5;

/// The colors of the album cover, for the Chameleon theme and the Mosaic and Cover layouts.
#[derive(Default)]
pub(super) struct Cover {
    /// The cover they come from.
    url: String,
    request: Option<Pending<CoverColors>>,
    pub colors: Option<CoverColors>,
    /// The colors over the backdrop and how strongly it shows (see `CoverColors::backdrop`), and
    /// the palette and backdrop they were worked out for.
    backdrop: Option<(Palette, Backdrop, Palette, f32)>,
}

/// A change of colors on its way.
#[derive(Clone, Copy)]
struct Fade {
    from: Palette,
    to: Palette,
    start: f64,
}

/// The colors on screen and where they're heading.
#[derive(Default)]
pub(super) struct Colors {
    /// The palette egui is styled with.
    pub styled: Option<Palette>,
    /// The palette on screen, fading towards `target_palette`.
    shown: Option<Palette>,
    fade: Option<Fade>,
    pub cover: Cover,
}

impl GrooveApp {
    /// The colors on screen.
    pub(super) fn palette(&self) -> Palette {
        self.colors.shown.unwrap_or_else(|| self.target_palette())
    }

    /// The colors of the theme (or the album cover) and phase, before any backdrop.
    fn base_palette(&self) -> Palette {
        let phase = self.pomodoro.phase();
        match (&self.colors.cover.colors, &self.album) {
            (Some(colors), Some(_)) if self.prefs.layout.cover_colors() => {
                Palette::from_scheme(&colors.scheme, phase)
            }
            _ => Palette::new(self.prefs.theme, phase),
        }
    }

    /// The colors to show: the base ones, adjusted to the backdrop if there's one.
    pub(super) fn target_palette(&self) -> Palette {
        let base = self.base_palette();
        match (self.prefs.layout.backdrop(), self.colors.cover.backdrop) {
            (Some(backdrop), Some((made_for, b, palette, _)))
                if (made_for, b) == (base, backdrop) =>
            {
                palette
            }
            _ => base,
        }
    }

    /// How strongly the backdrop shows, from 0 to 1.
    pub(super) fn backdrop_strength(&self) -> f32 {
        self.colors
            .cover
            .backdrop
            .map_or(0.0, |(_, _, _, strength)| strength)
    }

    /// Fade the colors on screen towards the target ones.
    pub(super) fn update_palette(&mut self, ctx: &egui::Context) {
        if let (Some(backdrop), Some(colors), Some(_)) = (
            self.prefs.layout.backdrop(),
            &self.colors.cover.colors,
            &self.album,
        ) {
            let base = self.base_palette();
            if self.colors.cover.backdrop.map(|(p, b, _, _)| (p, b)) != Some((base, backdrop)) {
                let phase = self.pomodoro.phase();
                let (palette, strength) = colors.backdrop(base, backdrop, phase);
                self.colors.cover.backdrop = Some((base, backdrop, palette, strength));
            }
        }

        let target = self.target_palette();
        let now = ctx.input(|i| i.time);
        if self.colors.fade.map(|f| f.to) != Some(target) {
            let from = self.colors.shown.unwrap_or(target);
            self.colors.fade = Some(Fade {
                from,
                to: target,
                start: now,
            });
        }
        if let Some(fade) = self.colors.fade {
            let t = ((now - fade.start) / FADE).clamp(0.0, 1.0) as f32;
            // Ease in and out.
            let eased = t * t * (3.0 - 2.0 * t);
            self.colors.shown = Some(fade.from.lerp(fade.to, eased));
            if t < 1.0 {
                ctx.request_repaint();
            }
        }
    }

    /// Get the colors of the album's cover, if the theme or the layout use them.
    pub(super) fn update_cover(&mut self, ctx: &egui::Context) {
        if !self.prefs.layout.cover_colors() {
            return;
        }
        let url = self
            .album
            .as_ref()
            .map_or("", |album| album.info.cover_medium.as_str());
        if url != self.colors.cover.url {
            self.colors.cover = Cover {
                url: url.to_owned(),
                request: (!url.is_empty())
                    .then(|| chameleon::fetch(ctx, &chameleon::large_cover(url))),
                ..Cover::default()
            };
        }
        if let Some(result) = self.colors.cover.request.as_ref().and_then(Pending::poll) {
            self.colors.cover.request = None;
            match result {
                Ok(colors) => self.colors.cover.colors = Some(colors),
                // The theme's colors stay.
                Err(err) => log::warn!("Can't read the album cover's colors: {err}"),
            }
        }
    }
}
