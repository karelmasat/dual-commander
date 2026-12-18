//! Wake-up signal from background threads (file operations, Find Files, the
//! drive monitor) to the UI.
//!
//! The workers only share their progress through `Arc<Mutex<..>>`; a
//! [`Notifier`] tells the UI that something changed so it redraws without
//! waiting for its next timer tick. The UI side decides what a notification
//! does (in the application: wake a task on the GPUI main thread).

use std::sync::Arc;

#[derive(Clone, Default)]
pub struct Notifier(Option<Arc<dyn Fn() + Send + Sync>>);

impl Notifier {
    /// A notifier that calls `f` (from whatever thread notifies).
    pub fn new(f: impl Fn() + Send + Sync + 'static) -> Self {
        Notifier(Some(Arc::new(f)))
    }

    /// A notifier that does nothing: for tests, which poll instead.
    pub fn noop() -> Self {
        Notifier(None)
    }

    pub fn notify(&self) {
        if let Some(f) = &self.0 {
            f();
        }
    }
}

impl std::fmt::Debug for Notifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() { "Notifier" } else { "Notifier(noop)" })
    }
}
