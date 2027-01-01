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
    assert_eq!(1, ledger.mode_frames().len());
    assert_eq!(1, opener.opens());
    stop();
}
