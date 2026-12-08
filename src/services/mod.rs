//! The music services the app talks to over the network.

#[cfg(not(target_arch = "wasm32"))]
pub mod oauth;
#[cfg(not(target_arch = "wasm32"))]
pub mod spotify;
#[cfg(not(target_arch = "wasm32"))]
pub mod tidal;
