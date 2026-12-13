//! The countdown in a small window that stays on top of the others, in the browser: a Document
//! Picture-in-Picture window (Chrome and Edge), with the clock, the phase, the song and a
//! play / pause button. Other browsers, and the desktop app, get nothing.
//!
//! A hidden tab stops drawing, so the app stops ticking while another tab is in front. The
//! floating window stays visible, so its own timer ticks the app (`on_tick`) meanwhile, with
//! the same clock as egui's frames.

use egui::Color32;

/// What the floating window shows.
#[cfg_attr(
    not(target_arch = "wasm32"),
    expect(dead_code, reason = "no floating window outside the browser")
)]
pub struct OverlayView<'a> {
    /// `mm:ss` left.
    pub clock: &'a str,
    pub phase: &'a str,
    /// The song playing, or the album's title outside focus blocks.
    pub line: &'a str,
    pub cover_url: &'a str,
    pub running: bool,
    pub bg: Color32,
    pub ink: Color32,
}

#[cfg(target_arch = "wasm32")]
pub use web::Overlay;

#[cfg(not(target_arch = "wasm32"))]
pub use unsupported::Overlay;

#[cfg(not(target_arch = "wasm32"))]
mod unsupported {
    #[derive(Default)]
    pub struct Overlay;

    #[expect(clippy::unused_self, reason = "same API as the browser's")]
    impl Overlay {
        pub fn supported() -> bool {
            false
        }

        pub fn is_open(&self) -> bool {
            false
        }

        pub fn open(
            &self,
            _on_tick: impl FnMut(f64) + 'static,
            _on_toggle: impl FnMut() + 'static,
        ) {
        }

        pub fn update(&self, _view: &super::OverlayView<'_>) {}
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use std::cell::RefCell;
    use std::rc::Rc;

    use wasm_bindgen::JsCast as _;
    use wasm_bindgen::JsValue;
    use wasm_bindgen::prelude::Closure;
    use web_sys::{Document, Element, Window};

    use super::OverlayView;

    /// How often the floating window ticks the app, in milliseconds.
    const TICK_MS: i32 = 250;

    const STYLE: &str = r#"
        html, body { margin: 0; height: 100%; }
        body {
            display: flex; align-items: center; gap: 14px; padding: 12px 16px;
            box-sizing: border-box; overflow: hidden;
            background: var(--bg); color: var(--ink);
            font-family: system-ui, -apple-system, "Segoe UI", sans-serif;
            transition: background 0.6s, color 0.6s;
        }
        #cover {
            width: 64px; height: 64px; flex: none; border-radius: 8px; object-fit: cover;
            box-shadow: 0 2px 10px rgb(0 0 0 / 0.25);
        }
        #cover[src=""] { display: none; }
        #text { flex: 1; min-width: 0; }
        #phase { font-size: 11px; font-weight: 700; letter-spacing: 0.12em; opacity: 0.75; }
        #clock {
            font-size: clamp(28px, 16vw, 64px); font-weight: 700; line-height: 1.05;
            font-variant-numeric: tabular-nums;
        }
        #line {
            font-size: 13px; opacity: 0.85;
            white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
        }
        #line:empty { display: none; }
        #toggle {
            width: 44px; height: 44px; flex: none; border: 0; border-radius: 50%; padding: 0;
            display: grid; place-items: center; cursor: pointer;
            background: var(--ink); color: var(--bg);
        }
        #toggle:hover { transform: scale(1.06); }
        #toggle svg { width: 18px; height: 18px; fill: currentColor; }
    "#;

    const PLAY: &str = r#"<svg viewBox="0 0 16 16"><path d="M4 2.5v11l9.5-5.5z"/></svg>"#;
    const PAUSE: &str =
        r#"<svg viewBox="0 0 16 16"><path d="M3.5 2.5h3v11h-3zM9.5 2.5h3v11h-3z"/></svg>"#;

    #[derive(Default)]
    pub struct Overlay {
        state: Rc<RefCell<State>>,
    }

    #[derive(Default)]
    struct State {
        /// The floating window, once the browser opened it.
        window: Option<Window>,
        /// Waiting for the browser to open it.
        opening: bool,
        /// What's shown, to only touch the page when it changes.
        shown: String,
        /// What its timer and its button call. Kept until the next window replaces them, since
        /// dropping one while it runs would break it.
        callbacks: Vec<Closure<dyn FnMut()>>,
    }

    impl State {
        fn window(&mut self) -> Option<&Window> {
            if self
                .window
                .as_ref()
                .is_some_and(|w| w.closed().unwrap_or(true))
            {
                self.window = None;
                self.shown.clear();
            }
            self.window.as_ref()
        }
    }

    /// The browser's `documentPictureInPicture`, if it has one.
    fn api() -> Option<JsValue> {
        let window = web_sys::window()?;
        let api = js_sys::Reflect::get(&window, &"documentPictureInPicture".into()).ok()?;
        (!api.is_undefined()).then_some(api)
    }

    impl Overlay {
        pub fn supported() -> bool {
            api().is_some()
        }

        pub fn is_open(&self) -> bool {
            let mut state = self.state.borrow_mut();
            state.opening || state.window().is_some()
        }

        /// Opens the floating window. Only works right after a click: browsers open it only
        /// for something the user did. `on_tick` runs a few times a second while it's open,
        /// with the time in egui's clock; `on_toggle` when its play / pause button is pressed.
        pub fn open(&self, on_tick: impl FnMut(f64) + 'static, on_toggle: impl FnMut() + 'static) {
            if self.is_open() {
                return;
            }
            let Some(api) = api() else { return };
            self.state.borrow_mut().opening = true;
            let state = Rc::clone(&self.state);
            wasm_bindgen_futures::spawn_local(async move {
                let window = request_window(&api).await;
                let mut state = state.borrow_mut();
                state.opening = false;
                let window = match window {
                    Ok(window) => window,
                    Err(err) => {
                        log::warn!("Couldn't open the floating window: {err:?}");
                        return;
                    }
                };
                match build(&window, on_tick, on_toggle) {
                    Ok(callbacks) => {
                        state.window = Some(window);
                        state.callbacks = callbacks;
                    }
                    Err(err) => {
                        log::warn!("Couldn't fill the floating window: {err:?}");
                        // Not left open and empty.
                        window.close().ok();
                    }
                }
            });
        }

        pub fn update(&self, view: &OverlayView<'_>) {
            let mut state = self.state.borrow_mut();
            let key = format!(
                "{}|{}|{}|{}|{}|{:?}|{:?}",
                view.clock, view.phase, view.line, view.cover_url, view.running, view.bg, view.ink
            );
            if key == state.shown {
                return;
            }
            let Some(document) = state.window().and_then(Window::document) else {
                return;
            };
            let (bg, ink) = (hex(view.bg), hex(view.ink));
            if let Some(body) = document.body() {
                body.set_attribute("style", &format!("--bg:{bg};--ink:{ink}"))
                    .ok();
            }
            let set_text = |id: &str, text: &str| {
                if let Some(el) = document.get_element_by_id(id) {
                    el.set_text_content(Some(text));
                }
            };
            set_text("phase", view.phase);
            set_text("clock", view.clock);
            set_text("line", view.line);
            document.set_title(view.clock);
            if let Some(cover) = document.get_element_by_id("cover") {
                if cover.get_attribute("src").as_deref() != Some(view.cover_url) {
                    cover.set_attribute("src", view.cover_url).ok();
                }
            }
            if let Some(toggle) = document.get_element_by_id("toggle") {
                toggle.set_inner_html(if view.running { PAUSE } else { PLAY });
            }
            state.shown = key;
        }
    }

    async fn request_window(api: &JsValue) -> Result<Window, JsValue> {
        let options = js_sys::Object::new();
        js_sys::Reflect::set(&options, &"width".into(), &320.into())?;
        js_sys::Reflect::set(&options, &"height".into(), &120.into())?;
        let request: js_sys::Function =
            js_sys::Reflect::get(api, &"requestWindow".into())?.dyn_into()?;
        let promise: js_sys::Promise = request.call1(api, &options)?.dyn_into()?;
        // Not `dyn_into`: the window comes from another page, so it isn't an `instanceof`
        // this page's `Window`, and the check would always fail.
        Ok(wasm_bindgen_futures::JsFuture::from(promise)
            .await?
            .unchecked_into())
    }

    /// Fills the new window and starts its timer.
    fn build(
        window: &Window,
        mut on_tick: impl FnMut(f64) + 'static,
        on_toggle: impl FnMut() + 'static,
    ) -> Result<Vec<Closure<dyn FnMut()>>, JsValue> {
        let document = window.document().ok_or("no document")?;
        let head = document.head().ok_or("no head")?;
        let body = document.body().ok_or("no body")?;

        let style = document.create_element("style")?;
        style.set_text_content(Some(STYLE));
        head.append_child(&style)?;

        let cover = element(&document, "img", "cover")?;
        cover.set_attribute("src", "")?;
        cover.set_attribute("alt", "")?;
        let text = element(&document, "div", "text")?;
        for id in ["phase", "clock", "line"] {
            let line = element(&document, "div", id)?;
            text.append_child(&line)?;
        }
        let toggle = element(&document, "button", "toggle")?;
        for child in [&cover, &text, &toggle] {
            body.append_child(child)?;
        }

        let on_toggle: Closure<dyn FnMut()> = Closure::new(on_toggle);
        toggle.add_event_listener_with_callback("click", on_toggle.as_ref().unchecked_ref())?;
        let on_tick: Closure<dyn FnMut()> = Closure::new(move || on_tick(eframe::web::now_sec()));
        window.set_interval_with_callback_and_timeout_and_arguments_0(
            on_tick.as_ref().unchecked_ref(),
            TICK_MS,
        )?;
        Ok(vec![on_toggle, on_tick])
    }

    fn element(document: &Document, tag: &str, id: &str) -> Result<Element, JsValue> {
        let el = document.create_element(tag)?;
        el.set_id(id);
        Ok(el)
    }

    fn hex(c: egui::Color32) -> String {
        format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
    }
}
