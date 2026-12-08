//! Requests in flight, for the UI to poll every frame.

use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// A request in flight. Poll it every frame.
pub struct Pending<T, E = String>(pub(crate) Receiver<Result<T, E>>);

impl<T, E: From<String>> Pending<T, E> {
    /// `None` while still waiting.
    pub fn poll(&self) -> Option<Result<T, E>> {
        match self.0.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(E::from("request dropped".to_owned()))),
        }
    }
}

/// Runs `job` on a thread of its own (on the web, which has none, right away), for the UI to
/// poll.
pub fn spawn<T: Send + 'static, E: Send + 'static>(
    ctx: &egui::Context,
    job: impl FnOnce() -> Result<T, E> + Send + 'static,
) -> Pending<T, E> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    let run = move || {
        tx.send(job()).ok();
        ctx.request_repaint();
    };
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::spawn(run);
    #[cfg(target_arch = "wasm32")]
    run();
    Pending(rx)
}
