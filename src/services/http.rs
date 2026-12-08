//! Plain HTTP GETs, on the desktop and on the web.
//!
//! The desktop app uses plain HTTP requests. Browsers block those from other sites (Deezer's
//! API sends no CORS headers), so the web version asks for JSONP instead: a `<script>` whose
//! response calls one of our functions with the data.

/// GETs `url` and calls `on_done` with the response body.
#[cfg(not(target_arch = "wasm32"))]
pub fn get(url: &str, on_done: impl FnOnce(Result<Vec<u8>, String>) + Send + 'static) {
    ehttp::fetch(ehttp::Request::get(url), move |response| {
        on_done(response.and_then(|r| {
            if r.ok {
                Ok(r.bytes)
            } else {
                Err(format!("HTTP {} {}", r.status, r.status_text))
            }
        }));
    });
}

/// GETs `url` with JSONP and calls `on_done` with the response body.
#[cfg(target_arch = "wasm32")]
pub fn get(url: &str, on_done: impl FnOnce(Result<Vec<u8>, String>) + 'static) {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicU32, Ordering};

    use wasm_bindgen::{JsCast as _, JsValue, closure::Closure};

    static NEXT_ID: AtomicU32 = AtomicU32::new(0);
    let callback = format!("__groove_jsonp_{}", NEXT_ID.fetch_add(1, Ordering::Relaxed));

    let Some(window) = web_sys::window() else {
        return on_done(Err("no window".to_owned()));
    };
    let script = window
        .document()
        .and_then(|d| d.create_element("script").ok())
        .and_then(|e| e.dyn_into::<web_sys::HtmlScriptElement>().ok());
    let Some(script) = script else {
        return on_done(Err("can't create a script element".to_owned()));
    };

    // Called once: by the JSONP callback or by the script's error handler, whichever comes first.
    let finish = {
        let on_done = Rc::new(RefCell::new(Some(on_done)));
        let (window, script, callback) = (window.clone(), script.clone(), callback.clone());
        move |result: Result<Vec<u8>, String>| {
            script.remove();
            js_sys::Reflect::delete_property(&window, &JsValue::from_str(&callback)).ok();
            if let Some(on_done) = on_done.borrow_mut().take() {
                on_done(result);
            }
        }
    };
    let finish = Rc::new(finish);

    let on_data = {
        let finish = Rc::clone(&finish);
        Closure::once_into_js(move |data: JsValue| {
            let body = js_sys::JSON::stringify(&data)
                .ok()
                .and_then(|s| s.as_string())
                .map(String::into_bytes)
                .ok_or_else(|| "unreadable response".to_owned());
            finish(body);
        })
    };
    let on_error = Closure::once_into_js(move || finish(Err("network error".to_owned())));

    js_sys::Reflect::set(&window, &JsValue::from_str(&callback), &on_data).ok();
    script.set_onerror(Some(on_error.unchecked_ref()));
    script.set_src(&format!("{url}&output=jsonp&callback={callback}"));
    if let Some(body) = window.document().and_then(|d| d.body()) {
        body.append_child(&script).ok();
    }
}
