//! Regression tests for the actual release window's usable page width and responsive controls (#621).

/// Content scale and first whole logical window width with labels (#672).
pub const SIDEBAR_TRANSITIONS: [(f32, u16); 3] = [(1., 1184), (1.1, 1208), (1.25, 1243)];

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc, time::Duration};

    use i_slint_backend_testing::{AccessibleRole, ElementHandle, mock_elapsed_time};
    use slint::{
        ComponentHandle, LogicalSize, ModelRc, SharedString, VecModel,
        platform::{Key, WindowEvent},
    };

    use crate::{
        Actions, AppState, AppWindow, Connection, Page, PageWidthRules, PresetCard, Theme,
    };

    fn platform() {
        crate::test_window::hold_window();
        i_slint_backend_testing::init_no_event_loop();
    }

    fn new_window(scale: f32, language: &str) -> AppWindow {
        let window = AppWindow::new().unwrap();
        slint::select_bundled_translation(language).unwrap();
        let state = window.global::<AppState>();
        state.set_page(Page::Presets);
        state.set_connection(Connection::Connected);
        state.set_device_name("Liberty 4 Pro".into());
        state.set_sound_pages(ModelRc::new(VecModel::from(vec![
            Page::SoundModes,
            Page::Equalizer,
            Page::Effects,
            Page::Presets,
        ])));
        state.set_device_pages(ModelRc::new(VecModel::from(vec![
            Page::Controls,
            Page::Comfort,
            Page::Power,
            Page::Connections,
            Page::Case,
            Page::About,
        ])));
        state.set_preset_cards(ModelRc::new(VecModel::from(
            ["Morning", "Evening", "Commute", "Weekend"]
                .map(|name| PresetCard {
                    target: crate::PresetTarget {
                        name: name.into(),
                        ..Default::default()
                    },
                    fields: ModelRc::new(VecModel::from(
                        ["Noise canceling", "Equalizer", "Automatic power off"]
                            .map(SharedString::from)
                            .to_vec(),
                    )),
                    enabled_count: 3,
                    curve: "M 0 0 L 10 10".into(),
                    ..Default::default()
                })
                .to_vec(),
        )));
        window.global::<Theme>().set_content_scale(scale);
        window.show().unwrap();
        window
    }

    #[derive(Debug, Clone, Copy)]
    struct Geometry {
        menu: f32,
        left_margin: f32,
        right_margin: f32,
        page: f32,
        columns: u8,
    }

    fn geometry(window: &AppWindow) -> Geometry {
        let page = ElementHandle::find_by_element_type_name(window, "PresetsPage")
            .next()
            .expect("the actual presets page is visible");
        let menu = ElementHandle::find_by_element_type_name(window, "Sidebar")
            .next()
            .expect("the sidebar is visible");
        let scroll = ElementHandle::find_by_element_id(window, "AppWindow::scroll")
            .next()
            .expect("the page viewport is visible");
        let mut cards = ElementHandle::find_by_element_type_name(window, "PresetCardView");
        let first = cards
            .next()
            .expect("the first preset is visible")
            .absolute_position();
        let second = cards
            .next()
            .expect("the second preset is visible")
            .absolute_position();
        Geometry {
            menu: menu.size().width,
            left_margin: page.absolute_position().x - scroll.absolute_position().x,
            right_margin: scroll.absolute_position().x + scroll.size().width
                - 12.
                - page.absolute_position().x
                - page.size().width,
            page: page.size().width,
            columns: if (first.y - second.y).abs() < 1. {
                2
            } else {
                1
            },
        }
    }

    fn resize(window: &AppWindow, width: f32, height: f32) -> Geometry {
        window.window().set_size(LogicalSize::new(width, height));
        mock_elapsed_time(Duration::from_millis(16));
        geometry(window)
    }

    fn equal_geometry(a: Geometry, b: Geometry) -> bool {
        (a.menu - b.menu).abs() < 0.1
            && (a.left_margin - b.left_margin).abs() < 0.1
            && (a.right_margin - b.right_margin).abs() < 0.1
            && (a.page - b.page).abs() < 0.1
            && a.columns == b.columns
    }

    // Read the production Slint rules, not a second set of Rust breakpoints. The only constant outside
    // that API is the 12 px right gutter from the ScrollArea contract; actual window samples below
    // check that it is counted once and that the shell gives its content the calculated width.
    fn calculated_geometry(window: &AppWindow, width: f32) -> Geometry {
        let rules = window.global::<PageWidthRules>();
        let menu = rules.invoke_sidebar_width(width);
        let extra =
            rules.invoke_extra_margin(width - menu, menu == rules.get_compact_sidebar_width());
        let viewport = width - menu - 12. - 2. * extra;
        let margin = rules.invoke_page_padding(viewport) + extra;
        let page = rules.invoke_page_width(viewport);
        Geometry {
            menu,
            left_margin: margin,
            right_margin: margin,
            page,
            columns: if rules.invoke_wide_page(page) { 2 } else { 1 },
        }
    }

    #[test]
    fn the_sidebar_uses_two_widths_and_switches_at_the_scaled_column_boundary() {
        platform();
        for (scale, threshold) in super::SIDEBAR_TRANSITIONS {
            let window = new_window(scale, "ru");
            let compact = resize(&window, 800., 1200.).menu;
            let full = resize(&window, 1602., 1200.).menu;
            assert!(compact <= 78. && full >= 236. * scale);
            for width in [
                1030,
                1031,
                1097,
                1126,
                threshold - 1,
                threshold,
                threshold + 1,
                1487,
                1512,
            ] {
                let expanded = width >= threshold;
                let expected = if expanded { full } else { compact };
                let actual = resize(&window, f32::from(width), 1200.);
                assert_eq!(actual.menu, expected, "{scale} at {width}: {actual:?}");
                let groups =
                    ElementHandle::find_by_element_type_name(&window, "GroupLabel").count();
                assert_eq!(groups, if expanded { 2 } else { 0 });
                for kind in ["NavItem", "DeviceSwitch"] {
                    let mut nodes =
                        ElementHandle::find_by_element_type_name(&window, kind).peekable();
                    assert!(nodes.peek().is_some(), "{kind}");
                    for node in nodes {
                        assert!(node.accessible_label().is_some_and(|s| !s.is_empty()));
                        let label = node
                            .query_descendants()
                            .match_type_name("Text")
                            .find_first();
                        assert_eq!(
                            expanded,
                            label.is_some(),
                            "{kind} at {width}, scale {scale}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn expanding_the_window_does_not_reduce_the_actual_page_width() {
        platform();
        for scale in [1.0, 1.1, 1.25] {
            let window = new_window(scale, "ru");
            let mut last = calculated_geometry(&window, 800.);
            let mut sizes = vec![last];
            let mut deltas = (0_f32, 0_f32);
            let mut samples = std::collections::BTreeSet::from([
                800, 801, 880, 881, 1000, 1001, 1030, 1031, 1097, 1126, 1280, 1487, 1500, 1512,
                1602, 2560,
            ]);
            let rules = window.global::<PageWidthRules>();
            let mut wide_section = rules.invoke_wide_section(last.page);
            for width in 801..=2560 {
                let current = calculated_geometry(&window, width as f32);
                let next_wide_section = rules.invoke_wide_section(current.page);
                assert!(
                    current.page >= last.page - 0.1 && current.columns >= last.columns,
                    "{scale}: window {} to {width}, geometry {last:?} to {current:?}",
                    width - 1
                );
                assert!(
                    !wide_section || next_wide_section,
                    "section columns must not collapse while the window grows"
                );
                let next_deltas = (
                    current.menu - last.menu,
                    current.left_margin - last.left_margin,
                );
                if current.columns != last.columns
                    || next_wide_section != wide_section
                    || (next_deltas.0 - deltas.0).abs() > 0.05
                    || (next_deltas.1 - deltas.1).abs() > 0.05
                {
                    samples.extend([width - 1, width]);
                }
                deltas = next_deltas;
                wide_section = next_wide_section;
                last = current;
                sizes.push(current);
            }
            for width in (800..=2560).rev() {
                assert!(equal_geometry(
                    calculated_geometry(&window, width as f32),
                    sizes[(width - 800) as usize]
                ));
            }
            // Check the actual AppWindow on both sides of each allocation/column breakpoint and in both directions.
            for width in samples.iter().chain(samples.iter().rev()) {
                let current = resize(&window, *width as f32, 1200.);
                let expected = sizes[(*width - 800) as usize];
                assert!(
                    equal_geometry(current, expected),
                    "{scale} RU at {width}: actual {current:?}, expected {expected:?}"
                );
                eprintln!("RU scale {scale} width {width}: {current:?}");
            }
            drop(window);
            let english = new_window(scale, "en");
            for width in samples.iter().chain(samples.iter().rev()) {
                let current = resize(&english, *width as f32, 1200.);
                let expected = sizes[(*width - 800) as usize];
                assert!(
                    equal_geometry(current, expected),
                    "{scale} EN at {width}: actual {current:?}, expected {expected:?}"
                );
                eprintln!("EN scale {scale} width {width}: {current:?}");
            }
        }
    }

    #[test]
    fn screenshot_widths_use_the_logical_window_size_at_125_percent_system_dpi() {
        platform();
        let window = new_window(1., "ru");
        window
            .window()
            .dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1.25 });
        for (physical, menu) in [
            (1097, 68.),
            (1126, 68.),
            (1487, 236.),
            (1512, 236.),
            (1602, 236.),
        ] {
            let size = LogicalSize::new(physical as f32 / 1.25, 820.);
            window.window().set_size(size);
            window
                .window()
                .dispatch_event(WindowEvent::Resized { size });
            mock_elapsed_time(Duration::from_millis(16));
            let actual = geometry(&window);
            assert_eq!(
                actual.menu, menu,
                "{physical} physical px at 125 %: {actual:?}"
            );
        }
    }

    #[test]
    fn the_dpi_resize_does_not_hide_the_previously_visible_first_row_actions() {
        platform();
        let window = new_window(1., "ru");
        window
            .window()
            .dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1.25 });
        let mut geometries = Vec::new();
        for physical_width in [1286, 1288, 1286] {
            // A native backend divides physical dimensions by the system scale before delivering Resized.
            // Supply that fractional logical size directly; the headless adapter otherwise rounds it.
            let size = LogicalSize::new(physical_width as f32 / 1.25, 600.);
            window.window().set_size(size);
            window
                .window()
                .dispatch_event(WindowEvent::Resized { size });
            mock_elapsed_time(Duration::from_millis(16));
            let current = geometry(&window);
            assert!(
                (current.menu + current.left_margin + current.page + current.right_margin + 12.
                    - physical_width as f32 / 1.25)
                    .abs()
                    < 0.5,
                "measure the fractional logical width at simulated system DPI 120: {current:?}"
            );
            assert_eq!(
                current.columns, 2,
                "DPI 125 %, physical width {physical_width}: {current:?}"
            );
            let scroll = ElementHandle::find_by_element_id(&window, "AppWindow::scroll")
                .next()
                .unwrap();
            let bottom = scroll.absolute_position().y + scroll.size().height;
            for card in ElementHandle::find_by_element_type_name(&window, "PresetCardView").take(2)
            {
                let edit = card
                    .query_descendants()
                    .match_accessible_role(AccessibleRole::Button)
                    .match_predicate(|e| e.accessible_label().as_deref() == Some("Изменить"))
                    .find_first()
                    .expect("the Edit action is published");
                assert!(
                    edit.absolute_position().y + edit.size().height <= bottom + 0.1,
                    "previously visible Edit action must remain visible after resizing"
                );
            }
            geometries.push(current);
        }
        assert!(geometries[1].page + 0.1 >= geometries[0].page);
        assert!(equal_geometry(geometries[0], geometries[2]));
    }

    fn key(window: &AppWindow, key: Key) {
        window
            .window()
            .dispatch_event(WindowEvent::KeyPressed { text: key.into() });
        window
            .window()
            .dispatch_event(WindowEvent::KeyReleased { text: key.into() });
        mock_elapsed_time(Duration::from_millis(16));
    }

    #[test]
    fn a_settings_control_keeps_keyboard_focus_when_columns_change() {
        platform();
        let window = new_window(1., "en");
        window.global::<AppState>().set_page(Page::Settings);
        window.window().set_size(LogicalSize::new(800., 1200.));
        mock_elapsed_time(Duration::from_millis(16));
        let has_focus = |label: &str| {
            let button = ElementHandle::find_by_accessible_label(&window, label)
                .find(|e| e.accessible_role() == Some(AccessibleRole::Button))
                .expect("the setting choice is present");
            let p = button.absolute_position();
            let s = button.size();
            button
                .query_descendants()
                .match_type_name("Rectangle")
                .find_all()
                .into_iter()
                .any(|e| {
                    (e.absolute_position().x - p.x + 2.).abs() < 0.1
                        && (e.absolute_position().y - p.y + 2.).abs() < 0.1
                        && (e.size().width - s.width - 4.).abs() < 0.1
                        && (e.size().height - s.height - 4.).abs() < 0.1
                })
        };
        for _ in 0..40 {
            if has_focus("Dark") {
                break;
            }
            key(&window, Key::Tab);
        }
        assert!(
            has_focus("Dark"),
            "keyboard navigation reaches the Dark theme choice"
        );
        let invoked = Rc::new(RefCell::new(Vec::new()));
        window.global::<Actions>().on_set_app_theme({
            let invoked = invoked.clone();
            move |value| invoked.borrow_mut().push(value)
        });
        for width in [1500., 800.] {
            window.window().set_size(LogicalSize::new(width, 1200.));
            mock_elapsed_time(Duration::from_millis(16));
            assert!(
                has_focus("Dark"),
                "the focused control survives the arrangement change at {width}"
            );
            key(&window, Key::Return);
        }
        assert_eq!(*invoked.borrow(), vec![2, 2]);

        // Changing the scale on Settings itself folds a 1280 px window into one column.
        window.window().set_size(LogicalSize::new(1280., 820.));
        window.global::<Actions>().on_set_content_scale({
            let weak = window.as_weak();
            move |index| {
                let window = weak.unwrap();
                window.global::<AppState>().set_app_content_scale(index);
                window
                    .global::<Theme>()
                    .set_content_scale([1., 1.1, 1.25][index as usize]);
            }
        });
        for label in ["100%", "110%", "125%"] {
            key(&window, Key::Tab);
            assert!(has_focus(label), "Tab reaches {label}");
            key(&window, Key::Return);
            assert!(has_focus(label), "focus remains on {label}");
            let choice = ElementHandle::find_by_accessible_label(&window, label)
                .find(|e| e.accessible_role() == Some(AccessibleRole::Button))
                .unwrap();
            assert_eq!(choice.accessible_checked(), Some(true));
            let pos = choice.absolute_position();
            assert!(pos.y >= 2. && pos.y + choice.size().height + 2. < 820.);
        }
    }

    #[test]
    fn an_unsubmitted_preset_name_survives_resizing_superimposed_on_the_page() {
        platform();
        let window = new_window(1., "en");
        window.window().set_size(LogicalSize::new(800., 600.));
        window.global::<AppState>().set_creating_preset(true);
        mock_elapsed_time(Duration::from_millis(16));
        let invoked = Rc::new(RefCell::new(None));
        window.global::<Actions>().on_save_quick_preset({
            let invoked = invoked.clone();
            move |name, _| *invoked.borrow_mut() = Some(name.to_string())
        });
        for (width, text) in [(800., "Work"), (1500., " headset"), (800., " preset")] {
            window.window().set_size(LogicalSize::new(width, 600.));
            mock_elapsed_time(Duration::from_millis(16));
            for c in text.chars() {
                let text: SharedString = c.to_string().into();
                window
                    .window()
                    .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
                window
                    .window()
                    .dispatch_event(WindowEvent::KeyReleased { text });
            }
        }
        key(&window, Key::Return);
        assert_eq!(invoked.borrow().as_deref(), Some("Work headset preset"));
    }
}
