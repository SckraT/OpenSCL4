//! The one modular session behind the release window's `--desktop-pilot` backend.
//!
//! The lifecycle worker owns opening, switching and closing; it hands the window the handle of the session it just
//! opened. Every action reads the handle from here instead of keeping one of its own, and a new attempt clears it
//! before the previous session is closed, so a command cannot be stamped with a session the window no longer shows.
//! There is exactly one handle and one snapshot subscription at a time.

use std::sync::{Arc, Mutex, MutexGuard};

use openscl4_session::SessionHandle;

/// The handle of the active session, shared by the window's actions.
#[derive(Clone, Default)]
pub(super) struct SessionRef {
    handle: Arc<Mutex<Option<SessionHandle>>>,
}

impl SessionRef {
    pub(super) fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, Option<SessionHandle>> {
        self.handle
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    /// Takes the handle of a session the worker opened.
    pub(super) fn set(&self, handle: SessionHandle) {
        *self.lock() = Some(handle);
    }

    /// Forgets the active session; a command submitted from now on reaches nothing.
    pub(super) fn clear(&self) {
        *self.lock() = None;
    }

    /// The active session, if one is open.
    pub(super) fn handle(&self) -> Option<SessionHandle> {
        self.lock().clone()
    }
}
