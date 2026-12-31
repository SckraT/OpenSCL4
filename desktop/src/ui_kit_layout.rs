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

    use crate::{AppState, AppWindow, Connection, ModelOption, Page, Theme, ToastKind};

    /// One layout pass: the change handlers run once and the repeaters are materialized.
    const LAYOUT_PASS: Duration = Duration::from_millis(16);
    /// A layout's lengths are floats; the tree rounds nothing, so a comparison allows the fraction a wrapped text's
    /// line height and the scaled paddings leave behind.
    const TOLERANCE: f32 = 0.5;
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
}
