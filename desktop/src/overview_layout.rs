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
        import { AppState, Battery, QuickToggle, OverviewBlockData, OverviewRow, BlockKind, Page } from "../ui/types.slint";
        import { OverviewPage } from "../ui/pages/overview.slint";
        export { AppState, Battery, QuickToggle, OverviewBlockData, OverviewRow, BlockKind, Page } from "../ui/types.slint";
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
    // The selected cell's fill: the primary container of the purple accent.
    const SELECTED_CELL: (u8, u8, u8) = (233, 223, 252);
    // The accent, used by the hero before the cells move out of it.
    const ACCENT: (u8, u8, u8) = (103, 64, 180);
    // A shortcut card that is not the sage "Comfort" one: the "Sound and effects" card is the pink one, so every
    // card of the grid can be counted by one colour whatever the hero or the panels draw.
    const SHORTCUT: (u8, u8, u8) = (255, 215, 239);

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

    /// One row of shortcut cards, all of the "Sound and effects" kind so the picture draws every cell in one colour.
    fn fill_shortcut_row(probe: &OverviewProbe, count: usize, summary: &str) {
        let blocks: Vec<OverviewBlockData> = std::iter::repeat_with(|| OverviewBlockData {
            kind: BlockKind::Spatial,
            page: Page::Effects,
            text: summary.into(),
            on: true,
            wired: true,
            ..OverviewBlockData::default()
        })
        .take(count)
        .collect();
        let rows = vec![OverviewRow {
            shortcuts: true,
            blocks: ModelRc::new(VecModel::from(blocks)),
        }];
        probe
            .global::<AppState>()
            .set_overview_rows(ModelRc::new(VecModel::from(rows)));
    }

    /// The chosen quick toggles of the panel, all selected and short-named so the grid's cells are the only
    /// selected-cell runs in the picture.
    fn fill_toggle_grid(probe: &OverviewProbe, count: usize) {
        let toggles: Vec<QuickToggle> =
            std::iter::repeat_with(|| toggle("ldac", "LDAC", true, true))
                .take(count)
                .collect();
        let state = probe.global::<AppState>();
        state.set_quick_toggles(ModelRc::new(VecModel::from(toggles.clone())));
        state.set_all_toggles(ModelRc::new(VecModel::from(toggles)));
    }

    /// The columns a grid may hold at this width, by the requirement itself: every column needs a cell of the
    /// minimum and one gap of its own, so `N` columns need `N * minimum + (N - 1) * gap`. It is written as the
    /// requirement and not as a page's own expression, so the oracle cannot agree with a rule that forgets the gaps.
    fn columns_that_fit(width: f32, gap: f32, minimum: f32) -> usize {
        let mut columns = 1;
        while (columns as f32 + 1.0) * minimum + columns as f32 * gap <= width {
            columns += 1;
        }
        columns
    }

    /// The expected number of cells in each row: full rows first, the remainder last.
    fn row_counts(count: usize, columns: usize) -> Vec<usize> {
        let mut counts = Vec::new();
        let mut remaining = count;
        while remaining > 0 {
            let cells = remaining.min(columns);
            counts.push(cells);
            remaining -= cells;
        }
        counts
    }

    /// The number of shortcut cards in each rendered row, in drawing order.
    fn shortcut_rows(rendered: &Rendered) -> Vec<Vec<(usize, usize)>> {
        rendered
            .row_runs(0..rendered.width, SHORTCUT)
            .into_iter()
            .map(|band| rendered.column_runs(band.0..band.1, SHORTCUT))
            .collect()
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

    /// The quick-toggle panel is the card directly under the hero. Its rows carry the panel's own surface, cells and
    /// gaps and never the page background, while the page's gaps above and below it are page background from edge to
    /// edge; the grid itself leaves room at its end rather than stretching its bounded cells.
    fn panel(rendered: &Rendered, hero: (usize, usize)) -> (usize, usize) {
        let below = hero.1;
        let mut rows =
            (below..rendered.height).filter(|y| rendered.count_row(*y, PAGE) < rendered.width / 10);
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

    #[test]
    fn overview_shortcuts_dispatch_their_original_section_targets_in_saved_order() {
        use crate::{
            Actions, AppState, AppWindow, BlockKind, Connection, OverviewBlockData, OverviewRow,
            Page,
        };
        use i_slint_backend_testing::ElementHandle;

        crate::test_window::hold_window();
        i_slint_backend_testing::init_no_event_loop();
        let window = AppWindow::new().unwrap();
        let state = window.global::<AppState>();
        state.set_connection(Connection::Connected);
        state.set_page(Page::Overview);
        let blocks = [
            (BlockKind::Power, Page::Power),
            (BlockKind::Spatial, Page::Effects),
            (BlockKind::Comfort, Page::Comfort),
        ]
        .map(|(kind, page)| OverviewBlockData {
            kind,
            page,
            wired: true,
            ..Default::default()
        });
        state.set_overview_rows(ModelRc::new(VecModel::from(vec![OverviewRow {
            shortcuts: true,
            blocks: ModelRc::new(VecModel::from(Vec::from(blocks))),
        }])));
        let visits = Rc::new(RefCell::new(Vec::new()));
        let seen = Rc::clone(&visits);
        window
            .global::<Actions>()
            .on_navigate(move |page| seen.borrow_mut().push(page));
        window.show().unwrap();
        for card in ElementHandle::find_by_element_type_name(&window, "Shortcut") {
            card.invoke_accessible_default_action();
        }
        assert_eq!(
            *visits.borrow(),
            [Page::Power, Page::Effects, Page::Comfort]
        );
    }

    /// The shortcut grid takes its column count from the page's width and the content scale. Six shortcuts on a
    /// 1100 px page are six columns at 100 % and five at 110 % and 125 %: the grid drops a column and the last
    /// cards move to a second row. The count is this grid's own, so a transition may leave a card up to one gap
    /// below the nominal minimum; #623's shared rule is not used here.
    #[test]
    fn the_shortcut_grid_drops_a_column_when_the_content_scale_grows() {
        for (scale, columns) in [(1.0_f32, 6usize), (1.1, 5), (1.25, 5)] {
            let probe = probe();
            fill_identity(&probe);
            fill_shortcut_row(&probe, 6, "LDAC");
            set_content_scale(&probe, scale);
            let rendered = snapshot(&probe);

            let gap = 10.0 * scale;
            let rows = shortcut_rows(&rendered);
            assert_eq!(
                row_counts(6, columns),
                rows.iter().map(Vec::len).collect::<Vec<_>>(),
                "six shortcut cards on a 1100 px page take the width-and-scale column count at {scale}: {rows:?}"
            );
            for cells in &rows {
                for cell in cells {
                    let width = (cell.1 - cell.0) as f32;
                    assert!(
                        width >= 170.0 * scale - gap - 2.0,
                        "a shortcut card keeps the nominal minimum up to the gap its own count may leave at a transition at {scale}: {width} px"
                    );
                }
                let last = cells.last().expect("the row draws its cards");
                assert!(
                    last.1 <= rendered.width,
                    "the shortcut row at {scale} stays inside the page: its last card ends at {} of {} px",
                    last.1,
                    rendered.width
                );
            }
        }
    }

    /// The quick toggles are one grid whose column count follows the panel's width and the content scale. Seven
    /// cells (six toggles and the trailing add action) on a 1100 px page are six columns at 100 % and 110 % and
    /// five at 125 %, because a cell may not become narrower than 156 px at the current scale.
    #[test]
    fn the_quick_toggle_grid_takes_its_column_count_from_the_width_and_the_content_scale() {
        for scale in [1.0_f32, 1.1, 1.25] {
            let probe = probe();
            fill_identity(&probe);
            fill_toggle_grid(&probe, 6);
            set_content_scale(&probe, scale);
            let rendered = snapshot(&probe);

            // The panel pads its grid by `space-3` on both sides and its cells are `space-2` apart.
            let gap = 8.0 * scale;
            let padding = 12.0 * scale;
            let grid_width = rendered.width as f32 - 2.0 * padding;
            // The rule keeps a hundredth of a pixel of slack so that a width at which the columns fit exactly
            // does not lose a column to floating-point rounding; the oracle allows that slack and no more.
            let least = columns_that_fit(grid_width - 0.05, gap, 156.0 * scale).min(7);
            let most = columns_that_fit(grid_width + 0.05, gap, 156.0 * scale).min(7);
            let bands = rendered.row_runs(0..rendered.width, SELECTED_CELL);
            let rows: Vec<Vec<(usize, usize)>> = bands
                .iter()
                .map(|band| rendered.column_runs(band.0..band.1, SELECTED_CELL))
                .collect();
            // The add cell is not selected, so the selected cells are the six toggles alone.
            let drawn = rows.iter().map(Vec::len).collect::<Vec<_>>();
            assert!(
                (least..=most).any(|columns| row_counts(6, columns) == drawn),
                "six quick toggles on a 1100 px page take between {least} and {most} columns at {scale}: {rows:?}"
            );
            for (band, cells) in bands.iter().zip(&rows) {
                let height = (band.1 - band.0) as f32;
                assert!(
                    height <= 31.0 * scale + 2.0,
                    "a quick-toggle cell keeps the compact height at {scale}: {height} px"
                );
                for cell in cells {
                    let width = (cell.1 - cell.0) as f32;
                    assert!(
                        width >= 156.0 * scale - 2.0,
                        "a quick-toggle cell keeps the minimum width at {scale}: {width} px"
                    );
                    assert!(
                        width <= 170.0 * scale + 2.0,
                        "a quick-toggle cell keeps the bounded width at {scale}: {width} px"
                    );
                }
                let last = cells.last().expect("the row draws its cells");
                assert!(
                    last.1 <= rendered.width,
                    "the quick-toggle row at {scale} stays inside the page: its last cell ends at {} of {} px",
                    last.1,
                    rendered.width
                );
            }
        }
    }

    /// A long translated shortcut summary is shortened inside its card: it wraps into at most the card's lines and
    /// elides instead of growing past the card's height, so it cannot paint over the next row of the grid.
    #[test]
    fn a_long_translation_stays_inside_its_shortcut_card() {
        let scale = 1.25_f32;
        let probe = probe();
        fill_identity(&probe);
        // A summary far longer than any card can show at 125 %.
        fill_shortcut_row(
            &probe,
            6,
            "Компенсация утечки звука и обнаружение наушника в ухе при каждом включении устройства",
        );
        set_content_scale(&probe, scale);
        let rendered = snapshot(&probe);

        let bands = rendered.row_runs(0..rendered.width, SHORTCUT);
        let rows = shortcut_rows(&rendered);
        assert_eq!(
            2,
            rows.len(),
            "six shortcuts at 125 % take two rows: {rows:?}"
        );
        // The gap between the two card rows is page background: an overflowing translation would paint its words
        // there, and the cards' own height would grow past the grid's row pitch.
        let top = bands[0].1;
        let bottom = bands[1].0;
        assert!(
            bottom - top <= (10.0 * scale).ceil() as usize + 2,
            "the two shortcut rows are one grid gap apart, not a taller first row: {} to {} px",
            top,
            bottom
        );
        for y in (top + 1)..bottom.saturating_sub(1) {
            assert_eq!(
                rendered.width,
                rendered.count_row(y, PAGE),
                "row {y} between the shortcut rows is page background, so no translation overflows its card"
            );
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
