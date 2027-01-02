//! The device section pages' aside and the window's own scroll (#355).
//!
//! A device section page can show a header, settings, system actions or help. The page's height must be the
//! height its content needs — the aside card takes its height from its own text — and when the page is longer than
//! the window the window's `ScrollArea` scrolls the whole page, aside included, to its last line.
//!
//! `SectionPage` used to put that content in a second `ScrollArea` whose height was the preferred height of that
//! same content. The layout settled on a value one line short of the card: in the two-column arrangement the Sound
//! mode aside card (the tallest column there) was clipped at the window's edge, and the page's own height did not
//! include the clipped line, so the window could not scroll to it (#355). The page is now content again — the same
//! shape Settings and Equalizer pages keep — and the window's scroll owns the overflow.
//!
//! The tests read the geometry the element tree hands to an accessibility adapter, the same seam
//! `responsive_layout` uses. The probe window is much taller than the release window so an aside that sits below
//! the main column in the one-column arrangement is in the tree, and the minimum window at 125 % makes a real page
//! overflow and be scrolled the way a reader scrolls it.

#[cfg(test)]
mod tests {
    use std::ops::ControlFlow;
    use std::time::Duration;

    use i_slint_backend_testing::ElementHandle;
    use slint::{ComponentHandle, LogicalPosition, LogicalSize, ModelRc, VecModel};

    use crate::{
        Actions, AppState, AppWindow, Connection, Page, PanelKind, RowKind, SettingRow,
        SettingsPanel, Theme,
    };

    /// The probe window's height at 100 %: tall enough that the one-column arrangement's aside is on screen at every
    /// content scale, so the element tree carries its text.
    const PROBE_HEIGHT: f32 = 2400.0;
    /// One layout pass: the change handlers run once and the repeaters are materialized.
    const LAYOUT_PASS: Duration = Duration::from_millis(16);
    /// A layout's lengths are floats; the tree rounds nothing, so the comparison allows the fraction that a wrapped
    /// text's line height and the scaled paddings leave behind.
    const TOLERANCE: f32 = 0.5;

    fn platform() {
        crate::test_window::hold_window();
        i_slint_backend_testing::init_no_event_loop();
    }

    /// A row of the current sound mode the page draws under the scale, so the main column can be made as tall as
    /// a device's real one and the page outgrows the window.
    fn mode_row(label: &str) -> SettingRow {
        SettingRow {
            id: "noiseCancelingStrength".into(),
            kind: RowKind::Range,
            label: label.into(),
            enabled: true,
            reason: "".into(),
            minimum: 1,
            maximum: 5,
            step: 1,
            value: 3,
            ..Default::default()
        }
    }

    /// A shown window on the given page, with the content scale and a device state the page reads. It has had one
    /// layout pass, so its items carry the geometry the running window has.
    fn shown_window(
        width: f32,
        height: f32,
        content_scale: f32,
        page: Page,
        mode_rows: usize,
    ) -> AppWindow {
        let window = AppWindow::new().expect("the release window opens in tests");
        // The window's compilation unit registers the bundled translations; only then can the test pin the English
        // source instead of the machine's locale, which decides the words the element tree carries.
        slint::select_bundled_translation("en").expect("the English source is bundled");
        {
            let state = window.global::<AppState>();
            state.set_page(page);
            state.set_connection(Connection::Connected);
            state.set_mode_scale(true);
            state.set_has_sound_modes(page == Page::SoundModes);
            state.set_app_mode_view_applies(true);
            state.set_scale_position(6);
            state.set_normal_label("Normal".into());
            state.set_transparency_label("Transparency".into());
            state.set_noise_canceling_label("Noise canceling".into());
            state.set_device_name("Liberty 4 Pro".into());
            state.set_device_code("A3954".into());
            state.set_has_ldac(true);
            state.set_has_spatial(true);
            state.set_system_settings_available(true);
            if page == Page::Case {
                state.set_panels(ModelRc::new(VecModel::from(vec![SettingsPanel {
                    kind: PanelKind::CaseScreen,
                    rows: ModelRc::new(VecModel::from(vec![SettingRow {
                        kind: RowKind::Toggle,
                        id: "atmospheric".into(),
                        label: "Show air pressure".into(),
                        checked: true,
                        enabled: true,
                        ..Default::default()
                    }])),
                }])));
            } else if page != Page::SoundModes {
                state.set_panels(ModelRc::new(VecModel::from(vec![SettingsPanel {
                    kind: PanelKind::Plain,
                    rows: ModelRc::new(VecModel::from(vec![mode_row("Example setting")])),
                }])));
            }
            let rows: Vec<SettingRow> = (1..=mode_rows)
                .map(|number| mode_row(&format!("Mode row {number}")))
                .collect();
            state.set_mode_rows(ModelRc::new(VecModel::from(rows)));
        }
        window.global::<Theme>().set_content_scale(content_scale);
        window
            .show()
            .expect("the window shows in the test platform");
        window.window().set_size(LogicalSize::new(width, height));
        i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
        window
    }

    /// The explanatory column on pages with help.
    fn aside(window: &AppWindow) -> ElementHandle {
        let asides: Vec<ElementHandle> =
            ElementHandle::find_by_element_type_name(window, "AsideColumn").collect();
        assert_eq!(
            1,
            asides.len(),
            "the section page draws one aside column, found {}",
            asides.len()
        );
        asides.into_iter().next().expect("the aside is in the tree")
    }

    #[test]
    fn the_selected_side_stays_above_the_controls_at_every_width() {
        platform();
        let window = shown_window(800., PROBE_HEIGHT, 1.25, Page::Controls, 0);
        window.global::<AppState>().set_has_sides(true);
        window
            .global::<Actions>()
            .on_set_side(|_| panic!("resizing does not choose a side"));
        window
            .global::<Actions>()
            .on_set_number(|_, _| panic!("resizing does not edit a setting"));
        for width in [800., 1600., 800.] {
            window
                .window()
                .set_size(LogicalSize::new(width, PROBE_HEIGHT));
            i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
            let side = rectangle(&text(&window, "Left earbud"));
            let main = rectangle(&one(&window, "MainColumn"));
            assert!(
                side.3 <= main.1,
                "at {width} px the side {side:?} precedes the controls {main:?}"
            );
        }
    }

    #[test]
    fn controls_keep_each_gesture_and_common_action_in_one_place() {
        platform();
        let window = shown_window(1487., PROBE_HEIGHT, 1., Page::Controls, 0);
        let state = window.global::<AppState>();
        assert!(
            ElementHandle::find_by_element_type_name(&window, "Segmented")
                .next()
                .is_none()
        );
        state.set_has_sides(true);
        state.set_controls_side(crate::ControlSide::Right);
        state.set_panels(ModelRc::new(VecModel::from(vec![
            SettingsPanel {
                kind: PanelKind::Presses,
                rows: ModelRc::new(VecModel::from(vec![SettingRow {
                    id: "rightSinglePress".into(),
                    label: "Однократное нажатие".into(),
                    kind: RowKind::Select,
                    enabled: true,
                    options: ModelRc::new(VecModel::from(vec![
                        "Воспроизведение / пауза".into(),
                        "Пауза".into(),
                    ])),
                    ..Default::default()
                }])),
            },
            SettingsPanel {
                kind: PanelKind::Cycle,
                rows: ModelRc::new(VecModel::from(vec![mode_row("Shared")])),
            },
            SettingsPanel {
                kind: PanelKind::Plain,
                rows: ModelRc::new(VecModel::from(vec![SettingRow {
                    id: "resetButtonsToDefault".into(),
                    label: "Restore assignments".into(),
                    kind: RowKind::Action,
                    enabled: true,
                    ..Default::default()
                }])),
            },
        ])));
        use slint::platform::Key;
        use std::{cell::RefCell, rc::Rc};
        let changes = Rc::new(RefCell::new(Vec::new()));
        let log = changes.clone();
        window
            .global::<Actions>()
            .on_set_option(move |id, option| log.borrow_mut().push((id, option)));
        i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
        for _ in 0..32 {
            let right = one(&window, "Segmented")
                .query_descendants()
                .match_accessible_role(i_slint_backend_testing::AccessibleRole::Button)
                .match_predicate(|item| item.accessible_label().as_deref() == Some("Right earbud"))
                .find_first()
                .expect("right earbud");
            if right
                .query_descendants()
                .match_type_name("Rectangle")
                .find_first()
                .is_some()
            {
                break;
            }
            key(&window, "\t");
        }
        key(&window, "\t");
        for scale in [1., 1.1, 1.25] {
            window.global::<Theme>().set_content_scale(scale);
            for width in [
                1487., 1205., 1204., 1203., 1097., 800., 1097., 1203., 1204., 1205., 1487.,
            ] {
                window
                    .window()
                    .set_size(LogicalSize::new(width, PROBE_HEIGHT));
                i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
                let header = one(&window, "SectionHeader");
                let selector = one(&window, "Segmented");
                assert!(inside(rectangle(&selector), rectangle(&header)));
                let assignment = rectangle(&one(&window, "Select"));
                let main = rectangle(&one(&window, "MainColumn"));
                let actions = rectangle(&one(&window, "AsideColumn"));
                assert!(inside(assignment, main));
                let word = text(&window, "Воспроизведение / пауза");
                assert!(inside(rectangle(&word), assignment));
                assert_eq!(
                    one(&window, "Select").accessible_value().as_deref(),
                    Some("Воспроизведение / пауза")
                );
                assert!(rectangle(&header).3 <= main.1);
                assert_eq!(
                    ElementHandle::find_by_element_type_name(&window, "SettingsPanelView").count(),
                    3
                );
                for name in ["Shared", "Restore assignments"] {
                    assert!(
                        inside(rectangle(&text(&window, name)), actions),
                        "{name} in the secondary group at {width}"
                    );
                }
                if width == 1487. {
                    assert!(
                        main.2 <= actions.0 + TOLERANCE,
                        "main {main:?}, aside {actions:?}"
                    );
                    assert!(main.2 < rectangle(&text(&window, "Restore assignments")).0);
                } else if width <= 1203. {
                    assert!(main.3 <= actions.1);
                }
                assert_eq!(state.get_controls_side(), crate::ControlSide::Right);
                key(&window, &slint::SharedString::from(Key::Return));
                key(&window, &slint::SharedString::from(Key::Escape));
                assert!(changes.borrow().is_empty());
            }
        }
        // Only this explicit key may change the selection, on the same right-hand field.
        key(&window, &slint::SharedString::from(Key::DownArrow));
        assert_eq!(&*changes.borrow(), &[("rightSinglePress".into(), 1)]);
    }

    fn key(window: &AppWindow, text: &str) {
        use slint::platform::WindowEvent;
        window
            .window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.into() });
        window
            .window()
            .dispatch_event(WindowEvent::KeyReleased { text: text.into() });
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(300));
    }

    #[test]
    fn the_earbud_choice_wraps_in_place_and_tab_reaches_the_last_action() {
        use crate::model::device_art::{DeviceArt, EarbudsColor};
        use std::{cell::RefCell, rc::Rc};
        platform();
        let window = shown_window(800., 600., 1.25, Page::Controls, 0);
        slint::select_bundled_translation("ru").expect("Russian");
        window.global::<Theme>().set_dark(true);
        let state = window.global::<AppState>();
        state.set_has_sides(true);
        state.set_device_art(crate::art::image(
            DeviceArt::LibertyStem,
            EarbudsColor::Black,
        ));
        let mut rows = vec![
            mode_row(
                "Длинное название настройки, которое должно перенестись под переключателем"
            );
            8
        ];
        rows.push(SettingRow {
            id: "resetButtonsToDefault".into(),
            kind: RowKind::Action,
            label: "Сбросить настройки кнопок".into(),
            enabled: true,
            ..Default::default()
        });
        state.set_panels(ModelRc::new(VecModel::from(vec![SettingsPanel {
            kind: PanelKind::Plain,
            rows: ModelRc::new(VecModel::from(rows)),
        }])));
        let weak = window.as_weak();
        window.global::<Actions>().on_set_side(move |side| {
            weak.unwrap().global::<AppState>().set_controls_side(side);
        });
        let pressed = Rc::new(RefCell::new(Vec::new()));
        let observed = pressed.clone();
        window
            .global::<Actions>()
            .on_press(move |id| observed.borrow_mut().push(id));
        i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
        let right_focused = || {
            one(&window, "Segmented")
                .query_descendants()
                .match_accessible_role(i_slint_backend_testing::AccessibleRole::Button)
                .match_predicate(|item| {
                    item.accessible_label().as_deref() == Some("Правый наушник")
                })
                .find_first()
                .expect("right earbud")
                .query_descendants()
                .match_type_name("Rectangle")
                .find_first()
                .is_some()
        };
        for _ in 0..32 {
            if right_focused() {
                break;
            }
            key(&window, "\t");
        }
        assert!(right_focused());
        key(&window, " ");
        let wrapped_at = |width: i32| {
            window
                .window()
                .set_size(LogicalSize::new(width as f32, 600.));
            i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
            assert!(right_focused(), "the same option keeps focus at {width}");
            let header = one(&window, "SectionHeader");
            let strip = rectangle(&header);
            let group = rectangle(&one(&window, "Segmented"));
            let side = rectangle(&text_in(&window, &header, "Правый наушник"));
            assert!(inside(group, strip), "{width}: {group:?} inside {strip:?}");
            if group.1 < side.3 {
                assert!(side.2 <= group.0, "{width}: {side:?} and {group:?}");
            }
            group.1 >= side.3
        };
        // Find the actual transition for the installed font, including both adjacent pixels.
        let (mut narrow, mut wide) = (800, 1600);
        assert!(wrapped_at(narrow));
        assert!(!wrapped_at(wide));
        while wide > narrow + 1 {
            let middle = i32::midpoint(narrow, wide);
            if wrapped_at(middle) {
                narrow = middle;
            } else {
                wide = middle;
            }
        }
        assert!(wrapped_at(narrow));
        assert!(!wrapped_at(wide));
        assert!(wrapped_at(800));
        assert!(pressed.borrow().is_empty());
        // Eight sliders follow the last side option, then Reset.
        for _ in 0..9 {
            key(&window, "\t");
        }
        let viewport = ElementHandle::find_by_element_id(&window, "AppWindow::scroll")
            .next()
            .expect("page viewport");
        for width in [800., 1600., 800., 1600.] {
            window.window().set_size(LogicalSize::new(width, 600.));
            i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(300));
            let reset = rectangle(&text(&window, "Сбросить"));
            assert!(
                inside(reset, rectangle(&viewport)),
                "the focused reset action stays visible at {width}: {reset:?}"
            );
        }
        key(&window, "\n");
        assert_eq!(&*pressed.borrow(), &["resetButtonsToDefault"]);
    }

    /// The element the window draws with this accessible label: a Text item publishes its own words.
    fn text(window: &AppWindow, label: &str) -> ElementHandle {
        ElementHandle::find_by_accessible_label(window, label)
            .next()
            .unwrap_or_else(|| panic!("the window draws the {label:?} text"))
    }

    /// The element with this accessible label inside the given area. A mode's name is drawn both in the aside's
    /// tip and in the page's own mode scale, so a check that means the aside's line names the area it belongs to.
    fn text_in(window: &AppWindow, area: &ElementHandle, label: &str) -> ElementHandle {
        let area_rectangle = rectangle(area);
        ElementHandle::find_by_accessible_label(window, label)
            .find(|element| inside(rectangle(element), area_rectangle))
            .unwrap_or_else(|| panic!("the window draws the {label:?} text inside the aside"))
    }

    /// Every element of the given subtree, as `(label, left, top, right, bottom)`; an element without a label draws
    /// no words of its own. The failure messages of a geometry check name what the page drew instead of only that a
    /// query found nothing.
    fn subtree(element: &ElementHandle) -> Vec<(Option<String>, f32, f32, f32, f32)> {
        let mut elements = Vec::new();
        element.visit_descendants(|child| {
            let position = child.absolute_position();
            let size = child.size();
            elements.push((
                child.accessible_label().map(|label| label.to_string()),
                position.x,
                position.y,
                position.x + size.width,
                position.y + size.height,
            ));
            ControlFlow::<()>::Continue(())
        });
        elements
    }

    /// Whether an element's rectangle is inside another's, within the tolerance of the floats a layout leaves.
    fn inside(inner: (f32, f32, f32, f32), outer: (f32, f32, f32, f32)) -> bool {
        inner.0 >= outer.0 - TOLERANCE
            && inner.1 >= outer.1 - TOLERANCE
            && inner.2 <= outer.2 + TOLERANCE
            && inner.3 <= outer.3 + TOLERANCE
    }

    /// A rectangle as `(left, top, right, bottom)`.
    fn rectangle(element: &ElementHandle) -> (f32, f32, f32, f32) {
        let position = element.absolute_position();
        let size = element.size();
        (
            position.x,
            position.y,
            position.x + size.width,
            position.y + size.height,
        )
    }

    /// The page's own card inside the aside: Sound mode draws one panel there, and no second card.
    fn aside_card(aside: &ElementHandle) -> ElementHandle {
        let cards: Vec<ElementHandle> = aside
            .query_descendants()
            .match_type_name("Panel")
            .find_all();
        assert_eq!(
            1,
            cards.len(),
            "the Sound mode aside draws one card, found {}",
            cards.len()
        );
        cards
            .into_iter()
            .next()
            .expect("the aside card is in the tree")
    }

    /// The text the Sound mode aside's card draws, top to bottom.
    const SOUND_MODE_ASIDE: [&str; 7] = [
        "How modes work",
        "Noise canceling",
        "Lowers the noise around you.",
        "Transparency",
        "Keeps the sounds around you audible.",
        "Normal",
        "No processing of ambient sound.",
    ];

    #[test]
    fn sound_controls_precede_the_guide_and_the_codec_stays_with_its_platform_note() {
        platform();
        let window = shown_window(1512., PROBE_HEIGHT, 1., Page::SoundModes, 0);
        let state = window.global::<AppState>();
        let panel = |kind, label| SettingsPanel {
            kind,
            rows: ModelRc::new(VecModel::from(vec![mode_row(label)])),
        };
        let row = |label| rectangle(&text(&window, label));
        let windows = "Windows plays sound without LDAC. The setting is for your phone and other sources with LDAC.";
        state.set_linux(false);
        state.set_panels(ModelRc::new(VecModel::from(vec![
            panel(PanelKind::Codec, "LDAC control"),
            panel(PanelKind::Plain, "Spatial control"),
        ])));
        for (width, scale, paired) in [
            (1512., 1., true),
            (1126., 1., true),
            (1126., 1.25, false),
            (800., 1.1, false),
        ] {
            window.global::<Theme>().set_content_scale(scale);
            window
                .window()
                .set_size(LogicalSize::new(width, PROBE_HEIGHT));
            i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
            let mode = row("Mode and strength");
            let effects = row("Spatial control");
            let guide = row("How modes work");
            let codec = row("LDAC control");
            let title = row("Codec");
            assert!(
                mode.3 < effects.1
                    && guide.3 < title.1
                    && title.3 < codec.1
                    && codec.3 < row(windows).1
            );
            if paired {
                assert!(mode.2 < guide.0 && effects.2 < codec.0);
            } else {
                assert!(effects.3 < guide.1);
            }
        }
        state.set_linux(true);
        assert!(
            ElementHandle::find_by_accessible_label(&window, windows)
                .next()
                .is_none()
        );
        state.set_has_sound_modes(false);
        state.set_has_spatial(false);
        state.set_has_ldac(false);
        state.set_panels(ModelRc::new(VecModel::from(vec![panel(
            PanelKind::Plain,
            "Gaming control",
        )])));
        window
            .window()
            .set_size(LogicalSize::new(1512., PROBE_HEIGHT));
        i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
        for label in ["How modes work", "Mode and strength", "Codec"] {
            assert!(
                ElementHandle::find_by_accessible_label(&window, label)
                    .next()
                    .is_none()
            );
        }
        let section = rectangle(&one(&window, "SectionPage"));
        let settings = rectangle(&one(&window, "SettingsPanelView"));
        assert!((section.2 - settings.2).abs() <= TOLERANCE);
        assert!(inside(row("Gaming control"), settings));
    }

    /// The aside card of every arrangement is as tall as the text it draws: neither its own column nor the page's
    /// height clips it, and every line of the card is inside the card. Before #355 the two-column arrangement's page
    /// was one line shorter than the card, because the page's height was the preferred height of the content that
    /// page sized itself by.
    #[test]
    fn the_sound_mode_aside_card_takes_its_height_from_its_text() {
        platform();
        for (width, content_scale) in [
            (1280.0, 1.0),
            (1280.0, 1.1),
            (1600.0, 1.25),
            (1280.0, 1.25),
            (800.0, 1.0),
            (800.0, 1.25),
        ] {
            let window = shown_window(
                width,
                PROBE_HEIGHT * content_scale,
                content_scale,
                Page::SoundModes,
                0,
            );
            let aside = aside(&window);
            let aside_rectangle = rectangle(&aside);
            let card = rectangle(&aside_card(&aside));
            assert!(
                inside(card, aside_rectangle),
                "the Sound mode aside card stays inside its column at {width} px and the {content_scale} content scale: \
                 card {card:?} in aside {aside_rectangle:?}"
            );
            for label in SOUND_MODE_ASIDE {
                let line = rectangle(&text_in(&window, &aside, label));
                assert!(
                    inside(line, card),
                    "the {label:?} line stays inside the aside card at {width} px and the {content_scale} content \
                     scale: line {line:?} in card {card:?}"
                );
            }
        }
    }

    /// The aside card is its column's height, not the main column's: no other column's height squeezes it, and the
    /// card's bottom padding is drawn instead of being cut by the column.
    #[test]
    fn the_sound_mode_aside_column_is_as_tall_as_its_card() {
        platform();
        for content_scale in [1.0_f32, 1.1, 1.25] {
            let width = if content_scale < 1.25 { 1280.0 } else { 1600.0 };
            let window = shown_window(
                width,
                PROBE_HEIGHT * content_scale,
                content_scale,
                Page::SoundModes,
                0,
            );
            let aside = aside(&window);
            let column = rectangle(&aside);
            let card = rectangle(&aside_card(&aside));
            assert!(
                (column.3 - card.3).abs() <= TOLERANCE,
                "the aside column ends with its card at the {content_scale} content scale: column {column:?}, \
                 card {card:?}"
            );
        }
    }

    fn show_single_firmware(window: &AppWindow) {
        let state = window.global::<AppState>();
        state.set_firmware_parts(ModelRc::new(VecModel::from(vec![crate::FirmwarePart {
            unit: crate::FirmwareUnit::Device,
            value: "06.01".into(),
        }])));
        state.set_device_firmware("06.01".into());
        i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
    }

    #[test]
    fn about_identifies_each_firmware_copy_and_tracks_the_current_device() {
        use crate::{FirmwarePart, FirmwareUnit};
        use std::{cell::RefCell, rc::Rc};
        platform();
        let window = shown_window(1512., 1200., 1., Page::About, 0);
        show_single_firmware(&window);
        let state = window.global::<AppState>();
        let copied = Rc::new(RefCell::new(Vec::new()));
        window.global::<Actions>().on_copy({
            let copied = copied.clone();
            move |value| copied.borrow_mut().push(value.to_string())
        });
        let copy = |name| {
            ElementHandle::find_by_accessible_label(&window, name)
                .next()
                .unwrap_or_else(|| panic!("missing copy action {name}"))
                .invoke_accessible_default_action()
        };
        copy("Copy “Device”");
        assert_eq!(copied.take(), ["06.01"]);
        assert!(
            ElementHandle::find_by_accessible_label(&window, "Copy “All firmware versions”")
                .next()
                .is_none()
        );
        state.set_device_firmware("04.29 / 04.27 / 01.58".into());
        state.set_firmware_parts(ModelRc::new(VecModel::from(vec![
            FirmwarePart {
                unit: FirmwareUnit::Left,
                value: "04.29".into(),
            },
            FirmwarePart {
                unit: FirmwareUnit::Right,
                value: "04.27".into(),
            },
            FirmwarePart {
                unit: FirmwareUnit::Case,
                value: "01.58".into(),
            },
        ])));
        for (width, scale, paired) in [
            (1512., 1., true),
            (1097., 1.25, false),
            (800., 1., false),
            (1280., 1.1, true),
        ] {
            window.global::<Theme>().set_content_scale(scale);
            window
                .window()
                .set_size(LogicalSize::new(width, PROBE_HEIGHT));
            i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
            let header = rectangle(&one(&window, "SectionHeader"));
            let status = rectangle(&one(&window, "MainColumn"));
            let firmware = rectangle(&one(&window, "FirmwarePanel"));
            assert!(header.3 <= status.1 && header.3 <= firmware.1);
            assert!(if paired {
                status.2 <= firmware.0
            } else {
                status.3 <= firmware.1
            });
            for action in [
                "Copy “Left”",
                "Copy “Right”",
                "Copy “Case”",
                "Copy “All firmware versions”",
            ] {
                copy(action);
            }
            assert_eq!(
                copied.take(),
                ["04.29", "04.27", "01.58", "04.29 / 04.27 / 01.58"]
            );
        }
        // On this fixture all other controls have no callbacks. Enter triggers only a focused
        // CopyValue, so the first observed value identifies the keyboard entry point.
        for _ in 0..40 {
            key(&window, "\t");
            key(&window, "\n");
            if !copied.borrow().is_empty() {
                break;
            }
        }
        assert_eq!(copied.take(), ["04.29 / 04.27 / 01.58"]);
        window.window().set_size(LogicalSize::new(800., 600.));
        i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
        for expected in ["04.29", "04.27", "01.58"] {
            key(&window, "\t");
            key(&window, " ");
            assert_eq!(copied.take(), [expected]);
        }
        state.set_firmware_parts(ModelRc::default());
        state.set_device_firmware("".into());
        i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
        assert!(
            ElementHandle::find_by_element_type_name(&window, "FirmwarePanel")
                .next()
                .is_none()
        );
        assert!(
            ElementHandle::find_by_accessible_label(&window, "Copy “Left”")
                .next()
                .is_none()
        );
    }

    #[test]
    fn comfort_keeps_the_power_selector_focused_across_a_column_change() {
        use std::{cell::RefCell, rc::Rc};
        platform();
        let window = shown_window(1546., PROBE_HEIGHT, 1., Page::Comfort, 0);
        let state = window.global::<AppState>();
        let panel = |kind, row| SettingsPanel {
            kind,
            rows: ModelRc::new(VecModel::from(vec![row])),
        };
        let timer = SettingRow {
            id: "autoPowerOff".into(),
            label: "Auto power off".into(),
            kind: RowKind::Select,
            enabled: true,
            options: ModelRc::new(VecModel::from(vec![
                "10 minutes".into(),
                "20 minutes".into(),
            ])),
            ..Default::default()
        };
        let power = panel(PanelKind::Power, timer);
        let volume = panel(PanelKind::Volume, mode_row("Limit"));
        state.set_panels(ModelRc::new(VecModel::from(vec![
            panel(PanelKind::Wearing, mode_row("Wearing")),
            volume.clone(),
            power.clone(),
        ])));
        i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
        let calls = Rc::new(RefCell::new(Vec::new()));
        let target = calls.clone();
        window
            .global::<Actions>()
            .on_set_option(move |id, index| target.borrow_mut().push((id.to_string(), index)));
        let down = || {
            key(
                &window,
                slint::SharedString::from(slint::platform::Key::DownArrow).as_str(),
            )
        };
        for _ in 0..40 {
            key(&window, "\t");
            down();
            if !calls.borrow().is_empty() {
                break;
            }
        }
        let assert_focused = || {
            assert_eq!(calls.take(), [("autoPowerOff".to_owned(), 1)]);
        };
        assert_focused();
        let row = |label| rectangle(&text(&window, label));
        let storage = "These settings are stored in the device and work with any sound source.";
        for (locale, dark) in [("en", false), ("ru", true)] {
            slint::select_bundled_translation(locale).unwrap();
            window.global::<Theme>().set_dark(dark);
            for (width, scale, paired) in [
                (1546., 1., true),
                (1126., 1.25, false),
                (1280., 1.1, true),
                (800., 1.25, false),
            ] {
                window.global::<Theme>().set_content_scale(scale);
                window
                    .window()
                    .set_size(LogicalSize::new(width, PROBE_HEIGHT));
                i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
                down();
                assert_focused();
                let section = rectangle(&one(&window, "ComfortSection"));
                let first = row("Wearing");
                let second = row("Limit");
                let last = rectangle(&one(&window, "Select"));
                let note = row(if locale == "ru" {
                    "Эти настройки хранятся в самом устройстве и работают с любым источником звука."
                } else {
                    storage
                });
                assert!(first.3 < second.1 && last.3 < note.1);
                for rect in [first, second, last, note] {
                    assert!(inside(rect, section), "{rect:?} in {section:?}");
                }
                if paired {
                    assert!(second.2 < last.0 && second.2 < note.0);
                } else {
                    assert!(second.3 < last.1);
                }
            }
        }
        slint::select_bundled_translation("en").unwrap();
        for single in [power, volume] {
            state.set_panels(ModelRc::new(VecModel::from(vec![single])));
            window
                .window()
                .set_size(LogicalSize::new(1546., PROBE_HEIGHT));
            i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
            let section = rectangle(&one(&window, "ComfortSection"));
            let settings = rectangle(&one(&window, "SettingsPanelView"));
            assert!((settings.2 - section.2).abs() <= TOLERANCE);
            assert!(
                ElementHandle::find_by_accessible_label(&window, "Wearing and conversation")
                    .next()
                    .is_none()
            );
            assert!(settings.3 < row(storage).1);
        }
    }

    /// The other device section pages share the arrangement and keep their aside text inside the column: the change
    /// that lets Sound mode's card grow must not let another page's aside run out of its column.
    #[test]
    fn the_other_section_pages_keep_their_aside_text_inside_the_column() {
        platform();
        let pages = [Page::Controls, Page::About];
        for (width, content_scale) in [
            (1280.0, 1.0),
            (1280.0, 1.1),
            (1600.0, 1.25),
            (1280.0, 1.25),
            (800.0, 1.0),
            (800.0, 1.25),
        ] {
            for page in pages {
                let window =
                    shown_window(width, PROBE_HEIGHT * content_scale, content_scale, page, 0);
                if page == Page::About {
                    show_single_firmware(&window);
                }
                let aside = aside(&window);
                let column = rectangle(&aside);
                let section = rectangle(&one(&window, "SectionPage"));
                assert!(
                    inside(column, section),
                    "{page:?} fully fits the scroll content at {width} px and {content_scale}: {column:?} in {section:?}"
                );
                for (label, left, top, right, bottom) in subtree(&aside) {
                    let Some(label) = label.filter(|label| !label.is_empty()) else {
                        continue;
                    };
                    let element = (left, top, right, bottom);
                    assert!(
                        inside(element, column),
                        "{page:?} draws {label:?} inside its aside at {width} px and the {content_scale} content \
                         scale: element {element:?} in aside {column:?}"
                    );
                }
            }
        }
    }

    fn one(window: &AppWindow, name: &str) -> ElementHandle {
        let mut elements = ElementHandle::find_by_element_type_name(window, name);
        let element = elements.next().unwrap_or_else(|| panic!("missing {name}"));
        assert!(elements.next().is_none(), "duplicated {name}");
        element
    }

    #[test]
    fn copy_names_the_reading_and_only_copies_a_known_value() {
        platform();
        let window = shown_window(800., 600., 1.25, Page::About, 0);
        let copied = std::rc::Rc::new(std::cell::Cell::new(None));
        let target = copied.clone();
        window
            .global::<Actions>()
            .on_copy(move |value| target.set(Some(value)));
        for value in ["01.58", ""] {
            let row = SettingRow {
                kind: RowKind::Info,
                id: "firmwareVersion".into(),
                label: "Firmware version".into(),
                text: value.into(),
                ..Default::default()
            };
            window
                .global::<AppState>()
                .set_panels(ModelRc::new(VecModel::from(vec![SettingsPanel {
                    kind: PanelKind::Info,
                    rows: ModelRc::new(VecModel::from(vec![row])),
                }])));
            i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
            let row = one(&window, "SettingRowView");
            let buttons = row
                .query_descendants()
                .match_accessible_role(i_slint_backend_testing::AccessibleRole::Button)
                .find_all();
            if value.is_empty() {
                assert!(buttons.is_empty());
            } else {
                assert_eq!(buttons.len(), 1);
                assert_eq!(
                    buttons[0].accessible_label().as_deref(),
                    Some("Copy “Firmware version”")
                );
                buttons[0].invoke_accessible_default_action();
                assert_eq!(copied.take().as_deref(), Some(value));
            }
        }
    }

    fn info(id: &str, label: &str, value: &str) -> SettingRow {
        SettingRow {
            kind: RowKind::Info,
            id: id.into(),
            label: label.into(),
            text: value.into(),
            ..Default::default()
        }
    }

    fn case_readings(ru: bool) -> crate::CaseReadings {
        let [battery, firmware, pressure] = if ru {
            [
                "Уровень заряда кейса",
                "Версия прошивки кейса",
                "Атмосферное давление",
            ]
        } else {
            [
                "Case Battery Level",
                "Case Firmware Version",
                "Air Pressure",
            ]
        };
        crate::CaseReadings {
            battery: info("caseBatteryLevel", battery, "100%"),
            firmware: info("caseFirmwareVersion", firmware, "01.58"),
            pressure: info("airPressure", pressure, "0.98"),
        }
    }

    #[test]
    fn case_readings_wrap_before_settings_and_absent_values_leave_no_control() {
        platform();
        for scale in [1., 1.1, 1.25] {
            let window = shown_window(800., 600., scale, Page::Case, 0);
            let state = window.global::<AppState>();
            for (locale, ru) in [("en", false), ("ru", true)] {
                slint::select_bundled_translation(locale).unwrap();
                window.global::<Theme>().set_dark(ru);
                let readings = case_readings(ru);
                state.set_case_readings(readings.clone());
                let wrapped_at = |width: i32| {
                    let height = if width == 800 { 600. } else { 820. };
                    window
                        .window()
                        .set_size(LogicalSize::new(width as f32, height));
                    i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
                    let strip = one(&window, "SectionHeader");
                    let bounds = rectangle(&strip);
                    assert!(bounds.3 <= rectangle(&one(&window, "MainColumn")).1);
                    let buttons = strip
                        .query_descendants()
                        .match_accessible_role(i_slint_backend_testing::AccessibleRole::Button)
                        .find_all();
                    assert_eq!(buttons.len(), 3);
                    let mut boxes = Vec::new();
                    for (row, action) in [&readings.battery, &readings.firmware, &readings.pressure]
                        .iter()
                        .zip(&buttons)
                    {
                        let name = format!("{}: {}", row.label, row.text);
                        let reading = text_in(&window, &strip, &name);
                        assert_eq!(
                            reading.accessible_role(),
                            Some(i_slint_backend_testing::AccessibleRole::Text)
                        );
                        let value = rectangle(&reading);
                        let button = rectangle(action);
                        assert!(inside(value, bounds) && inside(button, bounds));
                        assert!(
                            value.2 <= button.0 + TOLERANCE,
                            "{width}: {value:?}, {button:?}"
                        );
                        let copy = if ru {
                            format!("Скопировать «{}»", row.label)
                        } else {
                            format!("Copy “{}”", row.label)
                        };
                        assert_eq!(action.accessible_label().as_deref(), Some(copy.as_str()));
                        boxes.push(button);
                    }
                    boxes[2].1 > boxes[0].3
                };
                for width in [800, 1127, 1280, 1512] {
                    let wrapped = wrapped_at(width);
                    if width == 800 && scale == 1.25 {
                        assert!(wrapped);
                    }
                    if width == 1512 {
                        assert!(!wrapped);
                    }
                }
                if scale == 1.25 {
                    let (mut narrow, mut wide) = (800, 1512);
                    while wide > narrow + 1 {
                        let mid = i32::midpoint(narrow, wide);
                        if wrapped_at(mid) {
                            narrow = mid;
                        } else {
                            wide = mid;
                        }
                    }
                    assert!(wrapped_at(narrow));
                    assert!(!wrapped_at(wide));
                }
                state.set_case_readings(crate::CaseReadings {
                    firmware: readings.firmware,
                    ..Default::default()
                });
                i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
                let header = one(&window, "SectionHeader");
                let copy = one(&window, "CopyValue");
                assert!(inside(rectangle(&copy), rectangle(&header)));
                state.set_case_readings(Default::default());
                i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
                assert!(
                    ElementHandle::find_by_element_type_name(&window, "SectionHeader")
                        .next()
                        .is_none()
                );
                assert!(
                    ElementHandle::find_by_element_type_name(&window, "CopyValue")
                        .next()
                        .is_none()
                );
                let heading = rectangle(&one(&window, "PageHeading"));
                let settings = rectangle(&one(&window, "MainColumn"));
                assert!((settings.1 - heading.3).abs() <= TOLERANCE);
            }
        }
    }

    #[test]
    fn refreshed_case_readings_preserve_focus_and_copy_in_visual_order() {
        use std::{cell::RefCell, rc::Rc};
        platform();
        let window = shown_window(800., 600., 1.25, Page::Case, 0);
        let state = window.global::<AppState>();
        let mut readings = case_readings(false);
        state.set_case_readings(readings.clone());
        let values = Rc::new(RefCell::new(Vec::new()));
        let target = values.clone();
        window
            .global::<Actions>()
            .on_copy(move |value| target.borrow_mut().push(value.to_string()));
        i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
        for _ in 0..40 {
            key(&window, "\t");
            let first = ElementHandle::find_by_element_type_name(&window, "CopyValue")
                .next()
                .unwrap();
            let focused = first
                .query_descendants()
                .match_type_name("DialogItemFocus")
                .find_first()
                .unwrap()
                .query_descendants()
                .match_type_name("Rectangle")
                .find_first()
                .is_some();
            if focused {
                break;
            }
        }
        readings.battery.text = "0%".into();
        state.set_case_readings(readings);
        i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
        key(&window, "\n");
        key(&window, "\t");
        key(&window, " ");
        key(&window, "\t");
        key(&window, "\n");
        assert_eq!(&*values.borrow(), &["0%", "01.58", "0.98"]);
    }

    #[test]
    fn remembered_sources_send_the_visible_ordinal_and_respect_read_only_state() {
        use std::{cell::RefCell, rc::Rc};
        platform();
        let window = shown_window(800., 600., 1.25, Page::Connections, 0);
        let removed = Rc::new(RefCell::new(Vec::new()));
        let log = removed.clone();
        window
            .global::<Actions>()
            .on_remove_item(move |_, handle| log.borrow_mut().push(handle));
        let state = window.global::<AppState>();
        for enabled in [false, true] {
            let sources = vec![crate::RememberedSource {
                label: "Device 4".into(),
                handle: 3,
            }];
            let row = SettingRow {
                kind: RowKind::List,
                id: "dualConnectionsDevices".into(),
                sources: ModelRc::new(VecModel::from(sources)),
                enabled,
                ..Default::default()
            };
            state.set_panels(ModelRc::new(VecModel::from(vec![SettingsPanel {
                kind: PanelKind::DualDevices,
                rows: ModelRc::new(VecModel::from(vec![row])),
            }])));
            i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
            let button = one(&window, "MainColumn")
                .query_descendants()
                .match_accessible_role(i_slint_backend_testing::AccessibleRole::Button)
                .find_first()
                .unwrap();
            assert_eq!(
                button.accessible_label().as_deref(),
                Some("Forget · Device 4")
            );
            button.invoke_accessible_default_action();
            if !enabled {
                assert!(removed.borrow().is_empty());
            }
        }
        assert_eq!(&*removed.borrow(), &[3]);
    }

    #[test]
    fn connections_tab_follows_visual_order_and_keeps_the_focused_link() {
        use std::{cell::RefCell, rc::Rc};
        platform();
        let window = shown_window(1512., 820., 1., Page::Connections, 0);
        let state = window.global::<AppState>();
        let commands = Rc::new(RefCell::new(Vec::new()));
        let log = commands.clone();
        window
            .global::<Actions>()
            .on_open_system_settings(move |page| {
                log.borrow_mut().push(match page {
                    crate::SystemPage::Bluetooth => "Bluetooth",
                    crate::SystemPage::Sound => "Sound",
                });
            });
        let log = commands.clone();
        window
            .global::<Actions>()
            .on_remove_item(move |_, _| log.borrow_mut().push("Forget"));
        let publish = |items: Vec<crate::RememberedSource>, enabled| {
            state.set_panels(ModelRc::new(VecModel::from(vec![SettingsPanel {
                kind: PanelKind::DualDevices,
                rows: ModelRc::new(VecModel::from(vec![SettingRow {
                    kind: RowKind::List,
                    id: "dualConnectionsDevices".into(),
                    sources: ModelRc::new(VecModel::from(items)),
                    enabled,
                    ..Default::default()
                }])),
            }])));
            i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
        };
        let resize = |width| {
            window.window().set_size(LogicalSize::new(width, 600.));
            i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(300));
        };
        publish(
            vec![crate::RememberedSource {
                label: "Device 4".into(),
                handle: 3,
            }],
            true,
        );
        for _ in 0..32 {
            key(&window, "\t");
            key(&window, "\n");
            if !commands.borrow().is_empty() {
                break;
            }
        }
        assert_eq!(&*commands.borrow(), &["Forget"]);
        key(&window, "\t");
        key(&window, "\n");
        assert_eq!(&*commands.borrow(), &["Forget", "Bluetooth"]);
        for width in [1097., 1512., 800.] {
            commands.borrow_mut().clear();
            resize(width);
            assert!(commands.borrow().is_empty());
            key(&window, "\n");
            assert_eq!(&*commands.borrow(), &["Bluetooth"], "at {width}");
        }
        key(&window, "\t");
        key(&window, "\n");
        key(&window, "\t");
        key(&window, "\n");
        assert_eq!(&*commands.borrow(), &["Bluetooth", "Sound", "Forget"]);
        window.global::<Theme>().set_content_scale(1.25);
        for enabled in [false, true] {
            publish(vec![], enabled);
            let main = one(&window, "MainColumn");
            assert!(
                main.query_descendants()
                    .match_accessible_role(i_slint_backend_testing::AccessibleRole::Button)
                    .find_first()
                    .is_none()
            );
            assert!(inside(
                rectangle(&text(
                    &window,
                    "No paired devices reported by your earbuds."
                )),
                rectangle(&main)
            ));
        }
    }

    #[test]
    fn system_links_precede_settings_in_one_column_and_leave_no_gap_when_absent() {
        platform();
        let window = shown_window(800., PROBE_HEIGHT, 1., Page::Connections, 0);
        let state = window.global::<AppState>();
        for (locale, linux, sound) in [("en", false, "Sound"), ("ru", true, "Звук")] {
            slint::select_bundled_translation(locale).unwrap();
            slint::update_all_translations();
            state.set_linux(linux);
            window.global::<Theme>().set_dark(linux);
            for scale in [1., 1.1, 1.25] {
                window.global::<Theme>().set_content_scale(scale);
                for width in [800., 1097., 1203., 1204., 1205., 1512., 1600., 1097., 800.] {
                    window
                        .window()
                        .set_size(LogicalSize::new(width, PROBE_HEIGHT));
                    i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
                    let actions = one(&window, "SystemActions");
                    let buttons: Vec<_> = actions
                        .query_descendants()
                        .match_accessible_role(i_slint_backend_testing::AccessibleRole::Button)
                        .find_all();
                    assert_eq!(buttons.len(), 2);
                    let bt = buttons[0].accessible_label().unwrap();
                    let audio = buttons[1].accessible_label().unwrap();
                    assert!(
                        bt.contains("Bluetooth") && audio.contains(sound),
                        "{bt}, {audio}"
                    );
                    if width == 1097. {
                        assert!(rectangle(&buttons[0]).2 < rectangle(&buttons[1]).0);
                        assert!(
                            (rectangle(&buttons[0]).1 - rectangle(&buttons[1]).1).abs() < TOLERANCE
                        );
                    }
                    let links = rectangle(&actions);
                    let settings = rectangle(&one(&window, "MainColumn"));
                    if width <= 1203. || (scale > 1. && width < 1300.) {
                        assert!(
                            links.3 < settings.1,
                            "links above the list: {links:?}, {settings:?}"
                        );
                    } else {
                        assert!(
                            links.0 > settings.2,
                            "links on the right: {links:?}, {settings:?}"
                        );
                    }
                    for (label, left, top, right, bottom) in subtree(&actions) {
                        if label.is_some_and(|s| !s.is_empty()) {
                            assert!(inside((left, top, right, bottom), links));
                        }
                    }
                }
            }
        }
        state.set_system_settings_available(false);
        for width in [800., 1600.] {
            window
                .window()
                .set_size(LogicalSize::new(width, PROBE_HEIGHT));
            i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
            let heading = rectangle(&one(&window, "PageHeading"));
            let settings = rectangle(&one(&window, "MainColumn"));
            assert!((settings.1 - heading.3).abs() <= TOLERANCE);
            assert!((settings.2 - heading.2).abs() <= TOLERANCE);
            assert!((settings.0 - heading.0).abs() <= TOLERANCE);
        }
    }

    /// The window's own scroll reaches the aside's last line: at the minimum window a page that carries the mode's
    /// rows is longer than the window, and scrolling the page to its end puts the Sound mode card's last line on
    /// screen. The page takes its content's height (#355), so the window's scroll owns the page's overflow and can
    /// reach its end.
    #[test]
    fn the_window_scroll_reaches_the_sound_mode_aside_last_line() {
        platform();
        for content_scale in [1.0_f32, 1.25] {
            // A device reports rows for the current mode, so the main column is taller than the window at the
            // minimum size and the page scrolls.
            let window = shown_window(800.0, 700.0, content_scale, Page::SoundModes, 3);
            let viewport = ElementHandle::find_by_element_id(&window, "AppWindow::scroll")
                .next()
                .expect("the window's scroll area is in the tree");
            let viewport_rectangle = rectangle(&viewport);

            // The mode controls precede the guide at the minimum width.
            for label in ["Mode and strength", "Mode row 1"] {
                let line = rectangle(&text(&window, label));
                assert!(
                    inside(line, viewport_rectangle),
                    "the {label:?} line is on screen when the page opens at {content_scale}: line {line:?} in \
                     viewport {viewport_rectangle:?}"
                );
            }
            let last_line = "No processing of ambient sound.";
            if let Some(line) = ElementHandle::find_by_accessible_label(&window, last_line).next() {
                let line = rectangle(&line);
                assert!(
                    line.1 > viewport_rectangle.3 - TOLERANCE,
                    "the last line is below the viewport before the page is scrolled at {content_scale}: \
                     line {line:?} in viewport {viewport_rectangle:?}"
                );
            }

            // Scroll the page the way a reader does, and go on until the scroll no longer moves the content: the
            // last line then is on screen and stays there at the end of the page.
            let mut last = None;
            for _ in 0..8 {
                window
                    .window()
                    .dispatch_event(slint::platform::WindowEvent::PointerScrolled {
                        position: LogicalPosition::new(400.0, 300.0),
                        delta_x: 0.0,
                        delta_y: -400.0,
                    });
                i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(200));
                let line = ElementHandle::find_by_accessible_label(&window, last_line)
                    .next()
                    .map(|line| rectangle(&line));
                if line == last {
                    break;
                }
                last = line;
            }
            let line = last.unwrap_or_else(|| {
                panic!(
                    "scrolling the {content_scale} page brings the {last_line:?} line into the element tree"
                )
            });
            assert!(
                inside(line, viewport_rectangle),
                "the page scrolls to its end, so the Sound mode aside's last line is inside the viewport at \
                 {content_scale}: line {line:?} in viewport {viewport_rectangle:?}"
            );
        }
    }
}
