//! Regression tests for the modal dialogs in the release window (#619).
//! The testing platform dispatches input to the real Slint controls. Only Bluetooth,
//! persistence and the clipboard are isolated by the same seams as the wiring tests.
use i_slint_backend_testing::ElementHandle;
use slint::platform::{Key, PointerEventButton, WindowEvent};

use super::super::super::profiles::Store;
use super::*;

fn dialog_setup(dir: &std::path::Path, seams: &TransferSeams) -> Setup {
    use openscl4_profiles::{
        PresetValue, ProfileKey, ProfileSnapshot, ProfileStore, QuickPreset, QuickPresetField,
    };
    let path = dir.join("profiles.json");
    let fields = [
        ("ambientSoundMode", PresetValue::String("Normal".into())),
        ("manualNoiseCanceling", PresetValue::I32(3)),
        (
            "volumeAdjustments",
            PresetValue::I16Vec(PRESET_GAINS.to_vec()),
        ),
        ("ldac", PresetValue::Bool(true)),
        ("limitHighVolume", PresetValue::Bool(true)),
        ("limitHighVolumeDbLimit", PresetValue::I32(85)),
        ("wearingDetection", PresetValue::Bool(true)),
        ("easyChat", PresetValue::Bool(true)),
        ("soundLeakCompensation", PresetValue::Bool(true)),
        ("lowBatteryPrompt", PresetValue::Bool(true)),
        ("dualConnections", PresetValue::Bool(true)),
    ]
    .into_iter()
    .map(|(id, value)| QuickPresetField {
        setting_id: id.into(),
        value,
        is_enabled: true,
    })
    .collect();
    ProfileStore::new(path.clone())
        .replace(&ProfileSnapshot {
            quick_presets: vec![QuickPreset {
                key: ProfileKey {
                    model: "A3954".into(),
                    name: PRESET.into(),
                },
                fields,
            }],
            ..Default::default()
        })
        .unwrap();
    Setup {
        library: Store::open(ProfileStore::new(path)),
        transfer: seams.setup(),
        ..test_setup()
    }
}

fn preview(window: &AppWindow, seams: &TransferSeams, n: usize) {
    let rows = (1..=n).map(|i| (format!("Studio {i:02}"), vec![0.; 8]));
    *seams.clipboard.lock().unwrap() = Some(profile_file(rows));
    window.global::<Actions>().invoke_eq_import_paste();
    assert_eq!(
        window.global::<AppState>().get_import_items().row_count(),
        n
    );
}

fn settle() {
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(50));
}

fn resize(window: &AppWindow, w: f32, h: f32) {
    window.window().set_size(slint::LogicalSize::new(w, h));
    settle();
}

fn assert_inside(outer: &ElementHandle, inner: &ElementHandle, padding: f32) {
    let a = outer.absolute_position();
    let b = inner.absolute_position();
    assert!(
        inner.size().width > 0.
            && inner.size().height > 0.
            && b.x - padding >= a.x - 0.1
            && b.y - padding >= a.y - 0.1
            && b.x + inner.size().width + padding <= a.x + outer.size().width + 0.1
            && b.y + inner.size().height + padding <= a.y + outer.size().height + 0.1,
        "{:?} at {b:?} {:?} outside {a:?} {:?} with {padding}px ring",
        inner.accessible_label(),
        inner.size(),
        outer.size()
    );
}

fn dialog_card(window: &AppWindow) -> ElementHandle {
    ElementHandle::find_by_element_id(window, "DialogFrame::card")
        .last()
        .expect("a modal card")
}

fn key(window: &AppWindow, key: impl Into<slint::SharedString>) {
    let text = key.into();
    window
        .window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    window
        .window()
        .dispatch_event(WindowEvent::KeyReleased { text });
    settle();
}

fn wheel(window: &AppWindow, element: &ElementHandle, delta: f32) {
    let p = element.absolute_position();
    scroll(
        window,
        slint::LogicalPosition::new(
            p.x + element.size().width / 2.,
            p.y + element.size().height / 2.,
        ),
        delta,
    );
}
fn scroll(window: &AppWindow, position: slint::LogicalPosition, delta: f32) {
    window
        .window()
        .dispatch_event(WindowEvent::PointerScrolled {
            position,
            delta_x: 0.,
            delta_y: delta,
        });
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(250));
}

fn last_in(card: &ElementHandle, kind: &str) -> ElementHandle {
    card.query_descendants()
        .match_inherits(kind)
        .find_all()
        .pop()
        .unwrap_or_else(|| panic!("no visible {kind}"))
}

fn click(e: &ElementHandle) {
    e.mock_single_click(PointerEventButton::Left);
    settle();
}

fn device_test(test: impl FnOnce(&AppWindow, &TransferSeams)) {
    element_platform();
    let window = reopened_window();
    let dir = tempfile::tempdir().unwrap();
    let seams = TransferSeams::new(dir.path());
    let events = start_for_test_with(
        &window,
        Arc::new(VirtualTestOpener::new()),
        dialog_setup(dir.path(), &seams),
    );
    wait_for_connected(&window, &events);
    window.global::<Actions>().invoke_navigate(Page::Overview);
    window.show().unwrap();
    resize(&window, 800., 600.);
    test(&window, &seams);
    super::super::stop();
}

fn language(window: &AppWindow, code: &str) {
    let index = crate::model::languages::LANGUAGES
        .iter()
        .position(|l| l.code == code)
        .unwrap() as i32
        + 1;
    window.global::<Actions>().invoke_set_language(index);
}

fn check_frame(window: &AppWindow, count: usize) -> ElementHandle {
    settle();
    let card = dialog_card(window);
    let at = card.absolute_position();
    let size = window
        .window()
        .size()
        .to_logical(window.window().scale_factor());
    assert!(
        at.x >= 23.9
            && at.y >= 29.9
            && at.x + card.size().width <= size.width - 23.9
            && at.y + card.size().height <= size.height - 29.9,
        "{at:?} {:?} in {size:?}",
        card.size()
    );
    let header = card
        .query_descendants()
        .match_id("DialogFrame::header")
        .find_first()
        .unwrap();
    assert_inside(&card, &header, 0.);
    assert_inside(&header, &last_in(&header, "IconButton"), 0.);
    let buttons = last_in(&card, "DialogActions")
        .query_descendants()
        .match_inherits("Button")
        .find_all();
    assert_eq!(buttons.len(), count);
    for button in &buttons {
        assert_inside(&card, button, 3.);
    }
    let body = last_in(&card, "DialogBody");
    assert!(
        body.absolute_position().y + body.size().height <= buttons[0].absolute_position().y - 3.
    );
    body
}

fn scroll_to_end(window: &AppWindow, body: &ElementHandle, kind: &str, label: &str) {
    // Slint omits fully clipped rows from the element tree. Check the last one it exposes at each end.
    let before = last_in(body, kind);
    let bottom = body.absolute_position().y + body.size().height;
    assert!(before.absolute_position().y <= bottom + 0.1);
    let origin = dialog_card(window).absolute_position();
    wheel(window, body, -4000.);
    assert_eq!(dialog_card(window).absolute_position(), origin);
    let end = last_in(body, kind);
    assert_eq!(end.accessible_label().as_deref(), Some(label));
    assert_inside(body, &end, 0.);
}

#[test]
fn long_dialog_actions_stay_inside_the_card() {
    device_test(|window, seams| {
        let actions = window.global::<Actions>();
        for locale in ["ru", "en"] {
            language(window, locale);
            for theme in [2, 1] {
                actions.invoke_set_app_theme(theme);
                for scale in [2, 1, 0] {
                    actions.invoke_set_content_scale(scale);
                    for (w, h) in [(800., 600.), (1031., 600.), (1280., 820.)] {
                        resize(window, w, h);
                        check_lists(window, seams, locale);
                    }
                }
            }
        }
    });
}

fn check_lists(window: &AppWindow, seams: &TransferSeams, locale: &str) {
    let actions = window.global::<Actions>();
    let state = window.global::<AppState>();
    for n in [12, 20] {
        preview(window, seams, n);
        let body = check_frame(window, 2);
        scroll_to_end(window, &body, "ImportRow", &format!("Studio {n}"));
        state.set_importing(false);
        settle();
    }
    actions.invoke_preset_edit(PRESET.into());
    let groups = state.get_preset_groups();
    assert_eq!(
        groups.iter().map(|g| g.fields.row_count()).sum::<usize>(),
        11
    );
    let last = groups.iter().last().unwrap().fields.iter().last().unwrap();
    let body = check_frame(window, 2);
    scroll_to_end(window, &body, "FieldRowView", &last.label);
    actions.invoke_preset_edit("".into());
    settle();
    actions.invoke_edit_layout();
    let body = check_frame(window, 1);
    scroll_to_end(
        window,
        &body,
        "Toggle",
        if locale == "ru" { "Кейс" } else { "Case" },
    );
    state.set_editing_layout(false);
    settle();
    state.set_choosing_toggles(true);
    let body = check_frame(window, 1);
    scroll_to_end(
        window,
        &body,
        "Toggle",
        &state.get_all_toggles().iter().last().unwrap().label,
    );
    state.set_choosing_toggles(false);
    settle();

    actions.invoke_open_add_device();
    settle();
    let card = dialog_card(window);
    let picker = last_in(&card, "ScrollArea");
    assert_inside(&card, &picker, 0.);
    scroll_to_end(
        window,
        &picker,
        "ModelCard",
        &state.get_models().iter().last().unwrap().name,
    );
    state.set_adding(false);
    settle();
}

#[test]
fn overview_switches_keep_visible_keyboard_focus_and_change_once() {
    device_test(|window, _| {
        let actions = window.global::<Actions>();
        let state = window.global::<AppState>();
        language(window, "ru");
        actions.invoke_set_app_theme(2);
        for (quick, scale) in [(false, 0), (true, 0), (false, 2), (true, 2)] {
            actions.invoke_set_content_scale(scale);
            resize(window, 1280., 820.);
            if quick {
                state.set_choosing_toggles(true);
            } else {
                actions.invoke_edit_layout();
            }
            let body = check_frame(window, 1);
            let name = if quick {
                "Быстрый разговор"
            } else {
                "Кейс"
            };
            let count = if quick {
                state.get_all_toggles().row_count()
            } else {
                state.get_layout_blocks().row_count()
            };
            for _ in 0..=count {
                key(window, Key::Tab);
            }
            resize(window, 800., 600.);
            let switch = last_in(&body, "Toggle");
            assert_eq!(switch.accessible_label().as_deref(), Some(name));
            let original = switch.accessible_checked().unwrap();
            assert_ring(&switch, &body);
            key(window, " ");
            assert_eq!(
                last_in(&body, "Toggle").accessible_checked(),
                Some(!original)
            );
            key(window, Key::Return);
            assert_eq!(
                last_in(&body, "Toggle").accessible_checked(),
                Some(original)
            );
            key(window, Key::Tab);
            let card = dialog_card(window);
            assert_ring(&last_in(&card, "Button"), &card);
            key(window, Key::Return);
            assert!(!state.get_editing_layout() && !state.get_choosing_toggles());
        }
    });
}

#[test]
fn preset_selection_and_scroll_survive_resize_and_nested_escape() {
    device_test(|window, _| {
        let actions = window.global::<Actions>();
        let state = window.global::<AppState>();
        actions.invoke_preset_edit(PRESET.into());
        let body = check_frame(window, 2);
        let last = state
            .get_preset_groups()
            .iter()
            .last()
            .unwrap()
            .fields
            .iter()
            .last()
            .unwrap();
        scroll_to_end(window, &body, "FieldRowView", &last.label);
        for _ in 0..12 {
            key(window, Key::Tab);
        }
        key(window, " ");
        assert_eq!(
            last_in(&body, "FieldRowView").accessible_checked(),
            Some(!last.enabled)
        );
        key(window, Key::Return);
        assert_eq!(
            last_in(&body, "FieldRowView").accessible_checked(),
            Some(last.enabled)
        );
        key(window, " ");
        for (w, h) in [(1280., 820.), (1031., 600.), (800., 600.)] {
            resize(window, w, h);
            let field = last_in(&body, "FieldRowView");
            assert_eq!(field.accessible_label(), Some(last.label.clone()));
            assert_inside(&body, &field, 0.);
            assert_eq!(field.accessible_checked(), Some(!last.enabled));
        }
        key(window, Key::Tab);
        key(window, Key::Return);
        assert!(state.get_loading_preset());
        assert!(dialog_card(window).size().height < 500.);
        key(window, Key::Escape);
        assert!(!state.get_loading_preset());
        assert_eq!(state.get_editing_preset(), PRESET);
        // Closing the confirmation returns focus to Load, without rebuilding the editor.
        key(window, Key::Return);
        assert!(state.get_loading_preset());
        key(window, Key::Escape);
        key(window, Key::Escape);
        assert_eq!(state.get_editing_preset(), "");
    });
}

#[test]
fn imports_retain_modal_focus_and_leave_the_page_in_place() {
    device_test(|window, seams| {
        let state = window.global::<AppState>();
        let page = ElementHandle::find_by_element_type_name(window, "OverviewPage")
            .next()
            .unwrap();
        let initial = page.absolute_position().y;
        preview(window, seams, 20);
        let body = check_frame(window, 2);
        for _ in 0..21 {
            key(window, Key::Tab);
        }
        let end = last_in(&body, "ImportRow");
        assert_eq!(end.accessible_label().as_deref(), Some("Studio 20"));
        assert_inside(&body, &end, 0.);
        wheel(window, &body, -500.);
        scroll(window, slint::LogicalPosition::new(765., 300.), -500.);
        assert_eq!(page.absolute_position().y, initial);
        key(window, Key::Tab);
        key(window, Key::Return);
        assert!(!state.get_importing());
        assert!(saved_profile_names(window).is_empty());
        preview(window, seams, 12);
        settle();
        click(&last_in(&dialog_card(window), "Button"));
        assert!(!state.get_importing());
        assert_eq!(saved_profile_names(window).len(), 12);
        preview(window, seams, 12);
        settle();
        let calls = std::rc::Rc::new(std::cell::Cell::new(0));
        window.global::<Actions>().on_eq_import({
            let calls = calls.clone();
            move || calls.set(calls.get() + 1)
        });
        key(window, Key::Tab);
        window.window().dispatch_event(WindowEvent::KeyPressed {
            text: Key::Shift.into(),
        });
        key(window, Key::Tab);
        window.window().dispatch_event(WindowEvent::KeyReleased {
            text: Key::Shift.into(),
        });
        key(window, Key::Return);
        assert_eq!(calls.get(), 1);
        key(window, Key::Escape);
        assert!(!state.get_importing());
        assert_eq!(calls.get(), 1);
        scroll(window, slint::LogicalPosition::new(765., 300.), -500.);
        assert!(page.absolute_position().y < initial);
    });
}

#[test]
fn model_picker_keeps_query_and_reaches_the_last_card() {
    device_test(|window, _| {
        let actions = window.global::<Actions>();
        let state = window.global::<AppState>();
        actions.invoke_set_content_scale(2);
        actions.invoke_open_add_device();
        settle();
        let models = state.get_models();
        let scroll = last_in(&dialog_card(window), "ScrollArea");
        scroll_to_end(
            window,
            &scroll,
            "ModelCard",
            &models.iter().last().unwrap().name,
        );
        key(window, "A");
        key(window, "3");
        resize(window, 1280., 820.);
        resize(window, 800., 600.);
        assert_eq!(state.get_model_query(), "A3");
        key(window, Key::Escape);
        assert!(!state.get_adding());
    });
}

#[test]
fn preset_name_survives_resize_and_escape_never_confirms() {
    device_test(|window, _| {
        let state = window.global::<AppState>();
        let names = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        window.global::<Actions>().on_save_quick_preset({
            let names = names.clone();
            move |name, _| names.borrow_mut().push(name.to_string())
        });
        state.set_creating_preset(true);
        settle();
        key(window, "x");
        resize(window, 1280., 820.);
        resize(window, 800., 600.);
        key(window, "y");
        key(window, Key::Return);
        assert_eq!(*names.borrow(), ["xy"]);
        key(window, Key::Escape);
        assert!(!state.get_creating_preset());
        assert_eq!(*names.borrow(), ["xy"]);
    });
}

fn focus_ring(control: &ElementHandle) -> Option<ElementHandle> {
    let at = control.absolute_position();
    let size = control.size();
    control
        .query_descendants()
        .match_type_name("Rectangle")
        .find_all()
        .into_iter()
        .find(|r| {
            (r.absolute_position().x - at.x + 3.).abs() < 0.1
                && (r.absolute_position().y - at.y + 3.).abs() < 0.1
                && (r.size().width - size.width - 6.).abs() < 0.1
                && (r.size().height - size.height - 6.).abs() < 0.1
        })
}

fn assert_ring(control: &ElementHandle, viewport: &ElementHandle) {
    let ring = focus_ring(control)
        .unwrap_or_else(|| panic!("no focus ring around {:?}", control.accessible_label()));
    assert_inside(viewport, &ring, 0.);
}

#[test]
fn paired_devices_scroll_above_back_and_bluetooth_actions() {
    element_platform();
    let window = reopened_window();
    let opener = Arc::new(VirtualTestOpener::new());
    let dir = tempfile::tempdir().unwrap();
    let catalog = TestCatalog::new(dir.path(), opener.clone(), vec![discovered_space_one_pro()]);
    let events = start_for_test_with(
        &window,
        opener,
        Setup {
            catalog,
            ..test_setup()
        },
    );
    wait_for_connected(&window, &events);
    let state = window.global::<AppState>();
    let actions = window.global::<Actions>();
    language(&window, "ru");
    actions.invoke_set_content_scale(2);
    window.show().unwrap();
    resize(&window, 800., 600.);
    actions.invoke_open_add_device();
    settle();
    actions.invoke_choose_model("A3062".into());
    wait(&window, &events, "paired devices", |w| {
        !w.global::<AppState>().get_add_loading()
    });
    assert_eq!(state.get_add_step(), 1);
    // Expand the discovered row for the layout check without pairing or asking Windows for devices.
    let sample = state
        .get_paired_options()
        .row_data(0)
        .expect("the scripted discovery returned a device");
    let rows = (1..=12)
        .map(|i| crate::PairedOption {
            name: format!("{} {i:02}", sample.name).into(),
            ..sample.clone()
        })
        .collect::<Vec<_>>();
    state.set_paired_options(ModelRc::new(VecModel::from(rows)));
    let body = check_frame(
        &window,
        1 + usize::from(state.get_system_settings_available()),
    );
    assert_eq!(state.get_paired_options().row_count(), 12);
    scroll_to_end(
        &window,
        &body,
        "PairedRow",
        &state.get_paired_options().iter().last().unwrap().name,
    );
    click(&last_in(
        &last_in(&dialog_card(&window), "DialogActions"),
        "Button",
    ));
    assert_eq!(state.get_add_step(), 0);
    key(&window, Key::Escape);
    assert!(!state.get_adding());
    super::super::stop();
}

#[test]
fn resizing_keeps_the_focused_profile_visible() {
    device_test(|window, seams| {
        resize(window, 1280., 820.);
        preview(window, seams, 20);
        let body = check_frame(window, 2);
        for _ in 0..13 {
            key(window, Key::Tab);
        }
        for (w, h) in [(1280., 820.), (800., 600.)] {
            resize(window, w, h);
            let row = body
                .query_descendants()
                .match_predicate(|e| e.accessible_label().as_deref() == Some("Studio 12"))
                .find_first()
                .expect("focused row remains visible");
            assert_inside(&body, &row, 0.);
        }
        wheel(window, &body, -4000.);
        window
            .window()
            .dispatch_event(WindowEvent::WindowActiveChanged(false));
        window
            .window()
            .dispatch_event(WindowEvent::WindowActiveChanged(true));
        settle();
        assert!(window.global::<AppState>().get_importing());
        key(window, Key::Escape);
        assert!(!window.global::<AppState>().get_importing());
        assert!(saved_profile_names(window).is_empty());
    });
}

#[test]
fn closing_the_preset_editor_also_dismisses_its_confirmation() {
    device_test(|window, _| {
        let state = window.global::<AppState>();
        let actions = window.global::<Actions>();
        state.set_creating_preset(true);
        settle();
        key(window, "x");
        key(window, Key::Return);
        assert!(!state.get_creating_preset());
        assert_eq!(state.get_editing_preset(), "x");
        let buttons = last_in(&dialog_card(window), "DialogActions")
            .query_descendants()
            .match_inherits("Button")
            .find_all();
        click(&buttons[0]);
        assert!(state.get_loading_preset());
        actions.invoke_preset_edit("".into());
        settle();
        assert!(!state.get_loading_preset());
        assert!(
            ElementHandle::find_by_element_id(window, "DialogFrame::card")
                .next()
                .is_none()
        );
    });
}

#[test]
fn the_first_pointer_click_on_close_cancels_import() {
    device_test(|window, seams| {
        preview(window, seams, 12);
        settle();
        let card = dialog_card(window);
        click(&last_in(&card, "IconButton"));
        assert!(!window.global::<AppState>().get_importing());
        assert!(saved_profile_names(window).is_empty());
    });
}

#[test]
fn confirmation_actions_stay_inside_the_card_for_user_supplied_names() {
    device_test(|window, _| {
        let state = window.global::<AppState>();
        language(window, "ru");
        window.global::<Actions>().invoke_set_content_scale(2);
        for long in [false, true] {
            state.set_deleting_preset(crate::PresetTarget {
                name: "длинное имя ".repeat(if long { 200 } else { 1 }).into(),
                ..Default::default()
            });
            let body = check_frame(window, 2);
            if long {
                let prompt = last_in(&body, "DialogDescription");
                let initial = prompt.absolute_position().y;
                key(window, Key::Tab);
                key(window, Key::Tab);
                key(window, Key::PageDown);
                assert!(prompt.absolute_position().y < initial);
                key(window, Key::PageUp);
                assert_eq!(prompt.absolute_position().y, initial);
                let card = dialog_card(window);
                let reader = last_in(&card, "ConfirmationPrompt");
                assert_ring(&reader, &card);
                resize(window, 1280., prompt.size().height + 400.);
                key(window, Key::Tab);
                assert!(focus_ring(&reader).is_none());
                let buttons = last_in(&card, "DialogActions")
                    .query_descendants()
                    .match_inherits("Button")
                    .find_all();
                assert_ring(&buttons[0], &card);
            } else {
                assert!(dialog_card(window).size().height < 400.);
            }
            key(window, Key::Escape);
            assert_eq!(state.get_deleting_preset(), crate::PresetTarget::default());
        }
    });
}

#[test]
fn moving_a_block_does_not_transfer_keyboard_input_to_its_neighbour() {
    device_test(|window, _| {
        let state = window.global::<AppState>();
        window.global::<Actions>().invoke_edit_layout();
        let body = check_frame(window, 1);
        key(window, Key::Tab);
        key(window, Key::Tab);
        let first = body
            .query_descendants()
            .match_inherits("LayoutRow")
            .find_first()
            .unwrap();
        assert_ring(&last_in(&first, "Toggle"), &body);
        let neighbour = state.get_layout_blocks().row_data(1).unwrap();
        click(&last_in(&first, "IconButton"));
        assert_eq!(
            state.get_layout_blocks().row_data(0).unwrap().kind,
            neighbour.kind
        );
        key(window, " ");
        assert_eq!(
            state.get_layout_blocks().row_data(0).unwrap().visible,
            neighbour.visible
        );
    });
}
