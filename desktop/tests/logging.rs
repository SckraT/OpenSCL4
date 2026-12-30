//! Use a separate process because the desktop subscriber installs a global log bridge.

#[cfg(test)]
mod tests {
    use std::{io::Seek, sync::Mutex};

    #[test]
    fn desktop_logs_one_event_once_even_when_built_with_android() {
        // When Cargo unifies client features, Android's unconditional forwarding to log
        // would send a second copy back through the desktop subscriber's log bridge.
        let mut log = tempfile::tempfile().unwrap();
        tracing_subscriber::fmt()
            .with_writer(Mutex::new(log.try_clone().unwrap()))
            .init();

        tracing::warn!("one session event");

        log.rewind().unwrap();
        let output = std::io::read_to_string(log).unwrap();
        assert_eq!(output.matches("one session event").count(), 1, "{output}");
    }
}
