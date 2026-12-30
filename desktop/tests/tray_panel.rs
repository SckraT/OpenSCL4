//! Headless checks of the compact Windows tray panel (#441): its structure, states, keyboard reachability and
//! accessibility. The panel is compiled as its own Slint unit in build.rs, so the bundled translations selected here
//! are the ones the panel itself carries. These probes are the component seam; the Windows placement and the real
//! session wiring are checked by their own tickets.

#[cfg(test)]
mod tests {

    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::{Mutex, MutexGuard, PoisonError};
    use std::time::Duration;

    use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};
    use openscq30_desktop::tray_panel_ui::{
        PaletteChoice, Theme, TrayPanel, TrayPanelBattery, TrayPanelConnection, TrayPanelMode,
        TrayPanelPreset, TrayPanelPresetStop,
    };
    use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

    static WINDOW: Mutex<()> = Mutex::new(());

    fn lock() -> MutexGuard<'static, ()> {
        WINDOW.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn install_platform() {
        i_slint_backend_testing::init_no_event_loop();
    }

    fn mode(key: &str, label: &str, enabled: bool) -> TrayPanelMode {
        TrayPanelMode {
            key: SharedString::from(key),
            label: SharedString::from(label),
            enabled,
        }
    }

    fn preset(key: &str, name: &str, state: i32, enabled: bool) -> TrayPanelPreset {
        TrayPanelPreset {
            key: SharedString::from(key),
            name: SharedString::from(name),
            state,
            enabled,
        }
    }

    fn battery(slot: i32, percent: i32, known: bool) -> TrayPanelBattery {
        TrayPanelBattery {
            slot,
            percent,
            known,
        }
    }

    fn device_art() -> slint::Image {
        slint::Image::load_from_svg_data(include_bytes!("../ui/art/sound_art_headphones_black.svg"))
            .expect("the catalog art loads")
    }

    fn set_modes(panel: &TrayPanel, modes: Vec<TrayPanelMode>) {
        panel.set_modes(ModelRc::new(VecModel::from(modes)));
    }

    fn set_presets(panel: &TrayPanel, presets: Vec<TrayPanelPreset>) {
        panel.set_presets(ModelRc::new(VecModel::from(presets)));
    }

    fn set_batteries(panel: &TrayPanel, batteries: Vec<TrayPanelBattery>) {
        panel.set_batteries(ModelRc::new(VecModel::from(batteries)));
    }

    fn ready_modes() -> Vec<TrayPanelMode> {
        vec![
            mode("NoiseCanceling", "Noise canceling", true),
            mode("Normal", "Normal", true),
            mode("Transparency", "Transparency", true),
        ]
    }

    fn ready_presets() -> Vec<TrayPanelPreset> {
        vec![
            preset("work-key", "Work", 0, true),
            preset("trip-key", "On the go", 0, true),
            preset("music-key", "Music", 0, true),
        ]
    }

    /// The panel wired to record every callback, with one English light 100 % window unless the test says otherwise.
    struct Harness {
        panel: TrayPanel,
        calls: Rc<RefCell<Vec<String>>>,
    }

    impl Harness {
        fn new(language: &str, dark: bool, scale: f32) -> Self {
            let panel = TrayPanel::new().expect("the tray panel opens in the headless backend");
            slint::select_bundled_translation(language)
                .expect("the panel registers its bundled translations");
            slint::update_all_translations();
            {
                let theme = panel.global::<Theme>();
                theme.set_dark(dark);
                theme.set_content_scale(scale);
                theme.set_palette(PaletteChoice::Purple);
            }
            let calls = Rc::new(RefCell::new(Vec::new()));
            {
                let calls = calls.clone();
                panel.on_choose_mode(move |key| {
                    calls.borrow_mut().push(format!("choose-mode:{key}"));
                });
            }
            {
                let calls = calls.clone();
                panel.on_apply_stored_quick_preset(move |key| {
                    calls
                        .borrow_mut()
                        .push(format!("apply-stored-quick-preset:{key}"));
                });
            }
            {
                let calls = calls.clone();
                panel.on_connect(move || calls.borrow_mut().push("connect".into()));
            }
            {
                let calls = calls.clone();
                panel.on_retry(move || calls.borrow_mut().push("retry".into()));
            }
            {
                let calls = calls.clone();
                panel.on_open(move || calls.borrow_mut().push("open".into()));
            }
            {
                let calls = calls.clone();
                panel.on_quit(move || calls.borrow_mut().push("quit".into()));
            }
            panel.show().expect("the panel shows");
            let harness = Self { panel, calls };
            harness.settle();
            harness
        }

        fn settle(&self) {
            i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(50));
            self.panel.show().expect("the panel relayouts");
        }

        fn take_calls(&self) -> Vec<String> {
            self.calls.borrow_mut().drain(..).collect()
        }
    }

    fn ready(harness: &Harness) {
        let panel = &harness.panel;
        panel.set_device_name("Space One Pro".into());
        panel.set_device_art(device_art());
        panel.set_connection(TrayPanelConnection::Ready);
        set_batteries(panel, vec![battery(3, 60, true)]);
        set_modes(panel, ready_modes());
        panel.set_mode_index(0);
        set_presets(panel, ready_presets());
        harness.settle();
    }

    fn all_elements(panel: &TrayPanel) -> Vec<ElementHandle> {
        ElementQuery::from_root(panel)
            .match_predicate(|_| true)
            .find_all()
    }

    fn labels_with_role(panel: &TrayPanel, role: AccessibleRole) -> Vec<String> {
        ElementQuery::from_root(panel)
            .match_accessible_role(role)
            .find_all()
            .iter()
            .map(|element| element.accessible_label().unwrap_or_default().to_string())
            .collect()
    }

    fn buttons(panel: &TrayPanel) -> Vec<ElementHandle> {
        ElementQuery::from_root(panel)
            .match_accessible_role(AccessibleRole::Button)
            .find_all()
    }

    fn button(panel: &TrayPanel, label: &str) -> ElementHandle {
        buttons(panel)
            .into_iter()
            .find(|element| element.accessible_label().as_deref() == Some(label))
            .unwrap_or_else(|| panic!("the tree has the {label:?} button:\n{}", tree(panel)))
    }

    fn has_label(panel: &TrayPanel, role: AccessibleRole, label: &str) -> bool {
        labels_with_role(panel, role)
            .iter()
            .any(|existing| existing == label)
    }

    fn tree(panel: &TrayPanel) -> String {
        all_elements(panel)
            .iter()
            .map(|element| {
                format!(
                    "{:?} {:?} {:?}",
                    element.accessible_role(),
                    element.accessible_label(),
                    element.type_name()
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn logical_size(panel: &TrayPanel) -> (f32, f32) {
        let size = panel.window().size();
        let factor = panel.window().scale_factor();
        (size.width as f32 / factor, size.height as f32 / factor)
    }

    fn footer_top(panel: &TrayPanel, quit_label: &str) -> f32 {
        button(panel, quit_label).absolute_position().y
    }

    fn description(element: &ElementHandle) -> String {
        element
            .accessible_description()
            .unwrap_or_default()
            .to_string()
    }

    fn press(panel: &TrayPanel, key: &str) {
        panel
            .window()
            .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: key.into() });
        // Let a Flickable finish scrolling the newly focused control into view before the next observation.
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(300));
        panel.show().expect("the panel relayouts after a key");
    }

    /// The focus ring is a real drawn rectangle of the control: the custom tiles and presets draw it inset inside their
    /// own cell, the shared Button draws it three pixels outside its own cell. Every other plain Rectangle in a button's
    /// subtree is either the button's own background-sized hover or nothing at all, so a rectangle of another size is the
    /// ring the keyboard focus currently draws.
    fn focus_ring(control: &ElementHandle) -> Option<ElementHandle> {
        let size = control.size();
        control
            .query_descendants()
            .match_type_name("Rectangle")
            .find_all()
            .into_iter()
            .find(|rectangle| {
                let other = rectangle.size();
                (other.width - size.width).abs() > 1.0 || (other.height - size.height).abs() > 1.0
            })
    }

    fn focused_labels(panel: &TrayPanel) -> Vec<String> {
        buttons(panel)
            .iter()
            .filter(|control| focus_ring(control).is_some())
            .map(|control| control.accessible_label().unwrap_or_default().to_string())
            .collect()
    }

    fn focus_until(panel: &TrayPanel, label: &str) {
        for _ in 0..16 {
            let focused = focused_labels(panel);
            if focused.iter().any(|focused| focused == label) {
                return;
            }
            press(panel, "\t");
        }
        panic!(
            "Tab reaches the {label:?} control; focused: {:?}\n{}",
            focused_labels(panel),
            tree(panel)
        );
    }

    #[derive(Clone, Copy, Debug)]
    struct Bounds {
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
    }

    impl Bounds {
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

        fn overlaps(self, other: Self) -> bool {
            self.left < other.right - 0.5
                && other.left < self.right - 0.5
                && self.top < other.bottom - 0.5
                && other.top < self.bottom - 0.5
        }
    }

    fn text_bounds(panel: &TrayPanel, label: &str) -> Bounds {
        let element = ElementQuery::from_root(panel)
            .match_accessible_role(AccessibleRole::Text)
            .find_all()
            .into_iter()
            .find(|element| element.accessible_label().as_deref() == Some(label))
            .unwrap_or_else(|| panic!("the panel has the text {label:?}:\n{}", tree(panel)));
        Bounds::of(&element)
    }

    #[test]
    fn the_device_card_shows_identity_art_status_and_every_battery_state() {
        let _lock = lock();
        install_platform();
        let harness = Harness::new("en", true, 1.0);
        let panel = &harness.panel;
        panel.set_device_name("Space One Pro".into());
        panel.set_connection(TrayPanelConnection::Ready);
        set_batteries(panel, vec![battery(3, 60, true)]);
        harness.settle();

        let texts = labels_with_role(panel, AccessibleRole::Text);
        for label in ["OpenSCL4", "Space One Pro", "Connected", "Battery: 60 %"] {
            assert!(
                texts.iter().any(|text| text == label),
                "the card shows {label:?}: {texts:?}"
            );
        }
        assert!(
            has_label(panel, AccessibleRole::Region, "Space One Pro"),
            "the device card is a region named by the model:\n{}",
            tree(panel)
        );

        let images = || {
            ElementQuery::from_root(panel)
                .match_type_name("Image")
                .find_all()
                .len()
        };
        let without_art = images();
        panel.set_device_art(device_art());
        harness.settle();
        assert_eq!(
            without_art + 1,
            images(),
            "the model illustration from the catalog is drawn once it is provided"
        );
        // The remaining battery measurements compare card heights without the art that otherwise dominates the row.
        panel.set_device_art(slint::Image::default());
        harness.settle();
        assert_eq!(without_art, images());

        set_batteries(panel, vec![battery(3, 0, true)]);
        harness.settle();
        let texts = labels_with_role(panel, AccessibleRole::Text);
        assert!(texts.iter().any(|text| text == "Battery: 0 %"), "{texts:?}");
        assert!(
            !texts.iter().any(|text| text == "Battery: Unknown"),
            "a real 0 % is not unknown: {texts:?}"
        );

        set_batteries(panel, vec![battery(3, 0, false)]);
        harness.settle();
        let texts = labels_with_role(panel, AccessibleRole::Text);
        assert!(
            texts.iter().any(|text| text == "Battery: Unknown"),
            "{texts:?}"
        );
        assert!(
            !texts.iter().any(|text| text == "Battery: 0 %"),
            "an unknown battery is not 0 %: {texts:?}"
        );

        set_batteries(
            panel,
            vec![
                battery(0, 97, true),
                battery(1, 76, true),
                battery(2, 60, true),
            ],
        );
        harness.settle();
        let texts = labels_with_role(panel, AccessibleRole::Text);
        for label in ["Left: 97 %", "Right: 76 %", "Case: 60 %"] {
            assert!(
                texts.iter().any(|text| text == label),
                "{label:?} in {texts:?}"
            );
        }
        assert!(!texts.iter().any(|text| text.starts_with("Battery:")));

        set_batteries(panel, vec![battery(0, 97, true)]);
        harness.settle();
        let texts = labels_with_role(panel, AccessibleRole::Text);
        assert!(texts.iter().any(|text| text == "Left: 97 %"), "{texts:?}");
        assert!(
            !texts
                .iter()
                .any(|text| text.starts_with("Right:") || text.starts_with("Case:")),
            "only the available side is shown: {texts:?}"
        );

        panel.set_show_battery(false);
        harness.settle();
        let hidden = footer_top(panel, "Quit");
        let texts = labels_with_role(panel, AccessibleRole::Text);
        assert!(
            !texts.iter().any(|text| text.contains(": 97 %")),
            "{texts:?}"
        );
        assert!(
            !texts.iter().any(|text| text.contains("Unknown")),
            "{texts:?}"
        );

        set_batteries(panel, vec![]);
        panel.set_show_battery(true);
        harness.settle();
        let empty = footer_top(panel, "Quit");
        assert!(
            (hidden - empty).abs() <= 0.5,
            "an empty battery list and show-battery=false leave the same space: {hidden} vs {empty}"
        );

        set_batteries(panel, vec![battery(3, 60, true)]);
        harness.settle();
        let with_battery = footer_top(panel, "Quit");
        assert!(
            with_battery > empty + 5.0,
            "a battery row is taller than the empty space: {with_battery} vs {empty}"
        );
    }

    #[test]
    fn battery_tiles_are_compact_and_adapt_to_long_text_and_the_125_percent_scale() {
        let _lock = lock();
        install_platform();
        let harness = Harness::new("en", true, 1.0);
        let panel = &harness.panel;
        ready(&harness);
        panel.set_device_art(slint::Image::default());

        set_batteries(
            panel,
            vec![
                battery(0, 97, true),
                battery(1, 76, true),
                battery(2, 60, true),
            ],
        );
        harness.settle();
        let three = [
            text_bounds(panel, "Left: 97 %"),
            text_bounds(panel, "Right: 76 %"),
            text_bounds(panel, "Case: 60 %"),
        ];
        let card = ElementQuery::from_root(panel)
            .match_accessible_role(AccessibleRole::Region)
            .find_all()
            .into_iter()
            .find(|element| element.accessible_label().as_deref() != Some("Quick controls"))
            .expect("the device card is a region");
        let card_bounds = Bounds::of(&card);
        assert!(
            card_bounds.bottom - card_bounds.top <= 181.0,
            "the battery row does not leave spare height in the device card: {card_bounds:?}"
        );
        for bounds in three {
            assert!(
                bounds.right - bounds.left >= 91.0 && bounds.bottom - bounds.top >= 67.0,
                "a compact tile follows the main BatteryTile's 92x68 footprint: {bounds:?}"
            );
            assert!(
                bounds.bottom - bounds.top <= 68.75,
                "the compact tile keeps the 68 px footprint instead of absorbing the card's spare height: {bounds:?}"
            );
        }
        for pair in three.windows(2) {
            assert!(
                !pair[0].overlaps(pair[1]),
                "the three tiles do not overlap: {pair:?}"
            );
            assert!(
                (pair[0].top - pair[1].top).abs() <= 0.75,
                "the three short tiles share one row: {pair:?}"
            );
        }

        set_batteries(panel, vec![battery(0, 97, true), battery(1, 76, true)]);
        harness.settle();
        let two = [
            text_bounds(panel, "Left: 97 %"),
            text_bounds(panel, "Right: 76 %"),
        ];
        assert!((two[0].top - two[1].top).abs() <= 0.75);
        assert!(!two[0].overlaps(two[1]));

        set_batteries(panel, vec![battery(2, 60, true)]);
        harness.settle();
        let one = text_bounds(panel, "Case: 60 %");
        assert!(
            one.right - one.left >= 91.0
                && one.bottom - one.top >= 67.0
                && one.bottom - one.top <= 68.75
        );
        let texts = labels_with_role(panel, AccessibleRole::Text);
        assert!(
            !texts.iter().any(|text| text.starts_with("Left:")
                || text.starts_with("Right:")
                || text.starts_with("Battery:")),
            "one battery draws one tile only: {texts:?}"
        );

        // Russian "Right: Unknown" is the longest short value. At 125 % the tile may wrap to a new row but it must
        // stay inside the panel, keep its full accessible label and never overlap a neighbour.
        slint::select_bundled_translation("ru").expect("Russian is bundled in the panel");
        slint::update_all_translations();
        panel.global::<Theme>().set_content_scale(1.25);
        set_batteries(
            panel,
            vec![
                battery(0, 97, true),
                battery(1, 0, false),
                battery(2, 60, true),
            ],
        );
        harness.settle();
        let labels = labels_with_role(panel, AccessibleRole::Text);
        for expected in ["Левый: 97 %", "Правый: Неизвестно", "Кейс: 60 %"]
        {
            assert!(labels.iter().any(|label| label == expected), "{labels:?}");
        }
        let large = [
            text_bounds(panel, "Левый: 97 %"),
            text_bounds(panel, "Правый: Неизвестно"),
            text_bounds(panel, "Кейс: 60 %"),
        ];
        let (width, _) = logical_size(panel);
        let margin = 16.0 * 1.25;
        for bounds in large {
            assert!(
                bounds.left >= margin - 0.5 && bounds.right <= width - margin + 0.75,
                "the tile stays inside the panel at 125 %: {bounds:?} in {width}"
            );
            assert!(
                bounds.right - bounds.left >= 92.0 * 1.25 - 1.0,
                "the compact size grows with the content scale: {bounds:?}"
            );
            assert!(
                bounds.bottom - bounds.top <= 68.0 * 1.25 + 0.75,
                "the scaled tile stays at the 68 logical px height at 125 %: {bounds:?}"
            );
        }
        for pair in large.windows(2) {
            assert!(
                !pair[0].overlaps(pair[1]),
                "wrapped battery tiles do not overlap: {pair:?}"
            );
        }
        slint::select_bundled_translation("en").expect("English is bundled in the panel");
        slint::update_all_translations();
    }

    #[test]
    fn the_panel_outline_overlay_does_not_swallow_pointer_clicks() {
        let _lock = lock();
        install_platform();
        let harness = Harness::new("en", false, 1.0);
        ready(&harness);
        let panel = &harness.panel;
        let quit = Bounds::of(&button(panel, "Quit"));
        let position = slint::LogicalPosition::new(
            (quit.left + quit.right) / 2.0,
            (quit.top + quit.bottom) / 2.0,
        );
        for event in [
            slint::platform::WindowEvent::PointerMoved { position },
            slint::platform::WindowEvent::PointerPressed {
                position,
                button: slint::platform::PointerEventButton::Left,
            },
            slint::platform::WindowEvent::PointerReleased {
                position,
                button: slint::platform::PointerEventButton::Left,
            },
        ] {
            panel.window().dispatch_event(event);
        }
        harness.settle();
        assert_eq!(
            vec!["quit".to_string()],
            harness.take_calls(),
            "the transparent border overlay is not a hit target: a pointer click reaches the footer button"
        );
    }

    #[test]
    fn connection_states_gate_the_device_actions_and_offer_connect_and_retry() {
        let _lock = lock();
        install_platform();
        let harness = Harness::new("en", false, 1.0);
        let panel = &harness.panel;

        panel.set_connection(TrayPanelConnection::NoDevice);
        panel.set_can_connect(true);
        harness.settle();
        let texts = labels_with_role(panel, AccessibleRole::Text);
        assert!(texts.iter().any(|text| text == "No devices"), "{texts:?}");
        let connect = button(panel, "Connect");
        assert_eq!(Some(true), connect.accessible_enabled());
        connect.invoke_accessible_default_action();
        assert_eq!(vec!["connect".to_string()], harness.take_calls());

        panel.set_can_connect(false);
        panel.set_device_name("Space One Pro".into());
        for (connection, word) in [
            (TrayPanelConnection::Connecting, "Connecting…"),
            (TrayPanelConnection::Ready, "Connected"),
            (TrayPanelConnection::Recovering, "Reconnecting…"),
            (TrayPanelConnection::Disconnected, "Disconnected"),
            (TrayPanelConnection::Failed, "Could not connect"),
            (TrayPanelConnection::NoDevice, "No devices"),
        ] {
            panel.set_connection(connection);
            harness.settle();
            let texts = labels_with_role(panel, AccessibleRole::Text);
            assert!(
                texts.iter().any(|text| text == word),
                "the {connection:?} status says {word:?}: {texts:?}"
            );
        }

        let modes = ready_modes();
        let presets = ready_presets();
        set_modes(panel, modes);
        panel.set_mode_index(0);
        set_presets(panel, presets);
        for connection in [
            TrayPanelConnection::Connecting,
            TrayPanelConnection::Recovering,
            TrayPanelConnection::Disconnected,
            TrayPanelConnection::Failed,
        ] {
            panel.set_connection(connection);
            harness.settle();
            let chosen_mode = button(panel, "Noise canceling");
            let chosen_preset = button(panel, "Work");
            assert_eq!(
                Some(false),
                chosen_mode.accessible_enabled(),
                "a mode is unavailable while {connection:?}"
            );
            assert_eq!(
                Some(false),
                chosen_preset.accessible_enabled(),
                "a preset is unavailable while {connection:?}"
            );
            chosen_mode.invoke_accessible_default_action();
            chosen_preset.invoke_accessible_default_action();
            assert!(
                harness.take_calls().is_empty(),
                "no write leaves the panel while {connection:?}"
            );
        }

        panel.set_connection(TrayPanelConnection::Ready);
        harness.settle();
        button(panel, "Noise canceling").invoke_accessible_default_action();
        assert_eq!(
            vec!["choose-mode:NoiseCanceling".to_string()],
            harness.take_calls()
        );
        button(panel, "Work").invoke_accessible_default_action();
        assert_eq!(
            vec!["apply-stored-quick-preset:work-key".to_string()],
            harness.take_calls()
        );

        panel.set_busy(true);
        harness.settle();
        for label in ["Noise canceling", "Work", "Open OpenSCL4", "Quit"] {
            let control = button(panel, label);
            if label == "Noise canceling" || label == "Work" {
                assert_eq!(
                    Some(false),
                    control.accessible_enabled(),
                    "{label} waits while busy"
                );
            } else {
                assert_eq!(
                    Some(true),
                    control.accessible_enabled(),
                    "the footer stays available while busy: {label}"
                );
            }
        }
        button(panel, "Noise canceling").invoke_accessible_default_action();
        button(panel, "Work").invoke_accessible_default_action();
        assert!(harness.take_calls().is_empty());
        button(panel, "Open OpenSCL4").invoke_accessible_default_action();
        button(panel, "Quit").invoke_accessible_default_action();
        assert_eq!(
            vec!["open".to_string(), "quit".to_string()],
            harness.take_calls()
        );
        panel.set_busy(false);

        panel.set_connection(TrayPanelConnection::Disconnected);
        panel.set_can_connect(true);
        panel.set_can_retry(false);
        harness.settle();
        button(panel, "Connect").invoke_accessible_default_action();
        assert_eq!(vec!["connect".to_string()], harness.take_calls());
        panel.set_busy(true);
        harness.settle();
        let connect = button(panel, "Connect");
        assert_eq!(Some(false), connect.accessible_enabled());
        connect.invoke_accessible_default_action();
        assert!(harness.take_calls().is_empty());
        panel.set_busy(false);
        panel.set_can_connect(false);

        panel.set_connection(TrayPanelConnection::Failed);
        panel.set_can_retry(true);
        harness.settle();
        let retry = button(panel, "Retry");
        retry.invoke_accessible_default_action();
        assert_eq!(vec!["retry".to_string()], harness.take_calls());
        assert!(
            buttons(panel)
                .iter()
                .all(|control| control.accessible_label().as_deref() != Some("Connect")),
            "a failed connection offers Retry, not a second Connect"
        );

        panel.set_connection(TrayPanelConnection::Connecting);
        panel.set_can_connect(true);
        panel.set_can_retry(true);
        harness.settle();
        assert!(
            buttons(panel).iter().all(|control| {
                let label = control.accessible_label().unwrap_or_default();
                label != "Connect" && label != "Retry"
            }),
            "no connection action is offered while the link is already being established"
        );
    }

    #[test]
    fn modes_keep_confirmed_pending_and_disabled_states_distinct_and_pass_keys() {
        let _lock = lock();
        install_platform();
        let harness = Harness::new("en", false, 1.0);
        let panel = &harness.panel;
        ready(&harness);
        let modes = vec![
            mode("nc-key", "Noise canceling", true),
            mode("normal-key", "Normal", true),
            mode("trans-key", "Transparency", true),
            mode("off-key", "Disabled mode", false),
        ];
        set_modes(panel, modes);
        panel.set_mode_index(0);
        harness.settle();

        assert!(
            has_label(panel, AccessibleRole::Groupbox, "Sound mode"),
            "the modes are one labelled group:\n{}",
            tree(panel)
        );
        let noise = button(panel, "Noise canceling");
        assert_eq!(Some(true), noise.accessible_checkable());
        assert_eq!(Some(true), noise.accessible_checked());
        assert_eq!(Some(true), noise.accessible_enabled());
        assert_eq!("", description(&noise));
        assert_eq!(Some(false), button(panel, "Normal").accessible_checked());
        let disabled = button(panel, "Disabled mode");
        assert_eq!(Some(false), disabled.accessible_enabled());
        assert_eq!(Some(false), disabled.accessible_checked());
        disabled.invoke_accessible_default_action();
        assert!(
            harness.take_calls().is_empty(),
            "a disabled mode never sends a request"
        );

        button(panel, "Normal").invoke_accessible_default_action();
        assert_eq!(
            vec!["choose-mode:normal-key".to_string()],
            harness.take_calls(),
            "the callback carries the stable key, not the index or the label"
        );

        panel.set_pending_mode("normal-key".into());
        panel.set_busy(true);
        harness.settle();
        let normal = button(panel, "Normal");
        assert_eq!(
            Some(false),
            normal.accessible_checked(),
            "a pending mode is not the confirmed selection"
        );
        assert_eq!(Some(false), normal.accessible_enabled());
        assert_eq!("Waiting for confirmation", description(&normal));
        assert_eq!(
            Some(true),
            button(panel, "Noise canceling").accessible_checked(),
            "the confirmed mode stays checked while another waits"
        );
        assert!(
            labels_with_role(panel, AccessibleRole::Text)
                .iter()
                .any(|text| text == "Pending"),
            "the pending marker is announced:\n{}",
            tree(panel)
        );
        normal.invoke_accessible_default_action();
        assert!(harness.take_calls().is_empty());

        panel.set_pending_mode("".into());
        panel.set_busy(false);
        harness.settle();
        assert_eq!("", description(&button(panel, "Normal")));

        panel.set_mode_index(-1);
        harness.settle();
        assert!(
            buttons(panel)
                .iter()
                .filter(|control| control.accessible_checkable() == Some(true))
                .all(|control| control.accessible_checked() == Some(false)),
            "mode-index -1 leaves no confirmed mode checked"
        );
    }

    #[test]
    fn many_long_modes_stay_reachable_inside_the_panel() {
        let _lock = lock();
        install_platform();
        let harness = Harness::new("en", false, 1.25);
        let panel = &harness.panel;
        ready(&harness);
        let labels = [
            "Noise canceling with a very long descriptive name",
            "Transparency with voice boost and a long label",
            "Normal without processing",
            "Airplane mode",
            "Night mode",
        ];
        let modes: Vec<TrayPanelMode> = labels
            .iter()
            .enumerate()
            .map(|(index, label)| mode(&format!("k{index}"), label, true))
            .collect();
        set_modes(panel, modes);
        panel.set_mode_index(0);
        harness.settle();

        let (width, _) = logical_size(panel);
        let rects: Vec<Bounds> = labels
            .iter()
            .map(|label| Bounds::of(&button(panel, label)))
            .collect();
        for (index, rect) in rects.iter().enumerate() {
            assert!(
                rect.left >= -0.5,
                "mode {index} starts inside the panel: {rect:?}"
            );
            assert!(
                rect.right <= width + 0.5,
                "mode {index} ends inside the panel ({width}): {rect:?}"
            );
            assert!(
                rect.right - rect.left > 30.0 && rect.bottom - rect.top > 20.0,
                "mode {index} has a visible cell: {rect:?}"
            );
            for (other_index, other) in rects.iter().enumerate().skip(index + 1) {
                assert!(
                    !rect.overlaps(*other),
                    "modes {index} and {other_index} do not overlap: {rect:?} vs {other:?}"
                );
            }
        }
        assert!(
            (rects[0].top - rects[1].top).abs() <= 1.0 && rects[3].top > rects[0].bottom,
            "five modes wrap into a second row: {rects:?}"
        );
        button(panel, labels[4]).invoke_accessible_default_action();
        assert_eq!(vec!["choose-mode:k4".to_string()], harness.take_calls());
    }

    #[test]
    fn presets_show_match_applied_pending_and_disabled_states() {
        let _lock = lock();
        install_platform();
        let harness = Harness::new("en", false, 1.0);
        let panel = &harness.panel;
        ready(&harness);
        set_presets(
            panel,
            vec![
                preset("work-key", "Work", 0, true),
                preset("trip-key", "On the go", 1, true),
                preset("music-key", "Music", 2, true),
            ],
        );
        harness.settle();

        assert!(
            has_label(panel, AccessibleRole::Groupbox, "Quick presets"),
            "the presets are one labelled group:\n{}",
            tree(panel)
        );
        let work = button(panel, "Work");
        let trip = button(panel, "On the go");
        let music = button(panel, "Music");
        assert_eq!(Some(true), work.accessible_checkable());
        assert_eq!(Some(false), work.accessible_checked());
        assert_eq!("", description(&work));
        assert_eq!(Some(true), trip.accessible_checkable());
        assert_eq!(Some(true), trip.accessible_checked());
        assert_eq!("Matches current settings", description(&trip));
        assert_eq!(Some(true), music.accessible_checkable());
        assert_eq!(Some(true), music.accessible_checked());
        assert_eq!("Last applied preset", description(&music));

        button(panel, "Work").invoke_accessible_default_action();
        assert_eq!(
            vec!["apply-stored-quick-preset:work-key".to_string()],
            harness.take_calls(),
            "the callback carries the stable preset key, not the name"
        );

        panel.set_pending_preset("work-key".into());
        panel.set_busy(true);
        harness.settle();
        let work = button(panel, "Work");
        assert_eq!(Some(false), work.accessible_checked());
        assert_eq!(Some(false), work.accessible_enabled());
        assert_eq!("Waiting for confirmation", description(&work));
        assert!(
            labels_with_role(panel, AccessibleRole::Text)
                .iter()
                .any(|text| text == "Pending"),
            "the pending marker is announced:\n{}",
            tree(panel)
        );
        assert_eq!(
            "Last applied preset",
            description(&button(panel, "Music")),
            "a confirmed applied preset keeps its confirmed state while another waits"
        );
        work.invoke_accessible_default_action();
        assert!(harness.take_calls().is_empty());

        panel.set_pending_preset("".into());
        panel.set_busy(false);
        harness.settle();
        assert_eq!("", description(&button(panel, "Work")));

        set_presets(
            panel,
            vec![
                preset("work-key", "Work", 0, true),
                preset("enabled-off", "Unavailable preset", 0, false),
            ],
        );
        harness.settle();
        let unavailable = button(panel, "Unavailable preset");
        assert_eq!(Some(false), unavailable.accessible_enabled());
        unavailable.invoke_accessible_default_action();
        assert!(
            harness.take_calls().is_empty(),
            "a disabled preset never sends a request"
        );
    }

    #[test]
    fn pending_on_confirmed_selected_and_applied_tiles_is_announced_and_gated() {
        let _lock = lock();
        install_platform();
        let harness = Harness::new("en", false, 1.0);
        let panel = &harness.panel;
        ready(&harness);
        set_modes(
            panel,
            vec![
                mode("NoiseCanceling", "Noise canceling", true),
                mode("Normal", "Normal", true),
            ],
        );
        panel.set_mode_index(0);
        set_presets(
            panel,
            vec![
                preset("trip-key", "On the go", 1, true),
                preset("music-key", "Music", 2, true),
            ],
        );
        panel.set_pending_mode("NoiseCanceling".into());
        panel.set_pending_preset("music-key".into());
        panel.set_busy(true);
        harness.settle();

        // The confirmed mode is already the selected tile; the pending key must still be announced as waiting and
        // must not be mistaken for a fresh confirmation.
        let noise = button(panel, "Noise canceling");
        assert_eq!(Some(true), noise.accessible_checked());
        assert_eq!(Some(false), noise.accessible_enabled());
        assert_eq!("Waiting for confirmation", description(&noise));
        let music = button(panel, "Music");
        assert_eq!(Some(true), music.accessible_checked());
        assert_eq!(Some(false), music.accessible_enabled());
        assert_eq!("Waiting for confirmation", description(&music));
        assert_eq!(
            2,
            labels_with_role(panel, AccessibleRole::Text)
                .iter()
                .filter(|text| text.as_str() == "Pending")
                .count(),
            "the pending mode and the pending preset each draw the accessible pending mark:\n{}",
            tree(panel)
        );

        // A matched (state 1) preset that is waiting keeps its confirmed checked state and its own description
        // becomes the pending one; a previously applied preset that is no longer pending returns to its state.
        panel.set_pending_preset("trip-key".into());
        harness.settle();
        let trip = button(panel, "On the go");
        assert_eq!(Some(true), trip.accessible_checked());
        assert_eq!(Some(false), trip.accessible_enabled());
        assert_eq!("Waiting for confirmation", description(&trip));
        let music = button(panel, "Music");
        assert_eq!("Last applied preset", description(&music));
        assert_eq!(Some(false), music.accessible_enabled());

        noise.invoke_accessible_default_action();
        trip.invoke_accessible_default_action();
        music.invoke_accessible_default_action();
        assert!(harness.take_calls().is_empty());
    }

    #[test]
    fn many_long_presets_stay_reachable_inside_the_panel() {
        let _lock = lock();
        install_platform();
        let harness = Harness::new("ru", false, 1.25);
        let panel = &harness.panel;
        ready(&harness);
        let names = [
            "Работа с очень длинным названием пресета",
            "В дороге и в аэропорту",
            "Музыка",
            "Звонки",
            "Поздний вечер",
        ];
        let presets: Vec<TrayPanelPreset> = names
            .iter()
            .enumerate()
            .map(|(index, name)| {
                preset(
                    &format!("p{index}"),
                    name,
                    if index == 1 {
                        1
                    } else if index == 2 {
                        2
                    } else {
                        0
                    },
                    index != 4,
                )
            })
            .collect();
        set_presets(panel, presets);
        harness.settle();

        let (width, _) = logical_size(panel);
        let rects: Vec<Bounds> = names
            .iter()
            .map(|name| Bounds::of(&button(panel, name)))
            .collect();
        for (index, rect) in rects.iter().enumerate() {
            assert!(
                rect.left >= -0.5,
                "preset {index} starts inside the panel: {rect:?}"
            );
            assert!(
                rect.right <= width + 0.5,
                "preset {index} ends inside the panel ({width}): {rect:?}"
            );
            assert!(
                rect.right - rect.left > 30.0 && rect.bottom - rect.top > 20.0,
                "preset {index} has a visible cell: {rect:?}"
            );
            for (other_index, other) in rects.iter().enumerate().skip(index + 1) {
                assert!(
                    !rect.overlaps(*other),
                    "presets {index} and {other_index} do not overlap: {rect:?} vs {other:?}"
                );
            }
        }
        assert!(
            rects[3].top > rects[0].bottom,
            "five presets wrap into a second row: {rects:?}"
        );
        button(panel, names[0]).invoke_accessible_default_action();
        assert_eq!(
            vec!["apply-stored-quick-preset:p0".to_string()],
            harness.take_calls()
        );
        button(panel, names[2]).invoke_accessible_default_action();
        assert_eq!(
            vec!["apply-stored-quick-preset:p2".to_string()],
            harness.take_calls()
        );
    }

    #[test]
    fn a_bounded_height_scrolls_and_keyboard_reaches_the_last_preset_and_quit() {
        let _lock = lock();
        install_platform();
        let harness = Harness::new("ru", false, 1.25);
        let panel = &harness.panel;
        ready(&harness);
        panel.set_device_name("Space One Pro с очень длинным названием модели".into());
        set_batteries(
            panel,
            vec![
                battery(0, 100, true),
                battery(1, 0, true),
                battery(2, 42, true),
                battery(3, 87, true),
            ],
        );
        let mode_labels = [
            "Адаптивное шумоподавление с длинным названием",
            "Прозрачность с усилением голоса",
            "Обычный режим без обработки",
            "Режим полёта",
            "Ночной режим",
        ];
        set_modes(
            panel,
            mode_labels
                .iter()
                .enumerate()
                .map(|(index, label)| mode(&format!("m{index}"), label, true))
                .collect(),
        );
        panel.set_mode_index(0);
        let preset_names = [
            "Работа с очень длинным названием пресета",
            "В дороге и в аэропорту",
            "Музыка",
            "Звонки",
            "Поздний вечер",
        ];
        set_presets(
            panel,
            preset_names
                .iter()
                .enumerate()
                .map(|(index, name)| {
                    preset(
                        &format!("p{index}"),
                        name,
                        if index == 1 {
                            1
                        } else if index == 2 {
                            2
                        } else {
                            0
                        },
                        true,
                    )
                })
                .collect(),
        );
        let last_preset = preset_names[4];
        let natural_last = Bounds::of(&button(panel, last_preset));
        let natural_footer = Bounds::of(&button(panel, "Выйти"));
        assert!(
            natural_last.bottom > 800.0 && natural_footer.bottom > 800.0,
            "without a cap the last preset and footer sit below 800 px: {natural_last:?} {natural_footer:?}"
        );
        panel.set_available_height(800.0);
        panel
            .window()
            .set_size(slint::LogicalSize::new(470.0, 800.0));
        harness.settle();

        // With the compact battery tiles and the wider footer padding the scrolled-away presets are no longer
        // exposed in the accessibility tree until the Flickable brings them into view.
        assert!(
            buttons(panel)
                .iter()
                .all(|control| control.accessible_label().as_deref() != Some(last_preset)),
            "the last preset starts outside the 800 px viewport and is not exposed before scrolling"
        );
        assert!(
            buttons(panel)
                .iter()
                .all(|control| control.accessible_label().as_deref() != Some("Выйти")),
            "the footer starts outside the 800 px viewport and is not exposed until it scrolls in"
        );

        // The pointer wheel shares the same container and brings the footer in and back out of view.
        button(panel, mode_labels[0]).scroll(0.0, -2000.0);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(500));
        panel.show().expect("the wheel-scrolled panel relayouts");
        assert!(
            buttons(panel)
                .iter()
                .any(|control| control.accessible_label().as_deref() == Some("Выйти")),
            "the mouse wheel scrolls the footer into the viewport"
        );
        let wheel_footer = Bounds::of(&button(panel, "Выйти"));
        assert!(
            wheel_footer.top >= -0.5 && wheel_footer.bottom <= 800.5,
            "the wheel scroll keeps the footer inside the 800 px viewport: {wheel_footer:?}"
        );
        button(panel, "Выйти").scroll(0.0, 2000.0);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(500));
        panel.show().expect("the wheel-scrolled panel relayouts");
        assert!(
            buttons(panel)
                .iter()
                .all(|control| control.accessible_label().as_deref() != Some("Выйти")),
            "a wheel scroll back to the top leaves the footer outside the viewport again"
        );

        focus_until(panel, last_preset);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(400));
        panel.show().expect("the scrolled panel relayouts");
        let rect = Bounds::of(&button(panel, last_preset));
        assert!(
            rect.top >= -0.5 && rect.bottom <= 800.5,
            "Tab scrolls the last preset into the 800 px viewport: {rect:?}"
        );
        press(panel, " ");
        assert_eq!(
            vec!["apply-stored-quick-preset:p4".to_string()],
            harness.take_calls()
        );

        focus_until(panel, "Открыть OpenSCL4");
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(400));
        panel.show().expect("the scrolled panel relayouts");
        let open = button(panel, "Открыть OpenSCL4");
        let ring = focus_ring(&open).expect("the focused Open button draws its outward focus ring");
        let ring = Bounds::of(&ring);
        assert!(
            ring.top >= -0.5 && ring.bottom <= 800.5,
            "the complete focus ring of Open stays inside the 800 px viewport: {ring:?}"
        );
        press(panel, " ");
        assert_eq!(vec!["open".to_string()], harness.take_calls());

        focus_until(panel, "Выйти");
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(400));
        panel.show().expect("the scrolled panel relayouts");
        let quit = button(panel, "Выйти");
        let rect = Bounds::of(&quit);
        assert!(
            rect.top >= -0.5 && rect.bottom <= 800.5,
            "Tab scrolls the footer into the 800 px viewport: {rect:?}"
        );
        let ring = focus_ring(&quit).expect("the focused Quit button draws its outward focus ring");
        let ring = Bounds::of(&ring);
        assert!(
            ring.top >= -0.5 && ring.bottom <= 800.5,
            "the complete focus ring of Quit stays inside the 800 px viewport: {ring:?}"
        );
        press(panel, " ");
        assert_eq!(vec!["quit".to_string()], harness.take_calls());
    }

    #[test]
    fn empty_sections_leave_no_heading_and_no_space() {
        let _lock = lock();
        install_platform();
        let harness = Harness::new("en", false, 1.0);
        let panel = &harness.panel;
        panel.set_device_name("Space One Pro".into());
        panel.set_connection(TrayPanelConnection::Ready);
        harness.settle();

        let empty = footer_top(panel, "Quit");
        assert!(
            labels_with_role(panel, AccessibleRole::Groupbox).is_empty(),
            "no section heading is drawn for empty lists:\n{}",
            tree(panel)
        );
        assert!(
            !labels_with_role(panel, AccessibleRole::Text)
                .iter()
                .any(|text| text == "Sound mode"
                    || text == "Quick presets"
                    || text == "No presets yet"),
            "an empty section leaves no title and no placeholder"
        );

        set_modes(panel, ready_modes());
        harness.settle();
        let with_modes = footer_top(panel, "Quit");
        assert!(with_modes > empty + 20.0);
        assert!(has_label(panel, AccessibleRole::Groupbox, "Sound mode"));
        assert!(!has_label(panel, AccessibleRole::Groupbox, "Quick presets"));

        set_presets(panel, ready_presets());
        harness.settle();
        let with_both = footer_top(panel, "Quit");
        assert!(with_both > with_modes + 20.0);
        assert!(has_label(panel, AccessibleRole::Groupbox, "Quick presets"));

        panel.set_show_modes(false);
        harness.settle();
        assert!(!has_label(panel, AccessibleRole::Groupbox, "Sound mode"));
        assert!(has_label(panel, AccessibleRole::Groupbox, "Quick presets"));
        panel.set_show_presets(false);
        harness.settle();
        let hidden = footer_top(panel, "Quit");
        assert!(
            (hidden - empty).abs() <= 0.5,
            "hiding both sections restores the empty height: {hidden} vs {empty}"
        );

        panel.set_show_modes(true);
        panel.set_show_presets(true);
        set_modes(panel, vec![]);
        set_presets(panel, vec![]);
        harness.settle();
        let empty_again = footer_top(panel, "Quit");
        assert!((empty_again - empty).abs() <= 0.5);
    }

    #[test]
    fn a_notice_is_shown_and_retry_is_offered_only_when_the_model_allows_it() {
        let _lock = lock();
        install_platform();
        let harness = Harness::new("en", false, 1.0);
        let panel = &harness.panel;
        ready(&harness);

        // The generic notice is also a preset's only notice when its first write ended as an unconfirmed
        // result: say only that the command did not complete, never that nothing was applied.
        let failed = "The command did not complete. Try again.";
        let partial =
            "The preset was not applied in full: the device did not confirm every setting.";
        // Refused is only RejectedBeforeWrite, QueueTimeout or a synchronous DispatchError, so this wording
        // is guaranteed by the session: no frame was sent and the device's previous value is untouched.
        let rejected = "The change was rejected. The device kept its previous value.";
        // Unconfirmed also covers Disconnected and session errors that may arrive before transmission: the
        // wording names only the missing confirmation and makes no claim that the change was sent.
        let unconfirmed = "The device did not confirm the change. Its current value is unknown.";
        assert!(
            !unconfirmed.contains("sent"),
            "the unconfirmed notice must not claim a frame was sent"
        );
        assert!(
            !failed.contains("applied"),
            "the generic notice must not claim that nothing was applied"
        );

        panel.set_notice(1);
        harness.settle();
        let texts = labels_with_role(panel, AccessibleRole::Text);
        assert!(texts.iter().any(|text| text == failed), "{texts:?}");
        assert!(
            buttons(panel)
                .iter()
                .all(|control| control.accessible_label().as_deref() != Some("Retry")),
            "Retry is hidden when the model does not offer it"
        );

        panel.set_can_retry(true);
        harness.settle();
        let retry = button(panel, "Retry");
        retry.invoke_accessible_default_action();
        assert_eq!(vec!["retry".to_string()], harness.take_calls());

        panel.set_notice(2);
        harness.settle();
        let texts = labels_with_role(panel, AccessibleRole::Text);
        assert!(texts.iter().any(|text| text == partial), "{texts:?}");
        assert!(!texts.iter().any(|text| text == failed));

        panel.set_notice(3);
        harness.settle();
        let texts = labels_with_role(panel, AccessibleRole::Text);
        assert!(texts.iter().any(|text| text == rejected), "{texts:?}");
        assert!(
            !texts
                .iter()
                .any(|text| text == failed || text == unconfirmed)
        );

        panel.set_notice(4);
        harness.settle();
        let texts = labels_with_role(panel, AccessibleRole::Text);
        assert!(texts.iter().any(|text| text == unconfirmed), "{texts:?}");
        assert!(!texts.iter().any(|text| text == failed || text == rejected));

        panel.set_notice(7);
        harness.settle();
        let texts = labels_with_role(panel, AccessibleRole::Text);
        assert!(
            texts.iter().any(|text| text == failed),
            "a notice value added later has a safe generic wording: {texts:?}"
        );

        panel.set_notice(0);
        panel.set_can_retry(false);
        harness.settle();
        let texts = labels_with_role(panel, AccessibleRole::Text);
        assert!(!texts.iter().any(|text| text == failed || text == partial));
    }

    #[test]
    fn the_panel_follows_the_language_and_content_scale_and_stays_in_its_width() {
        let _lock = lock();
        install_platform();
        let mut heights = Vec::new();
        for language in ["en", "ru"] {
            for dark in [false, true] {
                for scale in [1.0_f32, 1.1, 1.25] {
                    let harness = Harness::new(language, dark, scale);
                    ready(&harness);
                    let panel = &harness.panel;
                    let (width, _) = logical_size(panel);
                    assert!(
                        (width - 376.0 * scale).abs() <= 1.5,
                        "{language} dark={dark} scale={scale}: default width is 376 * scale, got {width}"
                    );
                    let texts = labels_with_role(panel, AccessibleRole::Text);
                    let expected: &[&str] = if language == "ru" {
                        &["OpenSCL4", "Открыть OpenSCL4", "Выйти", "Подключено"]
                    } else {
                        &["OpenSCL4", "Open OpenSCL4", "Quit", "Connected"]
                    };
                    for label in expected {
                        assert!(
                            texts.iter().any(|text| text == label),
                            "{language} scale={scale}: {label:?} in {texts:?}"
                        );
                    }
                    let groupboxes = labels_with_role(panel, AccessibleRole::Groupbox);
                    let expected_groups: &[&str] = if language == "ru" {
                        &["Режим звука", "Быстрые пресеты"]
                    } else {
                        &["Sound mode", "Quick presets"]
                    };
                    for label in expected_groups {
                        assert!(
                            groupboxes.iter().any(|group| group == label),
                            "{groupboxes:?}"
                        );
                    }
                    let other = if language == "ru" {
                        "Sound mode"
                    } else {
                        "Режим звука"
                    };
                    assert!(
                        !texts
                            .iter()
                            .chain(groupboxes.iter())
                            .any(|word| word == other),
                        "the other language is not drawn: {texts:?} {groupboxes:?}"
                    );
                    let tile = button(panel, "Noise canceling");
                    assert!(
                        (tile.size().width - scale * 112.0).abs() <= 2.0,
                        "the tile follows the content scale ({scale}): {:?}",
                        tile.size()
                    );
                    heights.push((
                        language,
                        dark,
                        scale,
                        footer_top(
                            panel,
                            if language == "ru" {
                                "Выйти"
                            } else {
                                "Quit"
                            },
                        ),
                    ));
                    panel.hide().expect("the panel hides");
                }
            }
        }
        for language in ["en", "ru"] {
            for dark in [false, true] {
                let small = heights
                    .iter()
                    .find(|(lang, is_dark, scale, _)| {
                        lang == &language && is_dark == &dark && *scale == 1.0
                    })
                    .expect("the 100 % height is measured")
                    .3;
                let large = heights
                    .iter()
                    .find(|(lang, is_dark, scale, _)| {
                        lang == &language && is_dark == &dark && *scale == 1.25
                    })
                    .expect("the 125 % height is measured")
                    .3;
                let middle = heights
                    .iter()
                    .find(|(lang, is_dark, scale, _)| {
                        lang == &language && is_dark == &dark && *scale == 1.1
                    })
                    .expect("the 110 % height is measured")
                    .3;
                assert!(
                    middle > small * 1.05,
                    "{language} dark={dark}: 110 % grows the layout ({middle} vs {small})"
                );
                assert!(
                    large > middle * 1.05,
                    "{language} dark={dark}: 125 % grows past 110 % ({large} vs {middle})"
                );
                assert!(
                    large > small * 1.1,
                    "{language} dark={dark}: 125 % grows the layout ({large} vs {small})"
                );
            }
        }

        let harness = Harness::new("en", false, 1.0);
        ready(&harness);
        let panel = &harness.panel;
        let before = button(panel, "Noise canceling").size().width;
        slint::select_bundled_translation("ru").expect("Russian is bundled in the panel");
        slint::update_all_translations();
        harness.settle();
        let texts = labels_with_role(panel, AccessibleRole::Text);
        let groupboxes = labels_with_role(panel, AccessibleRole::Groupbox);
        assert!(
            groupboxes.iter().any(|group| group == "Режим звука"),
            "{groupboxes:?}"
        );
        assert!(!groupboxes.iter().any(|group| group == "Sound mode"));
        assert!(!texts.iter().any(|text| text == "Sound mode"));
        panel.global::<Theme>().set_content_scale(1.25);
        harness.settle();
        let after = button(panel, "Noise canceling").size().width;
        assert!(
            after > before * 1.15,
            "the live content scale grows the tile: {before} -> {after}"
        );
        let height_before_theme = footer_top(panel, "Выйти");
        panel.global::<Theme>().set_dark(true);
        harness.settle();
        assert!(
            (footer_top(panel, "Выйти") - height_before_theme).abs() < 0.5,
            "switching the theme keeps the layout"
        );
        assert!(height_before_theme > 0.0);
    }

    #[test]
    fn the_panel_keeps_symmetric_margins_and_a_full_width_divider() {
        let _lock = lock();
        install_platform();
        for scale in [1.0_f32, 1.25] {
            let harness = Harness::new("en", false, scale);
            ready(&harness);
            let panel = &harness.panel;
            let (width, _) = logical_size(panel);
            let card = ElementQuery::from_root(panel)
                .match_accessible_role(AccessibleRole::Region)
                .find_all()
                .into_iter()
                .find(|element| element.accessible_label().as_deref() == Some("Space One Pro"))
                .expect("the device card is a region named by the model");
            let card = Bounds::of(&card);
            let margin = 16.0 * scale;
            assert!(
                (card.left - margin).abs() <= 0.75,
                "scale {scale}: the card keeps the 16 logical px left margin: {card:?}"
            );
            assert!(
                (width - card.right - margin).abs() <= 0.75,
                "scale {scale}: the card keeps the 16 logical px right margin: {card:?} in {width}"
            );
            let divider = ElementQuery::from_root(panel)
                .match_type_name("Rectangle")
                .find_all()
                .into_iter()
                .find(|rectangle| {
                    let size = rectangle.size();
                    (size.height - 1.0).abs() <= 0.5 && size.width >= width - 1.0
                })
                .expect("the footer divider is a 1 px rule across the panel");
            let divider = Bounds::of(&divider);
            assert!(
                divider.left.abs() <= 0.5 && (divider.right - width).abs() <= 0.75,
                "scale {scale}: the footer divider spans the full panel width: {divider:?} in {width}"
            );
            let open = Bounds::of(&button(panel, "Open OpenSCL4"));
            let quit = Bounds::of(&button(panel, "Quit"));
            assert!(
                (open.left - margin).abs() <= 1.0,
                "scale {scale}: Open starts at the same 16 logical px content margin: {open:?}"
            );
            assert!(
                (width - margin - quit.right).abs() <= 1.0,
                "scale {scale}: Quit ends at the same 16 logical px content margin, clear of the rounded edge: {quit:?} in {width}"
            );
            assert!(
                quit.left > open.right,
                "scale {scale}: the two footer actions do not overlap: {open:?} {quit:?}"
            );
            panel.hide().expect("the panel hides");
        }
    }

    #[test]
    fn russian_new_strings_are_translated_in_the_panel_bundle() {
        let _lock = lock();
        install_platform();
        let harness = Harness::new("ru", false, 1.0);
        let panel = &harness.panel;
        ready(&harness);
        panel.set_device_name("Space One Pro".into());
        set_batteries(panel, vec![battery(3, 0, false)]);
        set_modes(
            panel,
            vec![
                mode("NoiseCanceling", "Шумоподавление", true),
                mode("Normal", "Обычный", true),
            ],
        );
        panel.set_mode_index(0);
        panel.set_pending_mode("Normal".into());
        panel.set_busy(true);
        panel.set_notice(1);
        panel.set_can_retry(true);
        harness.settle();

        let texts = labels_with_role(panel, AccessibleRole::Text);
        assert!(
            texts.iter().any(|text| text == "Заряд: Неизвестно"),
            "the unknown battery is worded in Russian: {texts:?}"
        );
        let normal = button(panel, "Обычный");
        assert_eq!("Ожидание подтверждения", description(&normal));
        assert!(
            texts
                .iter()
                .any(|text| text == "Не удалось выполнить команду. Попробуйте ещё раз."),
            "the command notice is worded in Russian: {texts:?}"
        );
        panel.set_notice(3);
        harness.settle();
        let texts = labels_with_role(panel, AccessibleRole::Text);
        assert!(
            texts
                .iter()
                .any(|text| text == "Изменение отклонено. На устройстве осталось прежнее значение."),
            "the refusal notice is worded in Russian: {texts:?}"
        );
        panel.set_notice(4);
        harness.settle();
        let texts = labels_with_role(panel, AccessibleRole::Text);
        assert!(
            texts.iter().any(|text| {
                text == "Устройство не подтвердило изменение. Текущее значение неизвестно."
            }),
            "the unconfirmed notice is worded in Russian: {texts:?}"
        );
        panel.set_notice(1);
        harness.settle();
        assert!(
            texts.iter().any(|text| text == "Ожидание"),
            "the pending mark comes from the shared StatusIcon in Russian: {texts:?}"
        );
        let texts = labels_with_role(panel, AccessibleRole::Text);
        assert!(texts.iter().any(|text| text == "Подключено"), "{texts:?}");
        assert!(
            labels_with_role(panel, AccessibleRole::Groupbox)
                .iter()
                .any(|group| group == "Режим звука")
        );
        panel.set_connection(TrayPanelConnection::Recovering);
        harness.settle();
        let texts = labels_with_role(panel, AccessibleRole::Text);
        assert!(
            texts.iter().any(|text| text == "Переподключение…"),
            "{texts:?}"
        );
    }

    #[test]
    fn tab_walks_every_enabled_action_in_order_with_one_visible_ring() {
        let _lock = lock();
        install_platform();
        let harness = Harness::new("en", false, 1.0);
        let panel = &harness.panel;
        ready(&harness);
        set_modes(
            panel,
            vec![
                mode("nc-key", "Noise canceling", true),
                mode("off-key", "Disabled mode", false),
                mode("trans-key", "Transparency", true),
            ],
        );
        panel.set_mode_index(0);
        set_presets(
            panel,
            vec![
                preset("work-key", "Work", 0, true),
                preset("trip-key", "Disabled preset", 0, false),
                preset("music-key", "Music", 0, true),
            ],
        );
        harness.settle();
        assert!(
            focused_labels(panel).is_empty(),
            "nothing holds the keyboard focus before the first Tab:\n{}",
            tree(panel)
        );

        let expected = [
            "Noise canceling",
            "Transparency",
            "Work",
            "Music",
            "Open OpenSCL4",
            "Quit",
        ];
        let mut visited = Vec::new();
        for _ in 0..expected.len() {
            press(panel, "\t");
            let focused = focused_labels(panel);
            assert_eq!(
                1,
                focused.len(),
                "exactly one control draws the keyboard ring after Tab: {focused:?}\n{}",
                tree(panel)
            );
            visited.push(focused[0].clone());
        }
        assert_eq!(
            expected.to_vec(),
            visited,
            "Tab order skips the two disabled controls"
        );

        // Space/Enter activate the focused control; the focused tile/preset also keeps its ring.
        press(panel, " ");
        assert_eq!(vec!["quit".to_string()], harness.take_calls());
        focus_until(panel, "Noise canceling");
        press(panel, " ");
        assert_eq!(vec!["choose-mode:nc-key".to_string()], harness.take_calls());
        focus_until(panel, "Transparency");
        press(panel, "\n");
        assert_eq!(
            vec!["choose-mode:trans-key".to_string()],
            harness.take_calls()
        );
        focus_until(panel, "Work");
        press(panel, " ");
        assert_eq!(
            vec!["apply-stored-quick-preset:work-key".to_string()],
            harness.take_calls()
        );
        focus_until(panel, "Music");
        press(panel, " ");
        assert_eq!(
            vec!["apply-stored-quick-preset:music-key".to_string()],
            harness.take_calls()
        );
        focus_until(panel, "Open OpenSCL4");
        press(panel, " ");
        assert_eq!(vec!["open".to_string()], harness.take_calls());
        focus_until(panel, "Quit");
        press(panel, "\n");
        assert_eq!(vec!["quit".to_string()], harness.take_calls());
    }

    #[test]
    fn the_panel_source_has_no_ldac_or_invented_extras() {
        let source = include_str!("../ui/tray_panel.slint").to_lowercase();
        for forbidden in ["ldac", "gaming", "multipoint"] {
            assert!(
                !source.contains(forbidden),
                "the tray panel source does not carry the unsupported {forbidden:?} surface"
            );
        }
        let code = include_str!("../ui/tray_panel.slint")
            .lines()
            .map(|line| line.split("//").next().unwrap_or(""))
            .collect::<Vec<_>>()
            .join("\n");
        for forbidden in ["AppState", "Actions"] {
            assert!(
                !code.contains(forbidden),
                "the panel never reads the window global {forbidden}; its shared components import types.slint transitively, which is expected"
            );
        }
        assert!(!source.contains("systemtrayicon"));

        let _lock = lock();
        install_platform();
        let harness = Harness::new("en", false, 1.0);
        let panel = &harness.panel;
        panel.set_device_name("Space One Pro".into());
        panel.set_connection(TrayPanelConnection::Ready);
        harness.settle();
        let labels = labels_with_role(panel, AccessibleRole::Button);
        assert!(
            labels
                .iter()
                .all(|label| !label.to_lowercase().contains("ldac")),
            "{labels:?}"
        );
        assert_eq!(
            vec!["Quit".to_string(), "Open OpenSCL4".to_string()].len(),
            labels.len()
        );
        assert!(
            labels
                .iter()
                .all(|label| label != "Work" && label != "Music"),
            "no preset is invented when the model sends none: {labels:?}"
        );
    }

    /// W7 (#445) additive W6 detail: the panel names the confirmed fields, the first unconfirmed field, the stop
    /// reason and the skipped count while a preset notice owns the notice slot; a sound-mode notice or no notice
    /// never shows stale preset detail. The existing skipped count stays when a later notice does not own it.
    #[test]
    fn preset_result_detail_is_shown_only_for_the_preset_notice_that_owns_the_slot() {
        let _lock = lock();
        install_platform();
        let harness = Harness::new("en", false, 1.0);
        let panel = &harness.panel;
        ready(&harness);

        panel.set_notice(2);
        panel.set_preset_confirmed("Sound mode, Equalizer".into());
        panel.set_preset_unconfirmed("LDAC".into());
        panel.set_preset_stop(TrayPanelPresetStop::Unavailable);
        panel.set_preset_unavailable_reason(
            "Changing is available when both earbuds are connected".into(),
        );
        panel.set_preset_skipped(2);
        harness.settle();
        let texts = labels_with_role(panel, AccessibleRole::Text);
        for expected in [
            "The device confirmed these settings before the application stopped: Sound mode, Equalizer.",
            "Could not change “LDAC”. Changing is available when both earbuds are connected.",
            "Settings not applied: 2.",
        ] {
            assert!(
                texts.iter().any(|text| text == expected),
                "missing {expected:?} in {texts:?}"
            );
        }

        panel.set_preset_stop(TrayPanelPresetStop::NotConfirmed);
        harness.settle();
        let texts = labels_with_role(panel, AccessibleRole::Text);
        assert!(
            texts
                .iter()
                .any(|text| { text == "The device did not confirm the change to “LDAC”." }),
            "{texts:?}"
        );
        assert!(
            !texts
                .iter()
                .any(|text| text.contains("The device kept its previous value")),
            "a read-back mismatch or refusal must not claim the device kept the old value: {texts:?}"
        );
        assert!(
            !texts
                .iter()
                .any(|text| text.contains(" sent") || text.contains("current value is unknown")),
            "NotConfirmed may be a refusal without a write: it must not claim the change was sent or may have been sent: {texts:?}"
        );

        panel.set_preset_stop(TrayPanelPresetStop::Interrupted);
        harness.settle();
        let texts = labels_with_role(panel, AccessibleRole::Text);
        assert!(
            texts.iter().any(|text| {
                text == "The preset stopped before the change to “LDAC” was sent."
            }),
            "{texts:?}"
        );
        assert!(
            !texts
                .iter()
                .any(|text| text.contains("kept its previous value")
                    || text.contains("current value is unknown")
                    || text.contains("may have been sent")),
            "a pre-write interruption must not claim the old value stayed or is unknown: {texts:?}"
        );

        panel.set_preset_stop(TrayPanelPresetStop::InterruptedMayHaveWritten);
        harness.settle();
        let texts = labels_with_role(panel, AccessibleRole::Text);
        assert!(
            texts.iter().any(|text| {
                text == "The change to “LDAC” may have been sent, but the device did not confirm it. Its current value is unknown."
            }),
            "{texts:?}"
        );

        // Field-less reasons (W6 can report no unconfirmed field when the link drops after all outcomes applied).
        panel.set_preset_unconfirmed("".into());
        panel.set_notice(2);
        panel.set_preset_stop(TrayPanelPresetStop::NotConfirmed);
        harness.settle();
        let texts = labels_with_role(panel, AccessibleRole::Text);
        assert!(
            texts
                .iter()
                .any(|text| text == "The device did not confirm the remaining settings."),
            "{texts:?}"
        );
        panel.set_preset_stop(TrayPanelPresetStop::Interrupted);
        harness.settle();
        let texts = labels_with_role(panel, AccessibleRole::Text);
        assert!(
            texts
                .iter()
                .any(|text| { text == "The preset stopped before the remaining change was sent." }),
            "{texts:?}"
        );
        panel.set_preset_stop(TrayPanelPresetStop::InterruptedMayHaveWritten);
        harness.settle();
        let texts = labels_with_role(panel, AccessibleRole::Text);
        assert!(
            texts.iter().any(|text| {
                text == "The connection was lost before the preset application completed. Changes may have been sent to the device but were not confirmed."
            }),
            "{texts:?}"
        );
        assert!(
            texts
                .iter()
                .all(|text| !text.contains("already sent") && !text.contains("already-sent")),
            "fieldless interrupted-may-have-written must not say the changes were already sent: {texts:?}"
        );
        assert!(
            texts.iter().any(|text| text.contains("may have been sent")),
            "fieldless interrupted-may-have-written must be hedged: {texts:?}"
        );

        // A plain failed preset has no field detail; the generic command notice remains, and the skipped count and
        // confirmed fields it still reports are not dropped.
        panel.set_notice(1);
        panel.set_preset_unconfirmed("".into());
        panel.set_preset_stop(TrayPanelPresetStop::Failed);
        harness.settle();
        let texts = labels_with_role(panel, AccessibleRole::Text);
        assert!(
            texts
                .iter()
                .any(|text| text == "The command did not complete. Try again.")
        );
        assert!(texts.iter().any(|text| text == "Settings not applied: 2."));
        assert!(
            !texts
                .iter()
                .any(|text| text.starts_with("Could not change"))
        );

        // The mode notice uses the same notice slot: W7 clears the preset detail, so no preset sentence is shown.
        panel.set_notice(1);
        panel.set_preset_confirmed("".into());
        panel.set_preset_stop(TrayPanelPresetStop::None);
        panel.set_preset_skipped(0);
        harness.settle();
        let texts = labels_with_role(panel, AccessibleRole::Text);
        assert!(
            !texts
                .iter()
                .any(|text| text.starts_with("The device confirmed"))
        );
        assert!(
            !texts
                .iter()
                .any(|text| text.starts_with("Settings not applied"))
        );
    }
}
