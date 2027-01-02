//! Accessibility invariants of the shared primitives.
//!
//! The window publishes an element to assistive technology from its own accessibility properties: the role, the
//! value, the value's minimum and maximum, the selected and the disabled state. The tests below read those properties
//! from the real components in a headless element tree instead of trusting the stylesheet to keep them bound, and they
//! read them through the same traversal an accessibility adapter uses: the shared input field announces its label, a
//! segmented choice and a drop-down row announce that they are checkable and which one is checked, the range slider
//! sets its value within the same step and bounds as dragging, a disabled button, choice and slider announce that they
//! are disabled while their enabled form stays enabled, and a settings row grows with its content so its action stays
//! inside the row. The same tree reports the geometry the managed layouts produce, so the page heading's breadcrumb
//! test reads the vertical centres of the device-name link, the chevron and the section name instead of trusting a
//! coordinate formula to keep them on one line, and the segmented choice's focus-ring test reads the rectangle the
//! focused option draws and checks that it wraps that option, not the whole group. The destructive confirmations'
//! test reads the three exported dialogs through `AppState` and checks their words, accessible buttons and button
//! order, then invokes Cancel, Close and the action to check that each clears its own field and runs its own action.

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
mod confirm_dialogs {
    //! #312: the three destructive confirmations share `ConfirmDialog`; their words, accessible roles, button order
    //! and state wiring must stay the ones each page had. The test opens each exported dialog through the window's
    //! own `AppState` flag and reads the accessibility tree, so a swapped action, a lost label or an extra button
    //! fails here. It also invokes the tree's default actions, which is how an assistive-technology client clicks a
    //! button: Close and Cancel must only clear the dialog's field, and the action must call its own `Actions`
    //! callback once with the original value and then clear the field.

    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::Duration;

    use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};
    use slint::ComponentHandle;

    use super::headless::install_platform;
    use crate::{Actions, AppState, AppWindow};

    const FORGET_MAC: &str = "AA:BB:CC:DD:EE:FF";
    const FORGET_NAME: &str = "Studio Headphones";
    const PROFILE_NAME: &str = "304 road";
    const PRESET_NAME: &str = "304 preset";

    const FORGET_DESCRIPTION_COMPUTER: &str = "The device leaves this list together with its profiles and presets in the app. Its pairing with this computer stays.";
    const FORGET_DESCRIPTION_WINDOWS: &str = "The device leaves this list together with its profiles and presets in the app. Its pairing with Windows stays.";
    const PROFILE_DESCRIPTION: &str = "Are you sure you want to delete “304 road”?";
    const PRESET_DESCRIPTION: &str =
        "Delete “304 preset”? Your current device settings will be kept.";

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Dialog {
        Forget,
        Profile,
        Preset,
    }

    impl Dialog {
        const ALL: [Self; 3] = [Self::Forget, Self::Profile, Self::Preset];

        fn field(self) -> &'static str {
            match self {
                Self::Forget => "confirm-forget-mac",
                Self::Profile => "eq-deleting",
                Self::Preset => "deleting-preset",
            }
        }

        fn title(self) -> String {
            match self {
                Self::Forget => format!("Forget {FORGET_NAME}?"),
                Self::Profile => "Delete equalizer profile?".into(),
                Self::Preset => "Delete preset?".into(),
            }
        }

        fn description(self, linux: bool) -> String {
            match self {
                Self::Forget => {
                    if linux {
                        FORGET_DESCRIPTION_COMPUTER
                    } else {
                        FORGET_DESCRIPTION_WINDOWS
                    }
                }
                Self::Profile => PROFILE_DESCRIPTION,
                Self::Preset => PRESET_DESCRIPTION,
            }
            .into()
        }

        fn action(self) -> &'static str {
            match self {
                Self::Forget => "Forget",
                Self::Profile | Self::Preset => "Delete",
            }
        }

        fn write_open_state(self, window: &AppWindow) {
            let state = window.global::<AppState>();
            match self {
                Self::Forget => {
                    state.set_confirm_forget_mac(FORGET_MAC.into());
                    state.set_confirm_forget_name(FORGET_NAME.into());
                }
                Self::Profile => state.set_eq_deleting(PROFILE_NAME.into()),
                Self::Preset => state.set_deleting_preset(crate::PresetTarget {
                    name: PRESET_NAME.into(),
                    token: "displayed".into(),
                }),
            }
        }

        fn state(self, window: &AppWindow) -> String {
            match self {
                Self::Forget => window
                    .global::<AppState>()
                    .get_confirm_forget_mac()
                    .to_string(),
                Self::Profile => window.global::<AppState>().get_eq_deleting().to_string(),
                Self::Preset => window
                    .global::<AppState>()
                    .get_deleting_preset()
                    .name
                    .to_string(),
            }
        }
    }

    fn settle(window: &AppWindow) {
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(50));
        window.show().expect("the window relayouts");
    }

    fn show_window() -> AppWindow {
        install_platform();
        let window = AppWindow::new().expect("the release window opens in tests");
        slint::select_bundled_translation("en")
            .expect("the window registers its bundled translations");
        window
            .window()
            .set_size(slint::LogicalSize::new(1280.0, 820.0));
        window.show().expect("the window shows");
        settle(&window);
        window
    }

    fn open_dialog(window: &AppWindow, dialog: Dialog) {
        let state = window.global::<AppState>();
        state.set_confirm_forget_mac("".into());
        state.set_eq_deleting("".into());
        state.set_deleting_preset(crate::PresetTarget::default());
        dialog.write_open_state(window);
        settle(window);
    }

    fn all_elements(window: &AppWindow) -> Vec<ElementHandle> {
        ElementQuery::from_root(window)
            .match_predicate(|_| true)
            .find_all()
    }

    fn buttons(window: &AppWindow) -> Vec<ElementHandle> {
        ElementQuery::from_root(window)
            .match_accessible_role(AccessibleRole::Button)
            .find_all()
    }

    fn button_labels(window: &AppWindow) -> Vec<String> {
        buttons(window)
            .iter()
            .map(|button| button.accessible_label().unwrap_or_default().to_string())
            .collect()
    }

    fn button(window: &AppWindow, label: &str) -> ElementHandle {
        buttons(window)
            .into_iter()
            .find(|button| button.accessible_label().as_deref() == Some(label))
            .unwrap_or_else(|| {
                panic!(
                    "the accessibility tree has the {label:?} button: {:?}",
                    button_labels(window)
                )
            })
    }

    fn position(window: &AppWindow, role: AccessibleRole, label: &str) -> usize {
        all_elements(window)
            .iter()
            .position(|element| {
                element.accessible_role() == Some(role)
                    && element.accessible_label().as_deref() == Some(label)
            })
            .unwrap_or_else(|| {
                panic!(
                    "the accessibility tree has {role:?} {label:?}: {:?}",
                    all_elements(window)
                        .iter()
                        .filter_map(|element| element
                            .accessible_label()
                            .map(|label| format!("{:?} {label:?}", element.accessible_role())))
                        .collect::<Vec<_>>()
                )
            })
    }

    /// The negative "Delete" dialog shares the Profile dialog's action label, and Slint drops the old dialog from the
    /// tree when its state is cleared, so one button of each label is present and exactly three buttons were added.
    #[test]
    fn the_three_destructive_confirmations_publish_their_words_roles_and_button_order() {
        let window = show_window();
        let baseline_buttons = button_labels(&window);
        let baseline_regions = all_elements(&window)
            .iter()
            .filter(|element| element.accessible_role() == Some(AccessibleRole::Region))
            .count();
        let state = window.global::<AppState>();

        for linux in [false, true] {
            state.set_linux(linux);
            for dialog in Dialog::ALL {
                open_dialog(&window, dialog);
                let title = dialog.title();
                let description = dialog.description(linux);
                let action = dialog.action();

                let labels = button_labels(&window);
                for label in ["Close", "Cancel", action] {
                    assert_eq!(
                        1,
                        labels.iter().filter(|other| *other == label).count(),
                        "the {} dialog ({linux}) has one {label:?} button: {labels:?}",
                        dialog.field(),
                    );
                }
                assert_eq!(
                    baseline_buttons.len() + 3,
                    labels.len(),
                    "the {} dialog ({linux}) adds only Close, Cancel and its action: {labels:?}",
                    dialog.field(),
                );
                let regions = all_elements(&window)
                    .iter()
                    .filter(|element| element.accessible_role() == Some(AccessibleRole::Region))
                    .count();
                assert_eq!(
                    baseline_regions,
                    regions,
                    "the {} dialog ({linux}) adds no region landmark",
                    dialog.field(),
                );

                // The tree reads title, Close, description, Cancel, action, in that order.
                let order = [
                    (AccessibleRole::Text, title.as_str()),
                    (AccessibleRole::Button, "Close"),
                    (AccessibleRole::Text, description.as_str()),
                    (AccessibleRole::Button, "Cancel"),
                    (AccessibleRole::Button, action),
                ];
                let positions: Vec<usize> = order
                    .iter()
                    .map(|(role, label)| position(&window, *role, label))
                    .collect();
                assert!(
                    positions.windows(2).all(|pair| pair[0] < pair[1]),
                    "the {} dialog ({linux}) keeps the tree order title, Close, description, Cancel, action: {positions:?}",
                    dialog.field(),
                );
            }
        }
        window.hide().expect("the window hides");
    }

    #[test]
    fn close_and_cancel_clear_the_field_and_confirm_runs_its_own_action_once() {
        let window = show_window();
        let forgets: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let deletes: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let preset_deletes: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let calls = {
            let forgets = forgets.clone();
            let deletes = deletes.clone();
            let preset_deletes = preset_deletes.clone();
            move || {
                [
                    forgets.borrow().clone(),
                    deletes.borrow().clone(),
                    preset_deletes.borrow().clone(),
                ]
            }
        };
        {
            let target = forgets.clone();
            window
                .global::<Actions>()
                .on_forget(move |mac| target.borrow_mut().push(mac.to_string()));
        }
        {
            let target = deletes.clone();
            window
                .global::<Actions>()
                .on_delete_equalizer_profile(move |name| {
                    target.borrow_mut().push(name.to_string());
                });
        }
        {
            let target = preset_deletes.clone();
            window
                .global::<Actions>()
                .on_delete_quick_preset(move |selection| {
                    assert_eq!("displayed", selection.token.as_str());
                    target.borrow_mut().push(selection.name.to_string());
                });
        }

        let baseline_buttons = button_labels(&window);
        let no_calls = || [Vec::new(), Vec::new(), Vec::new()];

        for dialog in Dialog::ALL {
            for dismissal in ["Cancel", "Close"] {
                open_dialog(&window, dialog);
                button(&window, dismissal).invoke_accessible_default_action();
                settle(&window);
                assert_eq!(
                    "",
                    dialog.state(&window),
                    "{dismissal} clears the {} dialog's field",
                    dialog.field(),
                );
                assert_eq!(
                    no_calls(),
                    calls(),
                    "{dismissal} on the {} dialog runs no action",
                    dialog.field(),
                );
                assert_eq!(
                    baseline_buttons,
                    button_labels(&window),
                    "{dismissal} closes the {} dialog",
                    dialog.field(),
                );
            }

            open_dialog(&window, dialog);
            button(&window, dialog.action()).invoke_accessible_default_action();
            settle(&window);
            assert_eq!(
                "",
                dialog.state(&window),
                "the {} dialog's action clears its field",
                dialog.field(),
            );
            let mut expected = no_calls();
            match dialog {
                Dialog::Forget => expected[0] = vec![FORGET_MAC.to_string()],
                Dialog::Profile => expected[1] = vec![PROFILE_NAME.to_string()],
                Dialog::Preset => expected[2] = vec![PRESET_NAME.to_string()],
            }
            assert_eq!(
                expected,
                calls(),
                "the {} dialog runs only its own action once with the dialog's value",
                dialog.field(),
            );
            assert_eq!(
                baseline_buttons,
                button_labels(&window),
                "the {} dialog closes after its action",
                dialog.field(),
            );
            forgets.borrow_mut().clear();
            deletes.borrow_mut().clear();
            preset_deletes.borrow_mut().clear();
        }
        window.hide().expect("the window hides");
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

#[cfg(test)]
mod mode_row {
    use i_slint_backend_testing::{AccessibleRole, ElementQuery};

    use super::headless::install_platform;

    slint::slint! {
        import { ModeRow } from "../ui/components/modes.slint";
        import { RowKind } from "../ui/types.slint";

        export component ModeRowProbe inherits Window {
            width: 480px;
            height: 300px;
            VerticalLayout {
                padding: 20px;
                alignment: start;
                ModeRow {
                    setting: {
                        id: "windNoiseSuppression",
                        kind: RowKind.toggle,
                        label: "Wind noise suppression",
                        enabled: true,
                        reason: "",
                        checked: true,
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
    fn a_mode_toggle_row_is_a_checked_switch_in_the_accessibility_tree() {
        install_platform();
        let probe = ModeRowProbe::new().expect("the probe window opens in tests");
        probe.show().expect("the probe window shows");
        let switch = ElementQuery::from_root(&probe)
            .match_accessible_role(AccessibleRole::Switch)
            .find_first()
            .expect("the mode row's toggle is a switch in the accessibility tree");
        assert_eq!(
            Some("Wind noise suppression"),
            switch.accessible_label().as_deref()
        );
        assert_eq!(Some(true), switch.accessible_checked());
    }
}

#[cfg(test)]
mod page_heading {
    use i_slint_backend_testing::{ElementHandle, ElementQuery};

    use super::headless::install_platform;

    // The real page heading, not a copy of its markup: the probe supplies the page and reads back the element
    // tree the heading publishes; the test sets the device name, the connection and the content scale on the
    // globals the heading reads.
    slint::slint! {
        import { PageHeading } from "../ui/shell.slint";
        import { AppState, Connection, Page } from "../ui/types.slint";
        import { Theme } from "../ui/theme.slint";

        export { AppState, Connection, Page, Theme }

        export component HeadingProbe inherits Window {
            width: 720px;
            height: 360px;
            VerticalLayout {
                padding: 20px;
                alignment: start;
                PageHeading { page: Page.controls; }
            }
        }
    }

    /// A connected device's name, and a name long enough to outgrow the breadcrumb row: the centres must
    /// agree for both.
    const SHORT_NAME: &str = "Liberty 4 Pro";
    const LONG_NAME: &str = "Liberty 4 Pro — наушники с очень длинным именем устройства";

    /// The acceptance of #343 allows one pixel between the vertical centres.
    const TOLERANCE: f32 = 1.0;

    fn centre_y(element: &ElementHandle) -> f32 {
        element.absolute_position().y + element.size().height / 2.0
    }

    /// Every element of the probe's tree, so a missing breadcrumb failure names what was drawn instead of only
    /// that a query found nothing.
    fn tree(probe: &HeadingProbe) -> String {
        ElementQuery::from_root(probe)
            .match_predicate(|_| true)
            .find_all()
            .iter()
            .map(|element| {
                let position = element.absolute_position();
                let size = element.size();
                format!(
                    "{:?} name={:?} at ({:.1}, {:.1}) {:.1}x{:.1}",
                    element.type_name(),
                    element.accessible_label(),
                    position.x,
                    position.y,
                    size.width,
                    size.height,
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The breadcrumb's device-name text and section name, and the chevron between them. The name is the text
    /// left of the chevron in its row; the section name is the text right of it. The title and the slogan below
    /// the breadcrumb are outside the row band the chevron sets.
    fn breadcrumb(probe: &HeadingProbe) -> Option<(ElementHandle, ElementHandle, ElementHandle)> {
        let chevron = ElementQuery::from_root(probe)
            .match_type_name("Icon")
            .find_first()?;
        let chevron_centre = centre_y(&chevron);
        let chevron_left = chevron.absolute_position().x;
        let chevron_right = chevron_left + chevron.size().width;
        let in_row = |text: &&ElementHandle| {
            (centre_y(text) - chevron_centre).abs() <= chevron.size().height
        };
        let texts: Vec<ElementHandle> = ElementQuery::from_root(probe)
            .match_type_name("Text")
            .find_all();
        let name = texts
            .iter()
            .filter(in_row)
            .filter(|text| text.absolute_position().x < chevron_left)
            .max_by(|left, right| {
                left.absolute_position()
                    .x
                    .total_cmp(&right.absolute_position().x)
            })
            .cloned()?;
        let section = texts
            .iter()
            .filter(in_row)
            .filter(|text| text.absolute_position().x >= chevron_right)
            .min_by(|left, right| {
                left.absolute_position()
                    .x
                    .total_cmp(&right.absolute_position().x)
            })
            .cloned()?;
        Some((name, chevron, section))
    }

    fn assert_centres_agree(label: &str, first: &ElementHandle, second: &ElementHandle) {
        let first_centre = centre_y(first);
        let second_centre = centre_y(second);
        let difference = (first_centre - second_centre).abs();
        assert!(
            difference <= TOLERANCE,
            "{label}: the vertical centres differ by {difference:.2} px (first {first_centre:.2}, second {second_centre:.2})"
        );
    }

    /// #343: the device name, the chevron and the section name are placed on one line by the breadcrumb layout,
    /// not by a coordinate formula. The row's own height includes its bottom padding while the layout places
    /// children in the content box, so a formula measured against the row's height cannot hit the content
    /// centre. This test therefore measures the drawn centres at the three content scales, and with a device name
    /// long enough that the row cannot rely on its short default width.
    #[test]
    fn the_breadcrumb_centres_the_name_chevron_and_section_at_every_content_scale() {
        install_platform();
        let probe = HeadingProbe::new().expect("the probe window opens in tests");
        let state = probe.global::<AppState>();
        state.set_connection(Connection::Connected);
        let theme = probe.global::<Theme>();
        probe.show().expect("the probe window shows");
        for scale in [1.0_f32, 1.1, 1.25] {
            theme.set_content_scale(scale);
            for name in [SHORT_NAME, LONG_NAME] {
                state.set_device_name(name.into());
                probe.show().expect("the probe window relayouts");
                i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(50));
                let (device, chevron, section) = breadcrumb(&probe).unwrap_or_else(|| {
                    panic!(
                        "the heading draws no breadcrumb at content scale {scale} with the device name {name:?}\n{}",
                        tree(&probe)
                    )
                });
                let case = format!("at content scale {scale} with the device name {name:?}");
                assert_centres_agree(
                    &format!("the device name and the chevron {case}"),
                    &device,
                    &chevron,
                );
                assert_centres_agree(
                    &format!("the section name and the chevron {case}"),
                    &section,
                    &chevron,
                );
                assert_centres_agree(
                    &format!("the device name and the section name {case}"),
                    &device,
                    &section,
                );
            }
        }
    }
}

#[cfg(test)]
mod device_cards {
    //! #342 and #676: measure the real window's device regions and controls. The cell must
    //! still contain its action when scaled, and the header, row and grid must preserve
    //! the same catalog actions as records are added, removed and reconnected.

    use std::cell::Cell;
    use std::rc::Rc;
    use std::time::Duration;

    use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};
    use slint::{ComponentHandle, ModelRc, VecModel};

    use super::headless::install_platform;
    use crate::{Actions, AppState, AppWindow, Connection, DeviceCard, DeviceUnavailable, Theme};

    /// The content scales the Settings page offers.
    const CONTENT_SCALES: [f32; 3] = [1.0, 1.1, 1.25];
    /// The devices grid contract: a cell is 360 px high at 100 % and the rows are 18 px apart. The height includes
    /// the content scale, because the card's captions and action are scaled theme dimensions.
    const CELL_HEIGHT_AT_100: f32 = 360.0;
    const CELL_GAP: f32 = 18.0;

    fn card(name: &str, code: &str, current: bool, demo: bool) -> DeviceCard {
        DeviceCard {
            mac: format!("AA:BB:CC:DD:EE:{code}").into(),
            name: name.into(),
            code: code.into(),
            firmware: "".into(),
            art: slint::Image::default(),
            current,
            demo,
            forgettable: !demo,
            unavailable: DeviceUnavailable::None,
            unavailable_saved: "".into(),
            unavailable_detected: "".into(),
        }
    }

    /// A drawn rectangle in the window's logical coordinates.
    #[derive(Clone, Copy, Debug)]
    struct Rect {
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
    }

    impl Rect {
        fn of(element: &ElementHandle) -> Self {
            let position = element.absolute_position();
            let size = element.size();
            Self {
                left: position.x,
                top: position.y,
                right: position.x + size.width,
                bottom: position.y + size.height,
            }
        }

        fn height(self) -> f32 {
            self.bottom - self.top
        }

        /// Whether the whole `other` rectangle stays inside this one; the element tree rounds to whole layout
        /// pixels, so one pixel of tolerance is not a layout error.
        fn contains(self, other: Self) -> bool {
            other.left >= self.left - 1.0
                && other.right <= self.right + 1.0
                && other.top >= self.top - 1.0
                && other.bottom <= self.bottom + 1.0
        }

        fn overlaps(self, other: Self) -> bool {
            self.left < other.right - 1.0
                && other.left < self.right - 1.0
                && self.top < other.bottom - 1.0
                && other.top < self.bottom - 1.0
        }
    }

    fn elements(window: &AppWindow, role: AccessibleRole) -> Vec<ElementHandle> {
        ElementQuery::from_root(window)
            .match_accessible_role(role)
            .find_all()
    }

    /// A device card's own region: the card publishes itself under the device's name, so the probe measures the
    /// card's background rather than a child's position.
    fn card_region(window: &AppWindow, name: &str) -> ElementHandle {
        elements(window, AccessibleRole::Region)
            .into_iter()
            .find(|element| element.accessible_label().as_deref() == Some(name))
            .unwrap_or_else(|| panic!("the {name} card is a region in the accessibility tree"))
    }

    #[test]
    fn only_one_add_action_is_offered_when_the_number_of_records_changes() {
        install_platform();
        let window = show_devices_window(1.);
        for count in [0, 1, 2, 3, 5, 2, 1, 0] {
            let cards = (0..count)
                .map(|index| card(&format!("Speaker {index}"), "A3116", index == 0, false))
                .collect::<Vec<_>>();
            window
                .global::<AppState>()
                .set_devices(ModelRc::new(VecModel::from(cards)));
            window
                .window()
                .set_size(slint::LogicalSize::new(800., 2200.));
            settle(&window);
            let adds = elements(&window, AccessibleRole::Button)
                .into_iter()
                .filter(|button| button.accessible_label().as_deref() == Some("Add device"))
                .collect::<Vec<_>>();
            assert_eq!(
                adds.len(),
                1,
                "{count} records must offer one Add device action"
            );
            let regions = elements(&window, AccessibleRole::Region);
            assert_eq!(regions.len(), count);
            if let Some(first) = regions.first() {
                assert!(Rect::of(&adds[0]).bottom <= Rect::of(first).top);
                let page = ElementQuery::from_root(&window)
                    .match_type_name("DevicesPage")
                    .find_first()
                    .unwrap();
                let bottom = Rect::of(regions.last().unwrap()).bottom;
                assert!(
                    (Rect::of(&page).bottom - bottom).abs() <= 1.,
                    "the page ends at its last device, count={count}"
                );
            }
        }
    }

    #[test]
    fn one_device_uses_a_compact_row_with_actions_and_optional_firmware() {
        install_platform();
        let name = "Liberty 4 Pro · Очень длинное имя наушников пользователя с пробелами и без_пробелов_в_конце_строки";
        let firmware = "01.00 / 01.00 / 01.58";
        for scale in CONTENT_SCALES {
            let window = show_devices_window(scale);
            let state = window.global::<AppState>();
            for (locale, open, forget, dark) in [
                ("en", "Open", "Forget device", false),
                ("ru", "Открыть", "Забыть устройство", true),
            ] {
                slint::select_bundled_translation(locale).unwrap();
                window.global::<Theme>().set_dark(dark);
                for (width, height) in [(800., 600.), (1280., 820.), (800., 600.)] {
                    window
                        .window()
                        .set_size(slint::LogicalSize::new(width, height));
                    for version in [firmware, ""] {
                        let mut record = card(name, "A3954", true, false);
                        record.firmware = version.into();
                        state.set_devices(ModelRc::new(VecModel::from(vec![record])));
                        settle(&window);
                        let row = card_region(&window, name);
                        let bounds = Rect::of(&row);
                        assert!(
                            bounds.height() < CELL_HEIGHT_AT_100 * scale * 0.8,
                            "one record is a row: {bounds:?}"
                        );
                        assert!(
                            bounds.right <= width && bounds.bottom <= height,
                            "{bounds:?}"
                        );
                        let action = Rect::of(&action_button(&row, open));
                        let remove = Rect::of(&action_button(&row, forget));
                        assert!(bounds.contains(action) && bounds.contains(remove));
                        assert!(!action.overlaps(remove));
                        let mut found = false;
                        for text in row
                            .query_descendants()
                            .match_accessible_role(AccessibleRole::Text)
                            .find_all()
                        {
                            if text.accessible_label().as_deref() == Some(open) {
                                continue; // the label inside the action itself
                            }
                            let rect = Rect::of(&text);
                            assert!(
                                bounds.contains(rect)
                                    && !action.overlaps(rect)
                                    && !remove.overlaps(rect),
                                "{bounds:?} {rect:?} {action:?} {remove:?}"
                            );
                            if text.accessible_label().as_deref() == Some(firmware) {
                                found = true;
                            }
                        }
                        assert_eq!(found, !version.is_empty());
                    }
                }
            }
            window.hide().unwrap();
        }
    }

    fn key(window: &AppWindow, text: &str) {
        use slint::platform::WindowEvent;
        window
            .window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.into() });
        window
            .window()
            .dispatch_event(WindowEvent::KeyReleased { text: text.into() });
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
    }

    // The shared Button paints an outward keyboard ring only while it has focus.
    fn has_focus_ring(button: &ElementHandle) -> bool {
        button
            .query_descendants()
            .match_type_name("Rectangle")
            .find_all()
            .into_iter()
            .any(|element| element.size().width > button.size().width)
    }

    #[test]
    fn cancelled_add_and_forget_keep_records_and_removal_restores_add_focus() {
        install_platform();
        let window = show_devices_window(1.);
        let state = window.global::<AppState>();
        let actions = window.global::<Actions>();
        let weak = window.as_weak();
        actions.on_open_add_device(move || weak.unwrap().global::<AppState>().set_adding(true));
        let forgotten = Rc::new(Cell::new(None));
        let target = forgotten.clone();
        actions.on_forget(move |mac| target.set(Some(mac)));
        // Cover a middle removal too: the next card slides into the old slot.
        for (count, removed) in [(3, 1), (3, 2), (2, 1), (1, 0)] {
            let cards = (0..count)
                .map(|index| {
                    card(
                        &format!("Speaker {index}"),
                        &format!("A3{index}"),
                        index == 0,
                        false,
                    )
                })
                .collect::<Vec<_>>();
            state.set_devices(ModelRc::new(VecModel::from(cards.clone())));
            settle(&window);
            let chosen = &cards[removed];
            for confirm in [false, true] {
                let row = card_region(&window, &chosen.name);
                action_button(&row, "Forget device").invoke_accessible_default_action();
                settle(&window);
                assert_eq!(state.get_confirm_forget_mac(), chosen.mac);
                assert!(forgotten.take().is_none());
                button(&window, if confirm { "Forget" } else { "Cancel" })
                    .invoke_accessible_default_action();
                settle(&window);
                assert!(state.get_confirm_forget_mac().is_empty());
                assert_eq!(forgotten.take(), confirm.then(|| chosen.mac.clone()));
            }
            // Only the catalog's successful response changes the model.
            let mut remaining = cards;
            remaining.remove(removed);
            state.set_devices(ModelRc::new(VecModel::from(remaining)));
            settle(&window);
            assert_eq!(elements(&window, AccessibleRole::Region).len(), count - 1);
            for (width, height) in [(800., 1100.), (1280., 820.), (800., 600.)] {
                window
                    .window()
                    .set_size(slint::LogicalSize::new(width, height));
                settle(&window);
                let add = button(&window, "Add device");
                assert!(
                    has_focus_ring(&add),
                    "Add focus after removing {removed} of {count}"
                );
                assert!(Rect::of(&add).bottom <= height);
            }
            key(&window, "\n");
            assert!(
                state.get_adding(),
                "Add receives focus after removal to {} records",
                count - 1
            );
            button(&window, "Close").invoke_accessible_default_action();
            window
                .window()
                .set_size(slint::LogicalSize::new(800., 1100.));
            settle(&window);
            assert!(!state.get_adding());
            assert_eq!(elements(&window, AccessibleRole::Region).len(), count - 1);
        }
    }

    fn button(window: &AppWindow, label: &str) -> ElementHandle {
        elements(window, AccessibleRole::Button)
            .into_iter()
            .find(|button| button.accessible_label().as_deref() == Some(label))
            .unwrap_or_else(|| panic!("missing button: {label}"))
    }

    #[test]
    fn actions_keep_their_device_and_connection_rules_across_layouts() {
        install_platform();
        let window = show_devices_window(1.);
        let state = window.global::<AppState>();
        let actions = window.global::<Actions>();
        let mut saved = card("Space One Pro", "A3062", true, false);
        let demo = card("Liberty 4 Pro", "A3954", false, true);
        let navigation = Rc::new(Cell::new(None));
        let target = navigation.clone();
        actions.on_navigate(move |page| target.set(Some(page)));
        let connects = Rc::new(Cell::new(0));
        let target = connects.clone();
        let id = saved.mac.clone();
        actions.on_connect(move |mac| {
            assert_eq!(mac, id);
            target.set(target.get() + 1);
        });
        for (i, grid) in [false, true].into_iter().enumerate() {
            let display = |saved: &DeviceCard, connection| {
                state.set_connection(connection);
                let mut cards = vec![saved.clone()];
                if grid {
                    cards.push(demo.clone());
                }
                state.set_devices(ModelRc::new(VecModel::from(cards)));
                settle(&window);
                card_region(&window, "Space One Pro")
            };
            saved.unavailable = DeviceUnavailable::None;
            let live = display(&saved, Connection::Connected);
            action_button(&live, "Open").invoke_accessible_default_action();
            assert!(matches!(navigation.take(), Some(crate::Page::Overview)));
            if grid {
                let demo = card_region(&window, "Liberty 4 Pro");
                let buttons = demo
                    .query_descendants()
                    .match_accessible_role(AccessibleRole::Button)
                    .find_all();
                assert_eq!(buttons.len(), 1);
                assert_eq!(buttons[0].accessible_label().as_deref(), Some("Connect"));
            }
            let pending = display(&saved, Connection::Connecting);
            let disabled = action_button(&pending, "Connecting…");
            assert_eq!(disabled.accessible_enabled(), Some(false));
            disabled.invoke_accessible_default_action();
            assert_eq!(connects.get(), 2 * i);
            let lost = display(&saved, Connection::Lost);
            action_button(&lost, "Connect").invoke_accessible_default_action();
            saved.unavailable = DeviceUnavailable::ProfileMismatch;
            let mismatch = display(&saved, Connection::Failed);
            action_button(&mismatch, "Connect").invoke_accessible_default_action();
            assert_eq!(connects.get(), 2 * (i + 1));
            saved.unavailable = DeviceUnavailable::UnsupportedModel;
            let unsupported = display(&saved, Connection::Off);
            let buttons = unsupported
                .query_descendants()
                .match_accessible_role(AccessibleRole::Button)
                .find_all();
            assert_eq!(buttons.len(), 1);
            assert_eq!(
                buttons[0].accessible_label().as_deref(),
                Some("Forget device")
            );
        }
    }

    #[test]
    fn tab_reaches_the_last_card_and_resize_preserves_the_connection_target() {
        install_platform();
        let window = show_devices_window(1.25);
        let connections = Rc::new(Cell::new(0));
        let target = connections.clone();
        window.global::<Actions>().on_connect(move |mac| {
            assert_eq!(mac, card("P20i", "A3949", false, true).mac);
            target.set(target.get() + 1);
        });
        window
            .window()
            .set_size(slint::LogicalSize::new(800., 600.));
        settle(&window);
        // Reach the initially clipped action by Tab alone. The shared Button paints an
        // outward focus ring that is wider than the button itself.
        for _ in 0..40 {
            key(&window, "\t");
            let Some(card) = elements(&window, AccessibleRole::Region)
                .into_iter()
                .find(|r| r.accessible_label().as_deref() == Some("P20i"))
            else {
                continue;
            };
            let Some(connect) = card
                .query_descendants()
                .match_accessible_role(AccessibleRole::Button)
                .find_first()
            else {
                continue;
            };
            if has_focus_ring(&connect) {
                assert!(Rect::of(&connect).bottom <= 600.);
                window
                    .window()
                    .set_size(slint::LogicalSize::new(1280., 820.));
                settle(&window);
                key(&window, "\n");
                break;
            }
        }
        assert_eq!(
            connections.get(),
            1,
            "Enter activates the last focused device"
        );
    }

    fn settle(window: &AppWindow) {
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(100));
        window.show().expect("the window relayouts");
    }

    /// The card's own action button, found inside the card's region so the card grouping is exercised as well.
    fn action_button(card: &ElementHandle, label: &str) -> ElementHandle {
        card.query_descendants()
            .match_accessible_role(AccessibleRole::Button)
            .find_all()
            .into_iter()
            .find(|element| element.accessible_label().as_deref() == Some(label))
            .unwrap_or_else(|| panic!("missing device action: {label}"))
    }

    /// Opens the release window on My devices at the requested application content scale, 800 x 1100: the window's
    /// minimum width, where the grid falls to two columns, with both rows in the viewport. The element tree, like the
    /// real UI Automation tree, excludes the items a clipping container hides, so the window is tall enough to show
    /// every card at every scale instead of scrolling. The cards are one connected device (Open), one
    /// saved record (Connect) and the demo entry (Connect); these fixtures have no known firmware.
    fn show_devices_window(scale: f32) -> AppWindow {
        let window = AppWindow::new().expect("the release window opens in tests");
        // The window follows the system language by default, and the test's device-card actions are the window's own
        // words; name them English so the assertions do not depend on the machine's locale. The window lock keeps
        // another test's language from changing them while this window is open.
        slint::select_bundled_translation("en")
            .expect("the window registers its bundled translations");
        window.global::<Theme>().set_content_scale(scale);
        let state = window.global::<AppState>();
        state.set_connection(Connection::Connected);
        state.set_devices(ModelRc::new(VecModel::from(vec![
            card("Liberty 4 Pro", "A3954", true, false),
            card("Space One Pro", "A3062", false, false),
            card("P20i", "A3949", false, true),
        ])));
        window
            .window()
            .set_size(slint::LogicalSize::new(800.0, 1100.0));
        window.show().expect("the window shows");
        settle(&window);
        window
    }

    fn device_cards() -> [(&'static str, &'static str); 3] {
        [
            ("Liberty 4 Pro", "Open"),
            ("Space One Pro", "Connect"),
            ("P20i", "Connect"),
        ]
    }

    #[test]
    fn a_device_card_grows_with_the_content_scale_and_keeps_its_action_inside() {
        install_platform();
        for scale in CONTENT_SCALES {
            let window = show_devices_window(scale);
            for (name, action) in device_cards() {
                let card = Rect::of(&card_region(&window, name));
                assert!(
                    card.height() >= CELL_HEIGHT_AT_100 * scale - 1.0,
                    "the {name} card grows with the {scale} content scale: {} px, expected at least {} px",
                    card.height(),
                    CELL_HEIGHT_AT_100 * scale,
                );
                let button = Rect::of(&action_button(&card_region(&window, name), action));
                assert!(
                    card.contains(button),
                    "the {name} card's {action} action stays inside the card background at {scale}: card {card:?}, action {button:?}",
                );
            }
            window.hide().expect("the window hides");
        }
    }

    #[test]
    fn the_devices_grid_rows_follow_the_scaled_cells_without_overlap() {
        install_platform();
        for scale in CONTENT_SCALES {
            let window = show_devices_window(scale);
            let cells: Vec<(&str, Rect)> = device_cards()
                .iter()
                .map(|(name, _)| (*name, Rect::of(&card_region(&window, name))))
                .collect();

            for (index, (left_name, left)) in cells.iter().enumerate() {
                for (right_name, right) in cells.iter().skip(index + 1) {
                    assert!(
                        !left.overlaps(*right),
                        "the {left_name} and {right_name} cells do not overlap at {scale}: {left:?}, {right:?}",
                    );
                }
            }

            // Every pair of consecutive rows is one scaled cell height plus one gap apart, so the grid's own height
            // follows the grown cells.
            let mut tops: Vec<f32> = cells.iter().map(|(_, rect)| rect.top).collect();
            tops.sort_by(f32::total_cmp);
            tops.dedup_by(|a, b| (*a - *b).abs() < 1.0);
            let row_pitch = CELL_HEIGHT_AT_100 * scale + CELL_GAP;
            for rows in tops.windows(2) {
                assert!(
                    (rows[1] - rows[0] - row_pitch).abs() <= 1.5,
                    "the rows at {scale} are {} px apart, expected {} px",
                    rows[1] - rows[0],
                    row_pitch,
                );
            }
            window.hide().expect("the window hides");
        }
    }

    /// The devices page with no cards draws its empty state. The window always offers its virtual demo entry, so this
    /// state is reached by the headless window rather than by the UI Automation scenario; it is the fourth card state
    /// the ticket names, and it must not draw a grid or a card landmark.
    #[test]
    fn the_devices_page_without_cards_draws_the_empty_state() {
        install_platform();
        let window = AppWindow::new().expect("the release window opens in tests");
        slint::select_bundled_translation("en")
            .expect("the window registers its bundled translations");
        window
            .window()
            .set_size(slint::LogicalSize::new(800.0, 700.0));
        window.show().expect("the window shows");
        settle(&window);

        let texts: Vec<String> = elements(&window, AccessibleRole::Text)
            .iter()
            .filter_map(|element| element.accessible_label())
            .map(|label| label.to_string())
            .collect();
        assert!(
            texts.iter().any(|text| text == "Your sound starts here."),
            "the empty devices page draws its own words: {texts:?}",
        );
        assert!(
            elements(&window, AccessibleRole::Region).is_empty(),
            "the empty devices page draws no device card",
        );
        let add_actions = elements(&window, AccessibleRole::Button)
            .into_iter()
            .filter(|element| element.accessible_label().as_deref() == Some("Add device"))
            .count();
        assert_eq!(
            1, add_actions,
            "the empty devices page offers the Add device action",
        );
        window.hide().expect("the window hides");
    }
}

#[cfg(test)]
mod segmented_focus_ring {
    //! #354: the segmented choice draws its keyboard focus ring around the option the layout sizes, not around the
    //! whole group.
    //!
    //! The ring took the group's width and height while being offset from the focused option, so Tab through the
    //! Theme, Content scale and Device color rows painted a group-wide rectangle that slid past the block. The test
    //! drives the real component with Tab and reads the ring element the component draws, so it measures the drawn
    //! ring instead of repeating the component's own formula.

    use std::time::Duration;

    use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};

    use super::headless::install_platform;

    slint::slint! {
        import { Segmented } from "../ui/components/settings.slint";
        import { Theme } from "../ui/theme.slint";

        export { Theme }

        // The real segmented choice, alone in its window: the probe gives it only the words and the state a
        // settings row gives it, and the test reads back which option the keyboard focuses.
        export component SegmentedRingProbe inherits Window {
            width: 640px;
            height: 160px;
            in-out property <int> index;
            VerticalLayout {
                padding: 20px;
                alignment: start;
                Segmented {
                    options: ["Follow system", "Light", "Dark"];
                    index: root.index;
                    label: "Theme";
                    chosen(i) => { root.index = i; }
                }
            }
        }
    }

    const OPTION_LABELS: [&str; 3] = ["Follow system", "Light", "Dark"];

    /// The ring is drawn 2 px outside the option it belongs to, and the element tree rounds to whole layout pixels.
    const RING_OUTSET: f32 = 2.0;
    const TOLERANCE: f32 = 1.0;

    /// A drawn rectangle in the window's logical coordinates.
    #[derive(Clone, Copy, Debug)]
    struct Rect {
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
    }

    impl Rect {
        fn of(element: &ElementHandle) -> Self {
            let position = element.absolute_position();
            let size = element.size();
            Self {
                left: position.x,
                top: position.y,
                right: position.x + size.width,
                bottom: position.y + size.height,
            }
        }

        fn contains(self, other: Self) -> bool {
            other.left >= self.left - TOLERANCE
                && other.right <= self.right + TOLERANCE
                && other.top >= self.top - TOLERANCE
                && other.bottom <= self.bottom + TOLERANCE
        }
    }

    /// Every element of the probe's tree, so a failed walk names what the component drew instead of only that a
    /// query found nothing.
    fn tree(probe: &SegmentedRingProbe) -> String {
        ElementQuery::from_root(probe)
            .match_predicate(|_| true)
            .find_all()
            .iter()
            .map(|element| {
                let position = element.absolute_position();
                let size = element.size();
                format!(
                    "{:?} name={:?} at ({:.1}, {:.1}) {:.1}x{:.1}",
                    element.type_name(),
                    element.accessible_label(),
                    position.x,
                    position.y,
                    size.width,
                    size.height,
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn show_probe(scale: f32) -> SegmentedRingProbe {
        let probe = SegmentedRingProbe::new().expect("the probe window opens in tests");
        probe.global::<Theme>().set_content_scale(scale);
        probe.show().expect("the probe window shows");
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(50));
        probe
    }

    fn option(probe: &SegmentedRingProbe, label: &str) -> ElementHandle {
        ElementQuery::from_root(probe)
            .match_accessible_role(AccessibleRole::Button)
            .find_all()
            .into_iter()
            .find(|element| element.accessible_label().as_deref() == Some(label))
            .unwrap_or_else(|| {
                panic!(
                    "the segmented option {label} is in the accessibility tree\n{}",
                    tree(probe)
                )
            })
    }

    /// The ring the focused option draws. The option's own rectangle is not its own descendant, so a rectangle
    /// inside the option's element subtree is the ring and nothing else.
    fn ring(button: &ElementHandle) -> Option<ElementHandle> {
        button
            .query_descendants()
            .match_type_name("Rectangle")
            .find_first()
    }

    /// The rectangle the group publishes: the segmented choice is one group in the accessibility tree.
    fn group(probe: &SegmentedRingProbe) -> ElementHandle {
        ElementQuery::from_root(probe)
            .match_accessible_role(AccessibleRole::Groupbox)
            .find_first()
            .expect("the segmented choice is one group in the accessibility tree")
    }

    fn press_key(probe: &SegmentedRingProbe, text: &str) {
        probe
            .window()
            .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: text.into() });
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
        probe.show().expect("the probe window relayouts");
    }

    /// The option that holds the keyboard focus, told by the ring it draws.
    fn focused_option(
        probe: &SegmentedRingProbe,
    ) -> Option<(String, ElementHandle, ElementHandle)> {
        OPTION_LABELS.iter().find_map(|label| {
            let button = option(probe, label);
            ring(&button).map(|ring| ((*label).to_string(), button, ring))
        })
    }

    /// The two-pixel ring wraps the option the layout sized and stays inside the group's own 4 px inset.
    fn assert_ring_around_option(
        scale: f32,
        label: &str,
        button: &ElementHandle,
        ring: &ElementHandle,
        group: &ElementHandle,
    ) {
        let option = Rect::of(button);
        let ring = Rect::of(ring);
        let case = format!("the {label} option at content scale {scale}");
        assert!(
            (ring.left - (option.left - RING_OUTSET)).abs() <= TOLERANCE,
            "{case}: the ring starts at the option's left edge minus {RING_OUTSET} px (option {option:?}, ring {ring:?})"
        );
        assert!(
            (ring.top - (option.top - RING_OUTSET)).abs() <= TOLERANCE,
            "{case}: the ring starts at the option's top edge minus {RING_OUTSET} px (option {option:?}, ring {ring:?})"
        );
        assert!(
            (ring.right - (option.right + RING_OUTSET)).abs() <= TOLERANCE,
            "{case}: the ring ends at the option's right edge plus {RING_OUTSET} px, not at the group's width (option {option:?}, ring {ring:?})"
        );
        assert!(
            (ring.bottom - (option.bottom + RING_OUTSET)).abs() <= TOLERANCE,
            "{case}: the ring ends at the option's bottom edge plus {RING_OUTSET} px, not at the group's height (option {option:?}, ring {ring:?})"
        );
        assert!(
            Rect::of(group).contains(ring),
            "{case}: the ring stays inside the segmented group (group {:?}, ring {ring:?})",
            Rect::of(group)
        );
    }

    /// #354: Tab through the choices of the Theme row draws the ring around the option the keyboard holds, at every
    /// content scale. The ring used to take the whole group's width and height, so the first option's ring ran past
    /// the block and the next option's ring started mid-block and still ran past it.
    #[test]
    fn the_segmented_focus_ring_wraps_the_focused_option_at_every_content_scale() {
        install_platform();
        for scale in [1.0_f32, 1.1, 1.25] {
            let probe = show_probe(scale);
            let group = group(&probe);

            for label in OPTION_LABELS {
                let mut reached = false;
                // Tab walks the options in order; the first Tab may land on the window's own chain.
                for _ in 0..OPTION_LABELS.len() + 2 {
                    press_key(&probe, "\t");
                    let Some((focused, button, ring)) = focused_option(&probe) else {
                        continue;
                    };
                    if focused != label {
                        continue;
                    }
                    assert_ring_around_option(scale, label, &button, &ring, &group);
                    reached = true;
                    break;
                }
                assert!(
                    reached,
                    "Tab reaches the {label} option at content scale {scale}\n{}",
                    tree(&probe)
                );
                // Tab only moves the focus: it does not choose the option it reaches.
                assert_eq!(
                    0,
                    probe.get_index(),
                    "Tab does not change the chosen option at content scale {scale}"
                );
                // Only the focused option draws a ring: the others stay bare while this one holds the focus.
                for other in OPTION_LABELS.iter().filter(|other| **other != label) {
                    assert!(
                        ring(&option(&probe, other)).is_none(),
                        "the {other} option draws no ring while the {label} option holds the focus at content scale {scale}"
                    );
                }
            }

            // Space still chooses the focused option, and the ring stays with it.
            press_key(&probe, " ");
            assert_eq!(
                2,
                probe.get_index(),
                "Space on the Dark option chooses it at content scale {scale}"
            );
            assert!(
                focused_option(&probe).is_some(),
                "the ring stays with the focused option after Space at content scale {scale}"
            );
            probe.hide().expect("the probe window hides");
        }
    }
}

#[cfg(test)]
mod tray_settings {
    //! #442: the Settings page's tray-item list is the same in both launch paths. The platform policy publishes
    //! whether the LDAC row is available; Windows hides it while the other three choices stay in place, and the
    //! Linux path keeps the LDAC choice.

    use i_slint_backend_testing::{AccessibleRole, ElementQuery};
    use slint::ComponentHandle;

    use super::headless::install_platform;
    use crate::{AppState, AppWindow, Page};

    fn show_settings(ldac_row_available: bool) -> AppWindow {
        install_platform();
        let window = AppWindow::new().expect("the release window opens in tests");
        slint::select_bundled_translation("en")
            .expect("the window registers its bundled translations");
        window
            .window()
            .set_size(slint::LogicalSize::new(1280.0, 820.0));
        let state = window.global::<AppState>();
        state.set_page(Page::Settings);
        state.set_app_tray(true);
        state.set_app_tray_items_available(true);
        state.set_app_tray_ldac_available(ldac_row_available);
        state.set_tray_battery(true);
        state.set_tray_modes(true);
        state.set_tray_airplane_mode(true);
        state.set_tray_presets(true);
        state.set_tray_ldac(true);
        window.show().expect("the window shows");
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(50));
        window.show().expect("the window relayouts");
        window
    }

    fn checkbox_labels(window: &AppWindow) -> Vec<String> {
        ElementQuery::from_root(window)
            .match_accessible_role(AccessibleRole::Checkbox)
            .find_all()
            .iter()
            .filter_map(|element| element.accessible_label().map(|label| label.to_string()))
            .collect()
    }

    #[test]
    fn windows_hides_the_ldac_tray_choice_but_keeps_battery_modes_and_presets() {
        let window = show_settings(false);
        let labels = checkbox_labels(&window);
        assert!(labels.iter().any(|label| label == "Battery"), "{labels:?}");
        assert!(
            labels.iter().any(|label| label == "Sound mode"),
            "{labels:?}"
        );
        assert!(
            labels.iter().any(|label| label == "Quick presets"),
            "{labels:?}"
        );
        assert!(
            labels.iter().any(|label| label == "Airplane Mode"),
            "{labels:?}"
        );
        assert!(
            !labels.iter().any(|label| label == "LDAC"),
            "Windows hides the LDAC row from the tray settings: {labels:?}"
        );
        assert_eq!(
            4,
            labels.len(),
            "the four offered tray choices are in the tree: {labels:?}"
        );

        // The same page with the platform's LDAC availability keeps the fourth row on Linux.
        window
            .global::<AppState>()
            .set_app_tray_ldac_available(true);
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(50));
        window.show().expect("the window relayouts");
        let labels = checkbox_labels(&window);
        assert!(
            labels.iter().any(|label| label == "LDAC"),
            "the Linux path keeps the LDAC tray choice: {labels:?}"
        );
        assert_eq!(5, labels.len());
    }
}
