//! Accessibility invariants of the shared primitives.
//!
//! The window publishes an element to assistive technology from its own accessibility properties: the role, the
//! value, the value's minimum and maximum, the selected and the disabled state. The tests below read those properties
//! from the real components in a headless element tree instead of trusting the stylesheet to keep them bound, and they
//! read them through the same traversal an accessibility adapter uses: the shared input field announces its label, a
//! segmented choice and a drop-down row announce that they are checkable and which one is checked, the range slider
//! sets its value within the same step and bounds as dragging, a disabled button, choice and slider announce that they
//! are disabled while their enabled form stays enabled, and a settings row grows with its content so its action stays
//! inside the row.

#[cfg(test)]
mod headless {
    /// The accessibility tree of a component needs a platform before the first window of the test thread exists.
    /// Every test opens its own headless window; the window lock keeps the process-wide language of another test
    /// from changing the words these probes assert.
    ///
    /// The testing backend is the seam Slint's own element tests use: it gives the window a size, lays the tree out
    /// and exposes the elements the way an accessibility adapter reads them. It has no event loop, so timers and
    /// animations stay frozen; none of these invariants depends on them.
    pub fn install_platform() {
        crate::test_window::hold_window();
        i_slint_backend_testing::init_no_event_loop();
    }
}

#[cfg(test)]
mod progress_bar {
    use super::headless::install_platform;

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
        install_platform();
        let probe = ProgressProbe::new().expect("the probe window opens in tests");
        probe.show().expect("the probe window shows");
        assert_announced(&probe, 0.0, 0.0);
        assert_announced(&probe, 0.5, 0.5);
        assert_announced(&probe, 1.0, 1.0);
        // A page that hands over a device percentage or an out-of-range request is clamped, not announced raw.
        assert_announced(&probe, 50.0, 1.0);
        assert_announced(&probe, 1.5, 1.0);
        assert_announced(&probe, -0.5, 0.0);
    }
}

#[cfg(test)]
mod shared_input {
    use i_slint_backend_testing::{AccessibleRole, ElementQuery};

    use super::headless::install_platform;

    slint::slint! {
        import { TextField } from "../ui/components/basics.slint";

        export component InputProbe inherits Window {
            width: 360px;
            height: 120px;
            in-out property <string> value;
            out property <int> edits;
            out property <int> accepts;
            VerticalLayout {
                padding: 12px;
                field := TextField {
                    label: "Profile name";
                    placeholder: "My sound";
                    text <=> root.value;
                    edited => { root.edits += 1; }
                    accepted => { root.accepts += 1; }
                }
            }
        }
    }

    #[test]
    fn the_shared_input_publishes_its_accessible_label_and_value() {
        install_platform();
        let probe = InputProbe::new().expect("the probe window opens in tests");
        probe.show().expect("the probe window shows");
        let input = ElementQuery::from_root(&probe)
            .match_accessible_role(AccessibleRole::TextInput)
            .find_first()
            .expect("the field is one text input in the accessibility tree");
        assert_eq!(
            Some("Profile name"),
            input
                .accessible_label()
                .map(|label| label.to_string())
                .as_deref(),
            "the shared input announces the label the page gives it"
        );
        assert_eq!(
            Some("My sound"),
            input
                .accessible_placeholder_text()
                .map(|hint| hint.to_string())
                .as_deref(),
            "the hint stays available to assistive technology"
        );

        // A value written through the accessibility tree reaches the page like a typed one.
        input.set_accessible_value("Studio");
        assert_eq!(probe.get_value(), "Studio");
        assert_eq!(1, probe.get_edits());
    }
}

#[cfg(test)]
mod button {
    use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};

    use super::headless::install_platform;

    slint::slint! {
        import { Button } from "../ui/components/basics.slint";

        export component ButtonProbe inherits Window {
            in property <bool> button-enabled: true;
            out property <int> clicks;
            button := Button {
                text: "Start capture";
                enabled: root.button-enabled;
                clicked => { root.clicks += 1; }
            }
        }
    }

    fn button(probe: &ButtonProbe) -> ElementHandle {
        ElementQuery::from_root(probe)
            .match_accessible_role(AccessibleRole::Button)
            .find_first()
            .expect("the button is one button in the accessibility tree")
    }

    #[test]
    fn a_disabled_button_announces_its_disabled_state() {
        install_platform();
        let probe = ButtonProbe::new().expect("the probe window opens in tests");
        probe.show().expect("the probe window shows");

        // The drawn state is the announced state: the enabled button is enabled and performs its action...
        let enabled = button(&probe);
        assert_eq!(
            Some("Start capture"),
            enabled.accessible_label().as_deref(),
            "the button announces the word it draws"
        );
        assert_eq!(
            Some(true),
            enabled.accessible_enabled(),
            "an enabled button reports enabled"
        );
        enabled.invoke_accessible_default_action();
        assert_eq!(
            1,
            probe.get_clicks(),
            "an enabled button performs its default action"
        );

        // ... and a disabled button reports disabled and reaches no callback.
        probe.set_button_enabled(false);
        let disabled = button(&probe);
        assert_eq!(
            Some(false),
            disabled.accessible_enabled(),
            "a disabled button reports disabled instead of offering the action"
        );
        disabled.invoke_accessible_default_action();
        assert_eq!(
            1,
            probe.get_clicks(),
            "the default action of a disabled button does nothing"
        );
    }
}

#[cfg(test)]
mod segmented_choice {
    use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};

    use super::headless::install_platform;

    slint::slint! {
        import { Segmented } from "../ui/components/settings.slint";

        export component SegmentedProbe inherits Window {
            in-out property <int> index;
            in property <bool> options-enabled: true;
            choice := Segmented {
                enabled: root.options-enabled;
                options: ["Weekly", "Monthly"];
                index: root.index;
                label: "Report";
                chosen(i) => { root.index = i; }
            }
        }
    }

    fn option(probe: &SegmentedProbe, label: &str) -> ElementHandle {
        ElementQuery::from_root(probe)
            .match_accessible_role(AccessibleRole::Button)
            .find_all()
            .into_iter()
            .find(|element| element.accessible_label().as_deref() == Some(label))
            .unwrap_or_else(|| panic!("the segmented option {label} is in the accessibility tree"))
    }

    #[test]
    fn a_segmented_choice_announces_which_option_is_selected() {
        install_platform();
        let probe = SegmentedProbe::new().expect("the probe window opens in tests");
        probe.show().expect("the probe window shows");
        probe.set_index(1);

        let weekly = option(&probe, "Weekly");
        assert_eq!(
            Some(true),
            weekly.accessible_checkable(),
            "a segmented option tells assistive technology that it has a selected state"
        );
        assert_eq!(
            Some(false),
            weekly.accessible_checked(),
            "the option that is not chosen reports the drawn state"
        );
        assert_eq!(
            Some(true),
            weekly.accessible_enabled(),
            "an option of an enabled choice reports enabled"
        );

        let monthly = option(&probe, "Monthly");
        assert_eq!(Some(true), monthly.accessible_checkable());
        assert_eq!(
            Some(true),
            monthly.accessible_checked(),
            "the chosen option reports the drawn state"
        );
    }

    #[test]
    fn a_disabled_segmented_choice_announces_its_disabled_state() {
        install_platform();
        let probe = SegmentedProbe::new().expect("the probe window opens in tests");
        probe.show().expect("the probe window shows");
        probe.set_options_enabled(false);
        for label in ["Weekly", "Monthly"] {
            assert_eq!(
                Some(false),
                option(&probe, label).accessible_enabled(),
                "the option {label} of a disabled choice reports disabled"
            );
        }
        // The drawn state is the announced one in both directions, so enabling the choice again
        // makes the same options report enabled.
        probe.set_options_enabled(true);
        for label in ["Weekly", "Monthly"] {
            assert_eq!(
                Some(true),
                option(&probe, label).accessible_enabled(),
                "the option {label} of the enabled choice reports enabled again"
            );
        }
    }
}

#[cfg(test)]
mod dropdown_row {
    use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};

    use super::headless::install_platform;

    slint::slint! {
        import { Select } from "../ui/components/select.slint";

        export component DropdownProbe inherits Window {
            in-out property <int> index;
            select := Select {
                model: ["Alpha", "Beta"];
                current-index: root.index;
                label: "Mode";
                selected(i) => { root.index = i; }
            }
        }
    }

    fn row(probe: &DropdownProbe, label: &str) -> ElementHandle {
        ElementQuery::from_root(probe)
            .match_accessible_role(AccessibleRole::Button)
            .find_all()
            .into_iter()
            .find(|element| element.accessible_label().as_deref() == Some(label))
            .unwrap_or_else(|| panic!("the drop-down row {label} is in the accessibility tree"))
    }

    #[test]
    fn a_dropdown_row_announces_which_row_is_selected() {
        install_platform();
        let probe = DropdownProbe::new().expect("the probe window opens in tests");
        probe.show().expect("the probe window shows");
        probe.set_index(0);
        let combo = ElementQuery::from_root(&probe)
            .match_accessible_role(AccessibleRole::Combobox)
            .find_first()
            .expect("the select control is a combo box in the accessibility tree");
        combo.invoke_accessible_expand_action();

        let alpha = row(&probe, "Alpha");
        assert_eq!(
            Some(true),
            alpha.accessible_checkable(),
            "a drop-down row tells assistive technology that it has a selected state"
        );
        assert_eq!(
            Some(true),
            alpha.accessible_checked(),
            "the selected row reports the drawn state"
        );

        let beta = row(&probe, "Beta");
        assert_eq!(Some(true), beta.accessible_checkable());
        assert_eq!(Some(false), beta.accessible_checked());
    }
}

#[cfg(test)]
mod range_slider {
    use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};

    use super::headless::install_platform;

    slint::slint! {
        import { RangeSlider } from "../ui/components/range_slider.slint";

        export component SliderProbe inherits Window {
            in-out property <int> value;
            in property <bool> slider-enabled: true;
            out property <int> committed;
            out property <int> commits;

            slider := RangeSlider {
                minimum: 0;
                maximum: 10;
                step: 2;
                value: root.value;
                enabled: root.slider-enabled;
                label: "Level";
                committed(v) => {
                    root.committed = v;
                    root.commits += 1;
                    root.value = v;
                }
            }
        }
    }

    fn slider(probe: &SliderProbe) -> ElementHandle {
        ElementQuery::from_root(probe)
            .match_accessible_role(AccessibleRole::Slider)
            .find_first()
            .expect("the slider is one slider in the accessibility tree")
    }

    #[test]
    fn the_range_slider_sets_its_value_with_the_dragging_step_and_bounds() {
        install_platform();
        let probe = SliderProbe::new().expect("the probe window opens in tests");
        probe.show().expect("the probe window shows");
        probe.set_value(4);
        let slider = slider(&probe);
        assert_eq!(Some(0.0), slider.accessible_value_minimum());
        assert_eq!(Some(10.0), slider.accessible_value_maximum());
        assert_eq!(Some(2.0), slider.accessible_value_step());

        // A value the pointer could reach on the drag grid keeps that grid: 7 snaps to 8 at step 2.
        slider.set_accessible_value("7");
        assert_eq!(
            8,
            probe.get_committed(),
            "7 is set to the nearest drag step"
        );
        assert_eq!(1, probe.get_commits());
        assert_eq!(
            Some("8"),
            slider.accessible_value().as_deref(),
            "the announced value follows the confirmed one"
        );

        // The same bound and step as dragging: a request outside the range is clamped, and the grid still holds.
        slider.set_accessible_value("15");
        assert_eq!(
            10,
            probe.get_committed(),
            "the maximum bounds the requested value"
        );
        slider.set_accessible_value("-3");
        assert_eq!(
            0,
            probe.get_committed(),
            "the minimum bounds the requested value"
        );

        // A request that cannot be a number is not a value and must not write the setting.
        let commits = probe.get_commits();
        slider.set_accessible_value("high");
        assert_eq!(
            commits,
            probe.get_commits(),
            "an unparsable request writes nothing"
        );

        // Increment and decrement keep the same step as dragging.
        slider.invoke_accessible_increment_action();
        assert_eq!(2, probe.get_committed());
        slider.invoke_accessible_decrement_action();
        assert_eq!(0, probe.get_committed());
        assert_eq!(
            Some(true),
            slider.accessible_enabled(),
            "an enabled slider reports enabled"
        );
    }

    #[test]
    fn a_disabled_range_slider_announces_its_disabled_state() {
        install_platform();
        let probe = SliderProbe::new().expect("the probe window opens in tests");
        probe.show().expect("the probe window shows");
        probe.set_slider_enabled(false);
        assert_eq!(
            Some(false),
            slider(&probe).accessible_enabled(),
            "a disabled slider reports disabled instead of offering its value"
        );
    }

    #[test]
    fn the_range_slider_sets_its_value_in_a_comma_decimal_language() {
        install_platform();
        // The bundled translations are registered by the window's compilation unit, and the language selects the
        // decimal separator it formats and parses with.
        let _app =
            crate::AppWindow::new().expect("the app window registers the bundled translations");
        slint::select_bundled_translation("ru").expect("the Russian translation is bundled");
        // Most translated windows parse decimals with a comma, while the accessibility request always carries an
        // unlocalized number: the request must be converted to the language's form, not silently dropped.
        let probe = SliderProbe::new().expect("the probe window opens in tests");
        probe.show().expect("the probe window shows");
        probe.set_value(4);
        let slider = slider(&probe);

        slider.set_accessible_value("7.4");
        assert_eq!(
            8,
            probe.get_committed(),
            "7.4 is set to the nearest drag step in a comma language"
        );
        assert_eq!(probe.get_value(), 8, "the page received the allowed value");

        slider.set_accessible_value("14.6");
        assert_eq!(
            10,
            probe.get_committed(),
            "the maximum bounds the requested value in a comma language"
        );

        slint::select_bundled_translation("en").expect("the English source is selectable again");
    }
}

#[cfg(test)]
mod settings_row {
    use i_slint_backend_testing::{AccessibleRole, ElementQuery};

    use super::headless::install_platform;

    slint::slint! {
        import { SettingRowView } from "../ui/components/settings.slint";
        import { RowKind, SettingRow } from "../ui/types.slint";

        export component RowProbe inherits Window {
            width: 480px;
            height: 400px;
            in-out property <string> label;
            in-out property <string> reason;
            out property <length> row-height: row.height;
            out property <length> row-top: row.absolute-position.y;
            out property <length> row-bottom: row.absolute-position.y + row.height;
            out property <length> row-left: row.absolute-position.x;
            out property <length> row-right: row.absolute-position.x + row.width;
            VerticalLayout {
                padding: 20px;
                alignment: start;
                row := SettingRowView {
                    setting: {
                        id: "focus-mode",
                        kind: RowKind.toggle,
                        label: root.label,
                        enabled: true,
                        reason: root.reason,
                        checked: false,
                        options: [],
                        index: 0,
                        minimum: 0,
                        maximum: 0,
                        step: 0,
                        value: 0,
                        text: "",
                    };
                }
            }
        }
    }

    #[test]
    fn a_settings_row_grows_with_its_content_and_keeps_its_action_inside() {
        install_platform();
        let probe = RowProbe::new().expect("the probe window opens in tests");
        probe.show().expect("the probe window shows");
        probe.set_label("Mute".into());
        probe.set_reason("".into());
        let short = probe.get_row_height();

        probe.set_label("Обнаружение наушника в ухе и автоматическая пауза при извлечении".into());
        probe.set_reason("Недоступно, пока наушники не сообщили состояние обоих наушников.".into());
        probe.show().expect("the probe window relayouts");
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(50));
        let long = probe.get_row_height();
        assert!(
            long > short,
            "the row grows with the wrapped label and the reason ({short:?} -> {long:?})"
        );

        let switch = ElementQuery::from_root(&probe)
            .match_accessible_role(AccessibleRole::Switch)
            .find_first()
            .expect("the row's toggle is a switch in the accessibility tree");
        let position = switch.absolute_position();
        let size = switch.size();
        assert!(
            position.y >= probe.get_row_top() - 1.0
                && position.y + size.height <= probe.get_row_bottom() + 1.0,
            "the toggle stays inside the row that its label grew"
        );
        assert!(
            position.x >= probe.get_row_left() - 1.0
                && position.x + size.width <= probe.get_row_right() + 1.0,
            "the label and the reason do not push the toggle out of the row"
        );
    }
}
