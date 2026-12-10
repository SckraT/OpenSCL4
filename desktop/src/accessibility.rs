//! Accessibility invariants of the shared primitives.
//!
//! The window publishes an element to assistive technology from its own accessibility properties: the role, the
//! value, the value's minimum and maximum, the selected state. The tests below read those properties from the real
//! components in a headless element tree instead of trusting the stylesheet to keep them bound, and they read them
//! through the same traversal an accessibility adapter uses: the shared input field announces its label, a segmented
//! choice and a drop-down row announce that they are checkable and which one is checked, the range slider sets its
//! value within the same step and bounds as dragging, and a settings row grows with its content so its action stays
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
mod segmented_choice {
    use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};

    use super::headless::install_platform;

    slint::slint! {
        import { Segmented } from "../ui/components/settings.slint";

        export component SegmentedProbe inherits Window {
            in-out property <int> index;
            choice := Segmented {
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

        let monthly = option(&probe, "Monthly");
        assert_eq!(Some(true), monthly.accessible_checkable());
        assert_eq!(
            Some(true),
            monthly.accessible_checked(),
            "the chosen option reports the drawn state"
        );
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
            out property <int> committed;
            out property <int> commits;

            slider := RangeSlider {
                minimum: 0;
                maximum: 10;
                step: 2;
                value: root.value;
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
mod device_cards {
    //! #342: the devices grid at the application content scale.
    //!
    //! The card keeps a fixed image and padding while its captions and action are theme dimensions, so those grow with
    //! the content scale. A 340 px cell was therefore shorter than the card's own content at 110 % and 125 %, and the
    //! action left the card's background. The test measures the card as the region an accessibility adapter sees and
    //! the action as a button inside that region, so it checks the drawn card instead of repeating the page's numbers.

    use std::time::Duration;

    use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};
    use slint::{ComponentHandle, ModelRc, VecModel};

    use super::headless::install_platform;
    use crate::{AppState, AppWindow, Connection, DeviceCard, DeviceUnavailable, Theme};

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
            forgettable: true,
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

    /// The Add card's cell: the page heading offers an "Add device" action too, and the cell is the taller button.
    fn add_card(window: &AppWindow) -> ElementHandle {
        elements(window, AccessibleRole::Button)
            .into_iter()
            .filter(|element| element.accessible_label().as_deref() == Some("Add device"))
            .max_by(|left, right| Rect::of(left).height().total_cmp(&Rect::of(right).height()))
            .expect("the Add card is a button in the accessibility tree")
    }

    /// The card's own action button, found inside the card's region so the card grouping is exercised as well.
    fn card_action(card: &ElementHandle, label: &str) -> Rect {
        let buttons = card
            .query_descendants()
            .match_accessible_role(AccessibleRole::Button)
            .find_all();
        if let Some(action) = buttons
            .iter()
            .find(|element| element.accessible_label().as_deref() == Some(label))
        {
            return Rect::of(action);
        }
        let labels: Vec<String> = buttons
            .iter()
            .map(|element| element.accessible_label().unwrap_or_default().to_string())
            .collect();
        panic!("the card offers the {label} action inside its region: {labels:?}")
    }

    /// Opens the release window on My devices at the requested application content scale, 800 x 1100: the window's
    /// minimum width, where the grid falls to two columns, with both rows in the viewport. The element tree, like the
    /// real UI Automation tree, excludes the items a clipping container hides, so the window is tall enough to show
    /// every card and the Add cell at every scale instead of scrolling. The cards are one connected device (Open), one
    /// saved record (Connect) and the demo entry (Connect); the firmware row stays empty because the release window's
    /// saved-device cards do not publish one.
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
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(100));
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
                let button = card_action(&card_region(&window, name), action);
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
            let mut cells: Vec<(&str, Rect)> = device_cards()
                .iter()
                .map(|(name, _)| (*name, Rect::of(&card_region(&window, name))))
                .collect();
            cells.push(("Add device", Rect::of(&add_card(&window))));

            for (index, (left_name, left)) in cells.iter().enumerate() {
                for (right_name, right) in cells.iter().skip(index + 1) {
                    assert!(
                        !left.overlaps(*right),
                        "the {left_name} and {right_name} cells do not overlap at {scale}: {left:?}, {right:?}",
                    );
                }
            }

            // The Add card is the grid's last cell, so it starts in the last row and never before a card.
            let add = cells
                .iter()
                .find(|(name, _)| *name == "Add device")
                .expect("the Add card is one of the cells")
                .1;
            for (name, card) in &cells[..cells.len() - 1] {
                assert!(
                    add.top >= card.top - 1.0,
                    "the Add card starts at or below the {name} card at {scale}: {add:?}, {card:?}",
                );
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

    /// The devices page with no cards draws its empty state. The pilot always offers its virtual demo entry, so this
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
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(100));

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
