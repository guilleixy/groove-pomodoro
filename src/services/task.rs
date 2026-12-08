//! Requests in flight, for the UI to poll every frame.

use std::sync::mpsc::{Receiver, TryRecvError};

/// A request in flight. Poll it every frame.
pub struct Pending<T>(pub(crate) Receiver<Result<T, String>>);

impl<T> Pending<T> {
    /// `None` while still waiting.
    pub fn poll(&self) -> Option<Result<T, String>> {
        match self.0.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("request dropped".to_owned())),
        }
    }
}
