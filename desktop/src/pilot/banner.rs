//! The window's one error banner, the command it belongs to and the retry that repeats it.
//!
//! The banner is shared by the sound-mode scale and the equalizer page, so it must not mix their results: every
//! submission gets a [`CommandToken`] with its own id, the connection generation it was admitted for and the typed
//! request it will repeat. A result only touches the banner of its own token or of an earlier command of the same
//! area, and a result of a connection generation the window no longer shows is ignored, so a late completion after
//! a reconnect cannot replace a current banner or make Retry repeat another request. Retry repeats the exact command
//! the shown banner belongs to, and only while that command's generation is still the shown one.
//!
//! The banner also names *how* a change failed, because the wording differs: a request refused before any frame
//! (admission, availability or a full queue) leaves the device's previous value in place, while a write that may
//! have reached the device but was not confirmed by a fresh snapshot says nothing about the device's current value.

use std::sync::{Arc, Mutex, MutexGuard};

use openscl4_models::{EqualizerSetting, SoundModeSetting};
use openscl4_session::{CommandError, CommandOutcome, DispatchError};
use slint::ComponentHandle;

use crate::{AppState, AppWindow};

/// The typed request the window's Retry re-submits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum RetryAction {
    Mode(SoundModeSetting),
    /// A sound-mode page control without a position scale: an ambient mode tile or a shared sub-mode row.
    ModeSelection(super::app_modes::ModeRequest),
    Equalizer(EqualizerSetting),
    /// Apply a device factory preset on the equalizer page.
    FactoryPreset(EqualizerSetting),
    /// A device-settings page command: a gesture, LDAC, a charging-case toggle, the case prompt language,
    /// multipoint, a reset or a remembered source.
    Setting(super::app_settings::SettingRequest),
    /// Apply a saved quick preset again, at the record revision and connection the failed attempt admitted.
    Preset(super::app_library::PresetRequest),
    /// Apply a saved equalizer profile again.
    Profile(String),
}

impl RetryAction {
    /// The subject the banner sentence quotes: a noun key the window words itself, or the shared setting id whose
    /// translated name the localization global supplies. The model sends the identifier, never the sentence (#319).
    fn subject(&self) -> &'static str {
        match self {
            Self::Mode(_) | Self::ModeSelection(_) => crate::messages::SUBJECT_SOUND_MODE,
            Self::Equalizer(_) => crate::messages::SUBJECT_EQUALIZER_BANDS,
            Self::FactoryPreset(_) => crate::messages::SUBJECT_EQUALIZER_PROFILE,
            Self::Setting(request) => request.subject(),
            // A saved preset is named by the user, so the sentence quotes the noun instead of carrying the user's
            // own text through the model's state.
            Self::Preset(_) => crate::messages::SUBJECT_QUICK_PRESET,
            Self::Profile(_) => crate::messages::SUBJECT_EQUALIZER_PROFILE,
        }
    }

    /// Two requests of one area supersede each other's banner; another area's banner is left alone.
    fn area(&self) -> RetryArea {
        match self {
            Self::Mode(_) | Self::ModeSelection(_) => RetryArea::Mode,
            Self::Equalizer(_) | Self::FactoryPreset(_) => RetryArea::Equalizer,
            Self::Setting(_) => RetryArea::Settings,
            Self::Preset(_) => RetryArea::Presets,
            Self::Profile(_) => RetryArea::Profile,
        }
    }
}

/// The part of the window a typed request belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RetryArea {
    Mode,
    Equalizer,
    Settings,
    Presets,
    Profile,
}

/// Why the change the banner names did not take effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FailureTone {
    /// The request was refused before a frame was sent, so the device kept its previous value.
    Refused,
    /// A frame may have reached the device, but no confirmed snapshot reported the request; the device's current
    /// value is unknown and the window must not claim it kept the previous one.
    Unconfirmed,
}

/// The identity of one typed request: its banner/retry id, the connection generation that admitted it and what
/// Retry re-submits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CommandToken {
    id: u64,
    generation: u64,
    action: RetryAction,
}

impl CommandToken {
    /// The request this token repeats.
    pub(super) fn action(&self) -> RetryAction {
        self.action.clone()
    }

    /// The connection generation this command was admitted for.
    pub(super) fn generation(&self) -> u64 {
        self.generation
    }
}

/// The failure currently shown by the banner.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Shown {
    token: CommandToken,
    tone: FailureTone,
}

/// The banner state without a window, so the identity rules are testable without a Slint window.
#[derive(Debug, Default)]
struct BannerState {
    next_id: u64,
    /// The connection generation the window currently shows; a result of another generation is stale.
    generation: u64,
    shown: Option<Shown>,
}

impl BannerState {
    /// Starts one typed request and returns the identity its result and retry will use.
    ///
    /// A retry passes the identity of the banner it repeats instead of starting a new one, so a successful retry
    /// resolves the banner it was offered for.
    fn submit(&mut self, generation: u64, action: RetryAction) -> CommandToken {
        let token = CommandToken {
            id: self.next_id,
            generation,
            action,
        };
        self.next_id += 1;
        token
    }

    /// Takes the connection generation of a new session snapshot and drops a banner it no longer describes.
    ///
    /// Returns whether the window shows a different banner now. A connection that has not published a confirmed
    /// snapshot yet (`generation` 0) does not drop the banner of the generation it is still opening.
    fn apply_generation(&mut self, generation: u64) -> bool {
        if generation == 0 || generation == self.generation {
            return false;
        }
        self.generation = generation;
        if self
            .shown
            .as_ref()
            .is_some_and(|shown| shown.token.generation != generation)
        {
            self.shown = None;
            return true;
        }
        false
    }

    fn dismiss(&mut self) -> bool {
        self.shown.take().is_some()
    }

    /// Shows the typed failure of one request.
    ///
    /// A stale generation is ignored. An older request does not replace the banner of a newer one that already
    /// failed, so a late completion cannot take the user's Retry back to an already superseded command.
    fn fail(&mut self, token: CommandToken, tone: FailureTone) -> bool {
        if token.generation != self.generation {
            return false;
        }
        if self
            .shown
            .as_ref()
            .is_some_and(|shown| shown.token.id > token.id)
        {
            return false;
        }
        let changed = self.shown.as_ref()
            != Some(&Shown {
                token: token.clone(),
                tone,
            });
        self.shown = Some(Shown { token, tone });
        changed
    }

    /// Resolves the banner of the request that just succeeded.
    ///
    /// Only the same request (a retry keeps its identity) or an earlier one of the same area is resolved; another
    /// area's banner, and the newer failure of a command this success cannot confirm, stay.
    fn succeed(&mut self, token: CommandToken) -> bool {
        if token.generation != self.generation {
            return false;
        }
        if self.shown.as_ref().is_some_and(|shown| {
            shown.token.action.area() == token.action.area() && shown.token.id <= token.id
        }) {
            self.shown = None;
            return true;
        }
        false
    }

    /// Resolves the banner of an area whose new value was accepted, before the device confirms it.
    ///
    /// This is not a confirmation: it only removes the older banner about a request of the same area, because the
    /// page has started a newer one. The page keeps showing the confirmed snapshot separately.
    fn clear_area(&mut self, generation: u64, area: RetryArea) -> bool {
        if generation != self.generation {
            return false;
        }
        if self
            .shown
            .as_ref()
            .is_some_and(|shown| shown.token.action.area() == area)
        {
            self.shown = None;
            return true;
        }
        false
    }

    /// The command the shown banner's Retry repeats, while the window still shows its generation.
    fn retry(&self, generation: u64) -> Option<CommandToken> {
        let shown = self.shown.as_ref()?;
        (shown.token.generation == generation && generation == self.generation)
            .then(|| shown.token.clone())
    }

    /// Clears the shown banner only when it still belongs to the exact command `token` identifies.
    ///
    /// A stale retry resolves its own failure without disturbing a newer command's banner or another area.
    fn dismiss_token(&mut self, token: &CommandToken) -> bool {
        if self
            .shown
            .as_ref()
            .is_some_and(|shown| shown.token == *token)
        {
            self.shown = None;
            true
        } else {
            false
        }
    }
}

/// The window's banner, shared by the actions that submit typed requests.
#[derive(Clone)]
pub(super) struct BannerBinding {
    state: Arc<Mutex<BannerState>>,
}

impl BannerBinding {
    pub(super) fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(BannerState::default())),
        }
    }

    fn lock(&self) -> MutexGuard<'_, BannerState> {
        self.state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    pub(super) fn submit(&self, generation: u64, action: RetryAction) -> CommandToken {
        self.lock().submit(generation, action)
    }

    /// Applies the generation of a session snapshot and hides a banner it no longer describes.
    pub(super) fn apply_generation(&self, window: &AppWindow, generation: u64) {
        let mut state = self.lock();
        if state.apply_generation(generation) {
            publish(window, &state);
        }
    }

    /// Shows a typed failure in the window's existing banner.
    pub(super) fn fail(&self, window: &AppWindow, token: CommandToken, tone: FailureTone) {
        let mut state = self.lock();
        if state.fail(token, tone) {
            publish(window, &state);
        }
    }

    /// Resolves the banner of a request the session confirmed.
    pub(super) fn succeed(&self, window: &AppWindow, token: CommandToken) {
        let mut state = self.lock();
        if state.succeed(token) {
            publish(window, &state);
        }
    }

    /// Resolves an area's older banner after a newer value of it was accepted; the value is not confirmed yet.
    pub(super) fn clear_area(&self, window: &AppWindow, generation: u64, action: RetryAction) {
        let mut state = self.lock();
        if state.clear_area(generation, action.area()) {
            publish(window, &state);
        }
    }

    pub(super) fn dismiss(&self, window: &AppWindow) {
        let mut state = self.lock();
        if state.dismiss() {
            publish(window, &state);
        }
    }

    /// Fills the shown banner's words again after the window's language changed; the request it belongs to stays.
    pub(super) fn retranslate(&self, window: &AppWindow) {
        publish(window, &self.lock());
    }

    /// The command Retry repeats, or `None` when the shown banner is already resolved or from another generation.
    pub(super) fn retry(&self, generation: u64) -> Option<CommandToken> {
        self.lock().retry(generation)
    }

    /// Drops the shown banner when it still belongs to `token`; another or a newer banner stays.
    pub(super) fn dismiss_token(&self, window: &AppWindow, token: &CommandToken) {
        let mut state = self.lock();
        if state.dismiss_token(token) {
            publish(window, &state);
        }
    }
}

/// Writes the banner state into the window's `AppState`: the failed change as a catalog message, or the empty
/// message when nothing is shown. The message's key separates a refusal before a frame from a write the device did
/// not confirm, and its subject names the setting or noun the change was about (#319).
fn publish(window: &AppWindow, state: &BannerState) {
    let app = window.global::<AppState>();
    let message = state
        .shown
        .as_ref()
        .map_or_else(crate::messages::empty, |shown| {
            failure_message(shown.tone, shown.token.action.subject())
        });
    app.set_error_message(message);
}

/// The catalog message of a failed change, for the banner and for a page that names a more precise subject.
pub(super) fn failure_message(tone: FailureTone, subject: &'static str) -> crate::UiMessage {
    match tone {
        FailureTone::Refused => crate::messages::setting_write_failure(subject),
        FailureTone::Unconfirmed => crate::messages::setting_write_unconfirmed(subject),
    }
}

/// The banner tone of a command's typed end.
///
/// A confirmed outcome (`Applied`, `AlreadyInState`, `Accepted`) is not a failure. A refusal the session decides
/// before any frame is the "kept its previous value" wording; everything that may have reached the device is
/// "not confirmed", because the window cannot know what the device now holds.
pub(super) fn tone_of_outcome(
    result: &Result<CommandOutcome, CommandError>,
) -> Option<FailureTone> {
    match result {
        Ok(
            CommandOutcome::Applied(_)
            | CommandOutcome::AlreadyInState(_)
            | CommandOutcome::Accepted(_),
        ) => None,
        Ok(_) => Some(FailureTone::Unconfirmed),
        Err(CommandError::RejectedBeforeWrite(_) | CommandError::QueueTimeout) => {
            Some(FailureTone::Refused)
        }
        Err(_) => Some(FailureTone::Unconfirmed),
    }
}

/// A command the session refused synchronously (availability, not ready, queue full, closed) was never sent.
pub(super) fn tone_of_dispatch_error(_error: &DispatchError) -> FailureTone {
    FailureTone::Refused
}

#[cfg(test)]
mod tests {
    use super::*;
    use openscl4_models::{EQUALIZER_BANDS, SoundMode};
    use openscl4_session::SessionError;

    use crate::pilot::test_fixtures::a3954_state;

    fn mode(position: u8) -> RetryAction {
        RetryAction::Mode(SoundModeSetting {
            mode: SoundMode::Normal,
            position,
        })
    }

    fn equalizer(gain: i16) -> RetryAction {
        RetryAction::Equalizer(EqualizerSetting {
            preset_id: 0,
            volume_adjustments: [gain; EQUALIZER_BANDS],
        })
    }

    /// The banner of a request that failed with the given tone.
    fn failed(state: &mut BannerState, action: RetryAction, tone: FailureTone) -> CommandToken {
        let token = state.submit(state.generation, action);
        state.fail(token.clone(), tone);
        token
    }

    #[test]
    fn a_finished_command_keeps_its_own_retry_while_another_is_queued() {
        let mut state = BannerState::default();
        state.apply_generation(1);
        let a = state.submit(1, mode(3));
        let b = state.submit(1, mode(9));
        // B is queued when A's failure arrives: the banner is A's and Retry must repeat A, not B.
        assert!(state.fail(a.clone(), FailureTone::Refused));
        assert_eq!(Some(a.clone()), state.retry(1));
        assert_eq!(Some(mode(3)), state.retry(1).map(|token| token.action()));
        // A success of the queued B resolves A's older banner of the same area, but only then.
        assert!(state.succeed(b));
        assert_eq!(None, state.retry(1));
    }

    #[test]
    fn an_older_late_failure_does_not_take_the_retry_back() {
        let mut state = BannerState::default();
        state.apply_generation(1);
        let a = state.submit(1, mode(3));
        let b = state.submit(1, mode(9));
        assert!(state.fail(b.clone(), FailureTone::Refused));
        // A finishes after B already failed: the newer failure keeps the banner and the retry.
        assert!(!state.fail(a, FailureTone::Refused));
        assert_eq!(Some(b), state.retry(1));
    }

    #[test]
    fn a_mode_result_does_not_touch_an_equalizer_banner_and_the_other_way_round() {
        let mut state = BannerState::default();
        state.apply_generation(1);
        let eq = failed(&mut state, equalizer(30), FailureTone::Refused);
        let mode_token = state.submit(1, mode(3));
        assert!(!state.succeed(mode_token));
        assert_eq!(
            Some(eq.clone()),
            state.retry(1),
            "a mode success keeps the EQ banner"
        );

        let mode = failed(&mut state, mode(3), FailureTone::Refused);
        assert!(!state.succeed(eq.clone()));
        assert_eq!(
            Some(mode),
            state.retry(1),
            "an EQ result keeps the mode banner"
        );
    }

    #[test]
    fn a_late_result_after_a_reconnect_is_ignored() {
        let mut state = BannerState::default();
        state.apply_generation(1);
        let old = state.submit(1, mode(3));
        assert!(state.fail(old.clone(), FailureTone::Refused));
        assert_eq!(Some(old.clone()), state.retry(1));
        // The device reconnected: generation 2 is shown now, and the banner of generation 1 is gone.
        assert!(state.apply_generation(2));
        assert_eq!(None, state.retry(2));
        assert!(!state.fail(old, FailureTone::Refused));
        assert_eq!(None, state.retry(2));
        let fresh = state.submit(2, mode(4));
        assert!(state.fail(fresh.clone(), FailureTone::Unconfirmed));
        assert_eq!(Some(fresh), state.retry(2));
    }

    #[test]
    fn a_retry_keeps_the_identity_so_its_success_resolves_the_banner() {
        let mut state = BannerState::default();
        state.apply_generation(1);
        let token = failed(&mut state, mode(3), FailureTone::Refused);
        let retried = state.retry(1).expect("the refused request stays retryable");
        assert_eq!(token, retried);
        assert!(state.succeed(retried));
        assert_eq!(None, state.retry(1));
    }

    #[test]
    fn a_result_refused_before_a_frame_is_not_an_unconfirmed_write() {
        let rejected = Err(CommandError::RejectedBeforeWrite(
            openscl4_models::ModelError::EqualizerUnavailable,
        ));
        assert_eq!(
            Some(FailureTone::Refused),
            tone_of_outcome(&rejected),
            "a refusal before a frame leaves the device's previous value in place"
        );
        assert_eq!(
            Some(FailureTone::Refused),
            tone_of_outcome(&Err(CommandError::QueueTimeout))
        );
        assert_eq!(
            Some(FailureTone::Unconfirmed),
            tone_of_outcome(&Err(CommandError::Unconfirmed(SessionError::Closed)))
        );
        assert_eq!(
            Some(FailureTone::Unconfirmed),
            tone_of_outcome(&Err(CommandError::Disconnected))
        );
        assert_eq!(
            FailureTone::Refused,
            tone_of_dispatch_error(&DispatchError::NotReady)
        );
    }

    #[test]
    fn a_confirmed_outcome_has_no_banner() {
        let state = a3954_state();
        assert_eq!(None, tone_of_outcome(&Ok(CommandOutcome::Applied(state))));
        assert_eq!(
            None,
            tone_of_outcome(&Ok(CommandOutcome::AlreadyInState(state)))
        );
        assert_eq!(None, tone_of_outcome(&Ok(CommandOutcome::Accepted(state))));
    }

    #[test]
    fn an_accepted_value_of_an_area_only_clears_that_areas_banner() {
        let mut state = BannerState::default();
        state.apply_generation(1);
        let eq = failed(&mut state, equalizer(30), FailureTone::Refused);
        assert_eq!(Some(eq.clone()), state.retry(1));
        // A newer equalizer value was accepted: it resolves the page's older refusal banner.
        assert!(state.clear_area(1, RetryArea::Equalizer));
        assert_eq!(None, state.retry(1));

        // A mode banner is not the equalizer page's, and the other way round.
        let mode = failed(&mut state, mode(3), FailureTone::Refused);
        assert!(!state.clear_area(1, RetryArea::Equalizer));
        assert_eq!(Some(mode), state.retry(1));
        let eq = failed(&mut state, equalizer(40), FailureTone::Refused);
        assert_eq!(Some(eq.clone()), state.retry(1));
        assert!(!state.clear_area(1, RetryArea::Mode));
        assert_eq!(Some(eq.clone()), state.retry(1));
        // A clear from another generation cannot drop a banner of the shown one.
        assert!(!state.clear_area(2, RetryArea::Equalizer));
        assert_eq!(Some(eq.clone()), state.retry(1));
    }

    /// The factory-preset chip and the sound-mode page's controls are their areas' requests: a failed preset is
    /// retried as that preset, and neither area's result replaces the other's banner.
    #[test]
    fn a_factory_preset_and_a_mode_selection_keep_their_own_request() {
        use openscl4_models::SoundMode;
        use openscl4_session::EqualizerSetting;

        let mut state = BannerState::default();
        state.apply_generation(1);
        let preset_setting = EqualizerSetting {
            preset_id: 14,
            volume_adjustments: [0; EQUALIZER_BANDS],
        };
        let preset = failed(
            &mut state,
            RetryAction::FactoryPreset(preset_setting),
            FailureTone::Refused,
        );
        assert_eq!(
            crate::messages::SUBJECT_EQUALIZER_PROFILE,
            preset.action.subject(),
            "the banner names the factory preset it will repeat by a catalog key"
        );
        assert_eq!(Some(preset.clone()), state.retry(1));

        // A mode tile's request is another area and does not replace the preset banner.
        let mode_selection = failed(
            &mut state,
            RetryAction::ModeSelection(super::super::app_modes::ModeRequest::Ambient(
                SoundMode::NoiseCanceling,
            )),
            FailureTone::Refused,
        );
        assert_eq!(RetryArea::Mode, mode_selection.action.area());
        assert_eq!(
            crate::messages::SUBJECT_SOUND_MODE,
            mode_selection.action.subject()
        );
        assert_eq!(Some(mode_selection), state.retry(1));
        assert_eq!(RetryArea::Equalizer, preset.action.area());
    }

    fn saved_preset_request(name: &str, revision: u64) -> RetryAction {
        RetryAction::Preset(super::super::app_library::PresetRequest {
            model: openscl4_models::ModelDriver::A3954,
            name: name.to_owned(),
            revision,
            generation: 1,
            epoch: 0,
        })
    }

    /// A saved-preset retry is its own area and carries the record's revision; a stale token only dismisses its
    /// own shown failure, never a newer command's banner, and a new generation clears it.
    #[test]
    fn a_saved_preset_retry_is_bound_to_its_record_and_generation() {
        let mut state = BannerState::default();
        state.apply_generation(1);
        let old = failed(
            &mut state,
            saved_preset_request("Работа", 1),
            FailureTone::Refused,
        );
        assert_eq!(RetryArea::Presets, old.action.area());
        assert_eq!(crate::messages::SUBJECT_QUICK_PRESET, old.action.subject());
        let newer = failed(
            &mut state,
            saved_preset_request("Работа", 2),
            FailureTone::Unconfirmed,
        );
        assert_ne!(old, newer, "a changed record revision is a different retry");
        assert!(
            !state.dismiss_token(&old),
            "the stale token does not dismiss the newer banner"
        );
        assert_eq!(
            Some(newer.clone()),
            state.retry(1),
            "the newer record's retry stays shown"
        );
        assert!(state.dismiss_token(&newer));
        assert_eq!(None, state.retry(1));

        let failed_preset = failed(
            &mut state,
            saved_preset_request("Работа", 2),
            FailureTone::Refused,
        );
        assert!(state.apply_generation(2));
        assert_eq!(None, state.retry(2));
        assert!(
            !state.dismiss_token(&failed_preset),
            "a new generation already dropped the old banner"
        );
        let next = failed(
            &mut state,
            saved_preset_request("Работа", 2),
            FailureTone::Unconfirmed,
        );
        assert_eq!(Some(next), state.retry(2));
    }
}
