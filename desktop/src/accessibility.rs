//! Accessibility invariants of the shared primitives.
//!
//! The window publishes an element to assistive technology from its own accessibility properties: the role, the
//! value, and the value's minimum and maximum. A progress indicator announces a number, so assistive technology
//! needs the range that number is relative to: a raw 0…100 device percentage announced while the element declares
//! no range (or a 0…1 one) is a value the announced range cannot explain. The shared `ProgressBar` therefore draws,
//! announces and bounds the same 0…1 fraction, and this test reads those properties from the real component instead
//! of trusting the stylesheet to keep clamping them.

#[cfg(test)]
mod progress_bar {
    use slint::platform::{
        Platform, PlatformError, WindowAdapter,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    };

    // A test-only compilation unit around the shared component: the probe forwards the item properties the
    // accessibility adapter publishes, so the assertions cannot pass by re-implementing the clamp in Rust.
    slint::slint! {
        import { ProgressBar } from "../ui/components/basics.slint";

        export component ProgressProbe inherits Window {
            in property <float> progress;
            out property <float> announced-progress: bar.announced-progress;
            out property <string> reported-value: bar.accessible-value;
            out property <float> reported-minimum: bar.accessible-value-minimum;
            out property <float> reported-maximum: bar.accessible-value-maximum;
            bar := ProgressBar { progress: root.progress; }
        }
    }

    /// Opens the probe window once per test thread and returns it; the platform must be installed before the
    /// first window of the thread is created.
    fn open_probe() -> ProgressProbe {
        struct Headless;
        impl Platform for Headless {
            fn create_window_adapter(
                &self,
            ) -> Result<std::rc::Rc<dyn WindowAdapter>, PlatformError> {
                Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
            }
        }
        crate::test_window::hold_window();
        slint::platform::set_platform(Box::new(Headless))
            .expect("this test thread's Slint context is free");
        ProgressProbe::new().expect("the probe window opens in tests")
    }

    /// The announced value as the adapter publishes it: the accessibility value is a string property.
    fn reported_value(probe: &ProgressProbe) -> f32 {
        probe
            .get_reported_value()
            .to_string()
            .parse()
            .expect("the accessibility value is a number")
    }

    fn assert_announced(probe: &ProgressProbe, progress: f32, announced: f32) {
        probe.set_progress(progress);
        assert_eq!(
            announced,
            probe.get_announced_progress(),
            "progress {progress} is drawn as {announced}"
        );
        assert_eq!(
            0.0,
            probe.get_reported_minimum(),
            "the announced range starts at 0"
        );
        assert_eq!(
            1.0,
            probe.get_reported_maximum(),
            "the announced range ends at 1"
        );
        let value = reported_value(probe);
        assert_eq!(
            announced, value,
            "progress {progress} is announced as {value}"
        );
        assert!(
            (0.0..=1.0).contains(&value),
            "the announced value {value} stays inside the range for progress {progress}"
        );
    }

    #[test]
    fn the_progress_bar_announces_a_clamped_fraction_between_zero_and_one() {
        let probe = open_probe();
        assert_announced(&probe, 0.0, 0.0);
        assert_announced(&probe, 0.5, 0.5);
        assert_announced(&probe, 1.0, 1.0);
        // A page that hands over a device percentage or an out-of-range request is clamped, not announced raw.
        assert_announced(&probe, 50.0, 1.0);
        assert_announced(&probe, 1.5, 1.0);
        assert_announced(&probe, -0.5, 0.0);
    }
}
