//! The music services the app talks to over the network, and the requests in flight.

pub mod account;
pub mod deezer;
mod http;
#[cfg(not(target_arch = "wasm32"))]
pub mod oauth;
#[cfg(not(target_arch = "wasm32"))]
pub mod spotify;
pub mod task;
#[cfg(not(target_arch = "wasm32"))]
pub mod tidal;
