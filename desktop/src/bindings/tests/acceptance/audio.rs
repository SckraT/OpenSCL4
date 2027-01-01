use super::*;

#[test]
fn a_factory_preset_supersedes_earlier_edits_while_the_library_is_still_waiting() {
    let opener = Arc::new(RecordingOpener::new());
    let ledger = opener.ledger();
    let (_directory, window, events) = migrated_window_with(silent_transfer(), opener);
    let actions = window.global::<Actions>();
    let app = window.global::<AppState>();
    let release = ledger.hold_next_mode_reply();
    actions.invoke_apply_stored_quick_preset(PRESET.into());
    wait_until("the first field awaiting its reply", || {
        ledger.mode_frames().len() == 1
    });
    actions.invoke_set_live_equalizer(0, -60);
    assert!(app.get_eq_pending());
    actions.invoke_apply_factory_equalizer_preset("Piano".into());
    assert!(!app.get_eq_pending());
    release.send(()).unwrap();
    dispatch(audio_result(&events));
    wait(&window, &events, "confirmed factory curve", |_| {
        app.get_eq_preset().as_str() == "Piano"
    });
    settle(&events);
    assert_eq!(2, ledger.equalizer_frames());
    assert_eq!("Piano", app.get_eq_preset().as_str());
    assert!(!app.get_eq_pending());
    stop();
}

#[test]
fn only_the_factory_completion_releases_the_next_band_edit() {
    let opener = Arc::new(RecordingOpener::new());
    let ledger = opener.ledger();
    let (_directory, window, events) = migrated_window_with(silent_transfer(), opener);
    let actions = window.global::<Actions>();
    let app = window.global::<AppState>();
    let release = ledger.hold_next_mode_reply();
    actions.invoke_apply_stored_quick_preset(PRESET.into());
    wait_until("the first field awaiting its reply", || {
        ledger.mode_frames().len() == 1
    });
    actions.invoke_set_live_equalizer(0, -60);
    actions.invoke_apply_factory_equalizer_preset("Piano".into());
    actions.invoke_set_live_equalizer(1, 45);
    release.send(()).unwrap();

    // Both operations have finished on the device. Deliver the library's
    // completion first, even if its event was scheduled later.
    let mut library = None;
    let mut factory = None;
    while library.is_none() || factory.is_none() {
        let event = events.recv_timeout(Duration::from_secs(20)).unwrap();
        match event {
            Event::AudioFinished { .. } => library = Some(event),
            Event::FactoryPresetFinished { tone: None, .. } => factory = Some(event),
            event => dispatch(event),
        }
    }
    dispatch(library.unwrap());
    assert!(app.get_eq_pending());
    assert_eq!("Piano", app.get_eq_preset().as_str());
    let mut expected = bands(&window);
    expected[1] = 45;
    assert_eq!(2, ledger.equalizer_frames());
    dispatch(factory.unwrap());
    wait(&window, &events, "the newer edit on Piano", |_| {
        !app.get_eq_pending() && bands(&window) == expected
    });
    assert_eq!(3, ledger.equalizer_frames());
    stop();
}

#[test]
fn an_unconfirmed_factory_preset_releases_edits_against_the_previous_read_back() {
    let opener = Arc::new(RecordingOpener::new());
    let ledger = opener.ledger();
    let (_directory, window, events) = migrated_window_with(silent_transfer(), opener);
    let actions = window.global::<Actions>();
    let app = window.global::<AppState>();
    let mut expected = bands(&window);
    expected[0] = -60;
    ledger.swallow_next_curve.store(true, SeqCst);
    actions.invoke_apply_factory_equalizer_preset("Piano".into());
    actions.invoke_set_live_equalizer(0, -60);
    let refused = wait_event(&events, "unconfirmed factory curve", |event| {
        matches!(event, Event::FactoryPresetFinished { tone: Some(_), .. })
    });
    assert!(app.get_eq_pending());
    assert_eq!(1, ledger.equalizer_frames());
    dispatch(refused);
    wait(
        &window,
        &events,
        "edit after an unconfirmed factory curve",
        |_| !app.get_eq_pending() && bands(&window) == expected,
    );
    assert_eq!(2, ledger.equalizer_frames());
    stop();
}

#[test]
fn band_edits_wait_for_the_preset_and_only_replace_the_moved_bands() {
    let opener = Arc::new(RecordingOpener::new());
    let ledger = opener.ledger();
    let (_directory, window, events) = migrated_window_with(silent_transfer(), opener.clone());
    let actions = window.global::<Actions>();
    let original = bands(&window);
    let release = ledger.hold_next_mode_reply();
    actions.invoke_apply_stored_quick_preset(PRESET.into());
    wait_until("the first field awaiting its reply", || {
        ledger.mode_frames().len() == 1
    });
    actions.invoke_set_live_equalizer(1, 30);
    actions.invoke_set_live_equalizer(4, -60);
    assert_eq!(original, bands(&window));
    assert_eq!(0, ledger.equalizer_frames());
    release.send(()).unwrap();
    let result = audio_result(&events);
    dispatch(result);
    wait(&window, &events, "both edits read back", |window| {
        let gains = bands(window);
        gains[1] == 30 && gains[4] == -60 && !window.global::<AppState>().get_eq_pending()
    });
    let mut expected = PRESET_GAINS.map(i32::from);
    expected[1] = 30;
    expected[4] = -60;
    assert_eq!(&expected[..original.len()], bands(&window));
    let confirmed = opener.handles()[0]
        .subscribe()
        .borrow()
        .last_confirmed
        .unwrap();
    assert_eq!(
        expected,
        confirmed
            .equalizer
            .unwrap()
            .volume_adjustments
            .map(i32::from)
    );
    let writes: Vec<_> = ledger
        .frames()
        .into_iter()
        .map(|frame| frame.command)
        .filter(|command| matches!(*command, SOUND_MODE_COMMAND | EQUALIZER_COMMAND))
        .collect();
    assert_eq!(
        [SOUND_MODE_COMMAND, EQUALIZER_COMMAND, EQUALIZER_COMMAND],
        writes.as_slice()
    );
    assert_eq!(1, opener.opens());
    stop();
}

#[test]
fn an_old_preset_result_cannot_release_edits_or_end_the_new_wait() {
    let opener = Arc::new(RecordingOpener::new());
    let ledger = opener.ledger();
    let (_directory, window, events) = migrated_window_with(silent_transfer(), opener.clone());
    let actions = window.global::<Actions>();
    let generation = tray_generation();
    let original = bands(&window);
    actions.invoke_apply_stored_quick_preset(PRESET.into());
    actions.invoke_set_live_equalizer(0, -60);
    let old = audio_result(&events);
    disconnect(&ledger);
    wait(&window, &events, "the next synchronized link", |window| {
        tray_generation() != generation
            && window.global::<AppState>().get_connection() == ConnectionView::Connected
    });
    assert_eq!(original, bands(&window));
    assert!(!window.global::<AppState>().get_eq_pending());
    let before = ledger.equalizer_frames();
    let release = ledger.hold_next_mode_reply();
    actions.invoke_apply_stored_quick_preset(PRESET.into());
    assert_eq!(Some(PRESET), tray_panel_view().pending_preset.as_deref());
    dispatch(old);
    assert_eq!(Some(PRESET), tray_panel_view().pending_preset.as_deref());
    assert_eq!(before, ledger.equalizer_frames());
    assert_eq!(original, bands(&window));
    release.send(()).unwrap();
    dispatch(audio_result(&events));
    settle(&events);
    assert!(!window.global::<AppState>().get_eq_pending());
    assert_eq!(None, tray_panel_view().pending_preset);
    assert_eq!(
        &PRESET_GAINS.map(i32::from)[..original.len()],
        bands(&window)
    );
    assert_eq!(before + 1, ledger.equalizer_frames());
    assert_eq!(2, ledger.links_opened());
    assert_eq!(1, opener.opens());
    stop();
}

// The regular window has a live slider and factory chips. Its session also accepts
// discrete saved curves, including requests that the model's UI cannot offer.
fn apply_custom(handle: &SessionHandle) -> Result<CommandOutcome, CommandError> {
    let curve = EqualizerSetting {
        preset_id: crate::equalizer::CUSTOM_PRESET_ID,
        volume_adjustments: [60, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    };
    session_command(
        handle,
        SessionCommand::ApplyQuickPreset(QuickPresetValues {
            equalizer: Some(curve),
            ..Default::default()
        }),
    )
}

#[test]
fn a3949_read_only_bands_reject_both_forms_of_custom_write_without_a_frame() {
    let window = seeded_headless_window();
    let opener = Arc::new(RecordingOpener::new());
    let events = start_for_test(&window, opener.clone());
    wait_for_connected(&window, &events);
    let actions = window.global::<Actions>();
    actions.invoke_connect("3".into());
    wait_for_connected(&window, &events);
    let app = window.global::<AppState>();
    assert_eq!("A3949", app.get_device_code().as_str());
    assert!(app.get_eq_available() && app.get_eq_read_only());
    let original = bands(&window);
    let ledger = opener.ledger();
    let before = ledger.frames().len();
    actions.invoke_set_live_equalizer(0, 60);
    assert_eq!(crate::EqOutcome::Invalid, app.get_eq_outcome());
    assert!(!app.get_eq_pending());
    assert!(matches!(
        apply_custom(&opener.handles()[1]),
        Err(CommandError::Model(
            openscl4_models::ModelError::InvalidEqualizerWrite
        ))
    ));
    assert_eq!(original, bands(&window));
    assert_eq!(before, ledger.frames().len());
    actions.invoke_apply_factory_equalizer_preset("Piano".into());
    wait(&window, &events, "confirmed factory preset", |_| {
        app.get_eq_preset().as_str() == "Piano"
    });
    assert!(
        ledger
            .frames()
            .iter()
            .any(|frame| frame.command == openscl4_models::A3949_EQUALIZER_COMMAND)
    );
    stop();
}

#[test]
fn a3949_with_one_earbud_disables_factory_chips_and_refuses_a_stale_action_without_a_write() {
    use i_slint_backend_testing::ElementHandle;
    element_platform();
    let window = element_window(|_| {});
    let opener = Arc::new(RecordingOpener::new());
    let ledger = opener.ledger();
    let events = start_for_test(&window, opener);
    wait_for_connected(&window, &events);

    // The A3949 reports TWS at offset 1. Change only that byte in its real state response.
    ledger.override_state_byte(1, 0);
    let actions = window.global::<Actions>();
    actions.invoke_connect("3".into());
    wait_for_connected(&window, &events);
    let app = window.global::<AppState>();
    assert_eq!(app.get_device_code(), "A3949");
    assert!(app.get_one_earbud());
    actions.invoke_navigate(Page::Equalizer);
    actions.invoke_eq_expand(true);
    let piano = app
        .get_eq_presets()
        .iter()
        .find(|preset| preset.value == "Piano")
        .expect("factory preset");
    let chip = ElementHandle::find_by_accessible_label(&window, piano.label.as_str())
        .find(|element| element.accessible_enabled().is_some())
        .expect("factory chip in the accessibility tree");
    assert_eq!(chip.accessible_enabled(), Some(false));
    let before = ledger.frames().len();
    chip.invoke_accessible_default_action();
    assert!(app.get_error_message().key.is_empty());
    // An action queued before the controls were disabled must also be refused by the session.
    actions.invoke_apply_factory_equalizer_preset(piano.value);
    assert_eq!(app.get_eq_outcome(), crate::EqOutcome::Unavailable);
    assert_eq!(app.get_eq_preset(), "SoundcoreSignature");
    assert_eq!(ledger.frames().len(), before);
    stop();
}

#[test]
fn a3909_acknowledgement_never_substitutes_the_requested_bands() {
    let window = seeded_headless_window();
    let opener = Arc::new(RecordingOpener::new());
    let catalog = Catalog::new(vec![saved_entry(ModelDriver::A3909, "A3909", 1)], None);
    let events = start_for_test_with_catalog(&window, opener.clone(), catalog, test_setup());
    wait_for_connected(&window, &events);
    let actions = window.global::<Actions>();
    actions.invoke_connect("1".into());
    wait_for_connected(&window, &events);
    let app = window.global::<AppState>();
    assert_eq!("A3909", app.get_device_code().as_str());
    // The recorded fixture reports one earbud. Reopen with only the TWS
    // flag set, so the real slider becomes accessible for the paired case.
    assert!(app.get_one_earbud());
    assert!(!app.get_eq_available());
    actions.invoke_disconnect();
    opener.ledger().override_state_byte(1, 1);
    actions.invoke_connect("1".into());
    wait_for_connected(&window, &events);
    assert!(app.get_eq_available() && !app.get_eq_read_only());
    let handle = &opener.handles()[2];
    let confirmed = handle
        .subscribe()
        .borrow()
        .last_confirmed
        .unwrap()
        .equalizer
        .unwrap();
    let original = bands(&window);
    assert_ne!(original[0], 60);
    actions.invoke_set_live_equalizer(0, 60);
    assert!(app.get_eq_pending());
    assert_eq!(60, app.get_eq_pending_bands().row_data(0).unwrap().value);
    assert_eq!(original, bands(&window));
    let ledger = opener.ledger();
    wait_until("the live A3909 frame", || {
        ledger
            .frames()
            .iter()
            .any(|frame| frame.command == openscl4_models::A3909_EQUALIZER_COMMAND)
    });
    let CommandOutcome::Accepted(reported) = apply_custom(handle).unwrap() else {
        panic!("the device confirms no custom gains")
    };
    assert_eq!(Some(confirmed), reported.equalizer);
    assert_eq!(
        2,
        ledger
            .frames()
            .iter()
            .filter(|frame| frame.command == openscl4_models::A3909_EQUALIZER_COMMAND)
            .count()
    );
    // Headless Slint has no native event loop. Republish the binding after its
    // real settle timer runs without synthesizing a session confirmation.
    wait_until("the bounded live wait", || {
        while let Ok(event) = events.try_recv() {
            dispatch(event);
        }
        backend_value(|backend| backend.eq.retranslate(&window, Numbers::default()));
        !app.get_eq_pending()
    });
    assert_eq!(crate::EqOutcome::Unconfirmed, app.get_eq_outcome());
    assert_eq!(original, bands(&window));
    assert_eq!(
        Some(confirmed),
        handle
            .subscribe()
            .borrow()
            .last_confirmed
            .unwrap()
            .equalizer
    );
    stop();
}

#[test]
fn a_partial_a3954_preset_keeps_the_mode_and_the_devices_curve() {
    let opener = Arc::new(RecordingOpener::new());
    let ledger = opener.ledger();
    let (_directory, window, events) = migrated_window_with(silent_transfer(), opener);
    let actions = window.global::<Actions>();
    let original = bands(&window);
    ledger.swallow_next_curve.store(true, SeqCst);
    actions.invoke_apply_stored_quick_preset(PRESET.into());
    dispatch(audio_result(&events));
    let app = window.global::<AppState>();
    assert!(app.get_preset_partial());
    assert!(!app.get_preset_confirmed().is_empty());
    assert_ne!(Some(2), preset_card_status(&window, PRESET));
    assert_eq!(SCALE_NORMAL, app.get_scale_position());
    assert_eq!(original, bands(&window));
    let result = tray_panel_view().preset_result.unwrap();
    assert_eq!(
        Some(SettingId::VolumeAdjustments),
        result.unconfirmed_field.map(|field| field.setting)
    );
    assert_eq!(TrayPresetStopReason::NotConfirmed, result.reason);
    assert_eq!(1, ledger.mode_frames().len());
    assert_eq!(1, ledger.equalizer_frames());
    stop();
}

#[test]
fn a_preset_supersedes_an_earlier_live_position_without_leaving_it_pending() {
    let opener = Arc::new(RecordingOpener::new());
    let ledger = opener.ledger();
    let (_directory, window, events) = migrated_window_with(silent_transfer(), opener);
    let actions = window.global::<Actions>();
    let original = bands(&window);
    actions.invoke_set_live_equalizer(0, -60);
    assert_eq!(original, bands(&window));
    assert!(window.global::<AppState>().get_eq_pending());
    actions.invoke_apply_stored_quick_preset(PRESET.into());
    assert!(!window.global::<AppState>().get_eq_pending());
    dispatch(audio_result(&events));
    settle(&events);
    assert_eq!(
        &PRESET_GAINS.map(i32::from)[..original.len()],
        bands(&window)
    );
    assert_eq!(Some(2), preset_card_status(&window, PRESET));
    let commands = ledger
        .frames()
        .into_iter()
        .map(|frame| frame.command)
        .skip_while(|command| *command != SOUND_MODE_COMMAND)
        .filter(|command| *command == EQUALIZER_COMMAND)
        .count();
    assert_eq!(1, commands, "only the preset curve followed the mode");
    stop();
}

#[test]
fn saved_profile_and_preset_use_the_latest_confirmed_curve_for_further_edits() {
    let window = seeded_headless_window();
    let opener = Arc::new(RecordingOpener::new());
    let events = start_for_test(&window, opener.clone());
    wait_for_connected(&window, &events);
    let actions = window.global::<Actions>();
    let app = window.global::<AppState>();
    let edit = |gain| {
        actions.invoke_set_live_equalizer(0, gain);
        wait(&window, &events, "confirmed gain", |w| {
            bands(w)[0] == gain && !app.get_eq_pending()
        });
    };
    actions.invoke_set_scale(SCALE_NORMAL);
    wait(&window, &events, "normal mode", |_| {
        app.get_scale_position() == SCALE_NORMAL
    });
    edit(60);
    actions.invoke_save_equalizer_profile(PROFILE.into(), false);
    assert_eq!([PROFILE], saved_profile_names(&window).as_slice());
    edit(-60);
    actions.invoke_apply_equalizer_profile(PROFILE.into());
    dispatch(audio_result(&events));
    assert_eq!(60, bands(&window)[0]);
    actions.invoke_save_quick_preset(PRESET.into(), false);
    actions.invoke_set_scale(11);
    wait(&window, &events, "noise canceling", |_| {
        app.get_scale_position() == 11
    });
    edit(0);
    actions.invoke_apply_stored_quick_preset(PRESET.into());
    dispatch(audio_result(&events));
    assert_eq!(Some(2), preset_card_status(&window, PRESET));
    assert_eq!(SCALE_NORMAL, app.get_scale_position());
    assert_eq!(60, bands(&window)[0]);

    // Hold the window completion. The session can confirm another curve on
    // this same link before the user finishes editing a different band.
    actions.invoke_apply_stored_quick_preset(PRESET.into());
    let held = audio_result(&events);
    actions.invoke_set_live_equalizer(1, -30);
    let handle = &opener.handles()[0];
    let mut newer = handle
        .subscribe()
        .borrow()
        .last_confirmed
        .unwrap()
        .equalizer
        .unwrap();
    newer.volume_adjustments[0] = 55;
    session_command(
        handle,
        SessionCommand::ApplyQuickPreset(QuickPresetValues {
            equalizer: Some(newer),
            ..Default::default()
        }),
    )
    .unwrap();
    wait(&window, &events, "the newer read-back", |w| {
        bands(w)[0] == 55
    });
    dispatch(held);
    wait(&window, &events, "the rebased edit", |w| {
        !app.get_eq_pending() && bands(w)[1] == -30
    });
    assert_eq!(55, bands(&window)[0]);
    assert_eq!(1, opener.opens());
    stop();
}

#[test]
fn a_mode_only_preset_preserves_live_edits_on_either_side_of_its_submission() {
    let dir = tempfile::tempdir().unwrap();
    let (_temp, window, events, _opener, ledger) =
        recording_tray_window(mode_only_preset_library(dir.path()));
    let actions = window.global::<Actions>();
    let app = window.global::<AppState>();
    actions.invoke_set_live_equalizer(1, 25);
    actions.invoke_apply_stored_quick_preset(PRESET.into());
    assert!(app.get_eq_pending());
    dispatch(audio_result(&events));
    wait(&window, &events, "the earlier live edit", |w| {
        bands(w)[1] == 25 && !app.get_eq_pending()
    });
    assert_eq!(SCALE_NORMAL, app.get_scale_position());
    assert_eq!(1, ledger.equalizer_frames());
    actions.invoke_set_scale(11);
    wait(&window, &events, "noise canceling restored", |_| {
        app.get_scale_position() == 11
    });
    let release = ledger.hold_next_mode_reply();
    actions.invoke_apply_stored_quick_preset(PRESET.into());
    wait_until("the mode-only write", || ledger.mode_frames().len() == 3);
    actions.invoke_set_live_equalizer(0, -30);
    assert!(app.get_eq_pending());
    assert_eq!(1, ledger.equalizer_frames());
    release.send(()).unwrap();
    dispatch(audio_result(&events));
    wait(&window, &events, "the later live edit", |w| {
        bands(w)[0] == -30 && !app.get_eq_pending()
    });
    assert_eq!(25, bands(&window)[1]);
    assert_eq!(SCALE_NORMAL, app.get_scale_position());
    assert_eq!(2, ledger.equalizer_frames());
    stop();
}
