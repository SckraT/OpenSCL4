use super::*;
use i_slint_backend_testing::{AccessibleRole, ElementHandle, mock_elapsed_time};
use slint::{
    LogicalSize,
    platform::{Key, PointerEventButton, WindowEvent},
};

const PAGES: [Page; 12] = [
    Page::Overview,
    Page::SoundModes,
    Page::Equalizer,
    Page::Presets,
    Page::Controls,
    Page::Comfort,
    Page::Connections,
    Page::Case,
    Page::About,
    Page::Devices,
    Page::Diagnostics,
    Page::Settings,
];

fn resize(window: &AppWindow, width: f32, height: f32) {
    window.window().set_size(LogicalSize::new(width, height));
    mock_elapsed_time(Duration::from_millis(16));
}

fn bottom(element: &ElementHandle) -> f32 {
    element.absolute_position().y + element.size().height
}

fn wheel(window: &AppWindow, delta_y: f32) {
    window
        .window()
        .dispatch_event(WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(34., 250.),
            delta_x: 0.,
            delta_y,
        });
    mock_elapsed_time(Duration::from_millis(200));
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

struct Menu<'a> {
    window: &'a AppWindow,
    sidebar: ElementHandle,
    sections: ElementHandle,
}

impl<'a> Menu<'a> {
    fn new(window: &'a AppWindow) -> Self {
        let sidebar = ElementHandle::find_by_element_type_name(window, "Sidebar")
            .next()
            .unwrap();
        let sections = sidebar
            .query_descendants()
            .match_type_name("ScrollArea")
            .find_first()
            .unwrap();
        Self {
            window,
            sidebar,
            sections,
        }
    }

    fn tab(&self, page: Page) -> ElementHandle {
        let title = self.window.global::<crate::Strings>().invoke_title(page);
        assert!(!title.is_empty());
        let tab = self
            .sidebar
            .query_descendants()
            .match_accessible_role(AccessibleRole::Tab)
            .match_predicate(move |e| e.accessible_label().as_ref() == Some(&title))
            .find_first()
            .unwrap_or_else(|| panic!("missing sidebar tab {page:?}"));
        let top = tab.absolute_position().y;
        let end = bottom(&tab);
        let bounds = if matches!(page, Page::Devices | Page::Diagnostics | Page::Settings) {
            &self.sidebar
        } else {
            &self.sections
        };
        assert!(
            top >= bounds.absolute_position().y - 0.1 && end <= bottom(bounds) + 0.1,
            "{page:?} at {top}..{end}, visible {}..{}",
            bounds.absolute_position().y,
            bottom(bounds)
        );
        tab
    }

    fn assert_selected(&self, page: Page, title: &str) {
        let tab = self.tab(page);
        assert_eq!(tab.accessible_label().as_deref(), Some(title));
        assert_eq!(tab.accessible_item_selected(), Some(true));
        assert_eq!(
            self.sidebar
                .query_descendants()
                .match_accessible_role(AccessibleRole::Tab)
                .find_all()
                .into_iter()
                .filter(|item| item.accessible_item_selected() == Some(true))
                .count(),
            1
        );
    }

    fn assert_focus(&self, page: Page) {
        let tab = self.tab(page);
        // The small marker on the selected tab cannot substitute for the inset keyboard ring.
        let pos = tab.absolute_position();
        let size = tab.size();
        let ring = tab
            .query_descendants()
            .match_type_name("Rectangle")
            .find_all()
            .into_iter()
            .any(|r| {
                let origin = r.absolute_position();
                (origin.x - pos.x - 2.).abs() < 0.1
                    && (origin.y - pos.y - 2.).abs() < 0.1
                    && (r.size().width - size.width + 4.).abs() < 0.1
                    && (r.size().height - size.height + 4.).abs() < 0.1
            });
        assert!(ring, "missing or clipped focus ring on {page:?}");
    }

    fn pointer(&self) {
        let window = self.window;
        window.global::<Actions>().invoke_navigate(Page::Overview);
        wheel(window, 500.);
        let overview = ElementHandle::find_by_element_type_name(window, "OverviewPage")
            .next()
            .unwrap();
        let top = overview.absolute_position();
        let last = self.tab(Page::Settings).absolute_position();
        let switch = self
            .sidebar
            .query_descendants()
            .match_type_name("DeviceSwitch")
            .find_first()
            .unwrap();
        let position = switch.absolute_position();
        assert!(position.y >= 0. && bottom(&switch) <= self.sections.absolute_position().y);
        wheel(window, -500.);
        self.tab(Page::About);
        assert_eq!(last, self.tab(Page::Settings).absolute_position());
        assert_eq!(position, switch.absolute_position());
        assert_eq!(top, overview.absolute_position());
        wheel(window, 500.);
        switch.mock_single_click(PointerEventButton::Left);
        assert_eq!(Page::Devices, window.global::<AppState>().get_page());
        for page in PAGES {
            if page == Page::Connections {
                wheel(window, -500.);
            }
            self.tab(page).mock_single_click(PointerEventButton::Left);
            assert_eq!(page, window.global::<AppState>().get_page());
            assert_eq!(Some(true), self.tab(page).accessible_item_selectable());
            assert_eq!(Some(true), self.tab(page).accessible_item_selected());
        }
    }

    fn keyboard(&self) {
        let window = self.window;
        for page in PAGES {
            if page != Page::Overview {
                key(window, Key::Tab);
            }
            self.assert_focus(page);
            key(window, Key::Return);
            assert_eq!(page, window.global::<AppState>().get_page());
        }
        window.window().dispatch_event(WindowEvent::KeyPressed {
            text: Key::Shift.into(),
        });
        for page in PAGES.into_iter().rev().skip(1) {
            key(window, Key::Tab);
            self.assert_focus(page);
        }
        window.window().dispatch_event(WindowEvent::KeyReleased {
            text: Key::Shift.into(),
        });
        press_key(window, " ");
        assert_eq!(Page::Overview, window.global::<AppState>().get_page());
    }
}

fn with_a3954(check: impl FnOnce(&AppWindow)) {
    element_platform();
    let window = reopened_window();
    let opener = Arc::new(VirtualTestOpener::new());
    let events = start_for_test(&window, opener.clone());
    wait_for_connected(&window, &events);
    window.show().unwrap();
    resize(&window, 800., 600.);
    check(&window);
    assert_eq!(1, opener.opens());
    super::super::stop();
}

fn matrix(menu: &Menu, check: impl Fn(&Menu)) {
    let window = menu.window;
    let actions = window.global::<Actions>();
    for lang in ["en", "ru"] {
        let index = crate::model::languages::LANGUAGES
            .iter()
            .position(|l| l.code == lang)
            .unwrap();
        actions.invoke_set_language(index as i32 + 1);
        for scale in 0..3 {
            actions.invoke_set_content_scale(scale);
            for theme in [1, 2] {
                actions.invoke_set_app_theme(theme);
                for width in [800., 1030., 1031., 1280.] {
                    resize(window, width, 600.);
                    check(menu);
                }
            }
        }
    }
}

#[test]
fn the_device_switch_opens_my_devices_from_the_keyboard_across_a_resize() {
    with_a3954(|window| {
        let state = window.global::<AppState>();
        window.global::<Actions>().invoke_navigate(Page::Overview);
        key(window, Key::Tab);
        for width in [1280., 800.] {
            resize(window, width, 600.);
            assert_eq!(Page::Overview, state.get_page());
            press_key(window, " ");
            assert_eq!(Page::Devices, state.get_page());
            window.global::<Actions>().invoke_navigate(Page::Overview);
        }
        key(window, Key::Tab);
        Menu::new(window).assert_focus(Page::Overview);
    });
}

#[test]
fn the_a3954_sidebar_scrolls_independently_and_every_tab_accepts_a_click() {
    with_a3954(|window| matrix(&Menu::new(window), |menu| menu.pointer()));
}

#[test]
fn the_a3954_sidebar_keeps_keyboard_focus_visible_in_both_directions() {
    with_a3954(|window| {
        let menu = Menu::new(window);
        // The device switch precedes Overview. Shift+Tab ends each pass on the first tab.
        key(menu.window, Key::Tab);
        key(menu.window, Key::Tab);
        matrix(&menu, |m| m.keyboard());
        // A focused row takes precedence over the selected Overview when the labels appear.
        resize(menu.window, 1030., 600.);
        for _ in PAGES.iter().take_while(|&&page| page != Page::About) {
            key(menu.window, Key::Tab);
        }
        menu.assert_focus(Page::About);
        for (index, (_, threshold)) in crate::page_width_layout::SIDEBAR_TRANSITIONS
            .into_iter()
            .enumerate()
        {
            window
                .global::<Actions>()
                .invoke_set_content_scale(index as i32);
            for width in [
                1031,
                threshold - 1,
                threshold,
                threshold + 1,
                1280,
                threshold - 1,
            ] {
                resize(menu.window, f32::from(width), 600.);
                menu.assert_focus(Page::About);
                assert_eq!(Page::Overview, window.global::<AppState>().get_page());
            }
        }
    });
}

#[test]
fn the_sidebar_keeps_the_device_and_footer_reachable_in_a_low_window() {
    with_a3954(|window| {
        let state = window.global::<AppState>();
        for width in [800., 1030., 1031., 1280.] {
            resize(window, width, 600.);
            let status = ElementHandle::find_by_element_type_name(window, "StatusBar")
                .next()
                .unwrap();
            for page in [Page::Devices, Page::Diagnostics, Page::Settings] {
                let title = window.global::<crate::Strings>().invoke_title(page);
                let tab = ElementHandle::find_by_accessible_label(window, &title)
                    .find(|e| e.accessible_role() == Some(AccessibleRole::Tab))
                    .unwrap();
                let pos = tab.absolute_position();
                assert!(
                    pos.y >= 0. && bottom(&tab) <= 600.,
                    "{width}×600 {page:?} spans {}..{}",
                    pos.y,
                    bottom(&tab)
                );
                assert!(pos.x + tab.size().width <= status.absolute_position().x);
                tab.mock_single_click(PointerEventButton::Left);
                assert_eq!(page, state.get_page());
            }
        }
    });
}

#[test]
fn clicking_a_different_tab_moves_keyboard_focus_before_a_resize() {
    with_a3954(|window| {
        resize(window, 1280., 820.);
        let menu = Menu::new(window);
        key(window, Key::Tab);
        key(window, Key::Tab);
        menu.assert_focus(Page::Overview);
        menu.tab(Page::About)
            .mock_single_click(PointerEventButton::Left);
        resize(window, 1031., 600.);
        menu.assert_focus(Page::About);
        key(window, Key::Return);
        assert_eq!(Page::About, window.global::<AppState>().get_page());
    });
}

#[test]
fn navigation_reveals_the_new_target_with_one_selected_menu_item() {
    with_a3954(|window| {
        let state = window.global::<AppState>();
        let actions = window.global::<Actions>();
        let menu = Menu::new(window);
        actions.invoke_set_content_scale(2);
        let heading = || {
            let title = window
                .global::<crate::Strings>()
                .invoke_title(state.get_page());
            ElementHandle::find_by_accessible_label(window, &title)
                .find(|e| e.absolute_position().x > menu.sidebar.size().width)
                .unwrap_or_else(|| panic!("missing visible section heading {title}"))
        };
        {
            let (start, next) = (Page::Comfort, Page::Controls);
            actions.invoke_navigate(start);
            mock_elapsed_time(Duration::from_millis(16));
            // A scrolled-out item disappears from accessible queries. Keep the original handle
            // so that we can measure how far the actual content moved.
            let original = heading();
            let top = original.absolute_position().y;
            assert!(top >= 0.);
            window
                .window()
                .dispatch_event(WindowEvent::PointerScrolled {
                    position: slint::LogicalPosition::new(340., 470.),
                    delta_x: 0.,
                    delta_y: -450.,
                });
            mock_elapsed_time(Duration::from_millis(200));
            assert!(
                original.absolute_position().y < top,
                "{start:?} scrolls in the minimum window"
            );
            actions.invoke_navigate(next);
            mock_elapsed_time(Duration::from_millis(16));
            assert_eq!(state.get_page_target(), next);
            assert!(
                (heading().absolute_position().y - top).abs() <= 1.,
                "the next heading is visible"
            );
            let selected: Vec<_> = menu
                .sidebar
                .query_descendants()
                .match_accessible_role(AccessibleRole::Tab)
                .find_all()
                .into_iter()
                .filter(|tab| tab.accessible_item_selected() == Some(true))
                .map(|tab| tab.accessible_label().unwrap())
                .collect();
            assert_eq!(
                selected,
                [window.global::<crate::Strings>().invoke_title(next)]
            );
        }
    });
}

#[test]
fn the_sidebar_follows_the_connected_device_and_the_active_section() {
    element_platform();
    let window = reopened_window();
    let opener = Arc::new(VirtualTestOpener::new());
    let release = opener.hold_next_open();
    let events = start_for_test(&window, opener.clone());
    window.show().unwrap();
    resize(&window, 800., 600.);
    let menu = Menu::new(&window);
    menu.tab(Page::Settings);
    assert!(
        menu.sections
            .query_descendants()
            .match_type_name("TouchArea")
            .find_first()
            .is_none(),
        "no scrollbar or rows before the connection publishes sections"
    );
    drop(release);
    wait_for_connected(&window, &events);
    let actions = window.global::<Actions>();
    let state = window.global::<AppState>();
    let device = state.get_device_name();
    let epoch = current_epoch();
    resize(&window, 800., 600.);
    menu.tab(Page::Overview);
    actions.invoke_navigate(Page::About);
    mock_elapsed_time(Duration::from_millis(16));
    menu.tab(Page::About);
    resize(&window, 1031., 600.);
    menu.tab(Page::About);
    menu.tab(Page::Settings)
        .mock_single_click(PointerEventButton::Left);
    resize(&window, 1030., 600.);
    assert_eq!(Page::Settings, state.get_page());
    menu.tab(Page::About)
        .mock_single_click(PointerEventButton::Left);
    assert_eq!(Page::About, state.get_page());
    resize(&window, 1280., 820.);
    let first = menu.tab(Page::Overview);
    assert_eq!(first.size().width, menu.tab(Page::Devices).size().width);
    let at_top = first.absolute_position();
    wheel(&window, -500.);
    assert_eq!(first.absolute_position(), at_top);
    menu.tab(Page::About);
    resize(&window, 1031., 600.);
    menu.tab(Page::About);
    assert_eq!(device, state.get_device_name());
    assert_eq!(epoch, current_epoch());
    assert_eq!(1, opener.opens());
    super::super::stop();
}

fn viewport(window: &AppWindow) -> ElementHandle {
    ElementHandle::find_by_element_id(window, "AppWindow::scroll")
        .next()
        .expect("main page scroll area")
}

fn assert_in_view(window: &AppWindow, item: &ElementHandle) {
    let scroll = viewport(window);
    assert!(
        item.absolute_position().y >= scroll.absolute_position().y
            && bottom(item) <= bottom(&scroll),
        "{:?} at {:?}, viewport {:?}..{}",
        item.accessible_label(),
        item.absolute_position(),
        scroll.absolute_position(),
        bottom(&scroll)
    );
}

#[test]
fn sound_menu_and_both_overview_destinations_reveal_their_own_controls() {
    with_a3954(|window| {
        let state = window.global::<AppState>();
        let actions = window.global::<Actions>();
        let menu = Menu::new(window);
        actions.invoke_set_content_scale(2);
        actions.invoke_layout_use(2);
        actions.invoke_set_mode_view(1);
        let mode = || ElementHandle::find_by_accessible_label(window, "Mode and strength").next();
        let spatial = || {
            let spatial = state
                .get_panels()
                .iter()
                .flat_map(|panel| panel.rows.iter().collect::<Vec<_>>())
                .find(|row| row.id == "spatialAudio")
                .expect("confirmed spatial audio setting");
            ElementHandle::find_by_accessible_label(window, &spatial.label)
                .find(|el| el.accessible_checkable() == Some(true))
        };
        for (width, height) in [(800., 600.), (1512., 1062.), (1126., 820.)] {
            resize(window, width, height);
            for (target, kind) in [
                (Page::Effects, BlockKind::Spatial),
                (Page::SoundModes, BlockKind::SoundMode),
            ] {
                actions.invoke_navigate(Page::Overview);
                let block = state
                    .get_overview_rows()
                    .iter()
                    .flat_map(|row| row.blocks.iter().collect::<Vec<_>>())
                    .find(|block| block.kind == kind)
                    .expect("A3954 overview block");
                assert!(block.wired);
                assert_eq!(block.page, target);
                mock_elapsed_time(Duration::from_millis(16));
                actions.invoke_navigate(block.page);
                // A short mode panel can already leave the spatial switch in view. Keep the
                // original heading handle to verify that the shortcut actually moved the page.
                let first = (target == Page::Effects && width == 800.)
                    .then(|| mode().expect("the mode heading starts in view"));
                if let Some(heading) = &first {
                    assert_in_view(window, heading);
                }
                mock_elapsed_time(Duration::from_millis(16));
                mock_elapsed_time(Duration::from_millis(16));
                assert_eq!(state.get_page_target(), target);
                assert_eq!(state.get_page(), Page::SoundModes);
                menu.assert_selected(Page::SoundModes, "Sound and effects");
                let item = if target == Page::Effects {
                    spatial()
                } else {
                    mode()
                }
                .unwrap_or_else(|| panic!("missing visible {target:?} on {width}"));
                assert_in_view(window, &item);
                if let Some(heading) = first {
                    assert!(
                        bottom(&heading) <= viewport(window).absolute_position().y,
                        "the effects shortcut scrolls past the mode heading"
                    );
                }
            }
        }
        actions.invoke_navigate(Page::Effects);
        mock_elapsed_time(Duration::from_millis(32));
        assert!(spatial().is_some());
        menu.tab(Page::SoundModes)
            .invoke_accessible_default_action();
        mock_elapsed_time(Duration::from_millis(32));
        assert_eq!(state.get_page_target(), Page::SoundModes);
        let mode = mode().expect("menu restores the mode control");
        assert_in_view(window, &mode);
    });
}

#[test]
fn the_comfort_menu_and_both_overview_shortcuts_reveal_their_own_controls() {
    with_a3954(|window| {
        let state = window.global::<AppState>();
        let actions = window.global::<Actions>();
        let menu = Menu::new(window);
        actions.invoke_set_content_scale(2);
        actions.invoke_layout_use(2);
        let blocks = || {
            state
                .get_overview_rows()
                .iter()
                .flat_map(|row| row.blocks.iter().collect::<Vec<_>>())
                .map(|block| (block.kind, block.page, block.wired))
                .collect::<Vec<_>>()
        };
        let original = blocks();
        let visible = |id: &str| {
            let label = published_label(window, id).expect("the setting was published");
            let item = ElementHandle::find_by_accessible_label(window, &label)
                .find(|el| el.accessible_checkable() == Some(true))
                .unwrap_or_else(|| panic!("missing visible switch {id} ({label})"));
            assert_in_view(window, &item);
        };
        for (width, height) in [(800., 600.), (1546., 1062.), (1126., 820.), (1280., 820.)] {
            resize(window, width, height);
            for (kind, target, id) in [
                (BlockKind::Comfort, Page::Comfort, "wearingDetection"),
                (BlockKind::Power, Page::Power, "lowBatteryPrompt"),
            ] {
                actions.invoke_navigate(Page::Overview);
                assert_eq!(
                    blocks(),
                    original,
                    "the saved Overview order survives navigation"
                );
                let (_, page, wired) = original
                    .iter()
                    .find(|row| row.0 == kind)
                    .expect("A3954 overview block");
                assert!(*wired);
                assert_eq!(*page, target);
                // Let the test backend draw the Overview before a shortcut replaces it.
                mock_elapsed_time(Duration::from_millis(16));
                assert!(
                    ElementHandle::find_by_element_type_name(window, "OverviewPage")
                        .next()
                        .is_some()
                );
                actions.invoke_navigate(*page);
                // Materialize the layout before advancing the one-shot reveal timer.
                assert!(
                    ElementHandle::find_by_element_type_name(window, "ComfortSection")
                        .next()
                        .is_some()
                );
                mock_elapsed_time(Duration::from_millis(16));
                mock_elapsed_time(Duration::from_millis(16));
                assert_eq!(state.get_page_target(), target);
                assert_eq!(state.get_page(), Page::Comfort);
                menu.assert_selected(Page::Comfort, "Comfort and power");
                visible(id);
            }
            menu.tab(Page::Comfort).invoke_accessible_default_action();
            mock_elapsed_time(Duration::from_millis(32));
            assert_eq!(state.get_page_target(), Page::Comfort);
            visible("wearingDetection");
        }
    });
}
