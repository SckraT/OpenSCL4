//! One process-wide lock for every test that opens a window.
//!
//! The app's language is process-wide: a test that selects a translation changes the words the library
//! materializes and Slint's `@tr` bindings for the whole process, so another test's window would publish the words
//! the first one selected. Every test that starts a window takes this lock for its own test thread and keeps it
//! until the thread ends, so a window test never observes another test's language.

use std::sync::{Mutex, MutexGuard};

static WINDOW: Mutex<()> = Mutex::new(());

thread_local! {
    /// This test thread's lock, taken by the first window it opens and released when the test thread ends. A
    /// test that opens a second window (a restart) reuses it instead of locking the same mutex twice.
    static WINDOW_GUARD: std::cell::RefCell<Option<MutexGuard<'static, ()>>> =
        const { std::cell::RefCell::new(None) };
}

/// Takes the window lock for this test thread, or keeps the one it already holds.
///
/// A test thread that panicked while holding the lock poisons it; the guard is taken anyway, because it only
/// serializes the tests and carries no state a panicking test could have left inconsistent.
pub fn hold_window() {
    WINDOW_GUARD.with(|guard| {
        if guard.borrow().is_some() {
            return;
        }
        let held = WINDOW
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard.borrow_mut() = Some(held);
    });
}
