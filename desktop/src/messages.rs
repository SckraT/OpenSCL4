//! Typed message keys for the phrases the device model sends to the window.
//!
//! A model field of type [`UiMessage`] carries a message key and up to two arguments; `ui/messages.slint` turns the
//! key back into its English source through `@tr`, so the `.po` documents translate a runtime phrase exactly like
//! static window text. Keys and arguments are internal identifiers, never UI copy: no English sentence is composed in
//! Rust. When a model field needs a phrase, add its key here, add the matching branch in `ui/messages.slint`, and add
//! that source string to the Russian document; the translation test requires exactly that for every key declared
//! here.
//!
//! A phrase that quotes a word inside its sentence takes that word as another key: the [`SUBJECT_*`] keys name a
//! noun the window words itself, a shared setting id names the setting a failed write was about, the [`REASON_*`]
//! keys say why a link is recovering or lost, and [`PART_UNKNOWN`] words a missing value. `ui/messages.slint`'s
//! `MessageParts` global resolves those argument keys, the setting ids through the localization global (the one
//! source of a setting's name); any other argument is a technical value (a firmware version, an operating-system
//! detail) and passes through unchanged.
//!
//! The module shape is adapted from SoundcoreNext `v2.0.0` (`desktop/src/messages.rs`,
//! c1bf3e6881d2806972bf1fbe7f52fd5589997462`), GPL-3.0-or-later, Copyright (C) 2026 Soundcore research contributors;
//! the key set is the OpenSCL4 model's phrases (#317, #319). See docs/history/upstream.md.

use crate::UiMessage;

/// Why a connection attempt failed: the saved device was not found.
pub const CONNECT_NOT_FOUND: &str = "connect.not-found";
/// Why a connection attempt failed: the device did not answer in time.
pub const CONNECT_TIMED_OUT: &str = "connect.timed-out";
/// Why a connection attempt failed: the identity or the state is not recognized.
pub const CONNECT_UNIDENTIFIED: &str = "connect.unidentified";
/// A link that is being recovered; `arg0` is a [`REASON_*`] key.
pub const CONNECT_RECOVERING: &str = "connect.recovering";
/// A link that ended when recovery was exhausted; `arg0` is a [`REASON_*`] key.
pub const CONNECT_LOST: &str = "connect.lost";
/// A connection attempt failed without a cause the window has words for, and the chosen device is a speaker. The
/// sentence is the connection advice the window already shows while a speaker is not connected.
pub const CONNECT_FAILED_SPEAKER: &str = "connect.failed-speaker";
/// A connection attempt failed without a cause the window has words for, and the chosen device is a pair of
/// headphones; the same advice as [`CONNECT_FAILED_SPEAKER`] for headphones.
pub const CONNECT_FAILED_HEADPHONES: &str = "connect.failed-headphones";

/// A failed change above the page: it was refused before a frame was sent, so the device kept its previous value.
/// `arg0` is a [`SUBJECT_*`] key.
pub const ERROR_SETTING_WRITE: &str = "error.setting-write";
/// A failed change above the page: a frame may have reached the device, but no confirmed snapshot reported it.
/// `arg0` is a [`SUBJECT_*`] key.
pub const ERROR_SETTING_WRITE_UNCONFIRMED: &str = "error.setting-write-unconfirmed";

/// The subject of a failed sound-mode change.
pub const SUBJECT_SOUND_MODE: &str = "subject.sound-mode";
/// The subject of a failed equalizer-profile change.
pub const SUBJECT_EQUALIZER_PROFILE: &str = "subject.equalizer-profile";
/// The subject of a failed custom-curve change.
pub const SUBJECT_EQUALIZER_BANDS: &str = "subject.equalizer-bands";
/// The subject of a failed LDAC change.
pub const SUBJECT_LDAC: &str = "subject.ldac";
/// The subject of a failed quick-preset change: a saved preset is named by the user, so the sentence names the noun
/// and the model keeps the user's own text out of its state.
pub const SUBJECT_QUICK_PRESET: &str = "subject.quick-preset";

/// The Add device dialog's own cause for a failure none of the typed causes describe; the window's sentence is the
/// one advice that fits an unknown failure.
pub const ADD_FAILED: &str = "add.failed";

/// Why a message quotes a cause: the device did not answer in time.
pub const REASON_NO_ANSWER: &str = "reason.no-answer";
/// Why a message quotes a cause: the Bluetooth link dropped.
pub const REASON_CONNECTION_LOST: &str = "reason.connection-lost";
/// Why a message quotes a cause: the device answered with something the session cannot read.
pub const REASON_UNREADABLE_ANSWER: &str = "reason.unreadable-answer";
/// Why a message quotes a cause: the saved device was not found.
pub const REASON_DEVICE_NOT_FOUND: &str = "reason.device-not-found";
/// Why a message quotes a cause: the transport failed for another typed cause.
pub const REASON_CONNECTION_FAILED: &str = "reason.connection-failed";
/// Why a message quotes a cause: the platform has no usable Bluetooth adapter.
pub const REASON_BLUETOOTH_UNAVAILABLE: &str = "reason.bluetooth-unavailable";

/// The word for a value a sentence cannot read; any other value argument is a technical reading and passes through.
pub const PART_UNKNOWN: &str = "part.unknown";

// The probe statuses the diagnostics page will show once #333 publishes the typed probe result and #320 adds the
// page: a probe answered, timed out, answered empty, answered for another command, or answered with a bad checksum,
// and one that has not run yet. They are catalog keys only in this wave; the page's mapping from `ProbeStatus` is
// #320's, and no core API is invented here.
/// A diagnostics probe answered.
pub const DIAGNOSTICS_PROBE_DONE: &str = "diagnostics.probe.done";
/// A diagnostics probe timed out.
pub const DIAGNOSTICS_PROBE_NO_ANSWER: &str = "diagnostics.probe.no-answer";
/// A diagnostics probe answered with an empty reply.
pub const DIAGNOSTICS_PROBE_EMPTY_REPLY: &str = "diagnostics.probe.empty-reply";
/// A diagnostics probe answered with a reply for another command.
pub const DIAGNOSTICS_PROBE_UNEXPECTED: &str = "diagnostics.probe.unexpected";
/// A diagnostics probe's reply had a bad checksum.
pub const DIAGNOSTICS_PROBE_BAD_CHECKSUM: &str = "diagnostics.probe.bad-checksum";
/// A diagnostics probe has not run yet.
pub const DIAGNOSTICS_PROBE_WAITING: &str = "diagnostics.probe.waiting";

/// A message with a key and its two arguments; pass `""` for an unused one.
pub fn with_args(key: &'static str, arg0: &str, arg1: &str) -> UiMessage {
    UiMessage {
        key: key.into(),
        arg0: arg0.into(),
        arg1: arg1.into(),
    }
}

/// The empty message: the model has nothing to explain.
pub fn empty() -> UiMessage {
    with_args("", "", "")
}

/// Why a connection attempt failed: the saved device was not found.
pub fn connect_not_found() -> UiMessage {
    with_args(CONNECT_NOT_FOUND, "", "")
}

/// Why a connection attempt failed: the device did not answer in time.
pub fn connect_timed_out() -> UiMessage {
    with_args(CONNECT_TIMED_OUT, "", "")
}

/// Why a connection attempt failed: the identity or the state is not recognized.
pub fn connect_unidentified() -> UiMessage {
    with_args(CONNECT_UNIDENTIFIED, "", "")
}

/// A recovering link, quoting the [`REASON_*`] key it started from.
pub fn connect_recovering(reason: &'static str) -> UiMessage {
    with_args(CONNECT_RECOVERING, reason, "")
}

/// A link that ended, quoting the [`REASON_*`] key it started from.
pub fn connect_lost(reason: &'static str) -> UiMessage {
    with_args(CONNECT_LOST, reason, "")
}

/// A connection failure without a typed cause the window has words for, worded as the advice its device kind needs.
pub fn connect_failed(speaker: bool) -> UiMessage {
    with_args(
        if speaker {
            CONNECT_FAILED_SPEAKER
        } else {
            CONNECT_FAILED_HEADPHONES
        },
        "",
        "",
    )
}

/// The Add device dialog's failure for a cause none of the typed causes describe.
pub fn add_failed() -> UiMessage {
    with_args(ADD_FAILED, "", "")
}

/// One diagnostics probe's state word, by the [`DIAGNOSTICS_PROBE_*`] key #333's typed status will map to.
pub fn probe_status(key: &'static str) -> UiMessage {
    with_args(key, "", "")
}

/// A rejected change above the page, quoting the [`SUBJECT_*`] key it was about.
pub fn setting_write_failure(subject: &'static str) -> UiMessage {
    with_args(ERROR_SETTING_WRITE, subject, "")
}

/// A change above the page that was sent but not confirmed, quoting the [`SUBJECT_*`] key it was about.
pub fn setting_write_unconfirmed(subject: &'static str) -> UiMessage {
    with_args(ERROR_SETTING_WRITE_UNCONFIRMED, subject, "")
}

#[cfg(test)]
mod tests {
    use slint::ComponentHandle;

    use super::*;

    /// Every key this module declares, so a message added without a catalog branch is caught by the translation
    /// test that reads this source file.
    const ALL_KEYS: &[&str] = &[
        CONNECT_NOT_FOUND,
        CONNECT_TIMED_OUT,
        CONNECT_UNIDENTIFIED,
        CONNECT_RECOVERING,
        CONNECT_LOST,
        CONNECT_FAILED_SPEAKER,
        CONNECT_FAILED_HEADPHONES,
        ERROR_SETTING_WRITE,
        ERROR_SETTING_WRITE_UNCONFIRMED,
        SUBJECT_SOUND_MODE,
        SUBJECT_EQUALIZER_PROFILE,
        SUBJECT_EQUALIZER_BANDS,
        SUBJECT_LDAC,
        SUBJECT_QUICK_PRESET,
        ADD_FAILED,
        REASON_NO_ANSWER,
        REASON_CONNECTION_LOST,
        REASON_UNREADABLE_ANSWER,
        REASON_DEVICE_NOT_FOUND,
        REASON_CONNECTION_FAILED,
        REASON_BLUETOOTH_UNAVAILABLE,
        PART_UNKNOWN,
        DIAGNOSTICS_PROBE_DONE,
        DIAGNOSTICS_PROBE_NO_ANSWER,
        DIAGNOSTICS_PROBE_EMPTY_REPLY,
        DIAGNOSTICS_PROBE_UNEXPECTED,
        DIAGNOSTICS_PROBE_BAD_CHECKSUM,
        DIAGNOSTICS_PROBE_WAITING,
    ];

    /// Opens the release window headlessly for one test, so the compiled Slint catalog can be asked for a phrase.
    fn with_window(test: impl FnOnce(&crate::AppWindow)) {
        struct Headless;
        impl slint::platform::Platform for Headless {
            fn create_window_adapter(
                &self,
            ) -> Result<
                std::rc::Rc<dyn slint::platform::WindowAdapter>,
                slint::platform::PlatformError,
            > {
                Ok(
                    slint::platform::software_renderer::MinimalSoftwareWindow::new(
                        slint::platform::software_renderer::RepaintBufferType::NewBuffer,
                    ),
                )
            }
        }
        crate::test_window::hold_window();
        slint::platform::set_platform(Box::new(Headless))
            .expect("this test thread's Slint context is free");
        let window = crate::AppWindow::new().expect("the window opens in tests");
        test(&window);
    }

    #[test]
    fn a_message_carries_its_key_and_both_arguments() {
        let message = with_args("example.key", "first", "second");
        assert_eq!("example.key", message.key.as_str());
        assert_eq!("first", message.arg0.as_str());
        assert_eq!("second", message.arg1.as_str());
    }

    #[test]
    fn the_empty_message_has_no_key_or_arguments() {
        assert_eq!(UiMessage::default(), empty());
        assert!(empty().key.is_empty());
    }

    /// A model field names a catalog branch and its parts; it never carries the sentence itself.
    #[test]
    fn the_message_constructors_carry_keys_not_sentences() {
        assert_eq!(
            with_args(CONNECT_RECOVERING, REASON_NO_ANSWER, ""),
            connect_recovering(REASON_NO_ANSWER)
        );
        assert_eq!(
            with_args(ERROR_SETTING_WRITE, SUBJECT_LDAC, ""),
            setting_write_failure(SUBJECT_LDAC)
        );
        assert_eq!(
            with_args(ERROR_SETTING_WRITE, SUBJECT_EQUALIZER_PROFILE, ""),
            setting_write_failure(SUBJECT_EQUALIZER_PROFILE)
        );
        assert_eq!(
            with_args(ERROR_SETTING_WRITE_UNCONFIRMED, SUBJECT_SOUND_MODE, ""),
            setting_write_unconfirmed(SUBJECT_SOUND_MODE)
        );
        assert_eq!(
            with_args(CONNECT_LOST, REASON_BLUETOOTH_UNAVAILABLE, ""),
            connect_lost(REASON_BLUETOOTH_UNAVAILABLE)
        );
        assert_eq!(
            with_args(CONNECT_FAILED_SPEAKER, "", ""),
            connect_failed(true)
        );
        assert_eq!(
            with_args(CONNECT_FAILED_HEADPHONES, "", ""),
            connect_failed(false)
        );
        assert_eq!(with_args(ADD_FAILED, "", ""), add_failed());
        assert_eq!(
            with_args(DIAGNOSTICS_PROBE_BAD_CHECKSUM, "", ""),
            probe_status(DIAGNOSTICS_PROBE_BAD_CHECKSUM)
        );
        for message in [
            connect_not_found(),
            connect_timed_out(),
            connect_unidentified(),
            connect_recovering(REASON_CONNECTION_LOST),
            connect_lost(REASON_NO_ANSWER),
            add_failed(),
            setting_write_failure(SUBJECT_EQUALIZER_BANDS),
            setting_write_unconfirmed(SUBJECT_LDAC),
        ] {
            assert!(!message.key.is_empty());
            assert!(!message.key.contains(' '), "{:?} is not a key", message.key);
            assert!(
                !message.arg0.contains(' '),
                "an argument key is an identifier, not a word: {:?}",
                message.arg0
            );
            assert!(message.arg1.is_empty());
        }
        for key in ALL_KEYS {
            assert!(!key.contains(' '), "a message key is not UI copy: {key:?}");
        }
    }

    /// The data chain the window follows at runtime, end to end: a key plus its part keys become the Russian
    /// sentence, including a phrase whose quoted setting name and reason are resolved by `MessageParts`.
    #[test]
    fn a_message_resolves_through_the_compiled_catalog_in_russian() {
        with_window(|window| {
            slint::select_bundled_translation("ru").expect("Russian is a bundled translation");
            slint::update_all_translations();
            let catalog = window.global::<crate::Messages>();
            let parts = window.global::<crate::MessageParts>();
            assert_eq!("", catalog.invoke_text(empty()).as_str());
            assert_eq!(
                "Переподключение: нет ответа. Настройки вернутся, когда устройство снова подключится.",
                catalog
                    .invoke_text(connect_recovering(REASON_NO_ANSWER))
                    .as_str()
            );
            assert_eq!(
                "Не удалось изменить «LDAC». На устройстве осталось прежнее значение.",
                catalog
                    .invoke_text(setting_write_failure(SUBJECT_LDAC))
                    .as_str()
            );
            assert_eq!(
                "Изменение «Профиль эквалайзера» отправлено, но устройство его не подтвердило. Текущее значение неизвестно.",
                catalog
                    .invoke_text(setting_write_unconfirmed(SUBJECT_EQUALIZER_PROFILE))
                    .as_str()
            );
            assert_eq!(
                "Не удалось изменить «Пользовательский профиль». На устройстве осталось прежнее значение.",
                catalog
                    .invoke_text(setting_write_failure(
                        openscq30_lib::settings::SettingId::CustomEqualizerProfile.into()
                    ))
                    .as_str(),
                "the legacy migration quotes the custom-profile setting id through the localization global"
            );
            assert_eq!(
                "Соединение завершено: Bluetooth недоступен.",
                catalog
                    .invoke_text(connect_lost(REASON_BLUETOOTH_UNAVAILABLE))
                    .as_str()
            );
            assert_eq!(
                "Проверьте, что наушники рядом и подключены к компьютеру по Bluetooth.",
                catalog.invoke_text(connect_failed(false)).as_str()
            );
            assert_eq!(
                "Попробуйте ещё раз.",
                catalog.invoke_text(add_failed()).as_str()
            );
            assert_eq!(
                "Не удалось изменить «LDAC». На устройстве осталось прежнее значение.",
                catalog.invoke_text(setting_write_failure("ldac")).as_str(),
                "a shared setting id resolves to its translated name in the quoted sentence"
            );
            assert_eq!(
                "Готово",
                catalog
                    .invoke_text(probe_status(DIAGNOSTICS_PROBE_DONE))
                    .as_str(),
                "the probe-status seam resolves through the same catalog"
            );
            assert_eq!(
                "Быстрый пресет",
                parts.invoke_subject(SUBJECT_QUICK_PRESET.into()).as_str()
            );
            assert_eq!(
                "Настройки громкости",
                parts.invoke_subject("volumeAdjustments".into()).as_str(),
                "a setting id's name comes from the localization global"
            );
            assert_eq!(
                "Настройка",
                parts.invoke_subject("not.a.setting".into()).as_str(),
                "a subject the catalogs cannot read still quotes a translated noun, never the identifier"
            );
            assert_eq!(
                "нет ответа",
                parts.invoke_reason(REASON_NO_ANSWER.into()).as_str()
            );
            assert_eq!(
                "неизвестно",
                parts.invoke_value(PART_UNKNOWN.into()).as_str()
            );
            assert_eq!(
                "38.39",
                parts.invoke_value("38.39".into()).as_str(),
                "a technical value passes through unchanged"
            );
            assert_eq!(
                "",
                catalog
                    .invoke_text(with_args("unknown.key", "", ""))
                    .as_str()
            );
            // The translation selection is process-wide, so leave the other window tests in the source language.
            slint::select_bundled_translation("en").expect("English is the source language");
            slint::update_all_translations();
        });
    }

    /// The guard for #317's other half: every English sentence the compiled catalog can return belongs to
    /// `ui/messages.slint` and the `.po` documents, and the model compiles keys instead. It covers all the failure
    /// phrases the window words itself (the connection failures, the recovering and lost links, the write-error
    /// banners, the Add dialog's generic failure) and the probe-status seam. Assembled from parts so this test's own
    /// text does not match the scan.
    #[test]
    fn english_sources_live_in_the_slint_catalog_not_in_rust() {
        let catalog = include_str!("../ui/messages.slint");
        let sources = [
            concat!(
                "The device was not found. Make sure it is turned on and ",
                "nearby."
            ),
            concat!("The device did not answer in time. Try ", "again."),
            concat!(
                "This device could not be identified. It may not be ",
                "supported by this release."
            ),
            concat!(
                "Reconnecting: {}. Settings will return when the device ",
                "reconnects."
            ),
            concat!("The connection ended: ", "{}."),
            concat!(
                "Check that your speaker is nearby and connected to this ",
                "computer by Bluetooth."
            ),
            concat!(
                "Check that your headphones are nearby and connected to ",
                "this computer by Bluetooth."
            ),
            concat!("Try ", "again."),
            concat!(
                "Could not change “{}”. The device kept its previous ",
                "value."
            ),
            concat!(
                "The change to “{}” was sent, but the device did not confirm it. Its ",
                "current value is unknown."
            ),
        ];
        for source in sources {
            assert!(
                catalog.contains(source),
                "the English source belongs in ui/messages.slint: {source}"
            );
            assert!(
                include_str!("../translations/ru/LC_MESSAGES/openscq30-desktop.po")
                    .contains(&format!("msgid \"{source}\"")),
                "the Russian document has no msgid for: {source}"
            );
        }
        for source in [
            "Done",
            "No answer",
            "Empty reply",
            "Unexpected",
            "Bad checksum",
            "Waiting…",
        ] {
            assert!(
                catalog.contains(&format!("@tr(\"{source}\")")),
                "the probe-status seam needs a catalog branch: {source}"
            );
            assert!(
                include_str!("../translations/ru/LC_MESSAGES/openscq30-desktop.po")
                    .contains(&format!("msgid \"{source}\"")),
                "the Russian document has no msgid for: {source}"
            );
        }
        for rust_source in [
            include_str!("messages.rs"),
            include_str!("pilot/app_wiring.rs"),
            include_str!("pilot/banner.rs"),
            include_str!("pilot/app_library.rs"),
            include_str!("pilot/app_catalog.rs"),
            include_str!("app/mod.rs"),
            include_str!("controller.rs"),
        ] {
            for source in sources {
                assert!(
                    !rust_source.contains(source),
                    "Rust carries a ready-made UI sentence: {source}"
                );
            }
        }
    }

    /// The structural half of the migration: the window state carries the four phrases as messages, and the string
    /// fields (and the `FailureText` fallback global that used to choose the words) are gone, so a caller cannot
    /// pass a sentence without a compiler error. This is the guard behind the #319 acceptance criterion "the old
    /// string fields are absent"; the reader-side guard is in `desktop/tests/translations.rs`.
    #[test]
    fn the_phrases_the_model_sends_are_messages_not_strings() {
        let types = include_str!("../ui/types.slint");
        for field in [
            "connection-message",
            "failure-message",
            "add-error-message",
            "error-message",
        ] {
            assert!(
                types.contains(&format!("in property <UiMessage> {field};")),
                "AppState.{field} must be a UiMessage"
            );
        }
        for retired in [
            "in property <string> connection-reason;",
            "in property <string> failure-text;",
            "in property <string> add-error;",
            "in property <string> error-label;",
            "in property <bool> error-unconfirmed;",
            // The FailureText fallback's failure-kind had no reader left once the phrases became messages; the
            // banner's tone is the message key now, so the classification state must not return (#319 review).
            "in property <FailureKind> failure-kind;",
        ] {
            assert!(
                !types.contains(retired),
                "the retired state field is still declared: {retired}"
            );
        }
    }
}
