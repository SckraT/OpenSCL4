//! One process-wide lock for every test that opens a window.
//!
//! The app's language is process-wide: a test that selects a translation changes the words the library
//! materializes and Slint's `@tr` bindings for the whole process, so another test's window would publish the words
//! the first one selected. Every test that starts a window takes this lock for its own test thread and keeps it
//! until the thread ends, so a window test never observes another test's language.

use std::sync::{Arc, Mutex, MutexGuard};

#[path = "bindings/tests/identifiers.rs"]
pub mod identifiers;

/// Installs the process-wide log capture once and returns the shared buffer.
///
/// The buffer lets a test check that no control identifier reaches the
/// logs. Other tests may write to the same buffer, so a test only checks for its own unique markers.
pub fn captured_logs() -> Arc<Mutex<Vec<u8>>> {
    use std::sync::OnceLock;
    static LOGS: OnceLock<Arc<Mutex<Vec<u8>>>> = OnceLock::new();
    struct Buffer(Arc<Mutex<Vec<u8>>>);
    impl std::io::Write for Buffer {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0
                .lock()
                .expect("the log buffer is not poisoned")
                .extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    LOGS.get_or_init(|| {
        let buffer = Arc::new(Mutex::new(Vec::new()));
        let writer = buffer.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(move || Buffer(Arc::clone(&writer)))
            .with_max_level(tracing::Level::TRACE)
            .finish();
        let _ = tracing::subscriber::set_global_default(subscriber);
        buffer
    })
    .clone()
}

/// The captured log text, so a test can check what the window wrote.
pub fn log_text() -> String {
    let bytes = captured_logs()
        .lock()
        .expect("the log buffer is not poisoned")
        .clone();
    String::from_utf8_lossy(&bytes).into_owned()
}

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
