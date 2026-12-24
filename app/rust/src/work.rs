//! Work done in the background for a screen that waits for its answer.
use std::future::Future;
use tokio::sync::oneshot::{self, Receiver, error::TryRecvError};

/// One piece of work at a time. Starting another, or dropping this, cancels
/// the one before.
pub struct Job<T>(Option<Receiver<T>>);

impl<T> Default for Job<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T: Send + 'static> Job<T> {
    pub fn new(ctx: &eframe::egui::Context, work: impl Future<Output = T> + Send + 'static) -> Self {
        let (mut send, receive) = oneshot::channel();
        let ctx = ctx.clone();
        tokio::spawn(async move {
            tokio::select! {
                () = send.closed() => {}
                answer = work => {
                    let _ = send.send(answer);
                    ctx.request_repaint();
                }
            }
        });
        Self(Some(receive))
    }

    /// The answer, once.
    pub fn take(&mut self) -> Option<T> {
        let answer = self.0.as_mut()?.try_recv();
        if !matches!(answer, Err(TryRecvError::Empty)) {
            self.0 = None;
        }
        answer.ok()
    }

    pub fn busy(&self) -> bool {
        self.0.is_some()
    }
}
