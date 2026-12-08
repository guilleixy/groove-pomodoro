//! The countdown outside the window: as text in the macOS menu bar, and as an icon with the
//! minutes left in the Windows notification area (it can only show icons, not text).
//! Clicking it brings the window back. Other platforms get nothing (Linux would need GTK).

use egui::Color32;

/// What the tray should show right now.
#[cfg_attr(
    not(any(target_os = "windows", target_os = "macos")),
    expect(dead_code, reason = "no tray on this platform")
)]
pub struct TrayView<'a> {
    /// `mm:ss` left.
    pub clock: &'a str,
    /// Whole minutes left, rounded up (what the Windows icon shows).
    pub minutes: u32,
    /// Hover text: time, phase and song.
    pub tooltip: &'a str,
    pub bg: Color32,
    pub ink: Color32,
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
pub use native::Tray;

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub use unsupported::Tray;

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
mod unsupported {
    #[derive(Default)]
    pub struct Tray;

    impl Tray {
        #[expect(
            clippy::unused_self,
            clippy::needless_pass_by_ref_mut,
            reason = "same API as the real tray"
        )]
        pub fn update(&mut self, _ctx: &egui::Context, _view: Option<&super::TrayView<'_>>) {}
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
mod native {
    use egui::Color32;
    use tray_icon::{Icon, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

    use super::TrayView;

    const ICON_SIZE: u32 = 32;

    #[derive(Default)]
    pub struct Tray {
        icon: Option<TrayIcon>,
        /// What's currently shown, to only touch the OS when it changes.
        shown: String,
    }

    impl Tray {
        /// Show `view` in the tray, or remove the tray icon when `view` is `None`.
        pub fn update(&mut self, ctx: &egui::Context, view: Option<&TrayView<'_>>) {
            let Some(view) = view else {
                self.icon = None; // dropping it removes it
                self.shown.clear();
                return;
            };

            let key = format!(
                "{}|{}|{:?}|{:?}",
                view.clock, view.tooltip, view.bg, view.ink
            );
            if key == self.shown && self.icon.is_some() {
                return;
            }

            if self.icon.is_none() {
                self.icon = create(ctx);
            }
            let Some(tray) = &self.icon else { return };

            if let Ok(icon) = Icon::from_rgba(render_icon(view), ICON_SIZE, ICON_SIZE) {
                tray.set_icon(Some(icon)).ok();
            }
            tray.set_tooltip(Some(view.tooltip)).ok();
            // Only macOS shows a title, next to the icon in the menu bar.
            tray.set_title(Some(view.clock));
            self.shown = key;
        }
    }

    fn create(ctx: &egui::Context) -> Option<TrayIcon> {
        // Clicking the tray icon brings the window back. This runs outside our frame loop,
        // so it also works while the window is minimized.
        let ctx = ctx.clone();
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            if let TrayIconEvent::Click {
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                ctx.request_repaint();
            }
        }));

        match TrayIconBuilder::new().build() {
            Ok(tray) => Some(tray),
            Err(err) => {
                log::warn!("Couldn't create the tray icon: {err}");
                None
            }
        }
    }

    /// macOS shows the time as text, so the icon is just a little record.
    /// Windows can't show text, so the icon holds the minutes left.
    fn render_icon(view: &TrayView<'_>) -> Vec<u8> {
        if cfg!(target_os = "macos") {
            record_icon(view.bg, view.ink)
        } else {
            minutes_icon(view.minutes, view.bg, view.ink)
        }
    }

    /// 3×5 pixel digits, one row per line, the 3 low bits are the columns.
    const DIGITS: [[u8; 5]; 10] = [
        [0b111, 0b101, 0b101, 0b101, 0b111],
        [0b010, 0b110, 0b010, 0b010, 0b111],
        [0b111, 0b001, 0b111, 0b100, 0b111],
        [0b111, 0b001, 0b111, 0b001, 0b111],
        [0b101, 0b101, 0b111, 0b001, 0b001],
        [0b111, 0b100, 0b111, 0b001, 0b111],
        [0b111, 0b100, 0b111, 0b101, 0b111],
        [0b111, 0b001, 0b001, 0b001, 0b001],
        [0b111, 0b101, 0b111, 0b101, 0b111],
        [0b111, 0b101, 0b111, 0b001, 0b111],
    ];

    struct Canvas(Vec<u8>);

    impl Canvas {
        fn new() -> Self {
            Self(vec![0; (ICON_SIZE * ICON_SIZE * 4) as usize])
        }

        fn set(&mut self, x: u32, y: u32, c: Color32) {
            if x < ICON_SIZE && y < ICON_SIZE {
                let i = ((y * ICON_SIZE + x) * 4) as usize;
                self.0[i..i + 4].copy_from_slice(&[c.r(), c.g(), c.b(), 255]);
            }
        }

        /// Fills pixels whose center is inside `inside(x, y)` (coordinates in pixels).
        fn fill(&mut self, c: Color32, inside: impl Fn(f32, f32) -> bool) {
            for y in 0..ICON_SIZE {
                for x in 0..ICON_SIZE {
                    if inside(x as f32 + 0.5, y as f32 + 0.5) {
                        self.set(x, y, c);
                    }
                }
            }
        }
    }

    /// A rounded square in the phase color with the minutes left in big pixel digits.
    pub(super) fn minutes_icon(minutes: u32, bg: Color32, ink: Color32) -> Vec<u8> {
        let mut canvas = Canvas::new();
        let size = ICON_SIZE as f32;
        let r = 6.0;
        canvas.fill(bg, |x, y| {
            let dx = (x - size / 2.0).abs() - (size / 2.0 - r);
            let dy = (y - size / 2.0).abs() - (size / 2.0 - r);
            dx.max(0.0).hypot(dy.max(0.0)) <= r
        });

        let text = minutes.min(99).to_string();
        let digits: Vec<usize> = text
            .bytes()
            .map(|b| usize::from(b.saturating_sub(b'0')).min(9))
            .collect();
        // Bigger cells for a single digit.
        let (cell, gap) = if digits.len() == 1 { (5, 0) } else { (4, 3) };
        let width = digits.len() as u32 * 3 * cell + (digits.len() as u32 - 1) * gap;
        let x0 = (ICON_SIZE - width) / 2;
        let y0 = (ICON_SIZE - 5 * cell) / 2;

        for (n, &digit) in digits.iter().enumerate() {
            let dx = x0 + n as u32 * (3 * cell + gap);
            for (row, bits) in DIGITS[digit].iter().enumerate() {
                for col in 0..3 {
                    if bits & (0b100 >> col) != 0 {
                        for py in 0..cell {
                            for px in 0..cell {
                                canvas.set(dx + col * cell + px, y0 + row as u32 * cell + py, ink);
                            }
                        }
                    }
                }
            }
        }
        canvas.0
    }

    /// A small record: a disc in the phase color with a label and spindle in the ink color.
    fn record_icon(bg: Color32, ink: Color32) -> Vec<u8> {
        let mut canvas = Canvas::new();
        let c = ICON_SIZE as f32 / 2.0;
        let dist = move |x: f32, y: f32| (x - c).hypot(y - c);
        canvas.fill(ink, move |x, y| dist(x, y) <= 15.0);
        canvas.fill(bg, move |x, y| dist(x, y) <= 6.0);
        canvas.fill(ink, move |x, y| dist(x, y) <= 1.6);
        canvas.0
    }
}

#[cfg(all(test, any(target_os = "windows", target_os = "macos")))]
mod tests {
    use egui::Color32;

    #[test]
    fn minutes_icon_draws_digits() {
        let icon = super::native::minutes_icon(25, Color32::BLACK, Color32::WHITE);
        assert_eq!(icon.len(), 32 * 32 * 4, "32×32 RGBA");
        let white = icon.chunks(4).filter(|p| p[..3] == [255, 255, 255]).count();
        // "2" and "5" each light 11 of their 15 cells, 4×4 pixels per cell.
        assert_eq!(white, 2 * 11 * 16, "digit pixels");
    }
}
