//! The two-column breakpoint of the release window (#341).
//!
//! A page with an aside keeps its main column and its side column only while the main column has the room the scaled
//! tokens need: at a raised content scale the same window width holds less logical content, so the page folds into one
//! column. The shell decides that from the content width (the window minus its sidebar) and the content scale; the
//! pages keep their arrangement private, so the tests read it from the element tree Slint hands to an accessibility
//! adapter: the first text of a page's aside sits in the right column of the two-column arrangement and below the
//! main column in the one-column arrangement, and Quick presets draws its two cards side by side or stacked.
//!
//! The probe window is much taller than the release window, because the one-column arrangement puts the aside below
//! the main column, out of the visible part of the release window: the tree an accessibility adapter reads carries
//! only the items on screen. The breakpoint only measures the width, so the height does not decide the arrangement.

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use i_slint_backend_testing::ElementHandle;
    use slint::{ComponentHandle, LogicalSize, ModelRc, SharedString, VecModel};

    use crate::{AppState, AppWindow, Connection, Page, PresetCard, Theme};

    /// The probe window's height at 100 %: tall enough that the one-column arrangement's aside is on screen at every
    /// content scale, so the element tree carries its text.
    const PROBE_HEIGHT: f32 = 2400.0;
    /// One layout pass: the change handlers run once and the repeaters are materialized.
    const LAYOUT_PASS: Duration = Duration::from_millis(16);

    /// Which arrangement the window draws a page in.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Arrangement {
        TwoColumns,
        OneColumn,
    }

    fn platform() {
        crate::test_window::hold_window();
        i_slint_backend_testing::init_no_event_loop();
    }

    /// A shown window of the given width on the given page, with the content scale and the state the page reads.
    /// It has had one layout pass, so its items carry the geometry the running window has.
    fn shown_window(
        width: f32,
        content_scale: f32,
        page: Page,
        fill: impl FnOnce(&AppState),
    ) -> AppWindow {
        let window = AppWindow::new().expect("the release window opens in tests");
        // The window's compilation unit registers the bundled translations; only then can the test pin the English
        // source instead of the machine's locale, which decides the words the element tree carries.
        slint::select_bundled_translation("en").expect("the English source is bundled");
        {
            let state = window.global::<AppState>();
            state.set_page(page);
            state.set_connection(Connection::Connected);
            fill(&state);
        }
        window.global::<Theme>().set_content_scale(content_scale);
        window
            .show()
            .expect("the window shows in the test platform");
        window
            .window()
            .set_size(LogicalSize::new(width, PROBE_HEIGHT * content_scale));
        i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
        window
    }

    /// The element the window draws with this accessible label: a Text item publishes its own words.
    fn text(window: &AppWindow, label: &str) -> ElementHandle {
        ElementHandle::find_by_accessible_label(window, label)
            .next()
            .unwrap_or_else(|| panic!("the window draws the {label:?} text"))
    }

    /// The aside starts on the right in a two-column arrangement. In a single column its heading
    /// or, on Equalizer, the corresponding dialog opener, starts on the left.
    fn aside_arrangement(window: &AppWindow, width: f32, aside: &str) -> Arrangement {
        let x = text(window, aside).absolute_position().x;
        if x > width / 2.0 {
            Arrangement::TwoColumns
        } else {
            Arrangement::OneColumn
        }
    }

    /// The arrangement of Quick presets, read from its two cards: side by side they share a row and split the page,
    /// stacked they share the page's left edge and follow each other.
    fn preset_arrangement(window: &AppWindow) -> Arrangement {
        let first = text(window, "Morning").absolute_position();
        let second = text(window, "Evening").absolute_position();
        let one_row = (first.y - second.y).abs() < 8.0 && (first.x - second.x).abs() > 8.0;
        let one_column = (first.x - second.x).abs() < 8.0 && (first.y - second.y).abs() > 8.0;
        match (one_row, one_column) {
            (true, false) => Arrangement::TwoColumns,
            (false, true) => Arrangement::OneColumn,
            _ => panic!(
                "the two preset cards are neither in one row nor in one column: {first:?} and {second:?}"
            ),
        }
    }

    /// The card model the Quick presets page draws two cards from.
    fn two_presets() -> ModelRc<PresetCard> {
        let card = |name: &str| PresetCard {
            target: crate::PresetTarget {
                name: name.into(),
                ..Default::default()
            },
            status: 0,
            fields: ModelRc::new(VecModel::<SharedString>::from(Vec::<SharedString>::new())),
            more: 0,
            enabled_count: 0,
            curve: "".into(),
        };
        ModelRc::new(VecModel::from(vec![card("Morning"), card("Evening")]))
    }

    /// What the page needs to draw its aside or its cards.
    fn page_state(page: Page) -> impl FnOnce(&AppState) {
        move |state| match page {
            Page::Presets => state.set_preset_cards(two_presets()),
            Page::Equalizer => state.set_has_saved_profiles(true),
            Page::Comfort => {
                let panel = |kind, id: &str, label: &str| crate::SettingsPanel {
                    kind,
                    rows: ModelRc::new(VecModel::from(vec![crate::SettingRow {
                        id: id.into(),
                        kind: crate::RowKind::Toggle,
                        label: label.into(),
                        enabled: true,
                        ..Default::default()
                    }])),
                };
                state.set_panels(ModelRc::new(VecModel::from(vec![
                    panel(
                        crate::PanelKind::Wearing,
                        "wearingDetection",
                        "Wearing detection",
                    ),
                    panel(
                        crate::PanelKind::Volume,
                        "limitHighVolume",
                        "Limit high volume",
                    ),
                    panel(
                        crate::PanelKind::Power,
                        "lowBatteryPrompt",
                        "Low battery prompt",
                    ),
                ])));
            }
            _ => {}
        }
    }

    /// The arrangement of one page that the shell decides between its two-column and one-column layouts.
    fn arrangement(page: Page, window: &AppWindow, width: f32) -> Arrangement {
        match page {
            Page::Settings => aside_arrangement(window, width, "Home screen"),
            Page::Equalizer => aside_arrangement(window, width, "My profiles"),
            Page::Presets => preset_arrangement(window),
            _ => aside_arrangement(window, width, "Power and prompts"),
        }
    }

    /// The pages the shell decides for: Settings, Equalizer, Quick presets and the device section pages (read on the
    /// Comfort page, whose second column contains power settings).
    const PAGES: [Page; 4] = [
        Page::Settings,
        Page::Equalizer,
        Page::Presets,
        Page::Comfort,
    ];

    fn assert_arrangement(width: f32, content_scale: f32, expected: Arrangement, context: &str) {
        for page in PAGES {
            let window = shown_window(width, content_scale, page, page_state(page));
            assert_eq!(
                expected,
                arrangement(page, &window, width),
                "{context}: {page:?} at {width} px and the {content_scale} content scale"
            );
        }
    }

    #[test]
    fn sidebar_expansion_preserves_the_page_arrangement_at_each_content_scale() {
        platform();
        for (scale, threshold) in crate::page_width_layout::SIDEBAR_TRANSITIONS {
            let threshold = f32::from(threshold);
            for page in PAGES {
                let width = threshold - 1.;
                let window = shown_window(width, scale, page, page_state(page));
                let current = arrangement(page, &window, width);
                for next in [threshold, threshold + 1., width] {
                    set_window_size(&window, next, PROBE_HEIGHT * scale);
                    assert_eq!(
                        current,
                        arrangement(page, &window, next),
                        "{page:?} at {next}, scale {scale}"
                    );
                }
            }
        }
    }

    /// The default window width provides room for the main column and aside at 100 % and 110 % (#341).
    #[test]
    fn the_pages_keep_their_two_columns_at_100_and_110_percent() {
        platform();
        assert_arrangement(1280.0, 1.0, Arrangement::TwoColumns, "1280 px at 100 %");
        assert_arrangement(1280.0, 1.1, Arrangement::TwoColumns, "1280 px at 110 %");
    }

    /// The defect #341 reports: at 125 % the scaled main column and the aside no longer fit into the default window,
    /// so the pages fold into one column; a window wide enough still carries two columns.
    #[test]
    fn the_pages_fold_into_one_column_at_125_percent() {
        platform();
        assert_arrangement(1280.0, 1.25, Arrangement::OneColumn, "1280 px at 125 %");
        assert_arrangement(1500.0, 1.25, Arrangement::TwoColumns, "1500 px at 125 %");
    }

    /// At the minimum window width the pages use one column at every content scale.
    #[test]
    fn the_pages_use_one_column_at_the_minimum_width() {
        platform();
        for scale in [1.0, 1.25] {
            assert_arrangement(
                800.0,
                scale,
                Arrangement::OneColumn,
                &format!("800 px at {scale}"),
            );
        }
    }

    fn scrolling_presets(count: usize) -> ModelRc<PresetCard> {
        ModelRc::new(VecModel::from(
            (0..count)
                .map(|index| PresetCard {
                    target: crate::PresetTarget {
                        name: preset_name(index).into(),
                        token: format!("token-{index}").into(),
                    },
                    status: (index % 3) as i32,
                    fields: ModelRc::new(VecModel::from(vec![
                        SharedString::from("Noise canceling"),
                        SharedString::from("Equalizer"),
                        SharedString::from("Automatic power off"),
                    ])),
                    more: 2,
                    enabled_count: 5,
                    curve: if index % 2 == 0 {
                        "M 0 0 L 10 10".into()
                    } else {
                        "".into()
                    },
                })
                .collect::<Vec<_>>(),
        ))
    }

    fn bounds(element: &ElementHandle) -> (f32, f32, f32, f32) {
        let position = element.absolute_position();
        let size = element.size();
        (
            position.x,
            position.y,
            position.x + size.width,
            position.y + size.height,
        )
    }

    fn viewport(window: &AppWindow) -> (f32, f32, f32, f32) {
        bounds(
            &ElementHandle::find_by_element_id(window, "AppWindow::scroll")
                .next()
                .expect("main page scroll area"),
        )
    }

    fn scroll_to_end(window: &AppWindow) {
        let (left, top, right, bottom) = viewport(window);
        for _ in 0..20 {
            window
                .window()
                .dispatch_event(slint::platform::WindowEvent::PointerScrolled {
                    position: slint::LogicalPosition::new(
                        (left + right) / 2.0,
                        (top + bottom) / 2.0,
                    ),
                    delta_x: 0.0,
                    delta_y: -400.0,
                });
            i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(200));
        }
    }

    #[test]
    fn scrolling_reaches_the_last_power_setting_and_storage_note() {
        platform();
        let window = shown_window(800., 1.25, Page::Comfort, page_state(Page::Comfort));
        set_window_size(&window, 800., 600.);
        scroll_to_end(&window);
        let view = viewport(&window);
        for label in [
            "Low battery prompt",
            "These settings are stored in the device and work with any sound source.",
        ] {
            assert_inside(bounds(&text(&window, label)), view, label);
        }
    }

    fn preset_name(index: usize) -> String {
        format!("Preset {index}: {}", "long name ".repeat(index % 3))
    }

    fn find_preset_card(window: &AppWindow, index: usize) -> Option<ElementHandle> {
        let name = preset_name(index);
        ElementHandle::find_by_element_type_name(window, "PresetCardView").find(|card| {
            card.query_descendants()
                .match_predicate({
                    let name = name.clone();
                    move |child| {
                        child
                            .accessible_label()
                            .is_some_and(|label| label.trim_end() == name.trim_end())
                    }
                })
                .find_first()
                .is_some()
        })
    }

    fn last_preset_card(window: &AppWindow, count: usize) -> ElementHandle {
        find_preset_card(window, count - 1).unwrap_or_else(|| {
            let visible = ElementHandle::find_by_element_type_name(window, "PresetCardView")
                .map(|card| bounds(&card))
                .collect::<Vec<_>>();
            panic!(
                "the final preset {:?} is reachable by scrolling; visible card bounds: {visible:?}",
                preset_name(count - 1)
            )
        })
    }

    fn set_window_size(window: &AppWindow, width: f32, height: f32) {
        window.window().set_size(LogicalSize::new(width, height));
        i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
    }

    fn assert_inside(rect: (f32, f32, f32, f32), view: (f32, f32, f32, f32), context: &str) {
        assert!(
            rect.0 >= view.0 - 0.5
                && rect.1 >= view.1 - 0.5
                && rect.2 <= view.2 + 0.5
                && rect.3 <= view.3 + 0.5,
            "{context}: bounds {rect:?}, viewport {view:?}"
        );
    }

    fn edit_button(card: &ElementHandle, locale: &str) -> ElementHandle {
        let label = if locale == "ru" {
            "Изменить"
        } else {
            "Edit"
        };
        card.query_descendants()
            .match_accessible_role(i_slint_backend_testing::AccessibleRole::Button)
            .match_predicate(move |child| child.accessible_label().as_deref() == Some(label))
            .find_first()
            .expect("the final card exposes Edit")
    }

    fn assert_scroll_end(window: &AppWindow, count: usize, locale: &str, context: &str) {
        let view = viewport(window);
        let before = find_preset_card(window, count - 1).map(|card| bounds(&card));
        scroll_to_end(window);
        let card = last_preset_card(window, count);
        let rect = bounds(&card);
        assert_inside(rect, view, context);
        // If scrolling was needed, the last row ends immediately above the page padding,
        // rather than leaving a blank screen at the end. Short pages need not fill the viewport.
        if before.is_none_or(|before| (before.3 - rect.3).abs() > 0.5) {
            assert!(
                view.3 - rect.3 <= 36.0,
                "{context}: the end of the page has only its bottom padding: card {rect:?}, viewport {view:?}"
            );
        }
        let edit = edit_button(&card, locale);
        assert_inside(bounds(&edit), view, context);
        let clicked = std::rc::Rc::new(std::cell::RefCell::new(None));
        window.global::<crate::Actions>().on_preset_edit({
            let clicked = clicked.clone();
            move |name| {
                *clicked.borrow_mut() = Some(name.to_string());
            }
        });
        edit.invoke_accessible_default_action();
        assert_eq!(
            clicked.borrow().as_deref(),
            Some(preset_name(count - 1).as_str()),
            "{context}"
        );
    }

    #[test]
    fn scrolling_reaches_the_last_preset_card_in_both_arrangements() {
        platform();
        for (width, scale, count) in [(800.0, 1.25, 4), (1500.0, 1.25, 8)] {
            let window = shown_window(width, scale, Page::Presets, |state| {
                state.set_preset_cards(scrolling_presets(count));
            });
            set_window_size(&window, width, 600.0);
            assert_scroll_end(
                &window,
                count,
                "en",
                &format!("{width} x 600, {scale}, {count} cards"),
            );
        }
    }

    #[test]
    fn preset_scroll_range_tracks_the_card_model_and_window_layout() {
        platform();
        for locale in ["en", "ru"] {
            for scale in [1.0, 1.25] {
                let window = shown_window(800.0, scale, Page::Presets, |_| {});
                slint::select_bundled_translation(locale).expect("the language is bundled");
                set_window_size(&window, 800.0, 600.0);
                let state = window.global::<AppState>();
                for count in [0, 1, 2, 4, 5, 8, 2, 0] {
                    state.set_preset_cards(scrolling_presets(count));
                    i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
                    if count == 0 {
                        scroll_to_end(&window);
                        let empty =
                            ElementHandle::find_by_element_type_name(&window, "EmptyPresets")
                                .next()
                                .expect("the empty state is reachable at the end of the page");
                        assert_inside(bounds(&empty), viewport(&window), "empty presets");
                        continue;
                    }
                    for width in [800.0, 1500.0] {
                        set_window_size(&window, width, 600.0);
                        assert_scroll_end(
                            &window,
                            count,
                            locale,
                            &format!("{locale}: {width} x 600, {scale}, {count} cards"),
                        );
                    }
                    // Switch back to one column while already scrolled, keeping the same model.
                    set_window_size(&window, 800.0, 600.0);
                    assert_scroll_end(
                        &window,
                        count,
                        locale,
                        "return to a single column while scrolled",
                    );
                }
            }
        }
    }

    fn focused_edit(window: &AppWindow, index: usize) -> Option<ElementHandle> {
        let card = find_preset_card(window, index)?;
        let edit = card
            .query_descendants()
            .match_accessible_role(i_slint_backend_testing::AccessibleRole::Button)
            .match_predicate(|child| child.accessible_label().as_deref() == Some("Edit"))
            .find_first()?;
        let size = edit.size();
        edit.query_descendants()
            .match_type_name("Rectangle")
            .find_all()
            .into_iter()
            .find(|ring| {
                // The shared Button's focus ring is the rectangle that extends three pixels
                // past its own bounds; the hover background is precisely the button's size.
                let ring_size = ring.size();
                (ring_size.width - size.width - 6.0).abs() <= 0.5
                    && (ring_size.height - size.height - 6.0).abs() <= 0.5
            })
    }

    fn press_key(window: &AppWindow, text: SharedString) {
        window
            .window()
            .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: text.clone() });
        window
            .window()
            .dispatch_event(slint::platform::WindowEvent::KeyReleased { text });
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(300));
        window.show().expect("the window relayouts after a key");
    }

    #[test]
    fn keyboard_reaches_the_last_preset_editor_and_keeps_its_identity_when_columns_change() {
        platform();
        let window = shown_window(800.0, 1.25, Page::Presets, |state| {
            state.set_preset_cards(scrolling_presets(4));
        });
        set_window_size(&window, 800.0, 600.0);
        for _ in 0..64 {
            if focused_edit(&window, 3).is_some() {
                break;
            }
            press_key(&window, slint::platform::Key::Tab.into());
        }
        let ring = focused_edit(&window, 3).expect("Tab reaches the final preset's Edit action");
        assert_inside(
            bounds(&ring),
            viewport(&window),
            "keyboard scrolling to final editor",
        );
        // Changing the number of columns does not rebuild a different model of the cards.
        set_window_size(&window, 1500.0, 600.0);
        let ring = focused_edit(&window, 3)
            .expect("the final editor retains keyboard focus in two columns");
        assert_inside(
            bounds(&ring),
            viewport(&window),
            "same editor after changing columns",
        );
        let clicked = std::rc::Rc::new(std::cell::RefCell::new(None));
        window.global::<crate::Actions>().on_preset_edit({
            let clicked = clicked.clone();
            move |name| {
                *clicked.borrow_mut() = Some(name.to_string());
            }
        });
        press_key(&window, " ".into());
        assert_eq!(clicked.borrow().as_deref(), Some(preset_name(3).as_str()));
    }
}
