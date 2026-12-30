//! AppWindow checks that drive Slint actions and hold transport replies or UI events independently.

mod audio;
mod connections;
mod settings;

use super::super::super::{commands::End, migration, open_library, open_library_with};
use std::fs;

use super::*;

fn bands(window: &AppWindow) -> Vec<i32> {
    window
        .global::<AppState>()
        .get_eq_bands()
        .iter()
        .map(|band| band.value)
        .collect()
}

fn audio_result(events: &std::sync::mpsc::Receiver<Event>) -> Event {
    wait_event(events, "the typed application result", |event| {
        matches!(event, Event::AudioFinished { .. })
    })
}

fn disconnect(ledger: &RecordingLedger) {
    ledger
        .links
        .lock()
        .unwrap()
        .last()
        .unwrap()
        .send(true)
        .unwrap();
}

fn session_command(
    handle: &SessionHandle,
    command: SessionCommand,
) -> Result<CommandOutcome, CommandError> {
    let pending = handle.dispatch(command).unwrap();
    build_runtime().unwrap().block_on(pending.wait())
}

#[test]
fn retrying_an_unmarked_1x_import_restores_the_original_profiles_once() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join(migration::DATABASE_FILE);
    drop(migration::fixture::legacy_database(&source));
    let bytes = fs::read(&source).unwrap();
    let marker = dir.path().join(migration::MARKER_FILE);
    let mut setup = test_setup();
    setup.library = open_library_with(dir.path(), |path| {
        migration::run_with(path, |_| Err(std::io::Error::other("marker write failed")))
    });
    let store = migration::destination(dir.path());
    assert_eq!(
        "ProfileMigration(Incomplete)",
        setup.library.error.as_ref().unwrap().code()
    );
    let saved = fs::read(&store).unwrap();
    assert!(!marker.exists());
    let window = seeded_headless_window();
    let events = start_for_test_with(&window, Arc::new(VirtualTestOpener::new()), setup);
    wait_for_connected(&window, &events);
    assert!(!window.global::<AppState>().get_has_saved_profiles());
    assert!(saved_profile_names(&window).is_empty());
    assert_eq!(
        0,
        window.global::<AppState>().get_preset_cards().row_count()
    );
    window
        .global::<Actions>()
        .invoke_save_equalizer_profile("Blocked".into(), false);
    assert_eq!(saved, fs::read(&store).unwrap());
    stop();
    drop(window);

    let window = reopened_window();
    let mut setup = test_setup();
    setup.library = open_library(dir.path());
    let events = start_for_test_with(&window, Arc::new(VirtualTestOpener::new()), setup);
    wait_for_connected(&window, &events);
    assert!(marker.exists());
    assert_eq!([PROFILE], saved_profile_names(&window).as_slice());
    assert_eq!(
        1,
        window.global::<AppState>().get_preset_cards().row_count()
    );
    window
        .global::<Actions>()
        .invoke_apply_stored_quick_preset(PRESET.into());
    dispatch(audio_result(&events));
    assert_eq!(Some(2), preset_card_status(&window, PRESET));
    assert_eq!(bytes, fs::read(&source).unwrap());
    stop();
}

#[test]
fn an_unreadable_1x_source_leaves_the_demo_usable_and_the_library_closed() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join(migration::DATABASE_FILE);
    fs::write(&source, b"broken SQLite database").unwrap();
    let mut setup = test_setup();
    setup.library = open_library(dir.path());
    assert_eq!(
        "ProfileMigration(Sqlite)",
        setup.library.error.as_ref().unwrap().code()
    );
    let window = seeded_headless_window();
    let catalog = Catalog::new(Vec::new(), Some(devices::CatalogError::Database));
    let events =
        start_for_test_with_catalog(&window, Arc::new(VirtualTestOpener::new()), catalog, setup);
    wait_for_connected(&window, &events);
    let state = window.global::<AppState>();
    assert_eq!(1, state.get_devices().row_count());
    assert_eq!("A3954", state.get_device_code().as_str());
    assert!(!state.get_has_saved_profiles());
    assert!(saved_profile_names(&window).is_empty());
    assert_eq!(0, state.get_preset_cards().row_count());
    window
        .global::<Actions>()
        .invoke_save_quick_preset("Blocked".into(), false);
    assert!(!migration::destination(dir.path()).exists());
    assert_eq!(
        b"broken SQLite database",
        fs::read(source).unwrap().as_slice()
    );
    stop();
}
