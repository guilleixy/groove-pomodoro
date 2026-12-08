#![warn(clippy::all, rust_2018_idioms)]

mod app;
mod chameleon;
mod i18n;
mod music;
#[cfg(not(target_arch = "wasm32"))]
mod oauth;
mod player;
mod pomodoro;
mod prefs;
mod sound;
#[cfg(not(target_arch = "wasm32"))]
mod spotify;
mod theme;
#[cfg(not(target_arch = "wasm32"))]
mod tidal;
mod tray;
mod widgets;

pub use app::GrooveApp;
