//! The one modular session behind the window and tray.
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
    handle: Arc<Mutex<Option<Arc<SessionHandle>>>>,
}

impl SessionRef {
    pub(super) fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, Option<Arc<SessionHandle>>> {
        self.handle
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    /// Takes the handle of a session the worker opened.
    pub(super) fn set(&self, handle: SessionHandle) {
        *self.lock() = Some(Arc::new(handle));
    }

    /// Forgets the active session; a command submitted from now on reaches nothing.
    pub(super) fn clear(&self) {
        *self.lock() = None;
    }

    /// Borrowers share the same receiver. Cloning the underlying session
    /// handle for each UI action would create additional watch receivers.
    pub(super) fn handle(&self) -> Option<Arc<SessionHandle>> {
        self.lock().clone()
    }
}
