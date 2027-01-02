use super::*;

#[test]
fn replacing_a_hung_open_cancels_discovery_and_rejects_the_old_snapshot() {
    let window = seeded_headless_window();
    let opener = Arc::new(VirtualTestOpener::new());
    let events = start_for_test(&window, opener.clone());
    wait_for_connected(&window, &events);
    let old = opener.handles()[0].clone();
    let late = Event::ViewChanged {
        epoch: current_epoch(),
        view: old.subscribe().borrow().clone(),
    };
    let actions = window.global::<Actions>();
    let gate = opener.hold_next_open();
    actions.invoke_connect("2".into());
    wait_until("discovery for the second model", || opener.opens() == 2);
    assert!(old.subscribe().borrow().connection.is_terminal());
    actions.invoke_set_scale(5);
    actions.invoke_set_live_equalizer(1, 30);
    dispatch(late);
    let state = window.global::<AppState>();
    assert_eq!(ConnectionView::Connecting, state.get_connection());
    assert!(active_is(Some(2)));
    assert!(state.get_device_code().is_empty());
    assert!(bands(&window).is_empty());
    actions.invoke_connect("3".into());
    wait_for_connected(&window, &events);
    assert!(gate.is_closed(), "the abandoned future was dropped");
    assert_eq!(3, opener.opens());
    assert_eq!(2, opener.handles().len());
    assert!(active_is(Some(3)));
    assert_eq!("A3949", state.get_device_code().as_str());
    assert!(!state.get_eq_pending());
    let next = opener.hold_next_open();
    actions.invoke_connect("1".into());
    wait_until("the last attempt started", || opener.opens() == 4);
    stop();
    assert!(next.is_closed(), "shutdown cancels discovery");
}

#[test]
fn discovery_timeout_keeps_the_saved_card_and_allows_a_retry() {
    let window = seeded_headless_window();
    let opener = Arc::new(VirtualTestOpener::new());
    let mut setup = test_setup();
    setup.open_timeout = Duration::from_secs(3);
    let events = start_for_test_with(&window, opener.clone(), setup);
    wait_for_connected(&window, &events);
    let gate = opener.hold_next_open();
    let actions = window.global::<Actions>();
    actions.invoke_connect("2".into());
    assert_eq!(OpenError::Timeout, wait_for_open_failure(&events));
    let state = window.global::<AppState>();
    assert_eq!(ConnectionView::Failed, state.get_connection());
    assert!(!state.get_failure_message().key.is_empty());
    assert!(active_is(Some(2)));
    assert!(gate.is_closed());
    assert_eq!(1, opener.handles().len());
    actions.invoke_connect("2".into());
    wait_for_connected(&window, &events);
    assert_eq!("A3062", state.get_device_code().as_str());
    assert_eq!(3, opener.opens());
    stop();
}

#[test]
fn host_loss_only_restores_a_tray_hidden_window_and_quit_releases_its_link() {
    use crate::app::tray::TrayStatus;
    let window = seeded_headless_window();
    let opener = Arc::new(RecordingOpener::new());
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
    let ledger = opener.ledger();
    let status = |available| {
        dispatch(Event::TrayStatus(TrayStatus {
            host: available,
            registered: available,
        }));
    };
    // A normal or manually minimized window was never hidden by the tray.
    for minimized in [false, true] {
        window.window().set_minimized(minimized);
        status(false);
        assert_eq!(0, seams.presentations());
        status(true);
    }
    with_backend(Backend::close_requested);
    assert!(backend_value(|backend| backend.tray.hidden_to_tray));
    assert_eq!(0, seams.end_requests());
    assert!(choose_tray_mode("Normal"));
    wait(&window, &events, "confirmed mode while hidden", |w| {
        w.global::<AppState>().get_scale_position() == SCALE_NORMAL
    });
    show_from_elsewhere();
    assert!(!backend_value(|backend| backend.tray.hidden_to_tray));
    assert_eq!(1, seams.presentations());
    assert_eq!(
        SCALE_NORMAL,
        window.global::<AppState>().get_scale_position()
    );
    with_backend(Backend::close_requested);
    quit_from_tray();
    assert_eq!(1, seams.end_requests());
    stop();
    assert_eq!(1, opener.opens());
    assert_eq!(1, ledger.links_opened());
    assert!(
        opener.handles()[0]
            .subscribe()
            .borrow()
            .connection
            .is_terminal()
    );
    assert!(
        ledger.links.lock().unwrap()[0].is_closed(),
        "the transport receiver was dropped"
    );
}

#[test]
fn a_recovering_link_refuses_writes_and_switching_cards_closes_it() {
    let window = seeded_headless_window();
    let opener = Arc::new(RecordingOpener::new());
    let events = start_for_test(&window, opener.clone());
    wait_for_connected(&window, &events);
    let ledger = opener.ledger();
    let original = bands(&window);
    let ldac = setting_row(&window, Page::Effects, "ldac").unwrap();
    disconnect(&ledger);
    wait(&window, &events, "the lost link", |w| {
        w.global::<AppState>().get_connection() == ConnectionView::Recovering
    });
    assert_eq!(original, bands(&window));
    let row = setting_row(&window, Page::Effects, "ldac").unwrap();
    assert_eq!(ldac.checked, row.checked);
    assert!(!row.enabled);
    let actions = window.global::<Actions>();
    actions.invoke_set_live_equalizer(0, -60);
    actions.invoke_set_toggle("ldac".into(), !ldac.checked);
    assert!(!window.global::<AppState>().get_eq_pending());
    actions.invoke_connect("2".into());
    wait_for_connected(&window, &events);
    assert_eq!(
        "A3062",
        window.global::<AppState>().get_device_code().as_str()
    );
    assert_eq!(0, ledger.equalizer_frames());
    assert!(
        !ledger
            .frames()
            .iter()
            .any(|frame| frame.command == openscl4_models::LDAC_COMMAND)
    );
    assert!(
        opener.handles()[0]
            .subscribe()
            .borrow()
            .connection
            .is_terminal()
    );
    assert!(ledger.links.lock().unwrap()[0].is_closed());
    stop();
}

#[test]
fn a_transport_failure_keeps_the_selected_model_until_retry() {
    struct Faults(AtomicUsize);
    impl SessionOpener for Faults {
        fn open(&self, entry: &DeviceEntry) -> lifecycle::OpenFuture {
            let model = entry.model;
            let attempt = self.0.fetch_add(1, SeqCst);
            Box::pin(async move {
                match attempt {
                    1 => Err(OpenError::Transport(TransportError::DeviceNotFound)),
                    2 => Err(OpenError::Timeout),
                    _ => lifecycle::start_virtual_session(model),
                }
            })
        }
    }
    let window = seeded_headless_window();
    let events = start_for_test(&window, Arc::new(Faults(AtomicUsize::new(0))));
    wait_for_connected(&window, &events);
    let actions = window.global::<Actions>();
    let app = window.global::<AppState>();
    let case = app.get_case_readings();
    assert!(!case.battery.text.is_empty());
    assert!(!case.firmware.text.is_empty());
    assert!(!case.pressure.text.is_empty());
    for expected in [FailureKind::NotFound, FailureKind::TimedOut] {
        actions.invoke_connect("2".into());
        let error = wait_for_open_failure(&events);
        assert!(active_is(Some(2)));
        assert_eq!(ConnectionView::Failed, app.get_connection());
        assert_eq!(expected, failure_kind_for_open(error));
        assert_eq!(
            failure_message(expected, false).key,
            app.get_failure_message().key
        );
        assert!(app.get_device_code().is_empty());
        let case = app.get_case_readings();
        assert!(case.battery.text.is_empty());
        assert!(case.firmware.text.is_empty());
        assert!(case.pressure.text.is_empty());
        assert!(bands(&window).is_empty());
    }
    actions.invoke_connect("2".into());
    wait_for_connected(&window, &events);
    assert_eq!("A3062", app.get_device_code().as_str());
    stop();
}

#[test]
fn a_reconnected_session_rejects_an_old_slider_and_ignores_a_late_mode() {
    let window = seeded_headless_window();
    let opener = Arc::new(RecordingOpener::new());
    let events = start_for_test(&window, opener.clone());
    wait_for_connected(&window, &events);
    let handle = &opener.handles()[0];
    let actions = window.global::<Actions>();
    let generation = tray_generation();
    let ledger = opener.ledger();
    actions.invoke_set_scale(SCALE_NORMAL);
    let late = wait_event(&events, "mode result", |event| {
        matches!(event, Event::ModeFinished { .. })
    });
    assert_eq!(
        Some(SoundMode::Normal),
        handle
            .subscribe()
            .borrow()
            .last_confirmed
            .unwrap()
            .sound_mode
    );
    disconnect(&ledger);
    // Keep the window one generation behind the session.
    wait_until("the next ready session snapshot", || {
        let view = handle.subscribe().borrow().clone();
        view.generation > generation && matches!(view.connection, ConnectionState::Ready(_))
    });
    let app = window.global::<AppState>();
    actions.invoke_set_live_equalizer(0, 60);
    assert_eq!(generation, tray_generation());
    assert!(!app.get_eq_pending());
    assert!(!app.get_error_message().key.is_empty());
    assert_eq!(0, ledger.equalizer_frames());
    wait(&window, &events, "the new generation on screen", |_| {
        tray_generation() > generation && app.get_connection() == ConnectionView::Connected
    });
    dispatch(late);
    assert_eq!(11, app.get_scale_position());
    actions.invoke_set_live_equalizer(0, -60);
    wait(&window, &events, "the new action confirmed", |w| {
        bands(w)[0] == -60 && !app.get_eq_pending()
    });
    assert_eq!(1, ledger.equalizer_frames());
    stop();
}

#[test]
fn a_tray_reconnect_releases_the_previous_link_before_opening_another() {
    struct Serialized(RecordingOpener);
    impl SessionOpener for Serialized {
        fn open(&self, entry: &DeviceEntry) -> lifecycle::OpenFuture {
            if self
                .0
                .ledger()
                .links
                .lock()
                .unwrap()
                .iter()
                .any(|link| !link.is_closed())
            {
                return Box::pin(async { Err(OpenError::Transport(TransportError::Io)) });
            }
            self.0.open(entry)
        }
    }
    let opener = Arc::new(Serialized(RecordingOpener::new()));
    let window = seeded_headless_window();
    let events = start_for_test(&window, opener.clone());
    wait_for_connected(&window, &events);
    let actions = window.global::<Actions>();
    let ledger = opener.0.ledger();
    actions.invoke_connect("1".into());
    actions.invoke_set_scale(SCALE_NORMAL);
    wait_for_connected(&window, &events);
    assert!(active_is(Some(1)));
    assert_eq!(0, ledger.mode_frames().len());
    actions.invoke_connect("1".into());
    assert_eq!(2, opener.0.opens(), "the live card has Open only");
    actions.invoke_disconnect();
    assert!(tray_panel_view().accepts(&TrayPanelAction::Connect));
    reconnect_from_tray();
    wait_for_connected(&window, &events);
    assert!(active_is(Some(1)));
    assert_eq!(3, opener.0.opens());
    stop();
    assert!(
        ledger
            .links
            .lock()
            .unwrap()
            .iter()
            .all(|link| link.is_closed())
    );
}
