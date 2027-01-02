//! The real review step keeps a common left grid when status text wraps or the window resizes.

use std::time::Duration;

use i_slint_backend_testing::{AccessibleRole, ElementHandle, mock_elapsed_time};
use slint::{ComponentHandle, LogicalSize, ModelRc, VecModel};

use crate::{
    Actions, AppState, AppWindow, Connection, DiagnosticProbe, DiagnosticStep, Messages, Page,
    ProbeState, Theme, messages,
};

fn row_text(row: &ElementHandle, label: &str) -> ElementHandle {
    row.query_descendants()
        .find_all()
        .into_iter()
        .find(|el| el.accessible_label().as_deref() == Some(label))
        .unwrap_or_else(|| panic!("missing accessible text {label}"))
}

fn probe(name: i32, state: ProbeState, key: &'static str) -> DiagnosticProbe {
    DiagnosticProbe {
        name,
        state,
        status: messages::probe_status(key),
    }
}

fn check_rows(
    window: &AppWindow,
    title: &str,
    labels: [&str; 3],
    probes: &[DiagnosticProbe],
    expect_wrap: bool,
) {
    let heading = ElementHandle::find_by_element_type_name(window, "PanelHeading")
        .next()
        .unwrap();
    let title_left = row_text(&heading, title).absolute_position().x;
    let rows: Vec<_> = ElementHandle::find_by_element_type_name(window, "ProbeRow").collect();
    assert_eq!(rows.len(), 3);
    let mut status_left: Option<f32> = None;
    let mut bottom = 0.;
    let mut single_line_height = 0.;
    for ((row, label), item) in rows.iter().zip(labels).zip(probes) {
        let icon = row
            .query_descendants()
            .match_type_name("StatusIcon")
            .find_first()
            .unwrap();
        let russian = title == "Пробы";
        let (english_label, russian_label) = match item.state {
            ProbeState::Waiting => ("Not run", "Не запускалось"),
            ProbeState::Done => ("Succeeded", "Успешно"),
            ProbeState::NoAnswer
            | ProbeState::EmptyReply
            | ProbeState::Unexpected
            | ProbeState::BadChecksum => ("Failed", "Ошибка"),
        };
        let expected = if russian {
            russian_label
        } else {
            english_label
        };
        assert_eq!(icon.accessible_role(), Some(AccessibleRole::Text));
        assert_eq!(icon.accessible_label().as_deref(), Some(expected));
        let name = row_text(row, label);
        let word = window.global::<Messages>().invoke_text(item.status.clone());
        let status = row_text(row, &word);
        if item.name == 0 {
            single_line_height = status.size().height;
        }
        if item.name == 1 && expect_wrap {
            assert!(
                status.size().height > single_line_height + 1.,
                "the long status must wrap"
            );
        }
        assert!(
            (icon.absolute_position().x - heading.absolute_position().x).abs() < 0.6,
            "probe icon {} vs heading {}",
            icon.absolute_position().x,
            heading.absolute_position().x
        );
        assert!((name.absolute_position().x - title_left).abs() < 0.6);
        let x = status.absolute_position().x;
        assert!((x - *status_left.get_or_insert(x)).abs() < 0.6);
        assert!(name.absolute_position().x + name.size().width <= x + 0.6);
        assert!(x + status.size().width <= row.absolute_position().x + row.size().width + 0.6);
        assert!(row.absolute_position().y >= bottom - 0.6);
        bottom = status.absolute_position().y + status.size().height;
        assert!(bottom <= row.absolute_position().y + row.size().height + 0.6);
    }
}

#[test]
fn review_aligns_the_probe_columns_without_restarting_or_losing_the_note() {
    crate::test_window::hold_window();
    i_slint_backend_testing::init_no_event_loop();
    let window = AppWindow::new().unwrap();
    let state = window.global::<AppState>();
    let theme = window.global::<Theme>();
    state.set_connection(Connection::Connected);
    state.set_page(Page::Diagnostics);
    state.set_diagnostic_step(DiagnosticStep::Review);
    state.set_diagnostic_note("Demo".into());
    window
        .global::<Actions>()
        .on_diagnostic_start(|| panic!("restarted on resize"));
    window.show().unwrap();
    for (lang, title, labels) in [
        ("en", "Probes", ["State", "Battery", "Charging"]),
        ("ru", "Пробы", ["Состояние", "Заряд", "Зарядка"]),
    ] {
        slint::select_bundled_translation(lang).unwrap();
        slint::update_all_translations();
        for scale in [1., 1.1, 1.25] {
            theme.set_content_scale(scale);
            for dark in [false, true] {
                theme.set_dark(dark);
                let mut probes = vec![
                    probe(0, ProbeState::Done, messages::DIAGNOSTICS_PROBE_DONE),
                    probe(
                        1,
                        ProbeState::NoAnswer,
                        messages::DIAGNOSTICS_PROBE_NO_ANSWER,
                    ),
                    probe(2, ProbeState::Waiting, messages::DIAGNOSTICS_PROBE_WAITING),
                ];
                let unrecognized = [
                    probe(
                        0,
                        ProbeState::EmptyReply,
                        messages::DIAGNOSTICS_PROBE_EMPTY_REPLY,
                    ),
                    probe(
                        1,
                        ProbeState::Unexpected,
                        messages::DIAGNOSTICS_PROBE_UNEXPECTED,
                    ),
                    probes[2].clone(),
                ];
                state.set_diagnostic_probes(ModelRc::new(VecModel::from(unrecognized.to_vec())));
                window.window().set_size(LogicalSize::new(1280., 820.));
                mock_elapsed_time(Duration::from_millis(100));
                check_rows(&window, title, labels, &unrecognized, false);
                for long in [false, true] {
                    if long {
                        probes[0] = probe(
                            0,
                            ProbeState::BadChecksum,
                            messages::DIAGNOSTICS_PROBE_BAD_CHECKSUM,
                        );
                        // Stress wrapping with a long localized sentence, without introducing a test-only message.
                        probes[1].status = messages::setting_write_unconfirmed(
                            messages::SUBJECT_EQUALIZER_PROFILE,
                        );
                    }
                    state.set_diagnostic_probes(ModelRc::new(VecModel::from(probes.clone())));
                    for (width, height) in [(1512., 1062.), (800., 600.), (1280., 820.)] {
                        window.window().set_size(LogicalSize::new(width, height));
                        mock_elapsed_time(Duration::from_millis(100));
                        check_rows(
                            &window,
                            title,
                            labels,
                            &probes,
                            long && width == 800. && scale == 1.25,
                        );
                        assert_eq!(state.get_diagnostic_note().as_str(), "Demo");
                        assert_eq!(state.get_diagnostic_step(), DiagnosticStep::Review);
                    }
                }
            }
        }
    }
}
