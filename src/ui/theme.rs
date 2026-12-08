//! Fonts (Krona One + Outfit, both under the SIL Open Font License) and the color themes.

use std::sync::Arc;

use egui::{Color32, CornerRadius, FontData, FontFamily, FontId, Stroke, TextStyle};

use crate::ui::chameleon::{contrast, luminance, mix};
use crate::domain::pomodoro::Phase;

/// The contrast text needs on its background (WCAG AA for normal text).
pub const READABLE: f32 = 4.5;

/// The contrast a fill needs on the background to show as one.
const SHOWS: f32 = 1.3;

const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// A color theme the user can pick in the settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub enum Theme {
    #[default]
    Sunset,
    Ocean,
    Forest,
    Bubblegum,
    Night,
    Mono,
}

/// Background and text color of each phase, plus the record's and the accent color.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scheme {
    pub work: (Color32, Color32),
    pub short_break: (Color32, Color32),
    pub long_break: (Color32, Color32),
    /// Color of the background record (drawn faded, so it should be dark).
    pub disc: Color32,
    /// Text selection and the record label before the cover loads.
    pub accent: Color32,
}

impl Theme {
    pub const ALL: [Self; 6] = [
        Self::Sunset,
        Self::Ocean,
        Self::Forest,
        Self::Bubblegum,
        Self::Night,
        Self::Mono,
    ];

    fn scheme(self) -> Scheme {
        match self {
            // https://colorhunt.co/palette/fba17ef7d794ff9a00ee6200
            Self::Sunset => Scheme {
                work: (hex(0xEE6200), hex(0xF7D794)),
                short_break: (hex(0xF7D794), hex(0x3B1A05)),
                long_break: (hex(0xFBA17E), hex(0x3B1A05)),
                disc: hex(0x3B1A05),
                accent: hex(0xFF9A00),
            },
            Self::Ocean => Scheme {
                work: (hex(0x1D4E89), hex(0xEAF4FB)),
                short_break: (hex(0xBFE3F2), hex(0x0E2A47)),
                long_break: (hex(0x7FB7D9), hex(0x0E2A47)),
                disc: hex(0x0B1E33),
                accent: hex(0x4FA3D9),
            },
            Self::Forest => Scheme {
                work: (hex(0x2F5D3A), hex(0xF1E9D2)),
                short_break: (hex(0xDDE5B6), hex(0x1E3324)),
                long_break: (hex(0xA3B18A), hex(0x1E3324)),
                disc: hex(0x142218),
                accent: hex(0x7FA36B),
            },
            Self::Bubblegum => Scheme {
                work: (hex(0xE0457B), hex(0xFFE4EE)),
                short_break: (hex(0xFFD1E0), hex(0x4A1028)),
                long_break: (hex(0xF7A1BE), hex(0x4A1028)),
                disc: hex(0x3A0A1F),
                accent: hex(0xFF7AA2),
            },
            Self::Night => Scheme {
                work: (hex(0x1C1A2E), hex(0xF2D7A6)),
                short_break: (hex(0x2B2840), hex(0xE7E3F7)),
                long_break: (hex(0x3A3557), hex(0xE7E3F7)),
                disc: hex(0x000000),
                accent: hex(0x8C7AE6),
            },
            Self::Mono => Scheme {
                work: (hex(0x151515), hex(0xF2F2F2)),
                short_break: (hex(0xF2F2F2), hex(0x151515)),
                long_break: (hex(0xD6D6D6), hex(0x151515)),
                disc: hex(0x000000),
                accent: hex(0x888888),
            },
        }
    }

    /// The backgrounds of the three phases, to preview the theme.
    pub fn swatch(self) -> [Color32; 3] {
        let s = self.scheme();
        [s.work.0, s.short_break.0, s.long_break.0]
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub bg: Color32,
    pub ink: Color32,
    pub disc: Color32,
    pub accent: Color32,
    /// How faded text can get, in percent of the ink (see `soft`): higher over a busy backdrop.
    pub min_soft: u8,
}

impl Palette {
    pub fn new(theme: Theme, phase: Phase) -> Self {
        Self::from_scheme(&theme.scheme(), phase)
    }

    pub fn from_scheme(s: &Scheme, phase: Phase) -> Self {
        let (bg, ink) = match phase {
            Phase::Work => s.work,
            Phase::ShortBreak => s.short_break,
            Phase::LongBreak => s.long_break,
        };
        Self {
            bg,
            ink,
            disc: s.disc,
            accent: s.accent,
            min_soft: 0,
        }
    }

    /// From `self` (`t` = 0) to `to` (`t` = 1).
    pub fn lerp(self, to: Self, t: f32) -> Self {
        let mix = |a: Color32, b: Color32| {
            let ch =
                |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
            Color32::from_rgb(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()))
        };
        Self {
            bg: mix(self.bg, to.bg),
            ink: mix(self.ink, to.ink),
            disc: mix(self.disc, to.disc),
            accent: mix(self.accent, to.accent),
            min_soft: to.min_soft,
        }
    }

    /// The ink color faded by `amount`, for secondary text: never so faded that it stops
    /// reading well on the background (WCAG AA), nor under `min_soft`.
    pub fn soft(self, amount: f32) -> Color32 {
        let mut amount = amount.max(f32::from(self.min_soft) / 100.0).min(1.0);
        while amount < 1.0 && contrast(mix(self.bg, self.ink, amount), self.bg) < READABLE {
            amount += 0.05;
        }
        self.ink.gamma_multiply(amount.min(1.0))
    }

    /// The ink color faded by `amount`, for the fills behind text and for lines (unlike
    /// `soft`, it can get as faint as asked, so text in its own ink stays readable on it).
    pub fn tint(self, amount: f32) -> Color32 {
        self.ink.gamma_multiply(amount)
    }

    /// `color` mixed into the background, as strongly as `amount` but no more than lets text
    /// in the ink still read well on it.
    fn readable_fill(self, color: Color32, amount: f32) -> Color32 {
        let mut amount = amount;
        while amount > 0.0 && contrast(mix(self.bg, color, amount), self.ink) < READABLE {
            amount -= 0.05;
        }
        mix(self.bg, color, amount.max(0.0))
    }

    /// The fill of the controls that hold no text: a checkbox's box, a slider's rail and
    /// knob. Like [`Self::readable_fill`] of the ink, unless the ink is too close to the
    /// background for any of it to be mixed in (Sunset and Bubblegum while focusing): then
    /// the background is taken away from the ink (darker under light ink), so the control
    /// shows and a check mark in the ink stands out on it.
    fn mark_fill(self, amount: f32) -> Color32 {
        if self.ink_reads() {
            self.readable_fill(self.ink, amount)
        } else {
            self.away_from_ink((amount + 0.18).min(0.5))
        }
    }

    /// Behind the selected option (a tone, a layout) and selected text, both in the ink:
    /// the accent, as far as the text still reads on it; or, where that wouldn't stand out
    /// from the background (the ink too close to it, or the accent), the background taken
    /// away from the ink.
    fn selected_fill(self) -> Color32 {
        let accent = self.readable_fill(self.accent, 0.7);
        if self.ink_reads() && contrast(accent, self.bg) >= SHOWS {
            accent
        } else {
            self.away_from_ink(0.45)
        }
    }

    /// Whether text in the ink reads well (WCAG AA) on the background.
    fn ink_reads(self) -> bool {
        contrast(self.bg, self.ink) >= READABLE
    }

    /// The background mixed by `amount` with black under light ink (white under dark ink),
    /// which sets it apart from the background and makes text in the ink read better on it.
    fn away_from_ink(self, amount: f32) -> Color32 {
        let away = if luminance(self.ink) > luminance(self.bg) {
            Color32::BLACK
        } else {
            Color32::WHITE
        };
        mix(self.bg, away, amount)
    }
}

const KRONA: &str = "krona-one";
const OUTFIT_MEDIUM: &str = "outfit-medium";

/// Big display font (Krona One).
pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(KRONA.into()))
}

/// Body text (Outfit Regular).
pub fn body(size: f32) -> FontId {
    FontId::proportional(size)
}

/// Emphasized body text (Outfit Medium).
pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(OUTFIT_MEDIUM.into()))
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let files: [(&str, &'static [u8]); 3] = [
        (
            "outfit",
            include_bytes!("../../assets/fonts/Outfit-Regular.ttf"),
        ),
        (
            OUTFIT_MEDIUM,
            include_bytes!("../../assets/fonts/Outfit-Medium.ttf"),
        ),
        (
            KRONA,
            include_bytes!("../../assets/fonts/KronaOne-Regular.ttf"),
        ),
    ];
    for (name, bytes) in files {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    }

    // egui's default fonts stay as fallbacks for symbols and emoji.
    let fallbacks = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let with_fallbacks = |first: &str| {
        let mut list = vec![first.to_owned()];
        list.extend(fallbacks.iter().cloned());
        list
    };
    fonts
        .families
        .insert(FontFamily::Proportional, with_fallbacks("outfit"));
    fonts.families.insert(
        FontFamily::Name(OUTFIT_MEDIUM.into()),
        with_fallbacks(OUTFIT_MEDIUM),
    );
    fonts
        .families
        .insert(FontFamily::Name(KRONA.into()), with_fallbacks(KRONA));

    ctx.set_fonts(fonts);
}

/// Restyle egui with the palette of the current phase.
pub fn apply(ctx: &egui::Context, p: Palette) {
    ctx.style_mut(|style| {
        style.text_styles = [
            (TextStyle::Small, body(13.0)),
            (TextStyle::Body, body(16.0)),
            (TextStyle::Button, medium(16.0)),
            (TextStyle::Heading, display(16.0)),
            (TextStyle::Monospace, FontId::monospace(14.0)),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(10.0, 10.0);
        style.spacing.button_padding = egui::vec2(14.0, 6.0);
        style.spacing.slider_width = 180.0;

        let v = &mut style.visuals;
        *v = egui::Visuals::light();
        v.override_text_color = Some(p.ink);
        v.panel_fill = p.bg;
        v.window_fill = p.bg;
        v.window_stroke = Stroke::new(1.0, p.tint(0.3));
        v.window_shadow = egui::Shadow::NONE;
        v.popup_shadow = egui::Shadow::NONE;
        v.extreme_bg_color = p.readable_fill(p.ink, 0.1);
        v.faint_bg_color = p.readable_fill(p.ink, 0.05);
        v.hyperlink_color = p.ink;
        v.selection.bg_fill = p.selected_fill();
        v.selection.stroke = Stroke::new(1.5, p.ink);
        v.text_cursor.stroke = Stroke::new(2.0, p.ink);

        // Buttons and fields: a fill faint enough for their text to read well, and an outline
        // when hovered or pressed (where a stronger fill could make the text unreadable).
        let w = &mut v.widgets;
        for (state, fill, outline) in [
            (&mut w.noninteractive, 0.0_f32, 0.0),
            (&mut w.inactive, 0.12, 0.0),
            (&mut w.hovered, 0.2, 1.0),
            (&mut w.active, 0.3, 1.5),
            (&mut w.open, 0.2, 1.0),
        ] {
            state.bg_fill = p.mark_fill(fill.max(0.12));
            state.weak_bg_fill = p.readable_fill(p.ink, fill);
            state.bg_stroke = if outline > 0.0 {
                Stroke::new(outline, p.ink)
            } else {
                Stroke::NONE
            };
            state.fg_stroke = Stroke::new(1.5, p.ink);
            state.corner_radius = CornerRadius::same(12);
            state.expansion = 0.0;
        }
        w.noninteractive.bg_stroke = Stroke::new(1.0, p.tint(0.2));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every theme and phase, plus the same palettes as they are over a cover backdrop (where
    /// faded text stays strong, see `min_soft`).
    fn palettes() -> Vec<Palette> {
        let mut all = Vec::new();
        for theme in Theme::ALL {
            for phase in [Phase::Work, Phase::ShortBreak, Phase::LongBreak] {
                let p = Palette::new(theme, phase);
                all.push(p);
                all.push(Palette { min_soft: 85, ..p });
            }
        }
        all
    }

    #[test]
    fn the_selected_option_shows() {
        for p in palettes() {
            let shows = contrast(p.selected_fill(), p.bg);
            assert!(
                shows >= 1.3,
                "selected option on {:?}: contrast {shows:.2}",
                p.bg
            );
        }
    }

    #[test]
    fn checkboxes_and_sliders_show() {
        for p in palettes() {
            let mark = p.mark_fill(0.12);
            let shows = contrast(mark, p.bg);
            assert!(
                shows >= 1.15,
                "box and rail on {:?}: contrast {shows:.2}",
                p.bg
            );
            // The check mark, in the ink, on the box: no harder to see than the text is.
            let check = contrast(mark, p.ink);
            let text = contrast(p.bg, p.ink);
            assert!(
                check >= READABLE.min(text) - 0.05,
                "check mark on {:?}: contrast {check:.2}",
                p.bg
            );
        }
    }

    #[test]
    fn controls_keep_their_text_readable() {
        for p in palettes() {
            // A few built-in focus palettes are below AA themselves: then no worse than that.
            let needed = READABLE.min(contrast(p.bg, p.ink)) - 0.05;
            for (what, fill) in [
                ("button", p.readable_fill(p.ink, 0.12)),
                ("pressed button", p.readable_fill(p.ink, 0.3)),
                ("field", p.readable_fill(p.ink, 0.1)),
                ("selected option", p.selected_fill()),
            ] {
                let ratio = contrast(fill, p.ink);
                assert!(ratio >= needed, "{what} on {:?}: contrast {ratio:.2}", p.bg);
            }
            let soft = mix(p.bg, p.ink, f32::from(p.soft(0.6).a()) / 255.0);
            let ratio = contrast(soft, p.bg);
            assert!(
                ratio >= needed - 0.1,
                "faded text on {:?}: contrast {ratio:.2}",
                p.bg
            );
        }
    }
}
