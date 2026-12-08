//! Colors and backdrops taken from the album cover: the Chameleon theme and the Mosaic and Cover
//! layouts.
//!
//! The cover is downloaded once, shrunk to [`SAMPLE`]×[`SAMPLE`] pixels and grouped into a few
//! swatches (k-means in `OKLab`, where distances match how different colors look). Each color of a
//! theme then takes the swatch that fits its role, the same roles the built-in themes follow:
//!
//! - **Focus:** a characterful background (the most present colorful swatch) with light text.
//! - **Short break:** a pale background, often the focus text color itself (as in Sunset).
//! - **Long break:** a mid-light background, colorful (from the accent if there's no such swatch).
//! - **Break text and record:** a deep dark shade.
//! - **Accent:** a vivid swatch with another hue.
//!
//! A role no swatch fits gets a color generated from the cover's hues. Then every text color is
//! pushed lighter or darker until it reads well on its background (WCAG AA: a contrast of 4.5).

use std::sync::mpsc::channel;

use egui::Color32;

use crate::music::Pending;
use crate::pomodoro::Phase;
use crate::theme::{Palette, Scheme};

/// The cover is analyzed at this size (pixels per side).
pub const SAMPLE: u32 = 48;

/// The size the cover is checked at for the text to read well on it (pixels per side): enough
/// to keep fine stripes and lettering, which a smaller copy would blur into gray.
pub const DETAIL: u32 = 200;

/// The contrast text needs over a cover backdrop (WCAG AAA), which is busier than a flat color.
const READABLE_ON_COVER: f32 = 7.0;

/// How faded text can get over a cover backdrop, in percent of the ink.
const MIN_SOFT_ON_COVER: u8 = 85;

/// The contrast text needs on its background (WCAG AA for normal text).
const READABLE: f32 = 4.5;

/// Everything the app takes from a cover.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoverColors {
    /// The Chameleon theme.
    pub scheme: Scheme,
    /// How many of the scheme's 8 colors are the cover's own (the rest were generated).
    pub from_cover: usize,
    /// The cover at [`DETAIL`]×[`DETAIL`], row by row.
    detail: Vec<Color32>,
    /// The swatch each pixel belongs to.
    labels: Vec<u8>,
    swatches: Vec<Color32>,
}

/// How a layout puts the cover behind the timer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Backdrop {
    /// Flat tiles in the cover's swatches.
    Mosaic,
    /// The cover itself.
    Cover,
}

impl CoverColors {
    /// The swatch most of the cover's area `(u0, v0)..(u1, v1)` (from 0 to 1) belongs to.
    pub fn tile(&self, u0: f32, v0: f32, u1: f32, v1: f32) -> Color32 {
        let n = SAMPLE as usize;
        let span = |a: f32, b: f32| {
            let start = ((a * n as f32) as usize).min(n - 1);
            let end = ((b * n as f32).ceil() as usize).clamp(start + 1, n);
            start..end
        };
        let mut counts = [0_u32; 256];
        for y in span(v0, v1) {
            for x in span(u0, u1) {
                counts[usize::from(self.labels[y * n + x])] += 1;
            }
        }
        let best = (0..self.swatches.len())
            .max_by_key(|&i| counts[i])
            .unwrap_or(0);
        self.swatches.get(best).copied().unwrap_or(Color32::GRAY)
    }

    /// The colors to draw over the backdrop, and how strongly it shows through their background
    /// (from 0 to 1): as much as it can with the text still reading well on every tile of the
    /// mosaic, or on nearly every pixel of the cover. Besides `p`'s own background, it tries a
    /// dark and a light one of the same hue. While focusing (the album plays) it keeps the one
    /// that looks most like the cover: a dark one on a dark cover. In a break it keeps the
    /// opposite tone, which sets the break apart, and of those the one that lets the cover
    /// show the most.
    pub fn backdrop(&self, p: Palette, backdrop: Backdrop, phase: Phase) -> (Palette, f32) {
        let (colors, max, share) = match backdrop {
            Backdrop::Mosaic => (&self.swatches, 0.9, 1.0),
            Backdrop::Cover => (&self.detail, 0.85, 0.99),
        };
        let allowed = colors.len() - (colors.len() as f32 * share).ceil() as usize;
        let readable = |bg: Color32, ink: Color32, strength: f32| {
            colors
                .iter()
                .filter(|&&c| contrast(ink, mix(bg, c, strength)) < READABLE_ON_COVER)
                .take(allowed + 1)
                .count()
                <= allowed
        };
        let strongest = |bg: Color32, ink: Color32| {
            if readable(bg, ink, max) {
                return max;
            }
            let (mut lo, mut hi) = (0.0, max);
            for _ in 0..7 {
                let mid = (lo + hi) / 2.0;
                if readable(bg, ink, mid) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            lo
        };

        let (bg, ink) = (Lab::from(p.bg), Lab::from(p.ink));
        let light_ink = if ink.l > bg.l { ink } else { ink.with_l(0.95) };
        let dark_ink = if ink.l < bg.l { ink } else { ink.with_l(0.2) };
        let candidates = [
            // The palette's own colors win a close call.
            ((p.bg, p.ink), 0.08),
            (readable_pair(bg.with_l(0.17), light_ink), 0.0),
            (readable_pair(bg.with_l(0.93), dark_ink), 0.0),
        ];
        let cover: Vec<Lab> = self.detail.iter().map(|&c| Lab::from(c)).collect();
        let cover_l = cover.iter().map(|c| c.l).sum::<f32>() / cover.len().max(1) as f32;
        // How different the cover looks through `bg` at `strength`: on average, how far its
        // pixels move.
        let unlike = |bg: Color32, strength: f32| {
            let bg = Lab::from(bg);
            (1.0 - strength) * cover.iter().map(|c| c.distance(bg)).sum::<f32>()
                / cover.len().max(1) as f32
        };
        let scored = candidates
            .into_iter()
            .map(|((bg, ink), bonus)| ((bg, ink), strongest(bg, ink), bonus));
        let chosen = if phase == Phase::Work {
            scored.min_by(|a, b| unlike(a.0.0, a.1).total_cmp(&unlike(b.0.0, b.1)))
        } else {
            let dark_cover = cover_l < 0.5;
            scored
                .filter(|((bg, _), _, _)| (Lab::from(*bg).l < 0.5) != dark_cover)
                .max_by(|a, b| (a.1 + a.2).total_cmp(&(b.1 + b.2)))
        };
        let ((bg, ink), strength) = chosen
            .map(|(pair, strength, _)| (pair, strength))
            .unwrap_or(((p.bg, p.ink), 0.0));
        let palette = Palette {
            bg,
            ink,
            min_soft: MIN_SOFT_ON_COVER,
            ..p
        };
        (palette, strength)
    }
}

/// A bigger version of a Deezer cover URL, to fill the window. Other URLs stay as they are.
pub fn large_cover(url: &str) -> String {
    url.replacen("/250x250-", "/500x500-", 1)
}

/// Downloads the cover at `url` and works out its colors.
pub fn fetch(ctx: &egui::Context, url: &str) -> Pending<CoverColors> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    ehttp::fetch(ehttp::Request::get(url), move |response| {
        let result = response
            .and_then(|r| {
                if r.ok {
                    Ok(r.bytes)
                } else {
                    Err(format!("HTTP {}", r.status))
                }
            })
            .and_then(|bytes| from_image(&bytes));
        tx.send(result).ok();
        ctx.request_repaint();
    });
    Pending(rx)
}

/// The colors of an encoded image (JPEG or PNG).
pub fn from_image(bytes: &[u8]) -> Result<CoverColors, String> {
    let image = image::load_from_memory(bytes)
        .map_err(|e| e.to_string())?
        .to_rgb8();
    let shrink = |side| -> Vec<Color32> {
        image::imageops::resize(&image, side, side, image::imageops::FilterType::Triangle)
            .pixels()
            .map(|p| Color32::from_rgb(p.0[0], p.0[1], p.0[2]))
            .collect()
    };
    Ok(CoverColors {
        detail: shrink(DETAIL),
        ..from_pixels(shrink(SAMPLE))
    })
}

/// The colors of a cover of [`SAMPLE`]×[`SAMPLE`] pixels, row by row (also used as its detail).
pub fn from_pixels(pixels: Vec<Color32>) -> CoverColors {
    let labs: Vec<Lab> = pixels.iter().map(|&c| Lab::from(c)).collect();
    let (swatches, labels) = kmeans(&labs, 8);
    let (scheme, from_cover) = roles(&swatches);
    CoverColors {
        scheme,
        from_cover,
        detail: pixels,
        labels,
        swatches: swatches.iter().map(|s| s.lab.to_color()).collect(),
    }
}

/// A group of similar colors of the cover.
#[derive(Clone, Copy, Debug)]
struct Swatch {
    lab: Lab,
    /// Share of the cover, from 0 to 1.
    weight: f32,
}

/// Groups `colors` into at most `k` swatches (dropping specks and merging swatches that look the same), and
/// says which swatch each color went to.
fn kmeans(colors: &[Lab], k: usize) -> (Vec<Swatch>, Vec<u8>) {
    // Start from colors far apart from each other, beginning with the average.
    let mean = colors.iter().fold(Lab::default(), |acc, c| acc + *c) * (1.0 / colors.len() as f32);
    let mut centers = vec![mean];
    while centers.len() < k {
        let farthest = colors.iter().copied().max_by(|a, b| {
            let d = |c: &Lab| {
                centers
                    .iter()
                    .map(|m| m.distance(*c))
                    .fold(f32::MAX, f32::min)
            };
            d(a).total_cmp(&d(b))
        });
        match farthest {
            Some(c) if centers.iter().all(|m| m.distance(c) > 0.02) => centers.push(c),
            _ => break,
        }
    }

    let nearest = |centers: &[Lab], c: Lab| {
        (0..centers.len())
            .min_by(|&a, &b| centers[a].distance(c).total_cmp(&centers[b].distance(c)))
            .unwrap_or(0)
    };
    let mut labels = vec![0_usize; colors.len()];
    for _ in 0..12 {
        for (label, &c) in labels.iter_mut().zip(colors) {
            *label = nearest(&centers, c);
        }
        let mut sums = vec![(Lab::default(), 0_u32); centers.len()];
        for (&label, &c) in labels.iter().zip(colors) {
            sums[label].0 = sums[label].0 + c;
            sums[label].1 += 1;
        }
        for (center, (sum, n)) in centers.iter_mut().zip(sums) {
            if n > 0 {
                *center = sum * (1.0 / n as f32);
            }
        }
    }

    // Drop specks (under 1.5% of the cover) and merge swatches that look the same.
    let total = colors.len() as f32;
    let mut swatches: Vec<Swatch> = Vec::new();
    let mut weights: Vec<(Lab, f32)> = centers.iter().map(|&c| (c, 0.0)).collect();
    for &label in &labels {
        weights[label].1 += 1.0 / total;
    }
    weights.sort_by(|a, b| b.1.total_cmp(&a.1));
    for (lab, weight) in weights {
        if weight < 0.015 {
            continue;
        }
        match swatches.iter_mut().find(|s| s.lab.distance(lab) < 0.04) {
            Some(s) => s.weight += weight,
            None => swatches.push(Swatch { lab, weight }),
        }
    }
    if swatches.is_empty() {
        swatches.push(Swatch {
            lab: mean,
            weight: 1.0,
        });
    }

    let swatch_labs: Vec<Lab> = swatches.iter().map(|s| s.lab).collect();
    let labels = colors
        .iter()
        .map(|&c| nearest(&swatch_labs, c) as u8)
        .collect();
    (swatches, labels)
}

/// The best swatch for a role: the highest score, among those `score` doesn't rule out.
fn best(swatches: &[Swatch], score: impl Fn(&Swatch) -> Option<f32>) -> Option<Lab> {
    swatches
        .iter()
        .filter_map(|s| Some((score(s)?, s.lab)))
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, lab)| lab)
}

/// Gives each color of a theme its swatch (or a generated color), and says how many came from
/// the cover.
fn roles(swatches: &[Swatch]) -> (Scheme, usize) {
    let mut from_cover = 0;
    let mut found = |lab: Option<Lab>, generated: Lab| {
        if lab.is_some() {
            from_cover += 1;
        }
        lab.unwrap_or(generated)
    };

    // Focus background: the cover's most present color, favoring colorful ones over black,
    // white and grays.
    let main = best(swatches, |s| {
        let tone = if (0.25..=0.93).contains(&s.lab.l) {
            1.0
        } else {
            0.3
        };
        Some(s.weight * (0.35 + 3.0 * s.lab.chroma()) * tone)
    })
    .unwrap_or_default();
    let work_bg = main.with_l(main.l.clamp(0.25, 0.75));

    // Accent: a vivid color of another hue.
    let accent = found(
        best(swatches, |s| {
            let other_hue = hue_distance(s.lab.hue(), main.hue()) > 25.0 || main.chroma() < 0.03;
            (s.lab.chroma() > 0.07 && other_hue && s.lab.distance(main) > 0.05)
                .then(|| s.weight * s.lab.chroma())
        }),
        main.with_l((main.l + 0.12).min(0.8))
            .with_chroma(main.chroma() * 1.1),
    );
    let accent = accent.with_l(accent.l.clamp(0.55, 0.82));

    // Focus text: a color of the cover far from the background in lightness, not too colorful.
    let light_bg = work_bg.l >= 0.62;
    let work_ink = found(
        best(swatches, |s| {
            let gap = (s.lab.l - work_bg.l).abs();
            (gap >= 0.35 && s.lab.chroma() < 0.12 && (s.lab.l < work_bg.l) == light_bg)
                .then_some(s.weight * (1.0 + gap))
        }),
        if light_bg {
            Lab::from_lch(0.22, (main.chroma() * 0.4).min(0.05), main.hue())
        } else {
            Lab::from_lch(0.95, (main.chroma() * 0.3).min(0.04), main.hue())
        },
    );
    // Crisp: nearly white or nearly black.
    let work_ink = if light_bg {
        work_ink.with_l(work_ink.l.min(0.25))
    } else {
        work_ink.with_l(work_ink.l.max(0.9))
    };
    let work = readable_pair(work_bg, work_ink);

    // Short break: a pale color (the focus text, if that's light).
    let pale = |l: Lab| l.l >= 0.82 && l.chroma() < 0.12;
    let short_bg = found(
        best(swatches, |s| pale(s.lab).then_some(s.weight)),
        if pale(work_ink) {
            work_ink
        } else {
            Lab::from_lch(0.9, (main.chroma() * 0.4).min(0.08), main.hue())
        },
    );

    // Long break: a colorful mid-light color, unlike the short break's.
    let long_bg = found(
        best(swatches, |s| {
            ((0.6..=0.86).contains(&s.lab.l) && s.lab.distance(short_bg) > 0.06)
                .then(|| s.weight * (0.3 + 3.0 * s.lab.chroma()))
        }),
        Lab::from_lch(0.78, (accent.chroma() * 0.7).min(0.12), accent.hue()),
    );

    // Break text: a deep dark color, shared by both breaks.
    let break_ink = found(
        best(swatches, |s| {
            (s.lab.l <= 0.35).then(|| s.weight * (0.5 + s.lab.chroma()))
        }),
        Lab::from_lch(0.25, (main.chroma() * 0.5).min(0.06), main.hue()),
    );
    let (short_bg, break_ink) = readable_pair(short_bg, break_ink);
    let (long_bg, break_ink) = readable_pair(long_bg, break_ink);
    let (short_bg, break_ink) = readable_pair(short_bg, break_ink);

    let break_ink_lab = Lab::from(break_ink);
    let scheme = Scheme {
        work,
        short_break: (short_bg, break_ink),
        long_break: (long_bg, break_ink),
        disc: break_ink_lab.with_l(break_ink_lab.l.min(0.22)).to_color(),
        accent: accent.to_color(),
    };
    // The focus background is always the cover's; its text, the breaks and the accent may be.
    (scheme, 1 + from_cover)
}

/// `bg` and `ink`, with the text made lighter or darker (and, if that's not enough, the
/// background the other way) until they read well together.
fn readable_pair(bg: impl Into<Lab>, ink: impl Into<Lab>) -> (Color32, Color32) {
    let (mut bg, mut ink) = (bg.into(), ink.into());
    let up = ink.l >= bg.l;
    for _ in 0..100 {
        let (b, i) = (bg.to_color(), ink.to_color());
        if contrast(b, i) >= READABLE {
            return (b, i);
        }
        let step = if up { 0.02 } else { -0.02 };
        if (0.0..=1.0).contains(&(ink.l + step)) {
            ink = ink.with_l(ink.l + step);
        } else {
            bg = bg.with_l((bg.l - step).clamp(0.0, 1.0));
        }
    }
    (bg.to_color(), ink.to_color())
}

/// `a` mixed with `b` (`t` = 0 is all `a`).
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let ch = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgb(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()))
}

fn hue_distance(a: f32, b: f32) -> f32 {
    let d = (a - b).abs() % 360.0;
    d.min(360.0 - d)
}

/// From 0–255 sRGB to 0–1 linear light (from a table: the backdrop checks call it a lot).
fn srgb_to_linear(v: u8) -> f32 {
    static TABLE: std::sync::OnceLock<[f32; 256]> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        std::array::from_fn(|i| {
            let v = i as f32 / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        })
    })[usize::from(v)]
}

fn linear_to_srgb(v: f32) -> u8 {
    let v = if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    (v * 255.0).round().clamp(0.0, 255.0) as u8
}

/// WCAG relative luminance.
fn luminance(c: Color32) -> f32 {
    0.2126 * srgb_to_linear(c.r()) + 0.7152 * srgb_to_linear(c.g()) + 0.0722 * srgb_to_linear(c.b())
}

/// WCAG contrast ratio, from 1 to 21.
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// A color in `OKLab`: lightness from 0 to 1, and two color axes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Lab {
    l: f32,
    a: f32,
    b: f32,
}

impl std::ops::Add for Lab {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self {
            l: self.l + o.l,
            a: self.a + o.a,
            b: self.b + o.b,
        }
    }
}

impl std::ops::Mul<f32> for Lab {
    type Output = Self;
    fn mul(self, k: f32) -> Self {
        Self {
            l: self.l * k,
            a: self.a * k,
            b: self.b * k,
        }
    }
}

impl From<Color32> for Lab {
    fn from(c: Color32) -> Self {
        let [r, g, b] = [c.r(), c.g(), c.b()].map(srgb_to_linear);
        let l = (0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
        let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
        let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
        Self {
            l: 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
            a: 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
            b: 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
        }
    }
}

impl Lab {
    fn from_lch(l: f32, c: f32, hue: f32) -> Self {
        let h = hue.to_radians();
        Self {
            l,
            a: c * h.cos(),
            b: c * h.sin(),
        }
    }

    fn chroma(self) -> f32 {
        self.a.hypot(self.b)
    }

    /// Hue in degrees.
    fn hue(self) -> f32 {
        self.b.atan2(self.a).to_degrees().rem_euclid(360.0)
    }

    fn with_l(self, l: f32) -> Self {
        Self { l, ..self }
    }

    fn with_chroma(self, c: f32) -> Self {
        Self::from_lch(self.l, c, self.hue())
    }

    fn distance(self, o: Self) -> f32 {
        ((self.l - o.l).powi(2) + (self.a - o.a).powi(2) + (self.b - o.b).powi(2)).sqrt()
    }

    /// Linear RGB, possibly out of range.
    fn to_linear(self) -> [f32; 3] {
        let l = (self.l + 0.396_337_78 * self.a + 0.215_803_76 * self.b).powi(3);
        let m = (self.l - 0.105_561_346 * self.a - 0.063_854_17 * self.b).powi(3);
        let s = (self.l - 0.089_484_18 * self.a - 1.291_485_5 * self.b).powi(3);
        [
            4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
            -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
            -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
        ]
    }

    /// The closest sRGB color: same lightness and hue, less chroma if it doesn't fit.
    fn to_color(self) -> Color32 {
        let fits = |lab: Self| lab.to_linear().iter().all(|v| (-0.001..=1.001).contains(v));
        let mut lab = self;
        if !fits(lab) {
            let (mut lo, mut hi) = (0.0, self.chroma());
            for _ in 0..16 {
                let mid = (lo + hi) / 2.0;
                if fits(self.with_chroma(mid)) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            lab = self.with_chroma(lo);
        }
        let [r, g, b] = lab.to_linear().map(|v| linear_to_srgb(v.clamp(0.0, 1.0)));
        Color32::from_rgb(r, g, b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const N: usize = SAMPLE as usize;

    /// A cover drawn by `paint(x, y)`, with x and y from 0 to 1.
    fn cover(paint: impl Fn(f32, f32) -> [u8; 3]) -> CoverColors {
        let pixels = (0..N * N)
            .map(|i| {
                let [r, g, b] = paint((i % N) as f32 / N as f32, (i / N) as f32 / N as f32);
                Color32::from_rgb(r, g, b)
            })
            .collect();
        from_pixels(pixels)
    }

    fn assert_readable(s: &Scheme, what: &str) {
        for (name, (bg, ink)) in [
            ("focus", s.work),
            ("short break", s.short_break),
            ("long break", s.long_break),
        ] {
            let ratio = contrast(bg, ink);
            assert!(ratio >= READABLE, "{what}, {name}: contrast {ratio:.2}");
        }
    }

    #[test]
    fn oklab_round_trip() {
        for c in [
            Color32::from_rgb(238, 98, 0),
            Color32::from_rgb(29, 78, 137),
            Color32::from_rgb(128, 128, 128),
            Color32::from_rgb(10, 200, 90),
            Color32::WHITE,
            Color32::BLACK,
        ] {
            let back = Lab::from(c).to_color();
            for (a, b) in [(c.r(), back.r()), (c.g(), back.g()), (c.b(), back.b())] {
                assert!(a.abs_diff(b) <= 1, "{c:?} → {back:?}");
            }
        }
    }

    #[test]
    fn takes_every_color_from_a_rich_cover() {
        // Orange with a cream title, a dark brown figure and a pink sun: like the Sunset theme.
        let colors = cover(|x, y| match (x, y) {
            (_, y) if y < 0.15 => [247, 215, 148],
            (x, y) if x > 0.6 && y > 0.6 => [59, 26, 5],
            (x, y) if x < 0.3 && y > 0.7 => [251, 161, 126],
            _ => [238, 98, 0],
        });
        let s = &colors.scheme;
        assert_readable(s, "sunset cover");
        assert!(
            Lab::from(s.work.0).distance(Lab::from(Color32::from_rgb(238, 98, 0))) < 0.08,
            "orange focus, got {:?}",
            s.work.0
        );
        assert!(
            Lab::from(s.short_break.0).distance(Lab::from(Color32::from_rgb(247, 215, 148))) < 0.05,
            "cream short break, got {:?}",
            s.short_break.0
        );
        assert!(
            colors.from_cover >= 5,
            "from the cover: {}",
            colors.from_cover
        );
    }

    #[test]
    fn generates_what_a_plain_cover_lacks() {
        let colors = cover(|_, _| [40, 90, 160]);
        assert_readable(&colors.scheme, "plain blue");
        assert!(colors.from_cover < 6, "some colors generated");
        // The generated breaks keep the cover's hue.
        let hue = Lab::from(Color32::from_rgb(40, 90, 160)).hue();
        let short = Lab::from(colors.scheme.short_break.0);
        assert!(
            hue_distance(short.hue(), hue) < 30.0,
            "blue-ish short break"
        );
    }

    #[test]
    fn text_reads_well_on_any_cover() {
        // Random covers: a few blocks of random colors, with some noise.
        let mut seed = 0x2545_f491_u32;
        let mut rand = move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        };
        for round in 0..100 {
            let palette: Vec<[u8; 3]> = (0..1 + rand() % 5)
                .map(|_| {
                    let v = rand();
                    [v as u8, (v >> 8) as u8, (v >> 16) as u8]
                })
                .collect();
            let cut = (rand() % 100) as f32 / 100.0;
            let noise: Vec<u32> = (0..N * N).map(|_| rand()).collect();
            let colors = cover(|x, y| {
                let i = ((x + y * cut * 3.0) * palette.len() as f32) as usize % palette.len();
                let n = noise[((y * N as f32) as usize * N + (x * N as f32) as usize) % (N * N)];
                palette[i].map(|c| c.saturating_add((n % 12) as u8))
            });
            assert_readable(&colors.scheme, &format!("random cover {round}"));
        }
    }

    #[test]
    fn mosaic_follows_the_cover() {
        let colors = cover(|_, y| {
            if y < 0.5 {
                [30, 70, 160]
            } else {
                [230, 180, 20]
            }
        });
        let blue = Lab::from(Color32::from_rgb(30, 70, 160));
        let yellow = Lab::from(Color32::from_rgb(230, 180, 20));
        assert!(Lab::from(colors.tile(0.0, 0.0, 0.3, 0.3)).distance(blue) < 0.03);
        assert!(Lab::from(colors.tile(0.6, 0.7, 1.0, 1.0)).distance(yellow) < 0.03);
    }

    #[test]
    fn backdrops_stay_readable() {
        let colors = cover(|x, y| {
            if (x * 4.0) as u32 % 2 == (y * 4.0) as u32 % 2 {
                [250, 250, 250]
            } else {
                [10, 10, 10]
            }
        });
        for (phase, backdrop) in [
            (Phase::Work, Backdrop::Mosaic),
            (Phase::Work, Backdrop::Cover),
            (Phase::ShortBreak, Backdrop::Mosaic),
            (Phase::LongBreak, Backdrop::Cover),
        ] {
            let p = Palette::from_scheme(&colors.scheme, phase);
            let (p, strength) = colors.backdrop(p, backdrop, phase);
            assert!(contrast(p.ink, p.bg) >= READABLE);
            assert!(strength > 0.0, "the cover shows");
            let unreadable = colors
                .detail
                .iter()
                .filter(|&&c| contrast(p.ink, mix(p.bg, c, strength)) < READABLE)
                .count();
            assert!(
                unreadable * 100 <= colors.detail.len(),
                "{unreadable} unreadable pixels"
            );
        }
        let p = Palette::from_scheme(&colors.scheme, Phase::Work);
        let (p, strength) = colors.backdrop(p, Backdrop::Mosaic, Phase::Work);
        for c in &colors.swatches {
            assert!(contrast(p.ink, mix(p.bg, *c, strength)) >= READABLE);
        }
    }

    #[test]
    fn focus_looks_like_the_cover_and_breaks_stand_apart() {
        // A dark cover with a little light lettering, and its negative.
        let dark = cover(|x, y| {
            if y < 0.1 && x > 0.2 && x < 0.8 {
                [235, 230, 220]
            } else if x > 0.5 && y > 0.5 {
                [60, 20, 30]
            } else {
                [15, 15, 20]
            }
        });
        let light = cover(|x, y| {
            if y < 0.1 && x > 0.2 && x < 0.8 {
                [20, 25, 35]
            } else if x > 0.5 && y > 0.5 {
                [220, 200, 170]
            } else {
                [240, 238, 232]
            }
        });
        for (name, colors, dark_cover) in [("dark", &dark, true), ("light", &light, false)] {
            for backdrop in [Backdrop::Mosaic, Backdrop::Cover] {
                for phase in [Phase::Work, Phase::ShortBreak, Phase::LongBreak] {
                    let p = Palette::from_scheme(&colors.scheme, phase);
                    let (p, _) = colors.backdrop(p, backdrop, phase);
                    let dark_bg = Lab::from(p.bg).l < 0.5;
                    let expected = if phase == Phase::Work {
                        dark_cover
                    } else {
                        !dark_cover
                    };
                    assert_eq!(
                        dark_bg, expected,
                        "{name} cover, {phase:?}: background {:?}",
                        p.bg
                    );
                }
            }
        }
    }

    #[test]
    fn larger_deezer_covers() {
        assert_eq!(
            large_cover("https://cdn-images.dzcdn.net/images/cover/abc/250x250-000000-80-0-0.jpg"),
            "https://cdn-images.dzcdn.net/images/cover/abc/500x500-000000-80-0-0.jpg"
        );
        assert_eq!(large_cover("https://x/y.jpg"), "https://x/y.jpg");
    }
}
