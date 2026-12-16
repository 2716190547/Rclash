use gpui::Global;
use std::future::Future;
use std::sync::Arc;
use tokio::runtime::Runtime;
use tokio::task::JoinHandle;

/// Cancels the underlying Tokio task automatically when dropped (e.g. view/endpoint teardown).
pub struct AbortOnDropHandle<T = ()>(JoinHandle<T>);

impl<T> AbortOnDropHandle<T> {
    pub fn is_finished(&self) -> bool {
        self.0.is_finished()
    }

    pub fn new(handle: JoinHandle<T>) -> Self {
        Self(handle)
    }

    pub async fn join(mut self) -> Result<T, tokio::task::JoinError> {
        (&mut self.0).await
    }
}

impl<T> Drop for AbortOnDropHandle<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Global 2-worker Tokio runtime bridging async backend I/O into GPUI's foreground executor.
#[derive(Clone)]
pub struct TokioBridge {
    runtime: Arc<Runtime>,
}

impl Global for TokioBridge {}

impl TokioBridge {
    pub fn new() -> std::io::Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("rclash-tokio")
            .enable_all()
            .build()?;
        Ok(Self {
            runtime: Arc::new(runtime),
        })
    }

    pub fn spawn<F>(&self, fut: F) -> JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        self.runtime.spawn(fut)
    }

    pub fn spawn_cancellable<F>(&self, fut: F) -> AbortOnDropHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        AbortOnDropHandle::new(self.runtime.spawn(fut))
    }

    pub fn spawn_blocking<F, R>(&self, f: F) -> JoinHandle<R>
    where
        F: FnOnce() -> R + Send + 'static,
        R: Send + 'static,
    {
        self.runtime.spawn_blocking(f)
    }

    pub fn block_on<F: Future>(&self, fut: F) -> F::Output {
        self.runtime.block_on(fut)
    }
}
