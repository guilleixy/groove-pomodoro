//! Logging in to a music service in the browser: OAuth with PKCE (so no secret ships with the
//! app), with the service sending the user back to a tiny server on [`REDIRECT_URI`]. Shared
//! by `spotify` and `tidal`. Every call here blocks: run them off the UI thread.

use std::io::{BufRead as _, BufReader, Write as _};
use std::net::TcpListener;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use serde_json::Value;
use sha2::Digest as _;

use crate::domain::music::url_encode;

/// Where the service sends the user back after they log in. It has to be listed, exactly like
/// this, in the app's settings in the service's developer dashboard.
pub const REDIRECT_URI: &str = "http://127.0.0.1:43117/callback";
const REDIRECT_ADDR: &str = "127.0.0.1:43117";

/// How long the user has to log in in the browser.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(300);

/// What went wrong asking for tokens.
#[derive(Debug)]
pub enum TokenError {
    /// The code or refresh token is no longer valid: log in again.
    InvalidGrant,
    Other(String),
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn random_text(len: usize) -> String {
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let mut bytes = vec![0_u8; len];
    if getrandom::fill(&mut bytes).is_err() {
        // Never seen in practice; a time-based fallback is still unique per login.
        let seed = now_secs().to_le_bytes();
        for (i, b) in bytes.iter_mut().enumerate() {
            *b = seed[i % 8].wrapping_mul(31).wrapping_add(i as u8);
        }
    }
    bytes
        .iter()
        .map(|b| char::from(CHARS[usize::from(*b) % CHARS.len()]))
        .collect()
}

/// The PKCE challenge of `verifier`: its SHA-256, in URL-safe base64 without padding.
fn challenge(verifier: &str) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(verifier))
}

fn form(pairs: &[(&str, &str)]) -> Vec<u8> {
    pairs
        .iter()
        .map(|(k, v)| format!("{k}={}", url_encode(v)))
        .collect::<Vec<_>>()
        .join("&")
        .into_bytes()
}

/// Asks the token endpoint `url` for tokens with `pairs` (a login code or a refresh token).
pub fn token_request(url: &str, pairs: &[(&str, &str)]) -> Result<Value, TokenError> {
    let mut request = ehttp::Request::post(url, form(pairs));
    request.headers.headers.retain(|(k, _)| k != "Content-Type");
    request
        .headers
        .insert("Content-Type", "application/x-www-form-urlencoded");
    let response = ehttp::fetch_blocking(&request).map_err(TokenError::Other)?;
    let body: Value = serde_json::from_slice(&response.bytes).unwrap_or(Value::Null);
    if !response.ok {
        let reason = body["error"].as_str().unwrap_or_default();
        return Err(if reason == "invalid_grant" {
            TokenError::InvalidGrant
        } else {
            TokenError::Other(format!(
                "HTTP {} {}",
                response.status,
                body["error_description"].as_str().unwrap_or(reason)
            ))
        });
    }
    Ok(body)
}

/// A login in the browser: what to send with the code it brings back.
pub struct Login {
    pub code: String,
    /// The PKCE verifier, for the token request.
    pub verifier: String,
}

/// Opens `authorize` (the service's login page, without the PKCE and redirect parameters)
/// in the browser and waits for the user to come back with a login code. `service` names the
/// service on the page the browser lands on.
pub fn login(ctx: &egui::Context, authorize: &str, service: &str) -> Result<Login, String> {
    let listener = TcpListener::bind(REDIRECT_ADDR)
        .map_err(|e| format!("can't listen on {REDIRECT_ADDR}: {e}"))?;
    listener.set_nonblocking(true).ok();

    let verifier = random_text(64);
    let state = random_text(16);
    let url = format!(
        "{authorize}&redirect_uri={}&state={state}&code_challenge_method=S256&code_challenge={}",
        url_encode(REDIRECT_URI),
        challenge(&verifier),
    );
    ctx.open_url(egui::OpenUrl::new_tab(url));
    ctx.request_repaint();

    let code = wait_for_code(&listener, &state, service)?;
    Ok(Login { code, verifier })
}

/// Serves the page the service sends the browser back to, and returns the login code in it.
fn wait_for_code(listener: &TcpListener, state: &str, service: &str) -> Result<String, String> {
    let deadline = Instant::now() + LOGIN_TIMEOUT;
    loop {
        if Instant::now() > deadline {
            return Err("the login timed out".to_owned());
        }
        let mut stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            Err(err) => return Err(err.to_string()),
        };
        stream.set_nonblocking(false).ok();
        stream.set_read_timeout(Some(Duration::from_secs(5))).ok();
        let mut line = String::new();
        BufReader::new(&stream).read_line(&mut line).ok();
        // `GET /callback?code=…&state=… HTTP/1.1`
        let Some(query) = line
            .split_whitespace()
            .nth(1)
            .and_then(|path| path.strip_prefix("/callback?"))
        else {
            // The browser asking for a favicon, say.
            respond(&mut stream, "404 Not Found", "");
            continue;
        };
        let param = |name: &str| {
            query
                .split('&')
                .filter_map(|pair| pair.split_once('='))
                .find(|(k, _)| *k == name)
                .map(|(_, v)| v.to_owned())
        };
        let ok = param("state").as_deref() == Some(state);
        let result = match (ok, param("code"), param("error")) {
            (true, Some(code), _) => Ok(code),
            (_, _, Some(error)) => Err(format!("{service} said: {error}")),
            _ => Err(format!("unexpected answer from {service}")),
        };
        let page = if result.is_ok() {
            format!(
                "<h2>Groove Pomodoro is connected to {service}.</h2><p>You can close this tab.</p>"
            )
        } else {
            format!(
                "<h2>Groove Pomodoro couldn't connect to {service}.</h2><p>Try again from the app.</p>"
            )
        };
        respond(&mut stream, "200 OK", &page);
        return result;
    }
}

fn respond(stream: &mut std::net::TcpStream, status: &str, body: &str) {
    let page = format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>Groove Pomodoro</title></head>\
         <body style=\"font-family:sans-serif;text-align:center;margin-top:20vh\">{body}</body></html>"
    );
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{page}",
        page.len()
    );
    stream.write_all(response.as_bytes()).ok();
}

/// Runs `job` on a thread of its own, for the UI to poll.
pub fn spawn<T: Send + 'static, E: std::fmt::Display>(
    ctx: &egui::Context,
    job: impl FnOnce() -> Result<T, E> + Send + 'static,
) -> crate::domain::music::Pending<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        tx.send(job().map_err(|e| e.to_string())).ok();
        ctx.request_repaint();
    });
    crate::domain::music::Pending(rx)
}

/// A client id built in from the environment at build time (see `build.rs`), if it's set.
pub fn built_in(id: Option<&'static str>) -> Option<&'static str> {
    id.map(str::trim).filter(|id| !id.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_challenge() {
        // SHA-256, in URL-safe base64 without padding (worked out with Python's hashlib).
        assert_eq!(
            challenge("dBjftJeZ4CVP-mJ92K-1q7_1gCaJHGfvEMXVjmc-7r4"),
            "3laciL7bYyXXqSP4ZxwdrezGXkhENhU_SopX9alRysI"
        );
    }
}
