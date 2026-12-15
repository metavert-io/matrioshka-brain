//! Child tasks that stop when their owner does.

use std::future::Future;

use tokio::task::AbortHandle;

/// Spawned tasks aborted when this is dropped, whether the owner returns or
/// is itself aborted.
#[derive(Default)]
pub struct Children(Vec<AbortHandle>);

impl Children {
    pub fn spawn<F>(&mut self, f: F)
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        self.0.push(tokio::spawn(f).abort_handle());
    }
}

impl Drop for Children {
    fn drop(&mut self) {
        for h in &self.0 {
            h.abort();
        }
    }
}
