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

    /// The arrangement of a page whose aside starts with this text. In the two-column arrangement the aside is the
    /// right column, in the one-column arrangement it follows the main column at the page's left edge.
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
            _ => {}
        }
    }

    /// The arrangement of one page that the shell decides between its two-column and one-column layouts.
    fn arrangement(page: Page, window: &AppWindow, width: f32) -> Arrangement {
        match page {
            Page::Settings => aside_arrangement(window, width, "Your color.\nYour mood."),
            Page::Equalizer => aside_arrangement(window, width, "Equalizer profiles"),
            Page::Presets => preset_arrangement(window),
            // The device section pages share the 860 px breakpoint; Comfort draws the aside's showcase.
            _ => aside_arrangement(window, width, "Small details. More comfort."),
        }
    }

    /// The pages the shell decides for: Settings, Equalizer, Quick presets and the device section pages (read on the
    /// Comfort page, whose aside draws a showcase).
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

    /// The two-column arrangement the window has always drawn: at the default window width, 100 % and 110 % keep
    /// their main column and aside. The fix for #341 must not take that away.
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
}
