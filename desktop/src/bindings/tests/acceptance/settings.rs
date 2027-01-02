use super::*;
use crate::test_window::identifiers::{
    CONTROL_DEVICE_MAC, CONTROL_PEER_MACS, assert_markers_absent,
};
use i_slint_backend_testing::{AccessibleRole, ElementHandle, mock_elapsed_time};

fn settings_control(window: &AppWindow, label: &str) -> ElementHandle {
    ElementHandle::find_by_accessible_label(window, label)
        .find(|element| element.accessible_enabled().is_some())
        .unwrap_or_else(|| panic!("missing Settings control {label:?}"))
}

fn project_links(window: &AppWindow) -> Vec<ElementHandle> {
    let panel = ElementHandle::find_by_element_type_name(window, "AboutPanel")
        .next()
        .expect("About strip");
    assert_eq!(panel.accessible_role(), Some(AccessibleRole::Region));
    let version = window.global::<AppState>().get_app_version();
    let heading = format!("OpenSCL4 {version} · ");
    let links = panel
        .query_descendants()
        .match_accessible_role(AccessibleRole::Button)
        .find_all();
    assert_eq!(links.len(), 2);
    assert_eq!(links[0].accessible_label().as_deref(), Some("OpenSCL4"));
    let upstream = links[1].accessible_label().expect("upstream project name");
    assert!(!upstream.is_empty() && upstream != "OpenSCL4");
    assert!(
        panel
            .query_descendants()
            .match_type_name("Text")
            .find_all()
            .iter()
            .any(|text| {
                text.accessible_label().is_some_and(|label| {
                    label.starts_with(&heading)
                        && label.contains("GNU GPL 3")
                        && label.contains("Kyle Scheuing")
                        && label.contains(upstream.as_str())
                })
            })
    );
    links
}

#[test]
fn settings_about_uses_the_build_version_without_a_fixed_demo_copy() {
    element_platform();
    let window = element_window(|state| state.set_page(Page::Settings));
    window
        .window()
        .set_size(slint::LogicalSize::new(1280., 2400.));
    let state = window.global::<AppState>();
    let built = env!("CARGO_PKG_VERSION");
    assert_eq!(state.get_app_version().as_str(), built);
    project_links(&window);

    // A hardcoded copy of today's version must not survive a change to the binding.
    state.set_app_version("test-build".into());
    mock_elapsed_time(Duration::from_millis(32));
    project_links(&window);
    assert!(
        ElementHandle::find_by_element_type_name(&window, "Text")
            .all(|text| !text.accessible_label().is_some_and(|s| s.contains(built)))
    );
}

// WCAG relative luminance of the opaque sRGB theme tokens.
fn luminance(color: slint::Color) -> f64 {
    let linear = |channel: u8| {
        let c = f64::from(channel) / 255.;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color.red()) + 0.7152 * linear(color.green()) + 0.0722 * linear(color.blue())
}

#[test]
fn settings_selections_keep_contrast_across_themes_and_palettes() {
    use crate::PaletteChoice::{Purple, Rose, Sage};

    element_platform();
    let window = element_window(|state| state.set_page(Page::Settings));
    window
        .window()
        .set_size(slint::LogicalSize::new(1280., 820.));
    let theme = window.global::<crate::Theme>();
    for dark in [false, true] {
        theme.set_dark(dark);
        for (index, palette) in [(0, Purple), (1, Sage), (2, Rose)] {
            theme.set_palette(palette);
            window.global::<AppState>().set_app_palette(index);
            mock_elapsed_time(Duration::from_millis(32));
            for (choice, label) in [(0, "Purple"), (1, "Sage"), (2, "Rose")] {
                let checked = ElementHandle::find_by_accessible_label(&window, label)
                    .find_map(|swatch| swatch.accessible_checked());
                assert_eq!(checked, Some(choice == index), "{label}, dark={dark}");
            }
            let accent = luminance(theme.get_primary());
            let contrast = |color| {
                let other = luminance(color);
                (accent.max(other) + 0.05) / (accent.min(other) + 0.05)
            };
            // Segmented uses accent text on Surface. Swatch draws its check over the accent.
            assert!(
                contrast(theme.get_surface()) >= 4.5,
                "{palette:?}, dark={dark}"
            );
            assert!(
                contrast(theme.get_on_primary()) >= 3.,
                "{palette:?}, dark={dark}"
            );
        }
    }
}

#[test]
fn settings_shortcuts_precede_desktop_controls_and_credits_follow_both_columns() {
    element_platform();
    let window = element_window(|state| {
        state.set_page(Page::Settings);
        state.set_app_mode_view_applies(true);
        state.set_one_earbud_badge_applies(true);
        state.set_app_tray(true);
        state.set_app_tray_items_available(true);
    });
    for (width, scale, wide) in [
        (1280., 1., true),
        (1097., 1., true),
        (800., 1., false),
        (1280., 1.1, true),
        (1280., 1.25, false),
        (1500., 1.25, true),
    ] {
        window.global::<crate::Theme>().set_content_scale(scale);
        // A tall viewport exposes the entire page in the accessibility tree.
        window
            .window()
            .set_size(slint::LogicalSize::new(width, 2400.));
        mock_elapsed_time(Duration::from_millis(32));
        let language = settings_control(&window, "App language");
        let edit = settings_control(&window, "Edit home screen");
        let diagnostics = settings_control(&window, "Open diagnostics");
        let tray = settings_control(&window, "Notification area icon");
        let quit = settings_control(&window, "Quit OpenSCL4");
        let links = project_links(&window);
        let bottom = |item: &ElementHandle| item.absolute_position().y + item.size().height;
        for action in [&edit, &diagnostics] {
            assert!(
                bottom(action) < tray.absolute_position().y,
                "shortcuts before the tray at {width} × {scale}: action ends at {}, tray starts at {}",
                bottom(action),
                tray.absolute_position().y
            );
            if wide {
                assert!(
                    action.absolute_position().x
                        > language.absolute_position().x + language.size().width
                );
            } else {
                assert!(action.absolute_position().y > bottom(&language));
            }
        }
        assert!(
            links
                .iter()
                .all(|link| link.absolute_position().y > bottom(&quit).max(bottom(&language)))
        );
        assert_eq!(edit.accessible_enabled(), Some(false));
        assert_eq!(diagnostics.accessible_enabled(), Some(true));
        assert_eq!(
            settings_control(&window, "Close to notification area").accessible_enabled(),
            Some(false)
        );
        assert!(
            ElementHandle::find_by_element_type_name(&window, "Showcase")
                .next()
                .is_none()
        );
    }
}

#[test]
fn settings_shortcuts_open_the_connected_editor_and_the_sidebars_diagnostics_page() {
    element_platform();
    let window = reopened_window();
    let opener = Arc::new(VirtualTestOpener::new());
    let events = start_for_test(&window, opener.clone());
    wait_for_connected(&window, &events);
    window.show().unwrap();
    window
        .window()
        .set_size(slint::LogicalSize::new(1280., 820.));
    let state = window.global::<AppState>();
    let actions = window.global::<Actions>();
    actions.invoke_navigate(Page::Settings);
    for _ in 0..2 {
        let edit = settings_control(&window, "Edit home screen");
        assert_eq!(edit.accessible_enabled(), Some(true));
        edit.invoke_accessible_default_action();
        assert!(state.get_editing_layout());
        press_key(
            &window,
            &slint::SharedString::from(slint::platform::Key::Escape),
        );
        assert!(!state.get_editing_layout());
        assert_eq!(state.get_page(), Page::Settings);
    }
    settings_control(&window, "Open diagnostics").invoke_accessible_default_action();
    assert_eq!(state.get_page(), Page::Diagnostics);
    actions.invoke_navigate(Page::Settings);
    ElementHandle::find_by_accessible_label(&window, "Diagnostics")
        .find(|item| item.accessible_role() == Some(AccessibleRole::Tab))
        .expect("Diagnostics in the sidebar")
        .invoke_accessible_default_action();
    assert_eq!(state.get_page(), Page::Diagnostics);
    assert_eq!(opener.opens(), 1);
    stop();
}

#[test]
fn settings_quit_and_both_project_links_remain_reachable_at_600_px() {
    element_platform();
    let window = element_window(|state| {
        state.set_page(Page::Settings);
        state.set_app_tray(true);
        state.set_app_tray_items_available(true);
        state.set_app_mode_view_applies(true);
        state.set_one_earbud_badge_applies(true);
    });
    let theme = window.global::<crate::Theme>();
    theme.set_content_scale(1.25);
    window
        .window()
        .set_size(slint::LogicalSize::new(800., 600.));
    for (locale, quit) in [
        ("en", "Quit OpenSCL4"),
        ("ru", "Выйти из OpenSCL4"),
        ("de", "OpenSCL4 beenden"),
    ] {
        slint::select_bundled_translation(locale).unwrap();
        theme.set_dark(locale == "ru");
        mock_elapsed_time(Duration::from_millis(32));
        for _ in 0..8 {
            window
                .window()
                .dispatch_event(slint::platform::WindowEvent::PointerScrolled {
                    position: slint::LogicalPosition::new(400., 300.),
                    delta_x: 0.,
                    delta_y: -360.,
                });
            mock_elapsed_time(Duration::from_millis(200));
        }
        for item in std::iter::once(settings_control(&window, quit)).chain(project_links(&window)) {
            let label = item.accessible_label().unwrap();
            let point = item.absolute_position();
            let size = item.size();
            assert!(
                point.x > 0. && point.x + size.width < 800.,
                "{locale} {label}: {point:?} {size:?}"
            );
            assert!(
                point.y > 0. && point.y + size.height < 600.,
                "{locale} {label}: {point:?} {size:?}"
            );
        }
    }
}

fn assert_window_redacted(window: &AppWindow) {
    let app = window.global::<AppState>();
    for text in [
        app.get_device_name(),
        app.get_device_code(),
        app.get_device_firmware(),
        app.get_failure_message().arg0,
        app.get_error_message().arg0,
        app.get_diagnostic_note(),
        app.get_diagnostic_saved_name(),
    ] {
        assert_markers_absent(text.as_str(), "window");
    }
    for card in app.get_devices().iter() {
        for text in [
            card.mac,
            card.name,
            card.code,
            card.firmware,
            card.unavailable_saved,
            card.unavailable_detected,
        ] {
            assert_markers_absent(text.as_str(), "device card");
        }
    }
    for panel in app.get_panels().iter() {
        for row in panel.rows.iter() {
            for text in [row.id, row.label, row.reason, row.text]
                .into_iter()
                .chain(row.options.iter())
            {
                assert_markers_absent(text.as_str(), "settings and remembered sources");
            }
        }
    }
}

#[test]
fn a_one_earbud_record_refuses_ldac_before_a_frame() {
    let window = seeded_headless_window();
    let opener = Arc::new(RecordingOpener::new());
    let ledger = opener.ledger();
    ledger.override_state_byte(1, 0);
    let events = start_for_test(&window, opener);
    wait_for_connected(&window, &events);
    assert!(window.global::<AppState>().get_one_earbud());
    let before = setting_row(&window, Page::Effects, "ldac").unwrap();
    assert!(!before.enabled);
    window
        .global::<Actions>()
        .invoke_set_toggle("ldac".into(), !before.checked);
    settle(&events);
    assert_eq!(
        before.checked,
        setting_row(&window, Page::Effects, "ldac").unwrap().checked
    );
    assert!(
        !ledger
            .frames()
            .iter()
            .any(|frame| frame.command == openscl4_models::LDAC_COMMAND)
    );
    stop();
}

#[test]
fn the_a3062_forget_action_tracks_a_source_across_reordering() {
    let window = seeded_headless_window();
    let opener = Arc::new(RecordingOpener::new());
    let ledger = opener.ledger();
    ledger.reorder_sources.store(true, SeqCst);
    let events = start_for_test(&window, opener.clone());
    wait_for_connected(&window, &events);
    let actions = window.global::<Actions>();
    actions.invoke_connect("2".into());
    wait_for_connected(&window, &events);
    assert_eq!(
        "A3062",
        window.global::<AppState>().get_device_code().as_str()
    );
    assert!(setting_row(&window, Page::Case, "caseLanguage").is_none());
    actions.invoke_set_option("caseLanguage".into(), 1);
    settle(&events);
    let press = setting_row(&window, Page::Controls, "doublePress").unwrap();
    let next = (press.index + 1).rem_euclid(press.options.row_count() as i32);
    actions.invoke_set_option(press.id, next);
    wait(&window, &events, "the A3062 button", |w| {
        setting_row(w, Page::Controls, "doublePress")
            .is_some_and(|row| row.index == next && row.enabled)
    });
    let ldac = setting_row(&window, Page::Effects, "ldac").unwrap();
    actions.invoke_set_toggle("ldac".into(), !ldac.checked);
    wait(&window, &events, "confirmed LDAC", |w| {
        setting_row(w, Page::Effects, "ldac").is_some_and(|row| row.checked != ldac.checked)
    });
    assert!(
        !ledger
            .frames()
            .iter()
            .any(|frame| frame.command == openscl4_models::CASE_LANGUAGE_COMMAND)
    );
    let handle = &opener.handles()[1];
    let ids = handle.dual_connections_peers().unwrap();
    let first = ids.iter().find(|peer| peer.connected).unwrap().id;
    let second = ids.iter().find(|peer| !peer.connected).unwrap().id;
    // The regular list offers Forget. Exercise Connect and Disconnect through
    // this same session while the virtual device reorders its replies.
    session_command(handle, SessionCommand::DisconnectPeer { id: first }).unwrap();
    session_command(handle, SessionCommand::ConnectPeer { id: first }).unwrap();
    for command in [
        openscl4_models::DUAL_CONNECTIONS_DISCONNECT_COMMAND,
        openscl4_models::DUAL_CONNECTIONS_CONNECT_COMMAND,
    ] {
        assert_eq!(
            [2, 0, 0, 0, 0, 1],
            ledger
                .frames()
                .into_iter()
                .find(|frame| frame.command == command)
                .unwrap()
                .body
                .as_slice()
        );
    }
    settle(&events);
    let sources = setting_row(&window, Page::Connections, "dualConnectionsDevices").unwrap();
    assert_eq!(2, sources.options.row_count());
    actions.invoke_remove_item("dualConnectionsDevices".into(), 1);
    wait(&window, &events, "the remembered source removed", |w| {
        setting_row(w, Page::Connections, "dualConnectionsDevices")
            .is_some_and(|row| row.options.row_count() == 1)
    });
    let peers = handle.dual_connections_peers().unwrap();
    assert_eq!(first, peers[0].id);
    assert_ne!(second, peers[0].id);
    stop();
}

#[test]
fn the_a3954_review_exports_sanitized_peer_frames_after_link_loss() {
    use crate::test_window::{captured_logs, log_text};
    let _logs = captured_logs();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("review.zip");
    let chosen = path.clone();
    let mut setup = test_setup();
    setup.diagnostics.chooser = Arc::new(move || Some(chosen.clone()));
    let window = seeded_headless_window();
    let opener = Arc::new(RecordingOpener::new());
    let ledger = opener.ledger();
    let saved =
        DeviceEntry::saved_a3954("A3954".into(), RedactedMac::from_octets(CONTROL_DEVICE_MAC));
    let events = start_for_test_with_catalog(
        &window,
        opener.clone(),
        Catalog::new(vec![saved], None),
        setup,
    );
    wait_for_connected(&window, &events);
    let actions = window.global::<Actions>();
    actions.invoke_connect("1".into());
    wait_for_connected(&window, &events);
    let handle = &opener.handles()[1];
    let app = window.global::<AppState>();
    let connected = |enabled| {
        actions.invoke_set_toggle("dualConnections".into(), enabled);
        wait(&window, &events, "the confirmed multipoint setting", |w| {
            setting_row(w, Page::Connections, "dualConnections")
                .is_some_and(|row| row.checked == enabled && row.enabled)
        });
    };
    connected(false);
    connected(true);
    wait(&window, &events, "the source list", |w| {
        setting_row(w, Page::Connections, "dualConnectionsDevices")
            .is_some_and(|row| row.options.row_count() == 4)
    });
    assert_window_redacted(&window);
    actions.invoke_navigate(Page::Diagnostics);
    let peers = handle.dual_connections_peers().unwrap();
    let id = peers.iter().find(|peer| peer.connected).unwrap().id;
    let other = peers.iter().find(|peer| !peer.connected).unwrap().id;
    let command = openscl4_models::DUAL_CONNECTIONS_CONNECT_COMMAND;
    assert!(matches!(
        session_command(handle, SessionCommand::ConnectPeer { id: other }),
        Err(CommandError::TooManyConnectedPeers)
    ));
    assert!(!ledger.frames().iter().any(|frame| frame.command == command));
    session_command(handle, SessionCommand::DisconnectPeer { id }).unwrap();
    session_command(handle, SessionCommand::ConnectPeer { id: other }).unwrap();
    session_command(handle, SessionCommand::ForgetPeer { id }).unwrap();
    actions.invoke_diagnostic_start();
    wait(&window, &events, "the completed review", |_| {
        app.get_diagnostic_step() == crate::DiagnosticStep::Review
    });
    assert!(app.get_diagnostic_report());
    assert!(app.get_diagnostic_frame_count() > 0);
    assert_window_redacted(&window);
    disconnect(&ledger);
    wait(&window, &events, "the dropped link", |_| {
        app.get_connection() == ConnectionView::Recovering
    });
    actions.invoke_diagnostic_save_zip();
    wait(&window, &events, "the review saved", |_| {
        !app.get_diagnostic_busy()
    });
    assert_eq!(crate::DiagnosticStep::Done, app.get_diagnostic_step());
    assert_eq!("review.zip", app.get_diagnostic_saved_name().as_str());
    let (names, contents) = archive_text(&path);
    let records: Vec<serde_json::Value> = archive_entry(&path, "frames.jsonl")
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let pages = records
        .iter()
        .filter(|frame| {
            frame["direction"] == "inbound" && frame["command"] == serde_json::json!([11, 1])
        })
        .collect::<Vec<_>>();
    assert!(pages.len() >= 2);
    for page in pages {
        assert_eq!("metadata_only", page["outcome"]);
        assert!(page.get("frame_hex").is_none());
    }
    for command in [
        command,
        openscl4_models::DUAL_CONNECTIONS_DISCONNECT_COMMAND,
        openscl4_models::DUAL_CONNECTIONS_FORGET_COMMAND,
    ] {
        let wire = ledger
            .frames()
            .into_iter()
            .find(|frame| frame.command == command)
            .unwrap();
        assert!(
            CONTROL_PEER_MACS
                .iter()
                .any(|address| wire.body.as_slice() == address)
        );
        let published = records
            .iter()
            .filter(|frame| {
                frame["direction"] == "outbound" && frame["command"] == serde_json::json!(command)
            })
            .collect::<Vec<_>>();
        assert_eq!(1, published.len());
        assert_eq!("sanitized", published[0]["outcome"]);
        let hex = published[0]["frame_hex"].as_str().unwrap();
        let data = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect::<Vec<_>>();
        assert_eq!([0; 6], recorded_frame(&data).unwrap().body.as_slice());
    }
    for name in names {
        assert_markers_absent(&name, "ZIP entry name");
    }
    assert_markers_absent(&contents, "ZIP contents");
    assert_window_redacted(&window);
    assert!(contents.contains("A3954"));
    stop();
    assert_markers_absent(&log_text(), "logs");
    assert!(handle.subscribe().borrow().connection.is_terminal());
    assert!(
        ledger
            .links
            .lock()
            .unwrap()
            .iter()
            .all(|link| link.is_closed())
    );
}

#[test]
fn a_delayed_save_cannot_publish_while_the_next_open_hangs_or_fails() {
    use crate::test_window::{captured_logs, log_text};

    struct OpenAttempts {
        ready: RecordingOpener,
        hanging: AtomicBool,
    }

    impl SessionOpener for OpenAttempts {
        fn open(&self, entry: &DeviceEntry) -> lifecycle::OpenFuture {
            match entry.id {
                1 => {
                    self.hanging.store(true, SeqCst);
                    Box::pin(std::future::pending())
                }
                2 => Box::pin(async { Err(OpenError::Transport(TransportError::Busy)) }),
                _ => self.ready.open(entry),
            }
        }
    }

    let _logs = captured_logs();
    let dir = tempfile::tempdir().unwrap();
    let chosen = dir.path().join("previous-review.zip");
    let (release, held) = std::sync::mpsc::channel::<()>();
    let held = Mutex::new(held);
    let mut setup = test_setup();
    setup.diagnostics.chooser = Arc::new(move || {
        held.lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(30))
            .unwrap();
        Some(chosen.clone())
    });
    let window = seeded_headless_window();
    let opener = Arc::new(OpenAttempts {
        ready: RecordingOpener::new(),
        hanging: AtomicBool::new(false),
    });
    let catalog = Catalog::new(
        vec![
            saved_entry(ModelDriver::A3062, "Unresponsive", 1),
            saved_entry(ModelDriver::A3062, "Busy", 2),
            DeviceEntry::saved_a3954("A3954".into(), RedactedMac::from_octets(CONTROL_DEVICE_MAC)),
        ],
        None,
    );
    let events = start_for_test_with_catalog(&window, opener.clone(), catalog, setup);
    wait_for_connected(&window, &events);
    let actions = window.global::<Actions>();
    let app = window.global::<AppState>();
    for (next, expected) in [
        ("1", ConnectionView::Connecting),
        ("2", ConnectionView::Failed),
    ] {
        actions.invoke_connect("3".into());
        wait_for_connected(&window, &events);
        actions.invoke_navigate(Page::Diagnostics);
        actions.invoke_diagnostic_start();
        wait(&window, &events, "the current review", |_| {
            app.get_diagnostic_step() == crate::DiagnosticStep::Review
        });
        actions.invoke_diagnostic_save_zip();
        assert!(app.get_diagnostic_busy());
        actions.invoke_connect(next.into());
        if expected == ConnectionView::Failed {
            assert_eq!(
                OpenError::Transport(TransportError::Busy),
                wait_for_open_failure(&events)
            );
        } else {
            wait_until("the hung attempt", || opener.hanging.load(SeqCst));
        }
        assert_eq!(expected, app.get_connection());
        release.send(()).unwrap();
        dispatch(wait_event(&events, "the stale save", |event| {
            matches!(event, Event::DiagnosticsSaved { .. })
        }));
        assert_eq!(expected, app.get_connection());
        assert_eq!(crate::DiagnosticStep::Device, app.get_diagnostic_step());
        assert_eq!(crate::DiagnosticFailure::None, app.get_diagnostic_failure());
        assert!(!app.get_diagnostic_busy());
        assert_eq!("", app.get_diagnostic_saved_name().as_str());
        assert_eq!(-1, app.get_diagnostic_saved_bytes());
        assert_window_redacted(&window);
    }
    stop();
    assert_eq!(3, opener.ready.opens());
    assert!(
        opener.ready.handles().iter().all(|handle| handle
            .subscribe()
            .borrow()
            .connection
            .is_terminal())
    );
    assert_markers_absent(&log_text(), "logs");
}

#[test]
fn a3954_serializes_settings_and_retains_confirmed_rows_on_a_dropped_write() {
    use openscl4_models::{BUTTON_RESET_COMMAND, CASE_FEATURES_COMMAND, LDAC_COMMAND};
    let opener = Arc::new(RecordingOpener::new());
    let window = seeded_headless_window();
    let events = start_for_test(&window, opener.clone());
    wait_for_connected(&window, &events);
    let ledger = opener.ledger();
    let actions = window.global::<Actions>();
    let setting = || {
        wait_event(&events, "setting completion", |event| {
            matches!(event, Event::SettingsFinished { .. })
        })
    };
    actions.invoke_set_toggle("ldac".into(), false);
    actions.invoke_set_toggle("atmospheric".into(), true);
    dispatch(setting());
    assert!(
        !ledger
            .frames()
            .iter()
            .any(|frame| frame.command == CASE_FEATURES_COMMAND)
    );
    assert_eq!(
        [0],
        ledger
            .frames()
            .into_iter()
            .find(|frame| frame.command == LDAC_COMMAND)
            .unwrap()
            .body
            .as_slice()
    );
    actions.invoke_set_toggle("atmospheric".into(), true);
    dispatch(setting());
    assert_eq!(
        [0, 1, 0, 1],
        ledger
            .frames()
            .into_iter()
            .find(|frame| frame.command == CASE_FEATURES_COMMAND)
            .unwrap()
            .body
            .as_slice()
    );
    let first = setting_row(&window, Page::Controls, "leftSinglePress").unwrap();
    let next = (first.index + 1).rem_euclid(first.options.row_count() as i32);
    actions.invoke_set_option(first.id, next);
    dispatch(setting());
    wait(&window, &events, "button configuration", |w| {
        setting_row(w, Page::Controls, "leftSinglePress").is_some_and(|row| row.index == next)
    });
    assert_eq!(1, ledger.button_frames().len());
    actions.invoke_press("resetButtonsToDefault".into());
    let reset = setting();
    let Event::SettingsFinished { report, .. } = &reset else {
        unreachable!()
    };
    let End::Outcome(result) = &report.end else {
        panic!("the button reset was rejected")
    };
    assert!(matches!(result.as_ref(), CommandOutcome::Accepted(_)));
    dispatch(reset);
    assert!(
        ledger
            .frames()
            .iter()
            .any(|frame| frame.command == BUTTON_RESET_COMMAND)
    );
    ledger.drop_after_next_mode_write.store(true, SeqCst);
    actions.invoke_set_scale(SCALE_NORMAL);
    wait(&window, &events, "loss before confirmation", |w| {
        w.global::<AppState>().get_connection() == ConnectionView::Recovering
    });
    let atmospheric = setting_row(&window, Page::Case, "atmospheric").unwrap();
    assert!(atmospheric.checked && !atmospheric.enabled);
    assert!(
        !setting_row(&window, Page::Case, "caseLanguage")
            .unwrap()
            .enabled
    );
    assert!(
        !setting_row(&window, Page::Controls, "leftSinglePress")
            .unwrap()
            .enabled
    );
    assert!(
        !setting_row(&window, Page::Connections, "dualConnections")
            .unwrap()
            .enabled
    );
    assert_eq!(11, window.global::<AppState>().get_scale_position());
    wait_for_connected(&window, &events);
    assert!(
        setting_row(&window, Page::Case, "atmospheric")
            .unwrap()
            .enabled
    );
    assert_eq!(1, ledger.mode_frames().len());
    assert_eq!(1, opener.opens());
    stop();
}
