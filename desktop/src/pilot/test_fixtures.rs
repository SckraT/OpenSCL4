//! Shared test data for the desktop pilot's release-window tests.
//!
//! The measured states come from `core/data`: each frame is decoded by the driver that owns its layout. The window
//! helper installs the minimal software platform so a test can publish into the release window without a display.
//! Tests keep their own scenarios, seeds and assertions.

use openscl4_models::{DeviceState, ModelDriver};
use openscl4_protocol::FrameDecoder;

use crate::AppWindow;

/// Decodes one measured state frame from `core/data` with the driver that owns its layout.
pub(super) fn state_from_fixture(model: ModelDriver, bytes: &[u8]) -> DeviceState {
    let mut decoder = FrameDecoder::default();
    decoder.push(bytes);
    let frame = decoder
        .next_frame()
        .expect("the fixture frame decodes")
        .expect("a complete frame");
    model
        .decode_state(&frame.body)
        .expect("the fixture is valid for its driver")
}

/// The measured virtual Liberty 4 Pro state from `core/data`, decoded by its own driver.
pub(super) fn a3954_state() -> DeviceState {
    state_from_fixture(
        ModelDriver::A3954,
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../core/data/a3954-pilot-state.bin"
        )),
    )
}

/// The measured virtual P20i/P25i/R50i state from `core/data`, decoded by its own driver.
pub(super) fn a3949_state() -> DeviceState {
    state_from_fixture(
        ModelDriver::A3949,
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../core/data/a3949-pilot-state.bin"
        )),
    )
}

/// A release window on this test thread's software platform, so the tests need no display or window manager.
///
/// Takes the process-wide window lock for the test thread: Slint's translation selection is process-wide, so a
/// window test holds the lock while it runs. The caller seeds whatever state its scenario starts from.
pub(super) fn headless_window() -> AppWindow {
    crate::test_window::hold_window();
    use slint::platform::{
        Platform, PlatformError, WindowAdapter,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    };
    struct Headless;
    impl Platform for Headless {
        fn create_window_adapter(&self) -> Result<std::rc::Rc<dyn WindowAdapter>, PlatformError> {
            Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
        }
    }
    slint::platform::set_platform(Box::new(Headless))
        .expect("this test thread's Slint context is free");
    AppWindow::new().expect("the release window opens in tests")
}
