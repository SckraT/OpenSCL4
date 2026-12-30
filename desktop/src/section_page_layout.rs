//! The device section pages' aside and the window's own scroll (#355).
//!
//! A device section page draws its settings and, beside them, an aside that explains the page: Sound mode's
//! "Your strength is remembered" card, Comfort's showcase, the About device card. The page's height must be the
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

    use crate::{AppState, AppWindow, Connection, Page, RowKind, SettingRow, Theme};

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
            checked: false,
            options: ModelRc::default(),
            list_handles: ModelRc::default(),
            index: 0,
            minimum: 1,
            maximum: 5,
            step: 1,
            value: 3,
            text: "".into(),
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
            state.set_scale_position(6);
            state.set_normal_label("Normal".into());
            state.set_transparency_label("Transparency".into());
            state.set_noise_canceling_label("Noise canceling".into());
            state.set_device_name("Liberty 4 Pro".into());
            state.set_device_code("A3954".into());
            state.set_case_battery("100%".into());
            state.set_has_ldac(true);
            state.set_has_spatial(true);
            state.set_system_settings_available(true);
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

    /// The page's aside column: a device section page draws exactly one.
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
    const SOUND_MODE_ASIDE: [&str; 8] = [
        "Your strength is remembered.",
        "Back in noise canceling or transparency, the last strength of that mode is used.",
        "Noise canceling",
        "Lowers the noise around you.",
        "Transparency",
        "Keeps the sounds around you audible.",
        "Normal",
        "No processing of ambient sound.",
    ];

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

    /// The other device section pages share the arrangement and keep their aside text inside the column: the change
    /// that lets Sound mode's card grow must not let another page's aside run out of its column. Decorative shapes a
    /// card clips itself (the Comfort showcase's circle) are not text and are left out by their missing label.
    #[test]
    fn the_other_section_pages_keep_their_aside_text_inside_the_column() {
        platform();
        let pages = [
            Page::Effects,
            Page::Controls,
            Page::Comfort,
            Page::Power,
            Page::Connections,
            Page::Case,
            Page::About,
        ];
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
                let aside = aside(&window);
                let column = rectangle(&aside);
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

            // The card's first lines are on screen when the page opens; its last line is below the viewport.
            for label in [
                "Your strength is remembered.",
                "Back in noise canceling or transparency, the last strength of that mode is used.",
            ] {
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
