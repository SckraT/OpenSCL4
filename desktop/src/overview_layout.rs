//! The overview's device hero and its quick-toggle panel, checked through the page's own structure and a rendered
//! snapshot.
//!
//! The page components are private to `ui/pages/overview.slint`, so the tests use the two seams the ticket names:
//! the page's structure (the hero and the panel are separate components, and only the panel carries the toggles)
//! and the picture the real `OverviewPage` draws in a headless software-rendered window. A hero that keeps its
//! height while the quick toggles are on screen, a panel below it whose cells stay inside the compact height and
//! the bounded width, and a long label that cannot widen its cell are all visible in that picture; the layout
//! storage is pinned by the configuration tests.

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use slint::platform::{
        Platform, PlatformError, WindowAdapter,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    };
    use slint::{ComponentHandle, LogicalSize, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};

    // The probe compiles the page and the types it reads into the test's own compilation unit, so the window can
    // fill `AppState` and render the real page without a running application.
    slint::slint! {
        import "../ui/fonts/onest.ttf";
        import { Theme, PaletteChoice } from "../ui/theme.slint";
        import { AppState, Battery, QuickToggle } from "../ui/types.slint";
        import { OverviewPage } from "../ui/pages/overview.slint";
        export { AppState, Battery, QuickToggle } from "../ui/types.slint";
        export { Theme, PaletteChoice } from "../ui/theme.slint";

        export component OverviewProbe inherits Window {
            width: 1100px;
            height: 900px;
            background: Theme.bg;
            default-font-family: "Onest";
            default-font-size: 13px;
            init => {
                Theme.dark = false;
                Theme.palette = PaletteChoice.purple;
            }
            page := OverviewPage {
                x: 0px;
                y: 0px;
                width: root.width;
                height: root.height;
                // The page is a vertical layout at its preferred height in the window; the probe gives it the
                // window's height, so it must not stretch its children over the spare room.
                alignment: start;
            }
        }
    }

    thread_local! {
        /// The adapter the probe's platform hands to Slint, kept so the test can drive it.
        static WINDOW: RefCell<Option<Rc<MinimalSoftwareWindow>>> = const { RefCell::new(None) };
        /// The thread's Slint context takes one platform; a test that renders twice reuses it.
        static PLATFORM: RefCell<bool> = const { RefCell::new(false) };
    }

    struct Headless;

    impl Platform for Headless {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
            let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
            WINDOW.with(|slot| *slot.borrow_mut() = Some(window.clone()));
            Ok(window)
        }
    }

    /// The theme colours the picture is recognised by, from `ui/theme.slint`'s light palette.
    const PAGE: (u8, u8, u8) = (247, 245, 242);
    const HERO: (u8, u8, u8) = (231, 238, 221);
    const SURFACE: (u8, u8, u8) = (255, 255, 255);
    // The selected cell's fill: the primary container of the purple accent.
    const SELECTED_CELL: (u8, u8, u8) = (233, 223, 252);
    // The accent, used by the hero before the cells move out of it.
    const ACCENT: (u8, u8, u8) = (103, 64, 180);

    const TOLERANCE: i16 = 3;

    /// The compact control height and the largest a quick-toggle cell may become, both from the theme tokens.
    const COMPACT_HEIGHT: f32 = 31.0;
    const MAX_CELL_WIDTH: f32 = 170.0;

    /// One rendered window: its pixels in row-major order.
    struct Rendered {
        width: usize,
        height: usize,
        pixels: Vec<Rgba8Pixel>,
    }

    impl Rendered {
        fn pixel(&self, x: usize, y: usize) -> Rgba8Pixel {
            self.pixels[y * self.width + x]
        }

        fn count_row(&self, y: usize, colour: (u8, u8, u8)) -> usize {
            (0..self.width)
                .filter(|x| is(self.pixel(*x, y), colour))
                .count()
        }

        /// Every pixel of the given rows that is `colour`.
        fn count_in(&self, rows: std::ops::Range<usize>, colour: (u8, u8, u8)) -> usize {
            rows.map(|y| self.count_row(y, colour)).sum()
        }

        /// The rows of one horizontal band, as `(first, one past the last)`, whose picture is mostly `colour`.
        fn band(&self, colour: (u8, u8, u8), share: usize) -> Option<(usize, usize)> {
            let mut rows =
                (0..self.height).filter(|y| self.count_row(*y, colour) >= self.width * share / 10);
            let first = rows.next()?;
            let mut last = first;
            for row in rows {
                if row != last + 1 {
                    break;
                }
                last = row;
            }
            Some((first, last + 1))
        }

        /// The columns of `colour` inside a row range, grouped into contiguous runs.
        fn column_runs(
            &self,
            rows: std::ops::Range<usize>,
            colour: (u8, u8, u8),
        ) -> Vec<(usize, usize)> {
            let columns =
                (0..self.width).filter(|x| rows.clone().any(|y| is(self.pixel(*x, y), colour)));
            runs(columns)
        }

        /// The rows of `colour` inside a column range, grouped into contiguous runs.
        fn row_runs(
            &self,
            columns: std::ops::Range<usize>,
            colour: (u8, u8, u8),
        ) -> Vec<(usize, usize)> {
            let rows =
                (0..self.height).filter(|y| columns.clone().any(|x| is(self.pixel(x, *y), colour)));
            runs(rows)
        }
    }

    /// Groups ascending indices into contiguous runs.
    fn runs(indices: impl Iterator<Item = usize>) -> Vec<(usize, usize)> {
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for index in indices {
            match runs.last_mut() {
                Some((_, end)) if *end == index => *end += 1,
                _ => runs.push((index, index + 1)),
            }
        }
        runs
    }

    /// Whether the pixel is the given colour within the renderer's rounding.
    fn is(pixel: Rgba8Pixel, colour: (u8, u8, u8)) -> bool {
        (i16::from(pixel.r) - i16::from(colour.0)).abs() <= TOLERANCE
            && (i16::from(pixel.g) - i16::from(colour.1)).abs() <= TOLERANCE
            && (i16::from(pixel.b) - i16::from(colour.2)).abs() <= TOLERANCE
    }

    fn probe() -> OverviewProbe {
        crate::test_window::hold_window();
        PLATFORM.with(|installed| {
            if !*installed.borrow() {
                slint::platform::set_platform(Box::new(Headless))
                    .expect("the test thread's Slint context is free");
                *installed.borrow_mut() = true;
            }
        });
        let probe = OverviewProbe::new().expect("the probe window opens");
        let window = WINDOW
            .with(|slot| slot.borrow_mut().take())
            .expect("the platform created the probe's adapter");
        window.set_size(LogicalSize::new(1100.0, 900.0));
        probe.show().expect("the probe window shows");
        probe
    }

    fn snapshot(probe: &OverviewProbe) -> Rendered {
        let buffer: SharedPixelBuffer<Rgba8Pixel> = probe
            .window()
            .take_snapshot()
            .expect("the software renderer snapshots the probe");
        Rendered {
            width: buffer.width() as usize,
            height: buffer.height() as usize,
            pixels: buffer.as_slice().to_vec(),
        }
    }

    fn battery(label: i32, value: &str) -> Battery {
        Battery {
            label,
            value: value.into(),
            progress: 0.9,
            known: true,
        }
    }

    fn toggle(id: &str, label: &str, on: bool, enabled: bool) -> QuickToggle {
        QuickToggle {
            id: id.into(),
            label: label.into(),
            on,
            enabled,
            reason: "".into(),
        }
    }

    /// A label long enough that its own width is far past the cell's bound.
    const LONG_LABEL: &str = "Sound leak compensation with a name long enough that it cannot fit into one quick-toggle cell";

    fn fill_identity(probe: &OverviewProbe) {
        let state = probe.global::<AppState>();
        state.set_device_name("Liberty 4 Pro".into());
        state.set_device_code("A3954".into());
        state.set_device_firmware("04.29 / 04.29 / 01.58".into());
        state.set_batteries(ModelRc::new(VecModel::from(vec![
            battery(0, "96%"),
            battery(1, "98%"),
            battery(2, "100%"),
        ])));
        state.set_one_earbud(false);
    }

    fn fill_toggles(probe: &OverviewProbe) {
        let state = probe.global::<AppState>();
        let toggles = vec![
            toggle("ldac", "LDAC", true, true),
            toggle("wearingDetection", "Wearing detection", false, true),
            toggle("soundLeakCompensation", LONG_LABEL, true, true),
        ];
        state.set_quick_toggles(ModelRc::new(VecModel::from(toggles.clone())));
        state.set_all_toggles(ModelRc::new(VecModel::from(toggles)));
    }

    fn clear_toggles(probe: &OverviewProbe) {
        let state = probe.global::<AppState>();
        state.set_quick_toggles(ModelRc::new(VecModel::from(Vec::<QuickToggle>::new())));
        state.set_all_toggles(ModelRc::new(VecModel::from(Vec::<QuickToggle>::new())));
    }

    fn set_content_scale(probe: &OverviewProbe, scale: f32) {
        probe.global::<Theme>().set_content_scale(scale);
    }

    /// The hero is the sage band of the page; the test fails with the picture's bands in the message when the page
    /// does not draw one.
    fn hero(rendered: &Rendered) -> (usize, usize) {
        rendered.band(HERO, 5).unwrap_or_else(|| {
            panic!(
                "the page draws the sage device hero; page band {PAGE:?} rows: {:?}",
                rendered.band(PAGE, 5)
            )
        })
    }

    /// The quick-toggle panel is the white card directly under the hero.
    fn panel(rendered: &Rendered, hero: (usize, usize)) -> (usize, usize) {
        let below = hero.1;
        let mut rows = (below..rendered.height)
            .filter(|y| rendered.count_row(*y, SURFACE) >= rendered.width * 5 / 10);
        let first = rows.next().unwrap_or_else(|| {
            panic!("the quick-toggle panel is drawn below the hero (hero {hero:?}, page {PAGE:?})")
        });
        let mut last = first;
        for row in rows {
            if row != last + 1 {
                break;
            }
            last = row;
        }
        (first, last + 1)
    }

    /// The selected quick-toggle cells are the primary-container runs inside the panel.
    fn selected_cells(rendered: &Rendered, panel: (usize, usize)) -> Vec<(usize, usize)> {
        rendered.column_runs(panel.0..panel.1, SELECTED_CELL)
    }

    /// The hero holds only the identification and the batteries: it keeps its own height (the identity and battery
    /// row plus its padding) while the quick toggles are on screen, and no toggle cell is drawn inside it.
    #[test]
    fn the_hero_holds_the_identity_and_the_batteries_and_not_the_quick_toggles() {
        let probe = probe();
        fill_identity(&probe);
        fill_toggles(&probe);
        let rendered = snapshot(&probe);

        let hero = hero(&rendered);
        let height = (hero.1 - hero.0) as f32;
        assert!(
            (130.0..=150.0).contains(&height),
            "the hero is the identity and battery row, 136 px at 100 %; it is {height} px tall"
        );
        assert_eq!(
            0,
            rendered.count_in(hero.0..hero.1, ACCENT),
            "the hero draws no quick-toggle cell, so the accent is not inside it"
        );

        let panel = panel(&rendered, hero);
        assert!(
            panel.0 >= hero.1,
            "the quick-toggle panel sits under the hero ({panel:?} after {hero:?})"
        );
        assert!(
            panel.0 - hero.1 <= 24,
            "the panel follows the hero with the page's own gap; it starts {} px under the hero",
            panel.0 - hero.1
        );
    }

    /// The quick-toggle panel keeps a compact height and bounded cells: its cells never grow past the compact
    /// control height and the largest cell width, and a long label shortens inside its cell instead of widening it.
    #[test]
    fn the_quick_toggle_panel_keeps_compact_bounded_cells() {
        for scale in [1.0_f32, 1.25] {
            let probe = probe();
            fill_identity(&probe);
            fill_toggles(&probe);
            set_content_scale(&probe, scale);
            let rendered = snapshot(&probe);

            let hero = hero(&rendered);
            let panel = panel(&rendered, hero);
            let panel_height = (panel.1 - panel.0) as f32;
            assert!(
                panel_height <= 100.0 * scale,
                "the panel is a compact strip at {scale} ({panel_height} px, at most {} px)",
                100.0 * scale
            );

            let cells = selected_cells(&rendered, panel);
            assert!(
                cells.len() >= 2,
                "the selected quick toggles are drawn as cells at {scale}: {cells:?}"
            );
            for cell in &cells {
                let width = (cell.1 - cell.0) as f32;
                assert!(
                    width <= (MAX_CELL_WIDTH + 2.0) * scale,
                    "a quick-toggle cell keeps to the bounded width at {scale}: {width} px, at most {} px",
                    (MAX_CELL_WIDTH + 2.0) * scale
                );
                let rows = rendered.row_runs(cell.0..cell.1, SELECTED_CELL);
                let height = rows
                    .iter()
                    .find(|(start, end)| *start >= panel.0 && *end <= panel.1)
                    .map_or(0, |(start, end)| end - start) as f32;
                assert!(
                    height <= (COMPACT_HEIGHT + 2.0) * scale,
                    "a quick-toggle cell keeps the compact control height at {scale}: {height} px, at most {} px",
                    (COMPACT_HEIGHT + 2.0) * scale
                );
            }
        }
    }

    /// The hero's height is its own: the quick toggles add no row to it, and the panel exists only when the device
    /// has on/off settings to show.
    #[test]
    fn the_hero_height_does_not_follow_the_quick_toggles() {
        let probe = probe();
        fill_identity(&probe);
        clear_toggles(&probe);
        let without = snapshot(&probe);
        let without_hero = hero(&without);

        fill_toggles(&probe);
        let with = snapshot(&probe);
        let with_hero = hero(&with);

        assert_eq!(
            without_hero.1 - without_hero.0,
            with_hero.1 - with_hero.0,
            "the hero keeps its height when the quick toggles are shown"
        );
        assert_eq!(
            with_hero.0, without_hero.0,
            "the hero starts at the same place whether or not the toggles are shown"
        );
    }

    /// The page is built from the passage the ticket names: a hero component without the toggles, and a separate
    /// panel component that draws them with the compact and bounded cell tokens.
    #[test]
    fn the_quick_toggles_are_their_own_component_outside_the_hero() {
        let overview = include_str!("../ui/pages/overview.slint");
        let hero = component(overview, "DeviceHero");
        assert!(
            !hero.contains("quick-toggles") && !hero.contains("all-toggles"),
            "the hero component carries no quick-toggle model"
        );
        assert!(
            !hero.contains("QuickToggle"),
            "the hero component names no quick-toggle type"
        );
        assert!(
            !hero.contains("ToggleCell"),
            "the hero component draws no quick-toggle cell"
        );

        let cell = component(overview, "ToggleCell");
        assert!(
            cell.contains("control-height-compact"),
            "a quick-toggle cell uses the compact control height token"
        );
        assert!(
            cell.contains("overflow: elide"),
            "a quick-toggle cell shortens a long label"
        );
        assert!(
            cell.contains("accessible-checkable: root.checkable"),
            "only a real quick toggle is announced as a checkable control"
        );

        let panel = component(overview, "QuickTogglesPanel");
        assert!(
            panel.contains("max-cell-width"),
            "the quick-toggle panel bounds its cell width"
        );
        assert!(
            panel.contains("accessible-role: region"),
            "the quick-toggle panel is its own landmark in the accessibility tree"
        );
        let add_cell = panel
            .find("add: true")
            .expect("the panel draws the trailing add cell");
        assert!(
            panel[add_cell..].contains("checkable: false"),
            "the add cell is a plain button, not an Off switch"
        );
        assert!(
            hero.contains("accessible-role: region"),
            "the device hero is its own landmark in the accessibility tree"
        );

        let page = component(overview, "OverviewPage");
        let hero_at = page
            .find("DeviceHero")
            .expect("the page draws the device hero");
        let panel_at = page
            .find("QuickTogglesPanel")
            .expect("the page draws the quick-toggle panel");
        assert!(
            hero_at < panel_at,
            "the quick-toggle panel follows the device hero"
        );
    }

    /// The body of one top-level component of the page's source.
    fn component<'a>(overview: &'a str, name: &str) -> &'a str {
        let start = overview
            .find(&format!("component {name} inherits"))
            .unwrap_or_else(|| panic!("the page declares {name}"));
        let rest = &overview[start..];
        // A nested component is indented; a top-level one starts at the line's beginning.
        rest.find("\ncomponent ").map_or(rest, |end| &rest[..end])
    }
}
