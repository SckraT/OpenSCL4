//! The window's shared column, grid and long-notification rules (#623).
//!
//! The rules themselves live in the UI kit (ui/layout_rules.slint) and are read from Slint, so a page and a test
//! cannot drift apart. These tests read the geometry the element tree hands to an accessibility adapter, the same
//! seam responsive_layout and page_width_layout use: the window is the real AppWindow or a probe around the real
//! SettingRowView, never a copy of its markup.

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};
    use slint::{
        ComponentHandle, LogicalSize, ModelRc, VecModel,
        platform::{Key, PointerEventButton, WindowEvent},
    };

    use crate::{
        AppState, AppWindow, Connection, ModelOption, Page, QuickToggle, Theme, ToastKind,
    };

    /// One layout pass: the change handlers run once and the repeaters are materialized.
    const LAYOUT_PASS: Duration = Duration::from_millis(16);
    /// A layout's lengths are floats; the tree rounds nothing, so a comparison allows the fraction a wrapped text's
    /// line height and the scaled paddings leave behind.
    const TOLERANCE: f32 = 0.5;
    /// The slack the column rule keeps so that a width at which the columns fit exactly does not lose a column to
    /// floating-point rounding; the oracle reads the count as the bracket that slack allows.
    const SLACK: f32 = 0.05;
    /// The room a toast keeps from the window's edges.
    const TOAST_MARGIN: f32 = 24.0;

    fn platform() {
        crate::test_window::hold_window();
        i_slint_backend_testing::init_no_event_loop();
    }

    /// A rectangle as (left, top, right, bottom).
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

    #[test]
    fn the_section_header_gives_space_only_to_present_groups() {
        use crate::model::device_art::{DeviceArt, EarbudsColor};
        platform();
        let window = AppWindow::new().expect("window");
        slint::select_bundled_translation("en").expect("English");
        let state = window.global::<AppState>();
        state.set_page(Page::About);
        state.set_connection(Connection::Connected);
        state.set_device_name("Liberty 4 Pro".into());
        state.set_device_code("A3954".into());
        window.show().expect("visible");
        for scale in [1.0, 1.1, 1.25] {
            window.global::<Theme>().set_content_scale(scale);
            for width in [800., 1280.] {
                window.window().set_size(LogicalSize::new(width, 820.));
                for with_image in [true, false] {
                    state.set_device_art(if with_image {
                        crate::art::image(DeviceArt::LibertyStem, EarbudsColor::Black)
                    } else {
                        slint::Image::default()
                    });
                    i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
                    let header = ElementHandle::find_by_element_type_name(&window, "SectionHeader")
                        .next()
                        .expect("identity above the info rows");
                    let bounds = rectangle(&header);
                    let images = header
                        .query_descendants()
                        .match_type_name("Image")
                        .find_all();
                    assert_eq!(images.len(), usize::from(with_image));
                    assert!(
                        header
                            .query_descendants()
                            .match_accessible_role(AccessibleRole::Image)
                            .find_first()
                            .is_none(),
                        "the art adds no unnamed item to the reading order"
                    );
                    let label = text(&window, "SOUNDCORE · A3954").expect("model code");
                    let inset = label.absolute_position().x - bounds.0;
                    let expected = if with_image { 20. + 96. + 16. } else { 20. };
                    assert!(
                        (inset - expected * scale).abs() <= TOLERANCE,
                        "image={with_image}, scale={scale}, inset={inset}"
                    );
                    let name = ElementHandle::find_by_accessible_label(&window, "Liberty 4 Pro")
                        .find(|name| rectangle(name).0 >= bounds.0 && rectangle(name).1 >= bounds.1)
                        .expect("full model name in the header");
                    assert!(rectangle(&name).3 <= bounds.3 - 20. * scale + TOLERANCE);
                    assert!(
                        header
                            .query_descendants()
                            .match_accessible_role(AccessibleRole::Button)
                            .find_first()
                            .is_none()
                    );
                }
            }
        }
    }

    #[test]
    fn about_header_wraps_current_batteries_and_skips_missing_readings() {
        use crate::model::device_art::{DeviceArt, EarbudsColor};
        platform();
        let window = AppWindow::new().unwrap();
        let state = window.global::<AppState>();
        state.set_page(Page::About);
        state.set_connection(Connection::Connected);
        state.set_device_name("Liberty 4 Pro".into());
        state.set_device_code("A3954".into());
        state.set_device_art(crate::art::image(
            DeviceArt::LibertyStem,
            EarbudsColor::Black,
        ));
        window.show().unwrap();
        for (locale, dark) in [("en", false), ("ru", true)] {
            slint::select_bundled_translation(locale).unwrap();
            window.global::<Theme>().set_dark(dark);
            for scale in [1., 1.1, 1.25] {
                window.global::<Theme>().set_content_scale(scale);
                for (width, height) in [(1512., 820.), (1097., 700.), (800., 600.), (1280., 820.)] {
                    window.window().set_size(LogicalSize::new(width, height));
                    for readings in [
                        &[(0, 85), (1, 90), (2, 100)][..],
                        &[(0, 65), (1, -1)],
                        &[(3, 42)],
                        &[],
                    ] {
                        let batteries = readings
                            .iter()
                            .map(|&(label, percent)| crate::Battery {
                                label,
                                value: if percent < 0 {
                                    "—".into()
                                } else {
                                    format!("{percent}%").into()
                                },
                                progress: percent as f32 / 100.,
                                known: percent >= 0,
                            })
                            .collect::<Vec<_>>();
                        state.set_batteries(ModelRc::new(VecModel::from(batteries)));
                        i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
                        let header =
                            ElementHandle::find_by_element_type_name(&window, "SectionHeader")
                                .next()
                                .unwrap();
                        let bounds = rectangle(&header);
                        let tiles = header
                            .query_descendants()
                            .match_inherits("BatteryTile")
                            .find_all();
                        let known: Vec<_> =
                            readings.iter().filter(|(_, value)| *value >= 0).collect();
                        assert_eq!(
                            tiles.len(),
                            known.len(),
                            "{locale} at {width} scale {scale}"
                        );
                        for (tile, (_, percent)) in tiles.iter().zip(known) {
                            let rect = rectangle(tile);
                            assert!(
                                rect.0 >= bounds.0
                                    && rect.1 >= bounds.1
                                    && rect.2 <= bounds.2
                                    && rect.3 <= bounds.3
                            );
                            assert!(
                                tile.accessible_label()
                                    .unwrap()
                                    .ends_with(&format!("{percent}%"))
                            );
                        }
                    }
                }
            }
        }
    }

    /// The shown release window with a toast that names a preset, at the given width and content scale.
    fn toast_window(width: f32, scale: f32, name: &str) -> AppWindow {
        let window = AppWindow::new().expect("the release window opens in tests");
        slint::select_bundled_translation("en").expect("the English source is bundled");
        {
            let state = window.global::<AppState>();
            state.set_page(Page::Presets);
            state.set_connection(Connection::Connected);
            state.set_device_name("Studio Headphones".into());
            state.set_toast_name(name.into());
            state.set_toast(ToastKind::PresetApplied);
        }
        window.global::<Theme>().set_content_scale(scale);
        window
            .show()
            .expect("the window shows in the test platform");
        window.window().set_size(LogicalSize::new(width, 600.));
        i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
        window
    }

    /// The element the window draws with this accessible label: a Text item publishes its own words.
    fn text(window: &AppWindow, label: &str) -> Option<ElementHandle> {
        ElementHandle::find_by_accessible_label(window, label).next()
    }

    /// A preset name without a single space: the words a word wrap cannot break.
    fn unbreakable_name(length: usize) -> String {
        "A".repeat(length)
    }

    /// The toast of a preset whose name is longer than the window can hold must still be readable: it is limited to
    /// the window minus its margins and its sentence wraps, so the whole name is on screen. Before #623 the toast
    /// took the width of its sentence, so at the minimum window width it was pushed off screen and its sentence was
    /// not in the tree an accessibility adapter reads at all.
    #[test]
    fn a_long_preset_name_stays_inside_the_window_and_wraps() {
        platform();
        let name = unbreakable_name(90);
        let window = toast_window(800., 1.25, &name);
        let sentence = format!("Preset “{name}” applied");
        let drawn = text(&window, &sentence).unwrap_or_else(|| {
            panic!(
                "the toast draws its sentence inside the window: {sentence:?} is not in the element tree, so the \
                 toast is wider than the window"
            )
        });
        let (left, _, right, _) = rectangle(&drawn);
        assert!(
            left >= TOAST_MARGIN - TOLERANCE && right <= 800. - TOAST_MARGIN + TOLERANCE,
            "the toast keeps its margins from the window's edges: {left}..{right} in 800 px"
        );

        // The same toast with a name that fits in one line: the long one must take more than that one line, which
        // is what a natural height means.
        let short = toast_window(800., 1.25, "A");
        let short_text =
            text(&short, "Preset “A” applied").expect("the short toast draws its sentence");
        assert!(
            drawn.size().height > short_text.size().height + TOLERANCE,
            "the long sentence wraps into more than one line instead of being cut: {} px against {}",
            drawn.size().height,
            short_text.size().height
        );
    }

    /// The messages of an imported profile library keep their words for 1, 2 and 5 profiles (#560) and stay on
    /// screen at the minimum window width.
    #[test]
    fn the_import_toasts_keep_their_words_and_stay_on_screen() {
        platform();
        for (count, sentence) in [
            (1, "Imported 1 profile"),
            (2, "Imported 2 profiles"),
            (5, "Imported 5 profiles"),
        ] {
            let window = AppWindow::new().expect("the release window opens in tests");
            slint::select_bundled_translation("en").expect("the English source is bundled");
            {
                let state = window.global::<AppState>();
                state.set_page(Page::Equalizer);
                state.set_connection(Connection::Connected);
                state.set_toast_count(count);
                state.set_toast(ToastKind::Imported);
            }
            window.global::<Theme>().set_content_scale(1.25);
            window
                .show()
                .expect("the window shows in the test platform");
            window.window().set_size(LogicalSize::new(800., 600.));
            i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
            let drawn = text(&window, sentence).unwrap_or_else(|| {
                panic!("the toast of {count} imported profiles draws {sentence:?}")
            });
            let (left, _, right, _) = rectangle(&drawn);
            assert!(
                left >= TOAST_MARGIN - TOLERANCE && right <= 800. - TOAST_MARGIN + TOLERANCE,
                "{sentence:?} stays inside the window: {left}..{right}"
            );
            window.hide().expect("the window hides");
        }
    }

    /// The real settings row, alone in a window of the width the test chooses. The two reference texts measure what
    /// the label and the field's own words need, so a test can tell a value drawn in full from an elided one.
    ///
    /// The probe compiles into a module of its own, so the globals its compilation unit generates stay out of this
    /// module's names, and it takes the window's size instead of binding one: the test decides the row's width.
    mod probe {
        slint::slint! {
            import "../ui/fonts/onest.ttf";
            import { SettingRowView } from "../ui/components/settings.slint";
            import { RowKind } from "../ui/types.slint";
            import { Theme } from "../ui/theme.slint";

            export { Theme }

            export component ControlRowProbe inherits Window {
                in-out property <string> label: "Gesture";
                in-out property <string> value;
                preferred-width: 900px;
                preferred-height: 400px;
                background: Theme.bg;
                default-font-family: "Onest";
                default-font-size: Theme.font-body;
                VerticalLayout {
                    x: 0px;
                    y: 0px;
                    width: root.width;
                    height: root.height;
                    padding: 0px;
                    alignment: start;
                    row := SettingRowView {
                        setting: {
                            id: "gesture",
                            kind: RowKind.select,
                            label: root.label,
                            enabled: true,
                            reason: "",
                            checked: false,
                            options: [root.value, "Short"],
                            index: 0,
                            minimum: 0,
                            maximum: 0,
                            step: 0,
                            value: 0,
                            text: "",
                        };
                    }
                }
                // The width the field's value needs, measured with the field's own font.
                reference := Text {
                    x: 0px;
                    y: 0px;
                    text: root.value;
                    font-size: Theme.font-body;
                    wrap: no-wrap;
                }
                // The width the row's label needs, measured with the label's own font.
                label-reference := Text {
                    x: 0px;
                    y: 0px;
                    text: root.label;
                    font-size: 14px;
                    font-weight: 500;
                    wrap: no-wrap;
                }
            }
        }
    }

    use probe::ControlRowProbe;

    /// The probe at the given row width and content scale, with the given label and drop-down value.
    fn row_probe_at(width: f32, scale: f32, label: &str, value: &str) -> ControlRowProbe {
        let probe = ControlRowProbe::new().expect("the probe window opens in tests");
        probe.set_label(label.into());
        probe.set_value(value.into());
        probe.global::<probe::Theme>().set_content_scale(scale);
        probe.show().expect("the probe window shows");
        probe.window().set_size(LogicalSize::new(width, 400.));
        i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
        probe
    }

    /// The probe at the given row width at 100 %.
    fn row_probe(width: f32, label: &str, value: &str) -> ControlRowProbe {
        row_probe_at(width, 1., label, value)
    }

    /// The row's drop-down.
    fn field(probe: &ControlRowProbe) -> ElementHandle {
        ElementQuery::from_root(probe)
            .match_type_name("Select")
            .find_first()
            .expect("the row draws its drop-down")
    }

    /// The text the drop-down draws its current value with.
    fn value_text(select: &ElementHandle) -> ElementHandle {
        select
            .query_descendants()
            .match_type_name("Text")
            .find_first()
            .expect("the drop-down draws its value")
    }

    /// The row itself.
    fn row(probe: &ControlRowProbe) -> ElementHandle {
        ElementHandle::find_by_element_id(probe, "ControlRowProbe::row")
            .next()
            .expect("the probe draws the row")
    }

    /// The text the row draws its label with: the first text of the row, which precedes the field.
    fn label_text(probe: &ControlRowProbe) -> ElementHandle {
        row(probe)
            .query_descendants()
            .match_type_name("Text")
            .find_first()
            .expect("the row draws its label")
    }

    /// One key press on the probe window, as the window's own keyboard handling receives it.
    fn key(probe: &ControlRowProbe, key: Key) {
        probe
            .window()
            .dispatch_event(WindowEvent::KeyPressed { text: key.into() });
        probe
            .window()
            .dispatch_event(WindowEvent::KeyReleased { text: key.into() });
        i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
    }

    /// Whether the drop-down's list is drawn: its rows are buttons in the element tree only while it is open.
    fn list_is_open(probe: &ControlRowProbe) -> bool {
        ElementQuery::from_root(probe)
            .match_accessible_role(AccessibleRole::Button)
            .find_all()
            .into_iter()
            .any(|element| element.accessible_label().as_deref() == Some("Short"))
    }

    /// The natural width of one of the probe's reference texts.
    fn reference_width(probe: &ControlRowProbe, id: &str) -> f32 {
        ElementHandle::find_by_element_id(probe, id)
            .next()
            .unwrap_or_else(|| panic!("the probe draws {id}"))
            .size()
            .width
    }

    /// The width the drop-down's own paddings, gap and chevron take, measured from the field itself.
    fn field_chrome(probe: &ControlRowProbe) -> f32 {
        let select = field(probe);
        select.size().width - value_text(&select).size().width
    }

    /// A drop-down's value must be readable in full while it sits beside its label: the row gives the field the
    /// width its own words need instead of a fixed one that elides them.
    #[test]
    fn a_long_value_is_drawn_in_full_beside_its_label() {
        platform();
        let value = unbreakable_name(70);
        let probe = row_probe(1200., "Gesture", &value);
        let select = field(&probe);
        let drawn = value_text(&select);
        let needed = reference_width(&probe, "ControlRowProbe::reference");
        assert!(
            drawn.size().width + TOLERANCE >= needed,
            "the value needs {needed} px and the drop-down gives its text {} px",
            drawn.size().width
        );
        let label = label_text(&probe);
        assert!(
            select.absolute_position().y < label.absolute_position().y + label.size().height,
            "a row with room to spare keeps its field beside the label"
        );
    }

    /// A row too narrow for its label and its field moves the field under the label and gives it the row's width,
    /// so the value stays readable instead of being squeezed.
    #[test]
    fn a_narrow_row_moves_the_field_under_its_label() {
        platform();
        let value = unbreakable_name(70);
        let probe = row_probe(320., "Gesture", &value);
        let select = field(&probe);
        let (_, _, _, label_bottom) = rectangle(&label_text(&probe));
        assert!(
            select.absolute_position().y + TOLERANCE >= label_bottom,
            "the field sits under its label: field top {} against label bottom {label_bottom}",
            select.absolute_position().y
        );
        assert!(
            (select.size().width - row(&probe).size().width).abs() <= TOLERANCE,
            "the field takes the row's width: {} against {}",
            select.size().width,
            row(&probe).size().width
        );
    }

    /// Between the two arrangements the row gives up its gap first: one pixel more than the label, the tight gap and
    /// the field need together still keeps the field beside the label.
    #[test]
    fn a_tight_row_shrinks_its_gap_before_it_moves_the_field() {
        platform();
        let value = unbreakable_name(70);
        let wide = row_probe(1600., "Gesture", &value);
        let needed = reference_width(&wide, "ControlRowProbe::reference") + field_chrome(&wide);
        let label_width = reference_width(&wide, "ControlRowProbe::label-reference");
        let width = label_width + 8. + needed + 1.;
        let probe = row_probe(width, "Gesture", &value);
        let select = field(&probe);
        let (_, _, label_right, label_bottom) = rectangle(&label_text(&probe));
        let gap = select.absolute_position().x - label_right;
        assert!(
            select.absolute_position().y < label_bottom,
            "one pixel more than the label, the tight gap and the field need keeps the field beside the label"
        );
        assert!(
            gap < 17.5,
            "the row shrinks its 18 px gap to {gap} px before it moves the field"
        );
        assert!(
            value_text(&select).size().width + TOLERANCE
                >= reference_width(&probe, "ControlRowProbe::reference"),
            "the value is still drawn in full"
        );
    }

    /// The model picker's grid ends with its last row: the rows are one cell height and one gap apart, and the grid
    /// keeps no gap below the row it ends with.
    #[test]
    fn the_model_grid_ends_with_its_last_row() {
        platform();
        let window = AppWindow::new().expect("the release window opens in tests");
        slint::select_bundled_translation("en").expect("the English source is bundled");
        {
            let state = window.global::<AppState>();
            state.set_page(Page::Devices);
            state.set_connection(Connection::Connected);
            state.set_add_step(0);
            state.set_models(ModelRc::new(VecModel::from(
                (0..5)
                    .map(|index| ModelOption {
                        code: format!("T{index}").into(),
                        name: format!("Model {index}").into(),
                        art: Default::default(),
                    })
                    .collect::<Vec<_>>(),
            )));
            state.set_adding(true);
        }
        window.global::<Theme>().set_content_scale(1.);
        window
            .show()
            .expect("the window shows in the test platform");
        window.window().set_size(LogicalSize::new(1280., 820.));
        i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);

        let grid = ElementHandle::find_by_element_id(&window, "AddDeviceDialog::models")
            .next()
            .expect("the model picker draws its grid");
        let cards: Vec<(f32, f32, f32, f32)> =
            ElementHandle::find_by_element_type_name(&window, "ModelCard")
                .map(|card| rectangle(&card))
                .collect();
        assert!(
            cards.len() >= 2,
            "the picker draws its cards in more than one row: {cards:?}"
        );
        let (_, _, _, grid_bottom) = rectangle(&grid);
        let last_bottom = cards.iter().map(|card| card.3).fold(f32::MIN, f32::max);
        assert!(
            (grid_bottom - last_bottom).abs() <= TOLERANCE,
            "the grid ends with its last row: grid bottom {grid_bottom}, last card bottom {last_bottom}"
        );
        window.hide().expect("the window hides");
    }

    /// The same long name in both bundled languages: the toast keeps its margins from the window's edges and draws
    /// the whole name, whatever words the sentence around it uses.
    #[test]
    fn a_long_name_stays_inside_the_window_in_both_languages() {
        platform();
        for (language, letter) in [("en", 'A'), ("ru", 'Ж')] {
            let name = letter.to_string().repeat(90);
            let window = AppWindow::new().expect("the release window opens in tests");
            slint::select_bundled_translation(language).expect("the language is bundled");
            {
                let state = window.global::<AppState>();
                state.set_page(Page::Presets);
                state.set_connection(Connection::Connected);
                state.set_toast_name(name.clone().into());
                state.set_toast(ToastKind::PresetApplied);
            }
            window.global::<Theme>().set_content_scale(1.25);
            window
                .show()
                .expect("the window shows in the test platform");
            window.window().set_size(LogicalSize::new(800., 600.));
            i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);

            let drawn = ElementHandle::find_by_element_id(&window, "AppWindow::toast-text")
                .next()
                .unwrap_or_else(|| panic!("the {language} toast draws its sentence"));
            let (left, _, right, _) = rectangle(&drawn);
            assert!(
                left >= TOAST_MARGIN - TOLERANCE && right <= 800. - TOAST_MARGIN + TOLERANCE,
                "the {language} toast keeps its margins from the window's edges: {left}..{right} in 800 px"
            );
            let label = drawn
                .accessible_label()
                .expect("the toast text publishes its words");
            assert!(
                label.to_string().contains(&name),
                "the {language} toast draws the whole name"
            );
            window.hide().expect("the window hides");
        }
    }

    /// The toast stays inside the window at every width from the minimum up, one pixel at a time, at the two widths
    /// the acceptance names, at every content scale and in both themes.
    #[test]
    fn the_toast_stays_inside_the_window_at_every_width_scale_and_theme() {
        platform();
        let name = unbreakable_name(90);
        let window = toast_window(800., 1.25, &name);
        for dark in [false, true] {
            window.global::<Theme>().set_dark(dark);
            for scale in [1., 1.1, 1.25] {
                window.global::<Theme>().set_content_scale(scale);
                for width in (800..=820).map(|width| width as f32).chain([1280., 1920.]) {
                    window.window().set_size(LogicalSize::new(width, 600.));
                    i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
                    let drawn = ElementHandle::find_by_element_id(&window, "AppWindow::toast-text")
                        .next()
                        .unwrap_or_else(|| panic!("the toast draws its sentence at {width} px"));
                    let (left, _, right, _) = rectangle(&drawn);
                    assert!(
                        left >= TOAST_MARGIN - TOLERANCE
                            && right <= width - TOAST_MARGIN + TOLERANCE,
                        "the toast keeps its margins at {width} px, scale {scale}, dark {dark}: {left}..{right}"
                    );
                }
            }
        }
        window.hide().expect("the window hides");
    }

    /// At every content scale the row measures its own words: a value that needs more than the field's fixed width
    /// is drawn in full beside its label, and a row one pixel too narrow for that moves the field under its label.
    #[test]
    fn the_row_measures_its_own_words_at_every_content_scale() {
        platform();
        let value = unbreakable_name(70);
        for scale in [1., 1.1, 1.25] {
            let wide = row_probe_at(1600., scale, "Gesture", &value);
            let needed = reference_width(&wide, "ControlRowProbe::reference") + field_chrome(&wide);
            assert!(
                value_text(&field(&wide)).size().width + TOLERANCE
                    >= reference_width(&wide, "ControlRowProbe::reference"),
                "at {scale} the value is drawn in full beside its label"
            );
            let label_width = reference_width(&wide, "ControlRowProbe::label-reference");
            let narrow = row_probe_at(label_width + 8. + needed - 1., scale, "Gesture", &value);
            let (_, _, _, label_bottom) = rectangle(&label_text(&narrow));
            assert!(
                field(&narrow).absolute_position().y + TOLERANCE >= label_bottom,
                "at {scale} a row one pixel too narrow moves the field under its label"
            );
        }
    }

    /// A resize that moves the field under its label keeps the field's keyboard focus: the same element answers the
    /// same key, so nothing the user chose is lost with the arrangement.
    #[test]
    fn a_resize_that_moves_the_field_keeps_its_focus() {
        platform();
        let value = unbreakable_name(70);
        let probe = row_probe(1200., "Gesture", &value);
        field(&probe).mock_single_click(PointerEventButton::Left);
        i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
        assert!(list_is_open(&probe), "a click opens the drop-down's list");
        key(&probe, Key::Escape);
        assert!(
            !list_is_open(&probe),
            "Escape closes the list and leaves the focus on the drop-down"
        );

        probe.window().set_size(LogicalSize::new(320., 400.));
        i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
        let (_, _, _, label_bottom) = rectangle(&label_text(&probe));
        assert!(
            field(&probe).absolute_position().y + TOLERANCE >= label_bottom,
            "the field moved under its label"
        );

        key(&probe, Key::Return);
        assert!(
            list_is_open(&probe),
            "the moved field still answers the keyboard, so it kept its focus"
        );
    }

    /// The shared column arithmetic on its own, read through the exported `GridRules`.
    mod rules_probe {
        slint::slint! {
            import { GridRules } from "../ui/layout_rules.slint";

            export component GridRulesProbe inherits Window {
                in-out property <length> available: 0px;
                in-out property <length> gap: 0px;
                in-out property <length> minimum: 0px;
                in-out property <length> maximum: 0px;
                in-out property <length> cell-height: 31px;
                in-out property <int> count: 1;
                out property <int> columns: GridRules.columns(available, gap, minimum);
                out property <int> columns-for: GridRules.columns-for(count, available, gap, minimum);
                out property <length> cell-width: GridRules.cell-width(available, gap, columns);
                out property <length> bounded-cell-width: GridRules.bounded-cell-width(available, gap, columns, maximum);
                out property <length> grid-height: GridRules.grid-height(count, columns, cell-height, gap);
            }
        }
    }

    /// The real add-device dialog in a window of its own, so a test can drive the width its model grid really gets.
    mod model_grid_probe {
        slint::slint! {
            import "../ui/fonts/onest.ttf";
            import { Theme } from "../ui/theme.slint";
            import { AppState, ModelOption } from "../ui/types.slint";
            import { AddDeviceDialog } from "../ui/pages/add_device.slint";

            export { Theme }
            export { AppState, ModelOption }

            export component ModelGridProbe inherits Window {
                in-out property <length> dialog-width: 680px;
                in-out property <bool> opened: false;
                preferred-width: 1600px;
                preferred-height: 900px;
                background: Theme.bg;
                default-font-family: "Onest";
                default-font-size: Theme.font-body;
                AddDeviceDialog {
                    x: 0px;
                    y: 0px;
                    width: root.width;
                    height: root.height;
                    dialog-width: root.dialog-width;
                    opened: root.opened;
                }
            }
        }
    }

    /// The real overview page in a window of its own, so a test can drive the width its quick-toggle grid really gets.
    mod toggles_grid_probe {
        slint::slint! {
            import "../ui/fonts/onest.ttf";
            import { Theme } from "../ui/theme.slint";
            import { AppState, QuickToggle } from "../ui/types.slint";
            import { OverviewPage } from "../ui/pages/overview.slint";

            export { Theme }
            export { AppState, QuickToggle }

            export component TogglesGridProbe inherits Window {
                preferred-width: 1100px;
                preferred-height: 900px;
                background: Theme.bg;
                default-font-family: "Onest";
                default-font-size: 13px;
                page := OverviewPage {
                    x: 0px;
                    y: 0px;
                    width: root.width;
                    height: root.height;
                    alignment: start;
                }
            }
        }
    }

    use model_grid_probe::ModelGridProbe;
    use rules_probe::GridRulesProbe;
    use toggles_grid_probe::TogglesGridProbe;

    /// The columns a grid may hold at this width, by the requirement itself: every column needs a cell of the
    /// minimum and one gap of its own, so `N` columns need `N * minimum + (N - 1) * gap`. It is written as the
    /// requirement and not as the rule's own expression, so a test cannot agree with a wrong rule.
    fn columns_that_fit(width: f32, gap: f32, minimum: f32) -> usize {
        let mut columns = 1;
        while (columns as f32 + 1.0) * minimum + columns as f32 * gap <= width {
            columns += 1;
        }
        columns
    }

    /// The cells of one element type a component draws, as (left, top, right, bottom).
    fn cells_of<C: ComponentHandle>(component: &C, type_name: &str) -> Vec<(f32, f32, f32, f32)> {
        ElementHandle::find_by_element_type_name(component, type_name)
            .map(|cell| rectangle(&cell))
            .collect()
    }

    /// The element a component draws with this id, as (left, top, right, bottom).
    fn element_of<C: ComponentHandle>(component: &C, id: &str) -> (f32, f32, f32, f32) {
        rectangle(
            &ElementHandle::find_by_element_id(component, id)
                .next()
                .unwrap_or_else(|| panic!("the component draws {id}")),
        )
    }

    /// A grid's cells grouped into rows, each row ordered from left to right and the rows from top to bottom.
    fn rows_of(cells: &[(f32, f32, f32, f32)]) -> Vec<Vec<(f32, f32, f32, f32)>> {
        let mut rows: Vec<Vec<(f32, f32, f32, f32)>> = Vec::new();
        for cell in cells {
            match rows
                .iter_mut()
                .find(|row| (row[0].1 - cell.1).abs() <= TOLERANCE)
            {
                Some(row) => row.push(*cell),
                None => rows.push(vec![*cell]),
            }
        }
        for row in &mut rows {
            row.sort_by(|left, right| left.0.total_cmp(&right.0));
        }
        rows.sort_by(|left, right| left[0].1.total_cmp(&right[0].1));
        rows
    }

    /// The invariants the topmost row of a grid keeps, and the columns that row holds: as many cells as the width
    /// allows by the requirement and no more than the grid has cells, none narrower than the minimum, one gap apart
    /// and inside the grid. The count is read as the bracket the rule's slack allows, which holds one number half a
    /// pixel away from a column transition.
    fn assert_row(
        name: &str,
        grid: (f32, f32, f32, f32),
        cells: &[(f32, f32, f32, f32)],
        minimum: f32,
        gap: f32,
        count: usize,
    ) -> usize {
        let width = grid.2 - grid.0;
        let least = columns_that_fit(width - SLACK, gap, minimum).min(count);
        let most = columns_that_fit(width + SLACK, gap, minimum).min(count);
        let rows = rows_of(cells);
        let row = rows
            .first()
            .unwrap_or_else(|| panic!("the {name} grid draws its topmost row"));
        assert!(
            row.len() >= least && row.len() <= most,
            "a {width} px {name} grid holds between {least} and {most} columns of {minimum} px cells {gap} px apart, and draws {row:?}"
        );
        for cell in row {
            assert!(
                cell.2 - cell.0 + TOLERANCE >= minimum,
                "a {name} cell keeps the {minimum} px minimum: it is {} px wide in a {width} px grid",
                cell.2 - cell.0
            );
        }
        assert!(
            (row[0].0 - grid.0).abs() <= TOLERANCE,
            "the {name} grid's first cell starts at its own left edge: {} against {}",
            row[0].0,
            grid.0
        );
        for pair in row.windows(2) {
            let spacing = pair[1].0 - pair[0].2;
            assert!(
                (spacing - gap).abs() <= TOLERANCE,
                "the {name} grid's cells are {gap} px apart: {spacing} px"
            );
        }
        let last = row.last().expect("the row holds its cells");
        assert!(
            last.2 <= grid.2 + TOLERANCE,
            "the {name} grid keeps its row inside itself: {} against {}",
            last.2,
            grid.2
        );
        row.len()
    }

    /// The real add-device dialog, open on its model step with `models` synthetic models, at the given scale.
    fn model_probe(scale: f32, models: usize) -> ModelGridProbe {
        let probe = ModelGridProbe::new().expect("the model grid probe opens");
        {
            let state = probe.global::<model_grid_probe::AppState>();
            state.set_add_step(0);
            state.set_models(ModelRc::new(VecModel::from(
                (0..models)
                    .map(|index| model_grid_probe::ModelOption {
                        code: format!("T{index}").into(),
                        name: format!("Model {index}").into(),
                        art: Default::default(),
                    })
                    .collect::<Vec<_>>(),
            )));
        }
        probe
            .global::<model_grid_probe::Theme>()
            .set_content_scale(scale);
        probe.show().expect("the probe window shows");
        probe.window().set_size(LogicalSize::new(1600., 900.));
        probe.set_opened(true);
        i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
        i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
        probe
    }

    /// The real overview page with `toggles` synthetic quick toggles, at the given scale.
    fn toggles_probe(scale: f32, toggles: usize) -> TogglesGridProbe {
        let probe = TogglesGridProbe::new().expect("the toggles grid probe opens");
        {
            let state = probe.global::<toggles_grid_probe::AppState>();
            let model = (0..toggles)
                .map(|index| toggles_grid_probe::QuickToggle {
                    id: format!("t{index}").into(),
                    label: format!("Toggle {index}").into(),
                    on: true,
                    enabled: true,
                    reason: "".into(),
                })
                .collect::<Vec<_>>();
            state.set_quick_toggles(ModelRc::new(VecModel::from(model.clone())));
            state.set_all_toggles(ModelRc::new(VecModel::from(model)));
        }
        probe
            .global::<toggles_grid_probe::Theme>()
            .set_content_scale(scale);
        probe.show().expect("the probe window shows");
        probe.window().set_size(LogicalSize::new(1100., 900.));
        i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
        probe
    }

    /// A column needs a cell of the minimum and one gap of its own: at `N * minimum + (N - 1) * gap` the rule
    /// holds `N` columns, one pixel less holds one fewer, and a cell is never narrower than the minimum. The
    /// numbers are the two grids' own at 100 %, 110 % and 125 %.
    #[test]
    fn a_column_needs_its_own_cell_and_its_own_gap() {
        platform();
        let probe = GridRulesProbe::new().expect("the rules probe opens");
        for (minimum, gap) in [(150.0_f32, 8.0), (156.0, 8.0), (171.6, 8.8), (195.0, 10.0)] {
            probe.set_minimum(minimum);
            probe.set_gap(gap);
            for columns in 1..=6 {
                let threshold = columns as f32 * minimum + (columns - 1) as f32 * gap;
                probe.set_available(threshold);
                assert_eq!(
                    probe.get_columns(),
                    columns,
                    "at {threshold} px a grid of {minimum} px cells {gap} px apart holds {columns} columns"
                );
                assert!(
                    probe.get_cell_width() + TOLERANCE >= minimum,
                    "at {threshold} px the {columns} cells keep the {minimum} px minimum: {} px",
                    probe.get_cell_width()
                );
                probe.set_available(threshold + 1.0);
                assert_eq!(
                    probe.get_columns(),
                    columns,
                    "one pixel more than {threshold} px still holds {columns} columns"
                );
                if columns > 1 {
                    probe.set_available(threshold - 1.0);
                    assert_eq!(
                        probe.get_columns(),
                        columns - 1,
                        "one pixel less than {threshold} px holds {} columns, not {columns}: {minimum} px cells {gap} px apart do not fit",
                        probe.get_columns()
                    );
                    assert!(
                        probe.get_cell_width() + TOLERANCE >= minimum,
                        "one pixel less than {threshold} px keeps the {minimum} px minimum: {} px",
                        probe.get_cell_width()
                    );
                }
            }
            probe.set_available(minimum - 1.0);
            assert_eq!(
                probe.get_columns(),
                1,
                "a grid narrower than one {minimum} px cell keeps one column"
            );
        }
    }

    /// The rule keeps its other promises: one column below one cell, never more columns than cells, a cell bounded
    /// by the maximum, and a last incomplete row of its own height.
    #[test]
    fn the_column_rule_keeps_its_fallback_its_clamp_and_its_last_row() {
        platform();
        let probe = GridRulesProbe::new().expect("the rules probe opens");
        probe.set_minimum(156.0);
        probe.set_gap(8.0);
        probe.set_maximum(170.0);
        probe.set_cell_height(31.0);

        probe.set_count(3);
        probe.set_available(2000.0);
        assert_eq!(
            probe.get_columns_for(),
            3,
            "a grid with room for six columns and three cells draws three"
        );
        assert!(
            probe.get_bounded_cell_width() <= 170.0 + TOLERANCE,
            "a bounded cell never grows past its maximum: {} px",
            probe.get_bounded_cell_width()
        );

        probe.set_available(100.0);
        assert_eq!(
            probe.get_columns(),
            1,
            "a grid narrower than one cell keeps one column"
        );
        assert_eq!(probe.get_columns_for(), 1, "and its clamp keeps one column");

        probe.set_count(5);
        probe.set_available(2.0 * 156.0 + 8.0);
        assert_eq!(probe.get_columns(), 2, "exactly two columns fit");
        assert!(
            (probe.get_grid_height() - (3.0 * (31.0 + 8.0) - 8.0)).abs() <= TOLERANCE,
            "five cells in two columns are three rows with no gap below the last: {} px",
            probe.get_grid_height()
        );
    }

    /// The model picker keeps every card at its 150 px minimum at every width its dialog gives the grid, and holds
    /// as many columns as that width allows by the requirement.
    #[test]
    fn the_model_grid_keeps_every_card_at_its_minimum() {
        platform();
        for scale in [1.0_f32, 1.1, 1.25] {
            let probe = model_probe(scale, 12);
            let mut seen: Vec<usize> = Vec::new();
            for dialog_width in (202..=700).map(|width| width as f32) {
                probe.set_dialog_width(dialog_width);
                i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
                let grid = element_of(&probe, "AddDeviceDialog::models");
                let cards = cells_of(&probe, "ModelCard");
                let width = grid.2 - grid.0;
                assert!(
                    (width - (dialog_width - 52.0)).abs() <= TOLERANCE,
                    "the dialog's own 26 px padding decides the grid's visible width: {width} px for a {dialog_width} px dialog"
                );
                seen.push(assert_row("model", grid, &cards, 150.0, 8.0, 12));
            }
            assert!(
                seen.contains(&1) && seen.contains(&2) && seen.contains(&3) && seen.contains(&4),
                "the sweep crosses every column count of the model grid at {scale}: {seen:?}"
            );
        }
    }

    /// The quick-toggle grid keeps every cell at its scaled minimum at every width the panel gives it, and holds as
    /// many columns as that width allows by the requirement.
    #[test]
    fn the_quick_toggle_grid_keeps_every_cell_at_its_minimum() {
        platform();
        for scale in [1.0_f32, 1.1, 1.25] {
            let minimum = 156.0 * scale;
            let gap = 8.0 * scale;
            let padding = 12.0 * scale;
            let probe = toggles_probe(scale, 6);
            let mut seen: Vec<usize> = Vec::new();
            for width in (minimum.ceil() as i32..=900).map(|width| width as f32) {
                probe
                    .window()
                    .set_size(LogicalSize::new(width + 2.0 * padding, 900.));
                i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
                let panel = ElementQuery::from_root(&probe)
                    .match_type_name("QuickTogglesPanel")
                    .find_first()
                    .expect("the page draws its quick-toggle panel");
                let panel = rectangle(&panel);
                let grid = (panel.0 + padding, panel.1, panel.2 - padding, panel.3);
                let cells = cells_of(&probe, "ToggleCell");
                assert!(
                    (panel.2 - panel.0 - (width + 2.0 * padding)).abs() <= TOLERANCE,
                    "the panel takes the page's width and pads its grid by {padding} px: {} px for a {width} px grid",
                    panel.2 - panel.0
                );
                seen.push(assert_row("quick toggle", grid, &cells, minimum, gap, 7));
            }
            assert!(
                seen.contains(&1) && seen.contains(&2) && seen.contains(&4),
                "the sweep crosses the column counts of the quick-toggle grid at {scale}: {seen:?}"
            );
        }
    }

    /// Both grids keep their minimums in the release window at the widths the acceptance names, at every scale.
    #[test]
    fn both_grids_keep_their_minimums_at_the_supported_window_widths() {
        platform();
        for scale in [1.0_f32, 1.1, 1.25] {
            for width in [800.0_f32, 1280.0, 1920.0] {
                let window = AppWindow::new().expect("the release window opens in tests");
                slint::select_bundled_translation("en").expect("the English source is bundled");
                {
                    let state = window.global::<AppState>();
                    state.set_page(Page::Devices);
                    state.set_connection(Connection::Connected);
                    state.set_add_step(0);
                    state.set_models(ModelRc::new(VecModel::from(
                        (0..8)
                            .map(|index| ModelOption {
                                code: format!("T{index}").into(),
                                name: format!("Model {index}").into(),
                                art: Default::default(),
                            })
                            .collect::<Vec<_>>(),
                    )));
                    state.set_adding(true);
                }
                window.global::<Theme>().set_content_scale(scale);
                window
                    .show()
                    .expect("the window shows in the test platform");
                window.window().set_size(LogicalSize::new(width, 820.));
                i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
                let grid = element_of(&window, "AddDeviceDialog::models");
                let cards = cells_of(&window, "ModelCard");
                let model_grid_width = grid.2 - grid.0;
                let model_columns = assert_row("model", grid, &cards, 150.0, 8.0, 8);
                assert!(
                    model_columns >= 2,
                    "the model picker holds more than one column at {width} px and {scale}: {model_columns}"
                );
                window.hide().expect("the window hides");

                let window = AppWindow::new().expect("the release window opens in tests");
                slint::select_bundled_translation("en").expect("the English source is bundled");
                {
                    let state = window.global::<AppState>();
                    state.set_page(Page::Overview);
                    state.set_connection(Connection::Connected);
                    state.set_device_name("Studio Headphones".into());
                    let toggles = (0..6)
                        .map(|index| QuickToggle {
                            id: format!("t{index}").into(),
                            label: format!("Toggle {index}").into(),
                            on: true,
                            enabled: true,
                            reason: "".into(),
                        })
                        .collect::<Vec<_>>();
                    state.set_quick_toggles(ModelRc::new(VecModel::from(toggles.clone())));
                    state.set_all_toggles(ModelRc::new(VecModel::from(toggles)));
                }
                window.global::<Theme>().set_content_scale(scale);
                window
                    .show()
                    .expect("the window shows in the test platform");
                window.window().set_size(LogicalSize::new(width, 820.));
                i_slint_backend_testing::mock_elapsed_time(LAYOUT_PASS);
                let panel = ElementQuery::from_root(&window)
                    .match_type_name("QuickTogglesPanel")
                    .find_first()
                    .expect("the window draws its quick-toggle panel");
                let panel = rectangle(&panel);
                let padding = 12.0 * scale;
                let grid = (panel.0 + padding, panel.1, panel.2 - padding, panel.3);
                let cells = cells_of(&window, "ToggleCell");
                let toggle_grid_width = grid.2 - grid.0;
                let toggle_columns =
                    assert_row("quick toggle", grid, &cells, 156.0 * scale, 8.0 * scale, 7);
                assert!(
                    toggle_columns >= 2,
                    "the quick-toggle grid holds more than one column at {width} px and {scale}: {toggle_columns}"
                );
                println!(
                    "grids at {width} px and scale {scale}: model picker {model_columns} columns in {} px, quick toggles {toggle_columns} columns in {} px",
                    model_grid_width, toggle_grid_width
                );
                window.hide().expect("the window hides");
            }
        }
    }
}
