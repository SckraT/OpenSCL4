//! The window's one error banner, the command it belongs to and the retry that repeats it.
//!
//! The banner is shared by the sound-mode scale and the equalizer page, so it must not mix their results: every
//! submission gets a [`CommandToken`] with its own banner-action id, its own submission id, the open attempt epoch
//! and connection generation it was admitted for, and the typed request it will repeat. Retry reuses the banner
//! action id of the shown failure but takes a fresh submission id, so two Retry clicks in flight remain ordered
//! independently. A result only touches the banner of its own token or of an earlier banner action of the same
//! area, and a result of another attempt epoch or connection generation is ignored, so a late completion after a
//! device switch or reconnect cannot replace a current banner or make Retry repeat another request. The newest
//! terminal submission per area is remembered, so an older failure arriving after a newer success (or after the
//! newer failure was dismissed) cannot bring that area's banner and Retry back. Retry repeats the exact command
//! the shown banner belongs to, and only while that command's epoch and generation are still the shown ones.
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
    ModeSelection(super::sound_modes::ModeRequest),
    Equalizer(EqualizerSetting),
    /// Apply a device factory preset on the equalizer page.
    FactoryPreset(EqualizerSetting),
    /// A device-settings page command: a gesture, LDAC, a charging-case toggle, the case prompt language,
    /// multipoint, a reset or a remembered source.
    Setting(super::app_settings::SettingRequest),
    /// Apply a saved quick preset again, at the record revision and connection the failed attempt admitted.
    Preset(super::preset_library::PresetRequest),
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

impl RetryArea {
    fn slot(self) -> usize {
        match self {
            Self::Mode => 0,
            Self::Equalizer => 1,
            Self::Settings => 2,
            Self::Presets => 3,
            Self::Profile => 4,
        }
    }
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

/// The identity of one typed request: its banner/retry id, the attempt epoch and connection generation that
/// admitted it, the id of this actual submission (fresh for each Retry) and what Retry re-submits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CommandToken {
    /// The shown banner action this token belongs to; Retry keeps it.
    banner_id: u64,
    /// One actual submission of the banner action; initial submit and every Retry click get a fresh value.
    submission: u64,
    epoch: u64,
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

    /// The open attempt this command was admitted for.
    pub(super) fn epoch(&self) -> u64 {
        self.epoch
    }
}

/// The failure currently shown by the banner.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Shown {
    token: CommandToken,
    tone: FailureTone,
    subject: &'static str,
}

/// The banner state without a window, so the identity rules are testable without a Slint window.
#[derive(Debug, Default)]
struct BannerState {
    next_banner_id: u64,
    next_submission: u64,
    /// The open attempt epoch the window currently shows; a result of another attempt is stale.
    epoch: u64,
    /// The connection generation the window currently shows; a result of another generation is stale.
    generation: u64,
    shown: Option<Shown>,
    /// The newest successful submission id per area of this attempt/generation, so an older late failure
    /// cannot return the banner a newer success already resolved.
    latest_success: [Option<u64>; 5],
    /// The newest terminal submission id per area of this attempt/generation (success, shown failure or a
    /// manually dismissed failure), so an older late failure cannot return the banner a newer result resolved.
    latest_terminal: [Option<u64>; 5],
}

impl BannerState {
    /// Starts one typed request and returns the identity its result and retry will use.
    ///
    /// A retry is a new submission of the shown banner action: it keeps the banner id but gets a fresh submission
    /// id from [`Self::retry`], so ordering its result against other Retry clicks never reuses an id.
    fn submit(&mut self, generation: u64, action: RetryAction) -> CommandToken {
        let token = CommandToken {
            banner_id: self.next_banner_id,
            submission: self.next_submission,
            epoch: self.epoch,
            generation,
            action,
        };
        self.next_banner_id += 1;
        self.next_submission += 1;
        token
    }

    /// Starts a new open attempt: every token of the previous attempt is stale.
    ///
    /// Returns whether a shown banner was dropped. Success watermarks of the previous attempt are forgotten.
    fn set_epoch(&mut self, epoch: u64) -> bool {
        if epoch == self.epoch {
            return false;
        }
        self.epoch = epoch;
        self.latest_success = [None; 5];
        self.latest_terminal = [None; 5];
        self.shown.take().is_some()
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
        self.latest_success = [None; 5];
        self.latest_terminal = [None; 5];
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
        let Some(shown) = self.shown.take() else {
            return false;
        };
        let slot = shown.token.action.area().slot();
        self.latest_terminal[slot] = Some(
            self.latest_terminal[slot].map_or(shown.token.submission, |sub| {
                shown.token.submission.max(sub)
            }),
        );
        true
    }

    /// Only commands from the same area supersede this operation. Another
    /// area's notice can own the banner while this result still matters in the panel.
    fn superseded(&self, token: &CommandToken) -> bool {
        let slot = token.action.area().slot();
        self.latest_success[slot].is_some_and(|id| id >= token.submission)
            || self.latest_terminal[slot].is_some_and(|id| id > token.submission)
    }

    /// Shows the typed failure of one request.
    ///
    /// A stale generation is ignored. An older request does not replace the banner of a newer one that already
    /// failed, so a late completion cannot take the user's Retry back to an already superseded command.
    fn fail(&mut self, token: CommandToken, tone: FailureTone) -> bool {
        let subject = token.action.subject();
        self.fail_with_subject(token, tone, subject)
    }

    fn fail_with_subject(
        &mut self,
        token: CommandToken,
        tone: FailureTone,
        subject: &'static str,
    ) -> bool {
        if token.epoch != self.epoch || token.generation != self.generation {
            return false;
        }
        let slot = token.action.area().slot();
        if self.superseded(&token) {
            return false;
        }
        if self
            .shown
            .as_ref()
            .is_some_and(|shown| shown.token.banner_id > token.banner_id)
        {
            return false;
        }
        let submission = token.submission;
        let failure = Shown {
            token,
            tone,
            subject,
        };
        let changed = self.shown.as_ref() != Some(&failure);
        self.shown = Some(failure);
        self.latest_terminal[slot] =
            Some(self.latest_terminal[slot].map_or(submission, |latest| submission.max(latest)));
        changed
    }

    /// Resolves the banner of the request that just succeeded.
    ///
    /// Only the same request (a retry keeps its identity) or an earlier one of the same area is resolved; another
    /// area's banner, and the newer failure of a command this success cannot confirm, stay. A success of an
    /// older submission never clears a failure of a newer terminal submission of the same area.
    fn succeed(&mut self, token: CommandToken) -> bool {
        if token.epoch != self.epoch || token.generation != self.generation {
            return false;
        }
        let slot = token.action.area().slot();
        let newer_terminal =
            self.latest_terminal[slot].is_some_and(|latest| latest > token.submission);
        self.latest_success[slot] = Some(
            self.latest_success[slot]
                .map_or(token.submission, |latest| token.submission.max(latest)),
        );
        self.latest_terminal[slot] = Some(
            self.latest_terminal[slot]
                .map_or(token.submission, |latest| token.submission.max(latest)),
        );
        if !newer_terminal
            && self.shown.as_ref().is_some_and(|shown| {
                shown.token.action.area() == token.action.area()
                    && shown.token.banner_id <= token.banner_id
            })
        {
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

    /// Invalidates the shown banner of `area` after a newer confirmed value made its command stale. Older
    /// submissions of that area may no longer show a banner, while a subsequent command gets a fresh id.
    fn invalidate_area(&mut self, generation: u64, area: RetryArea) -> bool {
        if generation != self.generation {
            return false;
        }
        let Some(submission) = self
            .shown
            .as_ref()
            .filter(|shown| shown.token.action.area() == area)
            .map(|shown| shown.token.submission)
        else {
            return false;
        };
        let slot = area.slot();
        let watermark = submission.saturating_add(1);
        self.latest_terminal[slot] =
            Some(self.latest_terminal[slot].map_or(watermark, |latest| latest.max(watermark)));
        self.shown = None;
        true
    }

    /// The command the shown banner's Retry repeats, while the window still shows its generation.
    ///
    /// Each call is one actual Retry click: it keeps the shown banner's id/action/epoch/generation but takes a
    /// fresh submission id, and the shown token is updated to it so a retry-path `dismiss_token` still compares
    /// equal. A later completion of any earlier submission of this banner remains ordered by its own submission.
    fn retry(&mut self, generation: u64) -> Option<CommandToken> {
        let shown = self.shown.as_ref()?;
        if shown.token.epoch != self.epoch
            || shown.token.generation != generation
            || generation != self.generation
        {
            return None;
        }
        let submission = self.next_submission;
        self.next_submission += 1;
        let token = CommandToken {
            submission,
            ..shown.token.clone()
        };
        if let Some(shown) = self.shown.as_mut() {
            shown.token.submission = submission;
        }
        Some(token)
    }

    /// Clears the shown banner only when it still belongs to the exact command `token` identifies.
    ///
    /// A stale retry resolves its own failure without disturbing a newer command's banner or another area.
    fn dismiss_token(&mut self, token: &CommandToken) -> bool {
        if token.epoch != self.epoch || token.generation != self.generation {
            return false;
        }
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

    /// Retires the shown banner only when it retries the failed tray mode selection `key`. A newer
    /// mode banner of another key (or another area) stays; the retired token's late duplicate cannot
    /// return, while fresh submissions keep their ids above the recorded watermark.
    fn clear_mode_selection(&mut self, generation: u64, key: &str) -> bool {
        if generation != self.generation {
            return false;
        }
        let Some(shown) = self.shown.as_ref() else {
            return false;
        };
        let matches = matches!(
            shown.token.action(),
            RetryAction::ModeSelection(request) if request.tray_key() == Some(key)
        );
        if !matches {
            return false;
        }
        let submission = shown.token.submission;
        let slot = RetryArea::Mode.slot();
        let watermark = submission.saturating_add(1);
        self.latest_terminal[slot] =
            Some(self.latest_terminal[slot].map_or(watermark, |latest| latest.max(watermark)));
        self.shown = None;
        true
    }

    /// Abandons the request `token` repeats without sending it: the shown banner is dropped and the
    /// area's terminal watermark passes this retry, so a late result of an older in-flight submission
    /// cannot bring the abandoned banner back. The next command's fresh submission remains allowed.
    fn abandon_token(&mut self, token: &CommandToken) -> bool {
        if token.epoch != self.epoch || token.generation != self.generation {
            return false;
        }
        let slot = token.action.area().slot();
        let watermark = token.submission.saturating_add(1);
        self.latest_terminal[slot] =
            Some(self.latest_terminal[slot].map_or(watermark, |latest| latest.max(watermark)));
        if self.shown.as_ref().is_some_and(|shown| {
            shown.token.banner_id == token.banner_id
                && shown.token.epoch == token.epoch
                && shown.token.generation == token.generation
                && shown.token.action == token.action
        }) {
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

    /// The action the shown banner retries, without spending a fresh retry submission for a click
    /// the backend will refuse before dispatching anything.
    pub(super) fn retry_action(&self, generation: u64) -> Option<RetryAction> {
        let state = self.lock();
        let shown = state.shown.as_ref()?;
        if shown.token.epoch != state.epoch
            || shown.token.generation != generation
            || generation != state.generation
        {
            return None;
        }
        Some(shown.token.action.clone())
    }

    /// Starts a new open attempt: every token and shown banner of the previous attempt becomes stale.
    pub(super) fn set_epoch(&self, window: &AppWindow, epoch: u64) {
        let mut state = self.lock();
        if state.set_epoch(epoch) {
            publish(window, &state);
        }
    }

    /// Applies the generation of a session snapshot and hides a banner it no longer describes.
    pub(super) fn apply_generation(&self, window: &AppWindow, generation: u64) {
        let mut state = self.lock();
        if state.apply_generation(generation) {
            publish(window, &state);
        }
    }

    pub(super) fn superseded(&self, token: &CommandToken) -> bool {
        let state = self.lock();
        // Retrying keeps the banner id but takes a fresh submission.
        // A queued result cannot settle the newer wait on that banner.
        state.superseded(token)
            || state.shown.as_ref().is_some_and(|shown| {
                shown.token.action.area() == token.action.area()
                    && shown.token.submission > token.submission
            })
    }

    /// Shows a typed failure in the window's existing banner.
    pub(super) fn fail(&self, window: &AppWindow, token: CommandToken, tone: FailureTone) {
        let mut state = self.lock();
        if state.fail(token, tone) {
            publish(window, &state);
        }
    }

    /// A preset can identify the field it could not confirm. The field and
    /// retry target belong to the same failure, even after retranslation.
    pub(super) fn fail_preset(
        &self,
        window: &AppWindow,
        token: CommandToken,
        tone: FailureTone,
        field: Option<&'static str>,
    ) {
        let Some(subject) = field else {
            return self.fail(window, token, tone);
        };
        let mut state = self.lock();
        if state.fail_with_subject(token, tone, subject) {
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

    /// Invalidates a stale mode banner after a newer confirmed sound mode replaced its failed command.
    pub(super) fn clear_mode(&self, window: &AppWindow, generation: u64) {
        let mut state = self.lock();
        if state.invalidate_area(generation, RetryArea::Mode) {
            publish(window, &state);
        }
    }

    /// A tray retry has its own token. When a confirmed mode change retires
    /// that retry, it also retires its earlier banner, never a later request.
    pub(super) fn retire_mode_through(&self, window: &AppWindow, token: &CommandToken) {
        let mut state = self.lock();
        if token.epoch == state.epoch
            && state
                .shown
                .as_ref()
                .is_some_and(|shown| shown.token.submission <= token.submission)
            && state.invalidate_area(token.generation, RetryArea::Mode)
        {
            publish(window, &state);
        }
    }

    /// Retires only a Mode banner that retries the given failed tray selection `key`.
    pub(super) fn clear_mode_selection(&self, window: &AppWindow, generation: u64, key: &str) {
        let mut state = self.lock();
        if state.clear_mode_selection(generation, key) {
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

    /// Dismisses a stale request without repeating it and raises the area's terminal watermark.
    pub(super) fn abandon_token(&self, window: &AppWindow, token: &CommandToken) {
        let mut state = self.lock();
        if state.abandon_token(token) {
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
            failure_message(shown.tone, shown.subject)
        });
    app.set_error_message(message);
}

/// The catalog message of a failed change, for the banner and for a page that names a more precise subject.
fn failure_message(tone: FailureTone, subject: &'static str) -> crate::UiMessage {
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

    use crate::bindings::test_fixtures::a3954_state;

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

    /// Whether two tokens name the same shown banner action, independent of their submission ids.
    fn same_banner(left: &CommandToken, right: &CommandToken) -> bool {
        left.banner_id == right.banner_id
            && left.epoch == right.epoch
            && left.generation == right.generation
            && left.action == right.action
    }

    /// Asserts that the shown failure banner still names `expected`'s banner action.
    fn assert_shown(state: &BannerState, expected: &CommandToken) {
        let shown = state.shown.as_ref().expect("a failure banner is shown");
        assert!(
            same_banner(&shown.token, expected),
            "the shown token {:?} is not the expected banner {:?}",
            shown.token,
            expected
        );
    }

    #[test]
    fn a_finished_command_keeps_its_own_retry_while_another_is_queued() {
        let mut state = BannerState::default();
        state.apply_generation(1);
        let a = state.submit(1, mode(3));
        let b = state.submit(1, mode(9));
        // B is queued when A's failure arrives: the banner is A's and Retry must repeat A, not B.
        assert!(state.fail(a.clone(), FailureTone::Refused));
        let retried = state.retry(1).expect("the shown failure offers Retry");
        assert!(same_banner(&a, &retried));
        assert_eq!(mode(3), retried.action());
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
        assert_shown(&state, &b);
    }

    #[test]
    fn a_mode_result_does_not_touch_an_equalizer_banner_and_the_other_way_round() {
        let mut state = BannerState::default();
        state.apply_generation(1);
        let eq = failed(&mut state, equalizer(30), FailureTone::Refused);
        let mode_token = state.submit(1, mode(3));
        assert!(!state.succeed(mode_token));
        assert_shown(&state, &eq);

        let mode = failed(&mut state, mode(3), FailureTone::Refused);
        assert!(!state.succeed(eq.clone()));
        assert_shown(&state, &mode);
    }

    #[test]
    fn a_late_result_after_a_reconnect_is_ignored() {
        let mut state = BannerState::default();
        state.apply_generation(1);
        let old = state.submit(1, mode(3));
        assert!(state.fail(old.clone(), FailureTone::Refused));
        assert_shown(&state, &old);
        // The device reconnected: generation 2 is shown now, and the banner of generation 1 is gone.
        assert!(state.apply_generation(2));
        assert_eq!(None, state.retry(2));
        assert!(!state.fail(old, FailureTone::Refused));
        assert_eq!(None, state.retry(2));
        let fresh = state.submit(2, mode(4));
        assert!(state.fail(fresh.clone(), FailureTone::Unconfirmed));
        assert_shown(&state, &fresh);
    }

    #[test]
    fn a_retry_keeps_the_banner_identity_with_a_fresh_submission_so_its_success_resolves_the_banner()
     {
        let mut state = BannerState::default();
        state.apply_generation(1);
        let token = failed(&mut state, mode(3), FailureTone::Refused);
        let retried = state.retry(1).expect("the refused request stays retryable");
        assert!(same_banner(&token, &retried));
        assert_ne!(
            token.submission, retried.submission,
            "every actual Retry click is a fresh submission"
        );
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
        assert_shown(&state, &eq);
        // A newer equalizer value was accepted: it resolves the page's older refusal banner.
        assert!(state.clear_area(1, RetryArea::Equalizer));
        assert_eq!(None, state.retry(1));

        // A mode banner is not the equalizer page's, and the other way round.
        let mode = failed(&mut state, mode(3), FailureTone::Refused);
        assert!(!state.clear_area(1, RetryArea::Equalizer));
        assert_shown(&state, &mode);
        let eq = failed(&mut state, equalizer(40), FailureTone::Refused);
        assert_shown(&state, &eq);
        assert!(!state.clear_area(1, RetryArea::Mode));
        assert_shown(&state, &eq);
        // A clear from another generation cannot drop a banner of the shown one.
        assert!(!state.clear_area(2, RetryArea::Equalizer));
        assert_shown(&state, &eq);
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
        assert_shown(&state, &preset);

        // A mode tile's request is another area and does not replace the preset banner.
        let mode_selection = failed(
            &mut state,
            RetryAction::ModeSelection(super::super::sound_modes::ModeRequest::Ambient(
                SoundMode::NoiseCanceling,
            )),
            FailureTone::Refused,
        );
        assert_eq!(RetryArea::Mode, mode_selection.action.area());
        assert_eq!(
            crate::messages::SUBJECT_SOUND_MODE,
            mode_selection.action.subject()
        );
        assert_shown(&state, &mode_selection);
        assert_eq!(RetryArea::Equalizer, preset.action.area());
    }

    fn saved_preset_request(name: &str, preset_revision: u64) -> RetryAction {
        RetryAction::Preset(super::super::preset_library::PresetRequest {
            model: openscl4_models::ModelDriver::A3954,
            name: name.to_owned(),
            preset_revision,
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
        assert_shown(&state, &newer);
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
        assert_shown(&state, &next);
    }

    /// S1-02: a newer success of an area remembers its place, so a late failure of an older request cannot
    /// bring that area's banner and Retry back.
    #[test]
    fn a_stale_failure_after_a_newer_success_does_not_return() {
        let mut state = BannerState::default();
        state.apply_generation(1);
        let older = state.submit(1, mode(3));
        let newer = state.submit(1, mode(9));
        let _ = state.succeed(newer);
        assert!(
            !state.fail(older.clone(), FailureTone::Refused),
            "an older failure after a newer success of the same area must not show the banner again"
        );
        assert_eq!(None, state.retry(1));

        // A failure newer than an earlier success is still shown normally.
        let old_success = state.submit(1, mode(2));
        let _ = state.succeed(old_success);
        let new_failure = state.submit(1, mode(7));
        assert!(state.fail(new_failure.clone(), FailureTone::Unconfirmed));
        assert_shown(&state, &new_failure);
        assert!(state.dismiss());

        // Another area's success is not this area's watermark.
        let old_equalizer = state.submit(1, equalizer(30));
        let newer_mode = state.submit(1, mode(4));
        let _ = state.succeed(newer_mode);
        assert!(state.fail(old_equalizer.clone(), FailureTone::Refused));
        assert_shown(&state, &old_equalizer);
    }

    #[test]
    fn an_old_epoch_token_cannot_show_clear_or_be_retried_after_an_attempt_switch() {
        let mut state = BannerState::default();
        state.apply_generation(1);
        let old = state.submit(1, mode(3));
        assert!(state.fail(old.clone(), FailureTone::Refused));
        assert!(state.retry(1).is_some());

        // A new attempt epoch drops the shown banner and every token of the previous attempt.
        assert!(state.set_epoch(1));
        assert_eq!(None, state.retry(1));
        assert!(!state.fail(old.clone(), FailureTone::Unconfirmed));
        assert_eq!(None, state.retry(1));
        let new = state.submit(1, mode(9));
        assert!(state.fail(new.clone(), FailureTone::Unconfirmed));
        assert_shown(&state, &new);

        // A stale completion cannot clear the new attempt's banner, dismiss it or become a watermark.
        let watermark_before = state.latest_terminal[RetryArea::Mode.slot()];
        assert!(!state.succeed(old.clone()));
        assert_shown(&state, &new);
        assert_eq!(
            watermark_before,
            state.latest_terminal[RetryArea::Mode.slot()],
            "a stale epoch success must not update the watermark"
        );
        assert!(!state.dismiss_token(&old));
        assert!(state.dismiss_token(&new));
        assert_eq!(None, state.retry(1));
        let fresh = state.submit(1, mode(4));
        assert!(
            state.fail(fresh.clone(), FailureTone::Refused),
            "a success of the previous epoch is not a watermark for the new attempt"
        );
        assert_shown(&state, &fresh);
    }

    #[test]
    fn a_stale_generation_success_does_not_update_the_watermark_or_clear_a_current_banner() {
        let mut state = BannerState::default();
        state.apply_generation(1);
        let old_success = state.submit(1, mode(2));
        let _ = state.succeed(old_success);
        state.apply_generation(2);
        let stale = state.submit(1, mode(3));
        let current = state.submit(2, mode(4));
        assert!(state.fail(current.clone(), FailureTone::Refused));
        let watermark_before = state.latest_terminal[RetryArea::Mode.slot()];
        assert!(!state.succeed(stale));
        assert_eq!(
            watermark_before,
            state.latest_terminal[RetryArea::Mode.slot()],
            "a stale generation success must not update the watermark"
        );
        assert_shown(&state, &current);
    }

    /// R6-01: Retry reuses the shown banner action id, so the watermark must order actual submissions. A
    /// second Retry click while the first is in flight is a newer submission; its real failure is not
    /// suppressed by the first retry's success.
    #[test]
    fn a_double_retry_keeps_the_second_real_failure_visible() {
        let mut state = BannerState::default();
        state.apply_generation(1);
        let initial = state.submit(1, mode(3));
        assert!(state.fail(initial.clone(), FailureTone::Refused));
        let first_retry = state.retry(1).expect("the shown failure offers Retry");
        let second_retry = state
            .retry(1)
            .expect("a second Retry click while the first is in flight");
        assert_ne!(
            first_retry, second_retry,
            "each actual Retry click must be its own submission"
        );
        assert_ne!(
            first_retry.submission, second_retry.submission,
            "the retry submissions have distinct submission ids"
        );
        assert!(
            state.succeed(first_retry),
            "the first retry's success resolves the shown banner"
        );
        assert!(
            state.fail(second_retry.clone(), FailureTone::Unconfirmed),
            "the second retry's real failure must not be suppressed by the first retry's success"
        );
        assert!(
            state.retry(1).is_some(),
            "the second retry's failure remains retryable"
        );
        assert!(
            !state.fail(initial, FailureTone::Refused),
            "the original failure's late duplicate is stale after the retry success"
        );
    }

    /// P3: dismissing the newer shown failure also retires older failures of that area, while a newer
    /// request's failure is still shown.
    #[test]
    fn dismissing_a_newer_failure_does_not_let_an_older_failure_return() {
        let mut state = BannerState::default();
        state.apply_generation(1);
        let older = state.submit(1, mode(3));
        let newer = state.submit(1, mode(9));
        assert!(state.fail(newer, FailureTone::Refused));
        assert!(state.dismiss());
        assert!(
            !state.fail(older, FailureTone::Unconfirmed),
            "an older failure must not return after the newer failure was dismissed"
        );
        assert_eq!(None, state.retry(1));
        let fresh = state.submit(1, mode(4));
        assert!(state.fail(fresh.clone(), FailureTone::Refused));
        assert_shown(&state, &fresh);
        assert_eq!(Some(mode(4)), state.retry(1).map(|token| token.action()));
    }

    /// R7-01: the older retry's success arrives after the newer retry already failed and its failure is
    /// shown. It must not clear that newer failure/Retry or lower the terminal watermark; the newer failure's
    /// tone may still be refreshed by a repeated result of the same submission.
    #[test]
    fn an_older_retry_success_does_not_clear_a_newer_retries_failure_banner() {
        let mut state = BannerState::default();
        state.apply_generation(1);
        let initial = state.submit(1, mode(3));
        assert!(state.fail(initial, FailureTone::Refused));
        let first_retry = state.retry(1).expect("the shown failure offers Retry");
        let second_retry = state
            .retry(1)
            .expect("a second Retry click while the first is in flight");
        assert_ne!(first_retry.submission, second_retry.submission);
        assert!(state.fail(second_retry.clone(), FailureTone::Unconfirmed));
        let slot = RetryArea::Mode.slot();
        assert_eq!(Some(second_retry.submission), state.latest_terminal[slot]);

        assert!(
            !state.succeed(first_retry.clone()),
            "an older retry success must not clear the newer retry's failure banner"
        );
        let shown = state
            .shown
            .as_ref()
            .expect("the newer retry's failure stays shown");
        assert!(same_banner(&shown.token, &second_retry));
        assert_eq!(FailureTone::Unconfirmed, shown.tone);
        assert_eq!(
            Some(second_retry.submission),
            state.latest_terminal[slot],
            "the older success must not lower the terminal watermark"
        );
        assert_eq!(
            Some(first_retry.submission),
            state.latest_success[slot],
            "the older success remains only its own success watermark"
        );
        assert!(
            state.fail(second_retry.clone(), FailureTone::Refused),
            "a repeated result of the same terminal submission may refresh its tone"
        );
        let shown = state.shown.as_ref().expect("the newer failure stays shown");
        assert!(same_banner(&shown.token, &second_retry));
        assert_eq!(FailureTone::Refused, shown.tone);
        assert_eq!(Some(second_retry.submission), state.latest_terminal[slot]);
        let retried = state
            .retry(1)
            .expect("the newer retry's failure remains retryable");
        assert_eq!(second_retry.action(), retried.action());
    }

    /// Mixed orders: another area's failure is untouched by a mode success; a newer retry success clears an
    /// older retry failure; a success while a newer retry is still pending clears the old banner but leaves
    /// the newer retry's future failure able to show.
    #[test]
    fn mixed_area_and_retry_orderings_keep_the_newest_terminal_result() {
        let mut state = BannerState::default();
        state.apply_generation(1);
        let eq = failed(&mut state, equalizer(30), FailureTone::Refused);
        let mode_initial = state.submit(1, mode(3));
        assert!(!state.succeed(mode_initial));
        assert_shown(&state, &eq);

        // Newer success r2 clears the older failure r1 of the same area.
        let mut state = BannerState::default();
        state.apply_generation(1);
        let initial = state.submit(1, mode(3));
        assert!(state.fail(initial, FailureTone::Refused));
        let r1 = state.retry(1).expect("first retry");
        let r2 = state.retry(1).expect("second retry");
        assert!(state.fail(r1.clone(), FailureTone::Unconfirmed));
        assert_shown(&state, &r1);
        assert!(
            state.succeed(r2.clone()),
            "a newer success clears the area's older failure banner"
        );
        assert_eq!(None, state.retry(1));
        assert_eq!(
            Some(r2.submission),
            state.latest_terminal[RetryArea::Mode.slot()]
        );

        // r1 succeeds while r2 is still pending: the old banner clears and a later r2 failure shows again.
        let mut state = BannerState::default();
        state.apply_generation(1);
        let initial = state.submit(1, mode(3));
        assert!(state.fail(initial, FailureTone::Refused));
        let r1 = state.retry(1).expect("first retry");
        let r2 = state.retry(1).expect("second retry");
        assert!(state.succeed(r1));
        assert_eq!(None, state.retry(1));
        assert!(state.fail(r2.clone(), FailureTone::Unconfirmed));
        assert_shown(&state, &r2);
    }

    /// Abandoning a stale Retry raises the area's terminal watermark past older in-flight submissions,
    /// so their delayed failure cannot return the dismissed banner; a fresh command is still allowed.
    #[test]
    fn abandoning_a_retry_rejects_a_late_failure_of_an_older_in_flight_submission() {
        let mut state = BannerState::default();
        state.apply_generation(1);
        let initial = state.submit(1, mode(3));
        assert!(state.fail(initial, FailureTone::Refused));
        let older_in_flight = state.retry(1).expect("the first Retry is in flight");
        let abandoned = state
            .retry(1)
            .expect("the click that finds the target confirmed");
        let _noop = state
            .retry(1)
            .expect("a second click is stamped but never dispatched");
        assert_ne!(older_in_flight.submission, abandoned.submission);
        let newer_issued = state.submit(1, mode(4));
        assert_ne!(abandoned.submission, newer_issued.submission);
        assert!(state.abandon_token(&abandoned));
        assert_eq!(None, state.shown);
        assert_eq!(None, state.retry(1));
        let slot = RetryArea::Mode.slot();
        assert_eq!(
            Some(abandoned.submission + 1),
            state.latest_terminal[slot],
            "abandoning raises the terminal watermark past the abandoned retry and its no-op stamp, not past already issued newer commands"
        );
        assert!(
            !state.fail(older_in_flight, FailureTone::Unconfirmed),
            "the older in-flight retry's delayed failure cannot bring back the abandoned banner"
        );
        assert!(
            state.fail(newer_issued.clone(), FailureTone::Refused),
            "a newer already-issued command is not suppressed by abandoning the old Retry"
        );
        assert_shown(&state, &newer_issued);
        let fresh = state.submit(1, mode(5));
        assert_eq!(
            newer_issued.submission + 1,
            fresh.submission,
            "the fresh command is the next submission after the abandoned one"
        );
        assert!(
            state.fail(fresh.clone(), FailureTone::Refused),
            "a fresh command after abandoning is still allowed to show its own failure"
        );
        assert_shown(&state, &fresh);
    }

    /// Invalidating a stale shown Mode banner records only its own submission boundary; a newer
    /// command already issued before the confirmed snapshot changed still shows its own failure.
    #[test]
    fn invalidating_a_stale_mode_banner_does_not_suppress_a_newer_issued_command() {
        let mut state = BannerState::default();
        state.apply_generation(1);
        let old = state.submit(1, mode(3));
        assert!(state.fail(old, FailureTone::Refused));
        let newer = state.submit(1, mode(9));
        assert!(state.invalidate_area(1, RetryArea::Mode));
        assert_eq!(None, state.shown);
        assert_eq!(
            Some(newer.submission),
            state.latest_terminal[RetryArea::Mode.slot()]
        );
        assert!(
            state.fail(newer.clone(), FailureTone::Refused),
            "a newer already-issued command's failure must still be shown"
        );
        assert_shown(&state, &newer);
    }

    /// Retiring an unoffered tray selection clears only its own banner and stops a late duplicate,
    /// while another newer mode banner (or a fresh command afterward) is left untouched.
    #[test]
    fn retiring_an_unoffered_tray_selection_only_clears_its_own_mode_banner() {
        use super::super::sound_modes::ModeRequest;
        use openscl4_models::SoundMode;

        let mut state = BannerState::default();
        state.apply_generation(1);
        let old = state.submit(
            1,
            RetryAction::ModeSelection(ModeRequest::Ambient(SoundMode::Normal)),
        );
        assert!(state.fail(old.clone(), FailureTone::Refused));
        assert!(state.clear_mode_selection(1, "Normal"));
        assert_eq!(None, state.shown);
        assert!(
            !state.fail(old, FailureTone::Unconfirmed),
            "a late duplicate of the retired tray failure cannot return"
        );
        let fresh = state.submit(1, mode(4));
        assert!(state.fail(fresh.clone(), FailureTone::Refused));
        assert_shown(&state, &fresh);

        let mut state = BannerState::default();
        state.apply_generation(1);
        let _older = state.submit(
            1,
            RetryAction::ModeSelection(ModeRequest::Ambient(SoundMode::Normal)),
        );
        let newer = state.submit(
            1,
            RetryAction::ModeSelection(ModeRequest::Ambient(SoundMode::Transparency)),
        );
        assert!(state.fail(newer.clone(), FailureTone::Refused));
        assert!(
            !state.clear_mode_selection(1, "Normal"),
            "retiring the old key must not clear a newer banner of another mode selection"
        );
        assert_shown(&state, &newer);
    }
}
