//! Delivery order at the same UI boundary used by the window and tray.
use super::*;

#[test]
fn old_mode_completion_cannot_change_a_new_ready_generation() {
    let (_directory, window, events, opener, ledger) = recording_tray_window(test_library());
    let generation = tray_generation();
    let release = ledger.hold_next_mode_reply();
    assert!(choose_tray_mode("Normal"));
    wait_until("the old mode write", || !ledger.mode_frames().is_empty());

    // Coalesce the disconnect and reconnect into one Ready update. Keep the
    // old link's reply gated until the new selection is on both surfaces.
    let mut next = opener.handles()[0].subscribe().borrow().as_ref().clone();
    next.generation += 1;
    next.revision += 10;
    dispatch(Event::ViewChanged {
        epoch: current_epoch(),
        view: Arc::new(next),
    });
    let after_switch = tray_panel_view();
    assert!(tray_generation() > generation);
    release.send(()).expect("old response released");
    let end = wait_event(&events, "old mode result", |event| {
        matches!(event, Event::TrayModeFinished { .. })
    });
    dispatch(end);
    let settled = tray_panel_view();
    assert_eq!(None, after_switch.pending_mode);
    assert_eq!(None, settled.pending_mode);
    assert_eq!(TrayPanelNotice::None, settled.notice);
    assert!(!settled.can_retry);
    assert_eq!(after_switch.mode_index, settled.mode_index);
    assert_eq!(11, window.global::<AppState>().get_scale_position());
    assert!(
        window
            .global::<AppState>()
            .get_error_message()
            .key
            .is_empty()
    );
    assert_eq!(1, ledger.mode_frames().len());
    assert_eq!(1, opener.opens());
    stop();
}

#[test]
fn duplicate_preset_completion_cannot_settle_the_next_application() {
    use crate::bindings::commands::{End, Finished};
    let directory = tempfile::tempdir().unwrap();
    let library = preset_library(directory.path(), true);
    let (_directory, window, events, opener, ledger) = recording_tray_window(library);
    assert!(tray_apply_stored_quick_preset(PRESET));
    let end = wait_event(&events, "first preset application", |event| {
        matches!(event, Event::AudioFinished { .. })
    });
    let Event::AudioFinished {
        token,
        preset,
        report,
    } = &end
    else {
        unreachable!()
    };
    let End::Outcome(outcome) = &report.end else {
        panic!("preset was not confirmed")
    };
    assert!(matches!(**outcome, CommandOutcome::Applied(_)));
    let duplicate = Event::AudioFinished {
        token: token.clone(),
        preset: preset.clone(),
        report: Finished {
            generation: report.generation,
            snapshot_revision: report.snapshot_revision,
            end: End::Outcome(outcome.clone()),
        },
    };
    dispatch(end);
    assert_eq!(Some(2), preset_card_status(&window, PRESET));
    let release = ledger.hold_next_reply();
    assert!(tray_apply_stored_quick_preset(PRESET));
    dispatch(duplicate);
    assert_eq!(Some(PRESET), tray_panel_view().pending_preset.as_deref());
    release.send(()).expect("second response released");
    let own_end = wait_event(&events, "second preset application", |event| {
        matches!(event, Event::AudioFinished { .. })
    });
    dispatch(own_end);
    assert_eq!(None, tray_panel_view().pending_preset);
    assert_eq!(Some(2), preset_card_status(&window, PRESET));
    let writes = ledger.mode_frames();
    assert_eq!(
        2,
        writes.len(),
        "one mode write for each explicit application"
    );
    assert_eq!(writes[0], writes[1]);
    assert_eq!(1, opener.opens());
    stop();
}

#[test]
fn retry_behind_a_preset_is_waiting_on_the_banner_and_panel() {
    let directory = tempfile::tempdir().unwrap();
    let library = preset_library(directory.path(), false);
    let (_directory, window, events, opener, ledger) = recording_tray_window(library);
    backend_value(|backend| backend.tray.install_test_tray_panel());
    let panel = backend_value(|backend| backend.tray.tray_panel_window_for_test()).unwrap();
    fail_tray_mode(&window, &events, &ledger, "Normal");
    let state = window.global::<AppState>();
    assert!(!state.get_mode_retry_pending());
    let release = ledger.hold_next_reply();
    assert!(tray_apply_stored_quick_preset(PRESET));
    window.global::<Actions>().invoke_retry();
    assert_eq!("Normal", panel.get_pending_mode().as_str());
    assert!(state.get_mode_retry_pending());
    window.global::<Actions>().invoke_retry();
    release.send(()).expect("preset response released");
    wait(
        &window,
        &events,
        "confirmed retry on both surfaces",
        |window| {
            window.global::<AppState>().get_scale_position() == 6
                && panel.get_pending_mode().is_empty()
                && window
                    .global::<AppState>()
                    .get_error_message()
                    .key
                    .is_empty()
        },
    );
    assert!(!state.get_mode_retry_pending());
    assert_eq!(2, ledger.mode_frames().len());
    assert_eq!(1, opener.opens());
    stop();
}

#[test]
fn a_window_scale_retry_skips_the_position_the_preset_confirmed() {
    assert_window_scale_retry(true);
}

#[test]
fn a_window_scale_retry_writes_once_if_the_preset_failed() {
    assert_window_scale_retry(false);
}

fn assert_window_scale_retry(preset_confirms: bool) {
    let directory = tempfile::tempdir().unwrap();
    let library = preset_library(directory.path(), true);
    let (_directory, window, events, opener, ledger) = recording_tray_window(library);

    ledger.swallow_next_mode_write.store(true, SeqCst);
    window.global::<Actions>().invoke_set_scale(6);
    wait(&window, &events, "failed scale change", |window| {
        window.global::<AppState>().get_error_message().key.as_str()
            == crate::messages::ERROR_SETTING_WRITE_UNCONFIRMED
    });
    let release = preset_confirms.then(|| ledger.hold_next_reply());
    ledger
        .swallow_next_mode_write
        .store(!preset_confirms, SeqCst);
    assert!(tray_apply_stored_quick_preset(PRESET));
    window.global::<Actions>().invoke_retry();
    window.global::<Actions>().invoke_retry();
    assert!(window.global::<AppState>().get_mode_retry_pending());
    assert_eq!(Some("Normal"), tray_panel_view().pending_mode.as_deref());
    if let Some(release) = release {
        assert_eq!(1, ledger.mode_frames().len());
        release.send(()).expect("preset response released");
    }
    wait(
        &window,
        &events,
        "preset or deferred retry confirms the scale position",
        |window| {
            let state = window.global::<AppState>();
            state.get_scale_position() == 6
                && !state.get_mode_retry_pending()
                && !tray_panel_view().busy()
        },
    );
    assert_eq!(
        if preset_confirms { 2 } else { 3 },
        ledger.mode_frames().len()
    );
    let remaining = backend_value(|backend| backend.banner.retry_action(backend.target.generation));
    if preset_confirms {
        assert!(remaining.is_none());
    } else {
        assert!(matches!(remaining, Some(RetryAction::Preset(_))));
    }
    assert_eq!(1, opener.opens());
    stop();
}

#[test]
fn waiting_on_a_mode_disables_the_accessible_retry_button() {
    use i_slint_backend_testing::{AccessibleRole, ElementHandle};

    element_platform();
    let window = element_window(|state| {
        state.set_page(Page::Overview);
        state.set_connection(ConnectionView::Connected);
        state.set_error_message(crate::messages::setting_write_unconfirmed(
            crate::messages::SUBJECT_SOUND_MODE,
        ));
    });
    let enabled = |label: &str| {
        ElementHandle::find_by_accessible_label(&window, label)
            .find(|e| e.accessible_role() == Some(AccessibleRole::Button))?
            .accessible_enabled()
    };
    assert_eq!(Some(true), enabled("Retry"));
    window.global::<AppState>().set_mode_retry_pending(true);
    assert_eq!(Some(false), enabled("Waiting for confirmation"));
    assert_eq!(None, enabled("Retry"));
}

#[test]
fn a_late_preset_field_error_cannot_relabel_the_newer_factory_curve_retry() {
    let (_directory, window, events, opener, ledger) = standard_fault_window();
    assert!(tray_apply_stored_quick_preset(PRESET));
    let old = wait_event(&events, "preset mismatch", |event| {
        matches!(event, Event::AudioFinished { .. })
    });
    ledger.swallow_next_curve.store(true, SeqCst);
    window
        .global::<Actions>()
        .invoke_apply_factory_equalizer_preset("Piano".into());
    let refused = wait_event(&events, "unconfirmed factory curve", |event| {
        matches!(event, Event::FactoryPresetFinished { tone: Some(_), .. })
    });
    dispatch(refused);
    let state = window.global::<AppState>();
    assert_eq!(
        crate::messages::SUBJECT_EQUALIZER_PROFILE,
        state.get_error_message().arg0.as_str()
    );
    dispatch(old);
    assert!(state.get_preset_partial());
    assert_eq!(
        crate::messages::SUBJECT_EQUALIZER_PROFILE,
        state.get_error_message().arg0.as_str()
    );
    window.global::<Actions>().invoke_retry();
    wait(
        &window,
        &events,
        "the newer factory preset succeeds",
        |_| state.get_eq_preset().as_str() == "Piano" && state.get_error_message().key.is_empty(),
    );
    assert_eq!(2, ledger.equalizer_frames());
    assert_eq!(1, ledger.mode_frames().len());
    assert_eq!(1, opener.opens());
    stop();
}

#[test]
fn an_explicit_disconnect_retires_device_modes_before_retranslation() {
    let (_directory, window, _events, opener, ledger) = recording_tray_window(test_library());
    let state = window.global::<AppState>();
    let actions = window.global::<Actions>();
    actions.invoke_set_mode_view(0);
    assert!(state.get_app_mode_view_applies());
    assert!(state.get_modes().row_count() > 0);
    actions.invoke_disconnect();
    assert!(!state.get_app_mode_view_applies());
    let ru = crate::model::languages::LANGUAGES
        .iter()
        .position(|language| language.code == "ru")
        .unwrap() as i32
        + 1;
    actions.invoke_set_language(ru);
    assert!(!state.get_app_mode_view_applies());
    assert_eq!(0, state.get_modes().row_count());
    assert_eq!(0, state.get_mode_rows().row_count());
    assert!(tray_panel_view().modes.is_empty());
    assert!(ledger.mode_frames().is_empty());
    assert_eq!(1, opener.opens());
    stop();
}

#[test]
fn an_older_tray_failure_settles_without_restoring_retry_after_a_newer_window_success() {
    let (_directory, window, events, opener, ledger) = recording_tray_window(test_library());
    ledger.swallow_next_mode_write.store(true, SeqCst);
    assert!(choose_tray_mode("Normal"));
    let old = wait_event(&events, "unconfirmed tray Normal", |event| {
        matches!(event, Event::TrayModeFinished { .. })
    });
    let actions = window.global::<Actions>();
    actions.invoke_set_scale(1);
    let new = wait_event(&events, "confirmed window Transparency", |event| {
        matches!(event, Event::ModeFinished { tone: None, .. })
    });
    dispatch(new);
    let state = window.global::<AppState>();
    assert_eq!(1, state.get_scale_position());
    assert_eq!(Some("Normal"), tray_panel_view().pending_mode.as_deref());
    dispatch(old);
    let panel = tray_panel_view();
    assert_eq!(None, panel.pending_mode);
    assert_eq!(TrayPanelNotice::None, panel.notice);
    assert!(!panel.can_retry);
    assert!(state.get_error_message().key.is_empty());
    assert_eq!(1, state.get_scale_position());
    assert_eq!(2, ledger.mode_frames().len());
    assert_eq!(1, opener.opens());
    stop();
}

#[test]
fn retrying_a_timer_read_cannot_revert_an_alarm_confirmed_while_the_retry_was_in_flight() {
    use crate::bindings::app_settings::TargetedReport;
    let window = seeded_headless_window();
    let opener = Arc::new(VirtualTestOpener::new());
    let catalog = catalog_with(vec![saved_entry(ModelDriver::D1301, "Sleep earbuds", 5)]);
    let events = start_for_test_catalog_with(&window, catalog, opener, test_setup());
    wait_for_connected(&window, &events);
    let actions = window.global::<Actions>();
    actions.invoke_connect("1".into());
    let mut initial = wait_event(&events, "D1301 timer and alarms", |event| {
        matches!(event, Event::ReadoutFinished { .. })
    });
    let Event::ReadoutFinished { report, .. } = &mut initial else {
        unreachable!()
    };
    let timer = report
        .reports
        .iter_mut()
        .find(|row| matches!(row, TargetedReport::AutoStopTimer(_)))
        .unwrap();
    *timer = TargetedReport::AutoStopTimer(Err("timeout".to_owned()));
    dispatch(initial);

    let held = wait_event(&events, "timer retry", |event| {
        matches!(event, Event::ReadoutFinished { .. })
    });
    let enabled = || {
        setting_row(&window, Page::Alarms, "alarm1Enabled")
            .unwrap()
            .checked
    };
    let target = !enabled();
    actions.invoke_set_toggle("alarm1Enabled".into(), target);
    wait(&window, &events, "confirmed alarm toggle", |_| {
        enabled() == target
    });
    dispatch(held);
    assert_eq!(target, enabled());
    stop();
}

#[test]
fn a_delayed_tray_success_keeps_the_retry_of_the_newer_window_failure() {
    check_delayed_mode_success(Some("Normal"), None);
}

#[test]
fn a_delayed_scale_success_and_later_unrelated_setting_keep_the_failed_position_retry() {
    check_delayed_mode_success(None, None);
}

#[test]
fn a_delayed_scale_success_keeps_the_newer_tray_retry_at_its_original_position() {
    check_delayed_mode_success(None, Some("Transparency"));
}

fn take_mode_result(
    events: &std::sync::mpsc::Receiver<Event>,
    snapshots: &mut Vec<Event>,
) -> Event {
    loop {
        let event = events.recv_timeout(Duration::from_secs(20)).unwrap();
        if matches!(
            &event,
            Event::ModeFinished { .. } | Event::TrayModeFinished { .. }
        ) {
            return event;
        }
        snapshots.push(event);
    }
}

/// Give the window the second command's failure first. Keep the first
/// success and every snapshot queued until the failure has been shown.
fn check_delayed_mode_success(tray_success: Option<&str>, tray_failure: Option<&str>) {
    let (_directory, window, events, opener, ledger) = recording_tray_window(test_library());
    let actions = window.global::<Actions>();
    let mut snapshots = Vec::new();
    let mut take_result = || take_mode_result(&events, &mut snapshots);
    if let Some(key) = tray_success {
        assert!(choose_tray_mode(key));
    } else {
        actions.invoke_set_scale(if tray_failure.is_some() { 1 } else { 6 });
    }
    let old = take_result();
    ledger.swallow_next_mode_write.store(true, SeqCst);
    if let Some(key) = tray_failure {
        assert!(choose_tray_mode(key));
    } else {
        actions.invoke_set_scale(1);
    }
    let failure = take_result();
    if tray_success.is_none() && tray_failure.is_none() {
        // This revision carries the earlier Normal confirmation, but only
        // wearing detection changed after the failed Transparency command.
        let wearing = setting_row(&window, Page::Comfort, "wearingDetection").unwrap();
        actions.invoke_set_toggle("wearingDetection".into(), !wearing.checked);
        let Event::ModeFinished {
            snapshot_revision, ..
        } = &failure
        else {
            unreachable!()
        };
        loop {
            let event = events.recv_timeout(Duration::from_secs(20)).unwrap();
            let done = if let Event::SettingsFinished { report, .. } = &event {
                assert!(report.snapshot_revision > *snapshot_revision);
                true
            } else {
                false
            };
            snapshots.push(event);
            if done {
                break;
            }
        }
    }
    dispatch(failure);
    let state = window.global::<AppState>();
    assert_eq!(
        crate::messages::SUBJECT_SOUND_MODE,
        state.get_error_message().arg0.as_str()
    );
    dispatch(old);
    for snapshot in snapshots {
        dispatch(snapshot);
    }
    assert_eq!(
        if tray_failure.is_some() { 1 } else { 6 },
        state.get_scale_position()
    );
    assert_eq!(tray_failure.is_some(), tray_panel_view().can_retry);
    assert_eq!(
        crate::messages::SUBJECT_SOUND_MODE,
        state.get_error_message().arg0.as_str()
    );
    assert_eq!(2, ledger.mode_frames().len());
    if tray_failure.is_some() {
        assert!(retry_tray_mode());
    } else {
        actions.invoke_retry();
    }
    let expected = if tray_failure.is_some() { 5 } else { 1 };
    wait(
        &window,
        &events,
        "the newer failed position was retried",
        |_| {
            state.get_scale_position() == expected
                && !tray_panel_view().busy()
                && state.get_error_message().key.is_empty()
        },
    );
    let frames = ledger.mode_frames();
    assert_eq!(3, frames.len());
    assert_eq!(frames[1], frames[2]);
    assert_eq!(1, opener.opens());
    stop();
}

#[test]
fn direct_retry_after_an_undelivered_success_keeps_its_own_failure() {
    check_direct_retry(RetryDelivery::FailureFirst);
}

#[test]
fn direct_retry_after_a_delayed_snapshot_remains_pending_until_its_failure() {
    check_direct_retry(RetryDelivery::SnapshotFirst);
}

#[test]
fn direct_retry_after_a_delayed_success_remains_pending_until_its_failure() {
    check_direct_retry(RetryDelivery::SuccessFirst);
}

#[test]
fn direct_retry_after_a_later_confirmed_selection_cannot_restore_an_old_failure() {
    check_direct_retry(RetryDelivery::NewerSelection);
}

enum RetryDelivery {
    FailureFirst,
    SnapshotFirst,
    SuccessFirst,
    NewerSelection,
}

fn check_direct_retry(order: RetryDelivery) {
    let (_directory, window, events, opener, ledger) = recording_tray_window(test_library());
    let actions = window.global::<Actions>();
    let state = window.global::<AppState>();
    ledger.swallow_next_mode_write.store(true, SeqCst);
    actions.invoke_set_scale(1);
    wait(&window, &events, "failed Transparency", |_| {
        state.get_error_message().key.as_str() == crate::messages::ERROR_SETTING_WRITE_UNCONFIRMED
    });

    // Normal succeeded on the device, but neither its snapshot nor its
    // outcome reached the window when the user retried Transparency.
    let mut snapshots = Vec::new();
    actions.invoke_set_scale(6);
    let normal = take_mode_result(&events, &mut snapshots);
    assert!(matches!(&normal, Event::ModeFinished { tone: None, .. }));
    ledger.swallow_next_mode_write.store(true, SeqCst);
    actions.invoke_retry();
    let failure = take_mode_result(&events, &mut snapshots);
    assert!(matches!(
        &failure,
        Event::ModeFinished { tone: Some(_), .. }
    ));
    assert!(state.get_mode_retry_pending());
    let mut normal = Some(normal);
    match order {
        RetryDelivery::FailureFirst => {}
        RetryDelivery::SuccessFirst => {
            dispatch(normal.take().unwrap());
            assert!(state.get_mode_retry_pending());
        }
        RetryDelivery::SnapshotFirst => {
            for snapshot in snapshots.drain(..) {
                dispatch(snapshot);
            }
            wait(&window, &events, "delayed Normal snapshot", |_| {
                state.get_scale_position() == 6
            });
            assert!(state.get_mode_retry_pending());
        }
        RetryDelivery::NewerSelection => {
            actions.invoke_set_scale(10);
            dispatch(take_mode_result(&events, &mut snapshots));
            assert_eq!(10, state.get_scale_position());
        }
    }
    dispatch(failure);
    if let Some(normal) = normal {
        dispatch(normal);
    }
    for snapshot in snapshots {
        dispatch(snapshot);
    }
    assert!(!state.get_mode_retry_pending());
    if matches!(order, RetryDelivery::NewerSelection) {
        assert!(state.get_error_message().key.is_empty());
        actions.invoke_retry();
        assert_eq!(10, state.get_scale_position());
        assert_eq!(4, ledger.mode_frames().len());
    } else {
        assert_eq!(6, state.get_scale_position());
        assert_eq!(
            crate::messages::ERROR_SETTING_WRITE_UNCONFIRMED,
            state.get_error_message().key.as_str()
        );
        actions.invoke_retry();
        wait(&window, &events, "retried Transparency", |_| {
            state.get_scale_position() == 1 && state.get_error_message().key.is_empty()
        });
        let writes = ledger.mode_frames();
        assert_eq!(4, writes.len());
        assert_eq!(writes[0], writes[2]);
        assert_eq!(writes[0], writes[3]);
    }
    assert_eq!(1, opener.opens());
    stop();
}

#[test]
fn a_coalesced_round_trip_on_the_scale_retires_the_visible_tray_failure() {
    let (_directory, window, events, opener, ledger) = recording_tray_window(test_library());
    let actions = window.global::<Actions>();
    let state = window.global::<AppState>();
    fail_tray_mode(&window, &events, &ledger, "Normal");
    assert!(tray_panel_view().can_retry);
    assert_eq!(11, state.get_scale_position());

    // Both selections complete before the UI processes the first result.
    // The latest view is once again at 11, and the snapshot of 10 is stale.
    let mut snapshots = Vec::new();
    actions.invoke_set_scale(10);
    let away = take_mode_result(&events, &mut snapshots);
    actions.invoke_set_scale(11);
    let back = take_mode_result(&events, &mut snapshots);
    assert_eq!(3, ledger.mode_frames().len());
    for event in [away, back] {
        assert!(matches!(&event, Event::ModeFinished { tone: None, .. }));
        dispatch(event);
    }
    for snapshot in snapshots {
        dispatch(snapshot);
    }
    assert_eq!(11, state.get_scale_position());
    assert!(state.get_error_message().key.is_empty());
    assert_eq!(TrayPanelNotice::None, tray_panel_view().notice);
    assert!(!retry_tray_mode());
    assert_eq!(3, ledger.mode_frames().len());
    assert_eq!(1, opener.opens());
    stop();
}

#[test]
fn an_old_tray_failure_stays_retired_after_presets_restore_the_original_position() {
    let directory = tempfile::tempdir().unwrap();
    let library = preset_library(directory.path(), true);
    let (_directory, window, events, opener, ledger) = recording_tray_window(library);
    let actions = window.global::<Actions>();
    let state = window.global::<AppState>();
    assert_eq!(11, state.get_scale_position());
    actions.invoke_save_quick_preset("Исходный".into(), false);
    actions.invoke_preset_edit("".into());
    ledger.swallow_next_mode_write.store(true, SeqCst);
    assert!(choose_tray_mode("Normal"));
    let failed = wait_event(&events, "tray Normal", |event| {
        matches!(event, Event::TrayModeFinished { .. })
    });

    // Both changes are visible in the window before the tray gets its
    // failure. Restoring the original value cannot restore the old retry.
    for (name, position) in [(PRESET, 6), ("Исходный", 11)] {
        actions.invoke_apply_stored_quick_preset(name.into());
        dispatch(wait_event(&events, "window preset", |event| {
            matches!(event, Event::AudioFinished { .. })
        }));
        assert_eq!(position, state.get_scale_position());
        assert!(
            preset_marks(&window)
                .iter()
                .any(|(key, mark)| key == name && *mark == 2)
        );
        assert_eq!(Some("Normal"), tray_panel_view().pending_mode.as_deref());
    }
    dispatch(failed);
    assert!(!tray_panel_view().busy());
    assert!(!tray_panel_view().can_retry);
    assert_eq!(TrayPanelNotice::None, tray_panel_view().notice);
    assert!(state.get_error_message().key.is_empty());
    actions.invoke_retry();
    assert!(!retry_tray_mode());
    assert_eq!(3, ledger.mode_frames().len());
    assert_eq!(1, opener.opens());
    stop();
}

#[test]
fn the_newer_scale_snapshot_before_an_older_tray_failure_keeps_the_retry_retired() {
    check_snapshot_before_failure(1);
}

#[test]
fn the_newer_strength_of_the_same_mode_retires_an_older_tray_failure() {
    check_snapshot_before_failure(10);
}

fn check_snapshot_before_failure(position: i32) {
    let (_directory, window, events, _opener, ledger) = recording_tray_window(test_library());
    ledger.swallow_next_mode_write.store(true, SeqCst);
    assert!(choose_tray_mode("Normal"));
    let old = wait_event(&events, "unconfirmed tray Normal", |event| {
        matches!(event, Event::TrayModeFinished { .. })
    });
    window.global::<Actions>().invoke_set_scale(position);
    let mut success = None;
    while success.is_none() || window.global::<AppState>().get_scale_position() != position {
        let event = events.recv_timeout(Duration::from_secs(20)).unwrap();
        if matches!(&event, Event::ModeFinished { tone: None, .. }) {
            success = Some(event);
        } else {
            dispatch(event);
        }
    }
    dispatch(old);
    assert!(!tray_panel_view().can_retry);
    assert!(
        window
            .global::<AppState>()
            .get_error_message()
            .key
            .is_empty()
    );
    dispatch(success.unwrap());
    let panel = tray_panel_view();
    assert_eq!(None, panel.pending_mode);
    assert_eq!(TrayPanelNotice::None, panel.notice);
    assert!(!panel.can_retry);
    assert!(
        window
            .global::<AppState>()
            .get_error_message()
            .key
            .is_empty()
    );
    assert_eq!(2, ledger.mode_frames().len());
    stop();
}

// The later preset has its own banner area. Only a confirmed change to the
// sound mode can displace an earlier mode failure that has not been displayed.
#[test]
fn a_delayed_scale_failure_cannot_restore_retry_after_a_tray_preset_changes_the_mode() {
    check_late_mode_failure_after_transparency(ModeSource::Scale);
}

#[test]
fn a_delayed_tray_failure_cannot_restore_retry_after_a_window_preset_changes_the_mode() {
    check_late_mode_failure_after_transparency(ModeSource::Tray);
}

#[test]
fn a_window_retry_displaced_by_a_confirmed_preset_retires_its_banner() {
    check_late_mode_failure_after_transparency(ModeSource::WindowRetry);
}

#[test]
fn a_panel_retry_displaced_by_a_confirmed_preset_retires_its_original_banner() {
    check_late_mode_failure_after_transparency(ModeSource::PanelRetry);
}

enum ModeSource {
    Scale,
    Tray,
    WindowRetry,
    PanelRetry,
}

fn check_late_mode_failure_after_transparency(source: ModeSource) {
    let directory = tempfile::tempdir().unwrap();
    let library = transparency_preset_library(directory.path());
    let (_directory, window, events, opener, ledger) = recording_tray_window(library);
    let actions = window.global::<Actions>();
    let state = window.global::<AppState>();
    let retry = matches!(source, ModeSource::WindowRetry | ModeSource::PanelRetry);
    if retry {
        fail_tray_mode(&window, &events, &ledger, "Normal");
    }
    ledger.swallow_next_mode_write.store(true, SeqCst);
    let failure = if !matches!(source, ModeSource::Scale) {
        match source {
            ModeSource::WindowRetry => actions.invoke_retry(),
            ModeSource::PanelRetry => assert!(retry_tray_mode()),
            ModeSource::Tray => assert!(choose_tray_mode("Normal")),
            ModeSource::Scale => unreachable!(),
        }
        let failed = wait_event(&events, "tray Normal", |event| {
            matches!(event, Event::TrayModeFinished { .. })
        });
        actions.invoke_apply_stored_quick_preset(PRESET.into());
        failed
    } else {
        actions.invoke_set_scale(6);
        let failed = wait_event(&events, "window Normal", |event| {
            matches!(event, Event::ModeFinished { tone: Some(_), .. })
        });
        assert!(tray_apply_stored_quick_preset(PRESET));
        failed
    };
    dispatch(wait_event(
        &events,
        "confirmed Transparency preset",
        |event| matches!(event, Event::AudioFinished { .. }),
    ));
    assert!(
        preset_marks(&window)
            .iter()
            .any(|(name, mark)| name == PRESET && *mark == 2)
    );
    let writes = ledger.mode_frames();
    assert_eq!(if retry { 3 } else { 2 }, writes.len());
    assert_ne!(writes[0], writes[writes.len() - 1]);
    dispatch(failure);
    let view = tray_panel_view();
    assert!(
        view.mode_index
            .is_some_and(|i| view.modes[i].key == "Transparency")
    );
    assert!(!view.busy());
    assert!(!view.can_retry);
    assert!(state.get_error_message().key.is_empty());
    assert!(
        backend_value(|backend| backend.banner.retry_action(backend.target.generation)).is_none()
    );
    actions.invoke_retry();
    assert_eq!(writes, ledger.mode_frames());
    assert!(
        preset_marks(&window)
            .iter()
            .any(|(name, mark)| name == PRESET && *mark == 2)
    );
    assert_eq!(1, opener.opens());
    stop();
}

#[test]
fn a_delayed_scale_failure_still_retries_normal_after_an_equalizer_only_preset() {
    let directory = tempfile::tempdir().unwrap();
    let library = equalizer_only_preset_library(directory.path());
    let (_directory, window, events, opener, ledger) = recording_tray_window(library);
    let actions = window.global::<Actions>();
    let state = window.global::<AppState>();
    ledger.swallow_next_mode_write.store(true, SeqCst);
    actions.invoke_set_scale(6);
    let failure = wait_event(&events, "window Normal", |event| {
        matches!(event, Event::ModeFinished { tone: Some(_), .. })
    });
    assert!(tray_apply_stored_quick_preset(PRESET));
    dispatch(wait_event(&events, "confirmed equalizer preset", |event| {
        matches!(event, Event::AudioFinished { .. })
    }));
    assert!(
        preset_marks(&window)
            .iter()
            .any(|(name, mark)| name == PRESET && *mark == 2)
    );
    assert_eq!(1, ledger.equalizer_frames());
    assert_eq!(1, ledger.mode_frames().len());
    dispatch(failure);
    assert_eq!(
        crate::messages::ERROR_SETTING_WRITE_UNCONFIRMED,
        state.get_error_message().key.as_str()
    );
    actions.invoke_retry();
    dispatch(wait_event(&events, "retried Normal", |event| {
        matches!(event, Event::ModeFinished { tone: None, .. })
    }));
    assert_eq!(6, state.get_scale_position());
    assert!(state.get_error_message().key.is_empty());
    let writes = ledger.mode_frames();
    assert_eq!(2, writes.len());
    assert_eq!(writes[0], writes[1]);
    assert_eq!(1, ledger.equalizer_frames());
    assert_eq!(1, opener.opens());
    stop();
}
