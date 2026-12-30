// AppWindow comparisons of the unique stand scenarios (#563). These run the ordinary callbacks with
// the existing recording/virtual transport and production session, not the comparison window.

fn comparison_bands(window: &AppWindow) -> Vec<i32> {
    window
        .global::<AppState>()
        .get_eq_bands()
        .iter()
        .map(|band| band.value)
        .collect()
}

#[test]
fn comparison_quit_releases_hidden_session_without_restore() {
    let window = seeded_headless_window();
    let opener = Arc::new(VirtualTestOpener::new());
    let seams = TestSeams::default();
    let events = start_for_test_with(
        &window,
        opener.clone(),
        seams.setup(
            TrayBinding::presence(true, true, true),
            test_config(),
            test_library(),
            app_diagnostics::Setup {
                chooser: Arc::new(|| None),
            },
        ),
    );
    wait_for_connected(&window, &events);
    window.show().expect("the window is visible");
    with_backend(Backend::close_requested);
    assert!(!window.window().is_visible());
    assert_eq!(0, seams.end_requests());
    super::quit_from_tray();
    with_backend(|backend| {
        backend.on_event(Event::TrayStatus(crate::app::tray::TrayStatus {
            host: false,
            registered: false,
        }))
    });
    assert_eq!(1, seams.end_requests());
    assert_eq!(0, seams.presentations());
    assert_eq!(1, opener.opens());
    super::stop();
    assert!(
        opener.handles()[0]
            .subscribe()
            .borrow()
            .connection
            .is_terminal()
    );
}

#[test]
fn comparison_visible_window_is_not_presented_when_tray_host_is_lost() {
    let window = seeded_headless_window();
    let opener = Arc::new(VirtualTestOpener::new());
    let seams = TestSeams::default();
    let events = start_for_test_with(
        &window,
        opener.clone(),
        seams.setup(
            TrayBinding::presence(true, true, true),
            test_config(),
            test_library(),
            app_diagnostics::Setup {
                chooser: Arc::new(|| None),
            },
        ),
    );
    wait_for_connected(&window, &events);
    window.show().expect("the window is visible");
    with_backend(|backend| {
        backend.on_event(Event::TrayStatus(crate::app::tray::TrayStatus {
            host: false,
            registered: false,
        }))
    });
    assert_eq!(0, seams.presentations(), "a visible window is not raised");
    assert!(window.window().is_visible());
    assert_eq!(1, opener.opens());
    with_backend(Backend::close_requested);
    assert_eq!(1, seams.end_requests());
    super::stop();
    assert!(
        opener.handles()[0]
            .subscribe()
            .borrow()
            .connection
            .is_terminal()
    );
}

#[test]
fn comparison_discovery_timeout_leaves_profile_and_allows_next_open() {
    let window = seeded_headless_window();
    let opener = Arc::new(VirtualTestOpener::new());
    let mut setup = test_setup();
    setup.open_timeout = Duration::from_millis(100);
    let events = start_for_test_with(&window, opener.clone(), setup);
    wait_for_connected(&window, &events);
    let release = opener.hold_next_open();
    window.global::<Actions>().invoke_connect("2".into());
    assert_eq!(OpenError::Timeout, wait_for_open_failure(&events));
    assert_eq!(
        ConnectionView::Failed,
        window.global::<AppState>().get_connection()
    );
    assert!(active_is(Some(2)));
    assert_eq!(1, opener.handles().len());
    assert!(
        release.send(()).is_err(),
        "timed-out discovery was cancelled"
    );
    window.global::<Actions>().invoke_connect("2".into());
    wait(&window, &events, "the retried saved record", |window| {
        let app = window.global::<AppState>();
        app.get_connection() == ConnectionView::Connected
            && app.get_device_code().as_str() == "A3062"
    });
    assert_eq!(3, opener.opens());
    assert!(
        opener.handles()[0]
            .subscribe()
            .borrow()
            .connection
            .is_terminal()
    );
    super::stop();
}

#[test]
fn comparison_switch_during_open_forbids_command_and_abandons_attempt() {
    let window = seeded_headless_window();
    let opener = Arc::new(RecordingOpener::new());
    let ledger = opener.ledger();
    let events = start_for_test(&window, opener.clone());
    wait_for_connected(&window, &events);
    let original = opener.handles()[0].clone();
    let modes = ledger.mode_frames().len();
    let release = opener.hold_next_open();
    let actions = window.global::<Actions>();
    actions.invoke_connect("2".into());
    actions.invoke_set_scale(6);
    assert_eq!(
        ConnectionView::Connecting,
        window.global::<AppState>().get_connection()
    );
    wait_until("held discovery reached the opener", || opener.opens() == 2);
    // Select another card while discovery is still hung; the old future is dropped rather than awaited.
    actions.invoke_connect("3".into());
    wait(&window, &events, "the replacement A3949", |window| {
        let app = window.global::<AppState>();
        app.get_connection() == ConnectionView::Connected
            && app.get_device_code().as_str() == "A3949"
    });
    assert!(release.send(()).is_err());
    assert!(original.subscribe().borrow().connection.is_terminal());
    assert_eq!(
        2,
        opener.handles().len(),
        "the hung discovery created no session"
    );
    assert!(active_is(Some(3)));
    assert_eq!(
        modes,
        ledger.mode_frames().len(),
        "no changing frame of the replaced session"
    );
    super::stop();
}

#[test]
fn comparison_a3949_read_only_curve_sends_no_custom_write() {
    let window = seeded_headless_window();
    let opener = Arc::new(RecordingOpener::new());
    let ledger = opener.ledger();
    let events = start_for_test(&window, opener.clone());
    wait_for_connected(&window, &events);
    window.global::<Actions>().invoke_connect("3".into());
    wait(&window, &events, "A3949", |window| {
        let app = window.global::<AppState>();
        app.get_connection() == ConnectionView::Connected
            && app.get_device_code().as_str() == "A3949"
    });
    let before = comparison_bands(&window);
    assert!(window.global::<AppState>().get_eq_read_only());
    let write_count = || {
        ledger
            .frames()
            .iter()
            .filter(|frame| frame.command == openscl4_models::A3949_EQUALIZER_COMMAND)
            .count()
    };
    let writes = write_count();
    window.global::<Actions>().invoke_eq_preview(0, 60);
    // The disabled slider is not present in the ordinary window; the direct callback exercises the guard.
    assert!(!window.global::<AppState>().get_eq_pending());
    let handle = opener.handles().pop().expect("the A3949 session");
    assert!(
        handle
            .set_eq_live(crate::equalizer::custom_curve(&[60; 10]))
            .is_err()
    );
    settle(&events);
    assert_eq!(writes, write_count());
    assert_eq!(before, comparison_bands(&window));
    super::stop();
}

#[test]
fn comparison_a3909_ack_keeps_confirmed_curve() {
    let window = seeded_headless_window();
    let opener = Arc::new(RecordingOpener::new());
    let ledger = opener.ledger();
    let catalog = Catalog::new(
        vec![saved_entry(ModelDriver::A3909, "A3909 · saved", 6)],
        None,
    );
    let events = start_for_test_with_catalog(&window, opener.clone(), catalog, test_setup());
    wait_for_connected(&window, &events);
    window.global::<Actions>().invoke_connect("1".into());
    wait(&window, &events, "A3909", |window| {
        let app = window.global::<AppState>();
        app.get_connection() == ConnectionView::Connected
            && app.get_device_code().as_str() == "A3909"
    });
    let confirmed = comparison_bands(&window);
    assert!(!confirmed.is_empty());
    let gain = if confirmed[0] == 60 { -60 } else { 60 };
    let write_count = || {
        ledger
            .frames()
            .iter()
            .filter(|frame| frame.command == openscl4_models::A3909_EQUALIZER_COMMAND)
            .count()
    };
    let ack_count = || {
        ledger
            .received
            .lock()
            .expect("the reply record")
            .iter()
            .filter(|frame| frame.command == openscl4_models::A3909_EQUALIZER_COMMAND)
            .count()
    };
    let before = write_count();
    let acknowledgments = ack_count();
    window.global::<Actions>().invoke_eq_preview(0, gain);
    assert!(window.global::<AppState>().get_eq_pending());
    assert_eq!(confirmed, comparison_bands(&window));
    wait_until("the live curve and its ACK", || {
        write_count() > before && ack_count() > acknowledgments
    });
    // The minimal software platform has no event-loop proxy. Feed the timer's actual settlement state back
    // through the normal EqBinding publication, rather than fabricating a confirmation or a timeout result.
    wait_until("the pending ACK-only curve settles", || {
        with_backend(|backend| backend.eq.retranslate(&window, Numbers::default()));
        !window.global::<AppState>().get_eq_pending()
    });
    assert_eq!(
        crate::EqOutcome::Unconfirmed,
        window.global::<AppState>().get_eq_outcome()
    );
    assert_eq!(confirmed, comparison_bands(&window));
    assert_eq!(2, opener.opens());
    super::stop();
}

#[test]
fn comparison_preset_orders_live_equalizer_writes() {
    let directory = tempfile::tempdir().expect("configuration directory");
    let library = preset_library(directory.path(), true);
    let (_directory, window, events, opener, ledger) = recording_tray_window(library);
    let actions = window.global::<Actions>();
    let initial = comparison_bands(&window);
    let first = if i32::from(PRESET_GAINS[0]) == 60 {
        -60
    } else {
        60
    };
    let third = if i32::from(PRESET_GAINS[2]) == -30 {
        30
    } else {
        -30
    };
    assert_ne!(
        initial[3],
        i32::from(PRESET_GAINS[3]),
        "fixture has a distinct untouched band"
    );
    let modes = ledger.mode_frames().len();
    let writes = ledger.equalizer_frames();
    let release = ledger.hold_next_mode_reply();
    actions.invoke_apply_preset(PRESET.into());
    wait_until("the preset mode write is held", || {
        ledger.mode_frames().len() > modes
    });
    actions.invoke_eq_preview(0, first);
    actions.invoke_eq_preview(2, third);
    assert!(window.global::<AppState>().get_eq_pending());
    assert_eq!(
        initial,
        comparison_bands(&window),
        "requested bands stay separate"
    );
    assert_eq!(
        writes,
        ledger.equalizer_frames(),
        "slider cannot overtake the held preset"
    );
    release.send(()).expect("release the preset mode reply");
    wait(
        &window,
        &events,
        "the preset and deferred curve",
        |window| {
            let gains = comparison_bands(window);
            gains[0] == first && gains[2] == third && !window.global::<AppState>().get_eq_pending()
        },
    );
    let mut expected = PRESET_GAINS
        .iter()
        .map(|gain| i32::from(*gain))
        .collect::<Vec<_>>();
    expected[0] = first;
    expected[2] = third;
    assert_eq!(
        expected,
        comparison_bands(&window),
        "the slider keeps every untouched preset band"
    );
    assert_eq!(
        writes + 2,
        ledger.equalizer_frames(),
        "preset then one coalesced live curve"
    );
    assert_eq!(1, opener.opens());
    super::stop();
}

#[test]
fn comparison_stale_equalizer_generation_sends_no_write() {
    let window = seeded_headless_window();
    let opener = Arc::new(RecordingOpener::new());
    let ledger = opener.ledger();
    let events = start_for_test(&window, opener.clone());
    wait_for_connected(&window, &events);
    let handle = opener.handles()[0].clone();
    let generation = handle.subscribe().borrow().generation;
    ledger.links.lock().expect("recording links")[0].send_replace(true);
    wait_until(
        "session ready on a new generation without applying window events",
        || {
            let receiver = handle.subscribe();
            let view = receiver.borrow();
            view.generation != generation && matches!(view.connection, ConnectionState::Ready(_))
        },
    );
    let before = ledger.equalizer_frames();
    window.global::<Actions>().invoke_eq_preview(0, 60);
    assert!(!window.global::<AppState>().get_eq_pending());
    assert_eq!(before, ledger.equalizer_frames());
    wait(&window, &events, "window has the new generation", |_| {
        tray_generation() != generation
            && tray_panel_view().connection == TrayPanelConnection::Ready
    });
    let gain = if comparison_bands(&window)[0] == -60 {
        60
    } else {
        -60
    };
    window.global::<Actions>().invoke_eq_preview(0, gain);
    wait(
        &window,
        &events,
        "the current generation writes",
        |window| {
            comparison_bands(window)[0] == gain && !window.global::<AppState>().get_eq_pending()
        },
    );
    assert_eq!(before + 1, ledger.equalizer_frames());
    assert_eq!(
        1,
        opener.opens(),
        "transport reconnect belongs to the existing session"
    );
    super::stop();
}

#[test]
fn comparison_deferred_band_is_dropped_on_generation_change() {
    let directory = tempfile::tempdir().expect("configuration directory");
    let library = preset_library(directory.path(), true);
    let (_directory, window, events, opener, ledger) = recording_tray_window(library);
    let actions = window.global::<Actions>();
    let initial = comparison_bands(&window);
    let gain = if initial[0] == 60 { -60 } else { 60 };
    let generation = tray_generation();
    let release = ledger.hold_next_mode_reply();
    actions.invoke_apply_preset(PRESET.into());
    wait_until("the preset started", || !ledger.mode_frames().is_empty());
    actions.invoke_eq_preview(0, gain);
    assert!(window.global::<AppState>().get_eq_pending());
    // The device response is still held; drop the transport and then let the blocked receive finish.
    ledger.links.lock().expect("recording links")[0].send_replace(true);
    release.send(()).expect("release the held reply");
    wait(&window, &events, "the fresh connection", |_| {
        tray_generation() != generation
            && tray_panel_view().connection == TrayPanelConnection::Ready
    });
    settle(&events);
    assert!(!window.global::<AppState>().get_eq_pending());
    assert_eq!(initial, comparison_bands(&window));
    let writes = ledger.equalizer_frames();
    assert_eq!(
        0, writes,
        "the held curve and waiting band never write into the new generation"
    );
    let fresh_gain = if initial[0] == -60 { 60 } else { -60 };
    actions.invoke_eq_preview(0, fresh_gain);
    wait(
        &window,
        &events,
        "fresh live position confirmed",
        |window| {
            comparison_bands(window)[0] == fresh_gain
                && !window.global::<AppState>().get_eq_pending()
        },
    );
    assert_eq!(writes + 1, ledger.equalizer_frames());
    assert_eq!(1, opener.opens());
    super::stop();
}

/// The ordinary window does not expose the stand's typed migration code; it disables the unavailable
/// library, while the production import path owns the typed failure. Open a second actual window also.
#[test]
fn comparison_incomplete_import_recovers_on_a_later_window() {
    use crate::pilot::migration::{DATABASE_FILE, MARKER_FILE, fixture::legacy_database};
    let directory = tempfile::tempdir().expect("configuration directory");
    drop(legacy_database(&directory.path().join(DATABASE_FILE)));
    let source = std::fs::read(directory.path().join(DATABASE_FILE)).expect("legacy source");
    let library = crate::pilot::open_library_with(directory.path(), |path| {
        crate::pilot::migration::run_with(path, |_| Err(std::io::Error::other("marker blocked")))
    });
    assert_eq!(
        "ProfileMigration(Incomplete)",
        library.error.as_ref().expect("typed import refusal").code()
    );
    let window = seeded_headless_window();
    let opener = Arc::new(VirtualTestOpener::new());
    let events = start_for_test_with(
        &window,
        opener,
        TestSeams::default().setup(
            TrayBinding::presence(false, false, true),
            test_config(),
            library,
            app_diagnostics::Setup {
                chooser: Arc::new(|| None),
            },
        ),
    );
    assert!(!window.global::<AppState>().get_has_saved_profiles());
    wait_for_connected(&window, &events);
    assert!(!window.global::<AppState>().get_has_saved_profiles());
    assert_eq!(
        0,
        window.global::<AppState>().get_preset_cards().row_count()
    );
    super::stop();
    drop(window);
    let library = crate::pilot::open_library(directory.path());
    assert!(library.error.is_none());
    assert!(directory.path().join(MARKER_FILE).exists());
    let window = AppWindow::new().expect("the next release window opens");
    seed_state(&window, EarbudsColor::Silver);
    let events = start_for_test_with(
        &window,
        Arc::new(VirtualTestOpener::new()),
        TestSeams::default().setup(
            TrayBinding::presence(false, false, true),
            test_config(),
            library,
            app_diagnostics::Setup {
                chooser: Arc::new(|| None),
            },
        ),
    );
    wait_for_connected(&window, &events);
    assert!(window.global::<AppState>().get_has_saved_profiles());
    assert_eq!(vec![PROFILE.to_owned()], saved_profile_names(&window));
    assert!(preset_marks(&window).iter().any(|(name, _)| name == PRESET));
    assert_eq!(
        source,
        std::fs::read(directory.path().join(DATABASE_FILE)).expect("legacy source unchanged")
    );
    super::stop();
}

#[test]
fn comparison_failed_import_is_visible_before_connection() {
    let directory = tempfile::tempdir().expect("configuration directory");
    let database = directory
        .path()
        .join(crate::pilot::migration::DATABASE_FILE);
    std::fs::write(&database, b"not a SQLite database").expect("invalid source fixture");
    let library = crate::pilot::open_library(directory.path());
    assert_eq!(
        "ProfileMigration(Sqlite)",
        library.error.as_ref().expect("typed import refusal").code()
    );
    let window = seeded_headless_window();
    let events = start_for_test_with(
        &window,
        Arc::new(VirtualTestOpener::new()),
        TestSeams::default().setup(
            TrayBinding::presence(false, false, true),
            test_config(),
            library,
            app_diagnostics::Setup {
                chooser: Arc::new(|| None),
            },
        ),
    );
    assert!(!window.global::<AppState>().get_has_saved_profiles());
    wait_for_connected(&window, &events);
    assert!(!window.global::<AppState>().get_has_saved_profiles());
    assert_eq!(
        0,
        window.global::<AppState>().get_preset_cards().row_count()
    );
    assert!(!crate::pilot::migration::destination(directory.path()).exists());
    assert_eq!(
        b"not a SQLite database",
        std::fs::read(&database)
            .expect("invalid source unchanged")
            .as_slice()
    );
    super::stop();
}

#[test]
fn comparison_switch_during_recovery_releases_old_session() {
    let window = seeded_headless_window();
    let opener = Arc::new(RecordingOpener::new());
    let ledger = opener.ledger();
    let events = start_for_test(&window, opener.clone());
    wait_for_connected(&window, &events);
    let handle = opener.handles()[0].clone();
    let original = comparison_bands(&window);
    ledger.drop_after_next_mode_write.store(true, SeqCst);
    let actions = window.global::<Actions>();
    actions.invoke_set_scale(6);
    wait(&window, &events, "the recovering connection", |window| {
        window.global::<AppState>().get_connection() == ConnectionView::Recovering
    });
    assert_eq!(original, comparison_bands(&window));
    let writes = ledger.equalizer_frames();
    actions.invoke_eq_preview(0, 60);
    assert!(!window.global::<AppState>().get_eq_pending());
    actions.invoke_connect("2".into());
    wait(&window, &events, "the replacement saved record", |window| {
        let app = window.global::<AppState>();
        app.get_connection() == ConnectionView::Connected
            && app.get_device_code().as_str() == "A3062"
    });
    assert!(handle.subscribe().borrow().connection.is_terminal());
    assert_eq!(2, opener.opens());
    assert_eq!(writes, ledger.equalizer_frames());
    assert_eq!(
        "",
        window.global::<AppState>().get_error_message().key.as_str()
    );
    super::stop();
}

#[test]
fn comparison_one_earbud_a3954_refuses_an_ldac_frame() {
    let window = seeded_headless_window();
    let opener = Arc::new(RecordingOpener::new());
    let ledger = opener.ledger();
    ledger.override_state_byte(openscl4_models::A3954_TWS_CONNECTED, 0);
    let events = start_for_test(&window, opener.clone());
    wait_for_connected(&window, &events);
    assert!(window.global::<AppState>().get_one_earbud());
    let before = setting_row(&window, Page::Effects, "ldac").expect("LDAC row remains visible");
    assert!(!before.enabled);
    let count = || {
        ledger
            .frames()
            .iter()
            .filter(|frame| frame.command == openscl4_models::LDAC_COMMAND)
            .count()
    };
    let writes = count();
    window
        .global::<Actions>()
        .invoke_set_toggle("ldac".into(), !before.checked);
    let handle = opener.handles()[0].clone();
    assert_eq!(
        Some(openscl4_session::DispatchError::LdacUnavailable),
        handle
            .dispatch(SessionCommand::SetLdac(!before.checked))
            .err()
    );
    settle(&events);
    assert_eq!(writes, count());
    assert_eq!(
        before.checked,
        setting_row(&window, Page::Effects, "ldac")
            .expect("confirmed LDAC")
            .checked
    );
    super::stop();
}

/// The two independently failing boundaries: platform resolution and the session's own transport connect.
struct ComparisonFailingOpener {
    inner: VirtualTestOpener,
    failure: AtomicUsize,
}

struct ComparisonConnectFailure;
#[async_trait]
impl TransportProvider for ComparisonConnectFailure {
    async fn connect(&self, _: &ConnectTarget) -> Result<Box<dyn TransportLink>, TransportError> {
        Err(TransportError::DeviceNotFound)
    }
}

impl SessionOpener for ComparisonFailingOpener {
    fn open(&self, entry: &DeviceEntry) -> lifecycle::OpenFuture {
        match self.failure.swap(0, SeqCst) {
            1 => Box::pin(async { Err(OpenError::Transport(TransportError::DeviceNotFound)) }),
            2 => Box::pin(async {
                Ok(SessionRunner::start_with_policy(
                    ComparisonConnectFailure,
                    probe_target(),
                    ReconnectPolicy::External,
                ))
            }),
            _ => self.inner.open(entry),
        }
    }
}

#[test]
fn comparison_platform_and_session_open_failure_keep_selected_record() {
    let window = seeded_headless_window();
    let opener = Arc::new(ComparisonFailingOpener {
        inner: VirtualTestOpener::new(),
        failure: AtomicUsize::new(0),
    });
    let events = start_for_test(&window, opener.clone());
    wait_for_connected(&window, &events);
    let actions = window.global::<Actions>();
    opener.failure.store(1, SeqCst);
    actions.invoke_connect("2".into());
    assert_eq!(
        OpenError::Transport(TransportError::DeviceNotFound),
        wait_for_open_failure(&events)
    );
    assert!(active_is(Some(2)));
    assert_eq!(
        ConnectionView::Failed,
        window.global::<AppState>().get_connection()
    );
    assert!(
        opener.inner.handles()[0]
            .subscribe()
            .borrow()
            .connection
            .is_terminal()
    );
    opener.failure.store(2, SeqCst);
    actions.invoke_connect("2".into());
    wait(
        &window,
        &events,
        "the selected transport failed",
        |window| window.global::<AppState>().get_connection() == ConnectionView::Failed,
    );
    assert!(active_is(Some(2)));
    assert!(
        !window
            .global::<AppState>()
            .get_failure_message()
            .key
            .is_empty()
    );
    actions.invoke_connect("2".into());
    wait(
        &window,
        &events,
        "the same selected record recovered",
        |window| {
            let app = window.global::<AppState>();
            app.get_connection() == ConnectionView::Connected
                && app.get_device_code().as_str() == "A3062"
        },
    );
    assert_eq!(2, opener.inner.handles().len());
    super::stop();
}
