//! The family and dual button value types shared by the model drivers.

use crate::{AmbientSoundModeCycle, ButtonAction, DISABLED_ACTION, TwsStatus};

/// One physical button of the family's shared layout whose action can be
/// reassigned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FamilyButton {
    /// Left single press.
    LeftSinglePress,
    /// Right single press.
    RightSinglePress,
    /// Left double press.
    LeftDoublePress,
    /// Right double press.
    RightDoublePress,
    /// Left triple press.
    LeftTriplePress,
    /// Right triple press.
    RightTriplePress,
    /// Left long press.
    LeftLongPress,
    /// Right long press.
    RightLongPress,
    /// Left slide up, a gesture of the A3954 layout.
    LeftSlideUp,
    /// Right slide up, a gesture of the A3954 layout.
    RightSlideUp,
    /// Left slide down, a gesture of the A3954 layout.
    LeftSlideDown,
    /// Right slide down, a gesture of the A3954 layout.
    RightSlideDown,
}

impl FamilyButton {
    /// Position of this button in the canonical state order.
    pub const fn index(self) -> usize {
        match self {
            Self::LeftSinglePress => 0,
            Self::RightSinglePress => 1,
            Self::LeftDoublePress => 2,
            Self::RightDoublePress => 3,
            Self::LeftTriplePress => 4,
            Self::RightTriplePress => 5,
            Self::LeftLongPress => 6,
            Self::RightLongPress => 7,
            Self::LeftSlideUp => 8,
            Self::RightSlideUp => 9,
            Self::LeftSlideDown => 10,
            Self::RightSlideDown => 11,
        }
    }

    /// The wire side byte: left is zero and right is one.
    pub const fn side(self) -> u8 {
        match self {
            Self::LeftSinglePress
            | Self::LeftDoublePress
            | Self::LeftTriplePress
            | Self::LeftLongPress
            | Self::LeftSlideUp
            | Self::LeftSlideDown => 0,
            Self::RightSinglePress
            | Self::RightDoublePress
            | Self::RightTriplePress
            | Self::RightLongPress
            | Self::RightSlideUp
            | Self::RightSlideDown => 1,
        }
    }

    /// The stable CLI identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::LeftSinglePress => "LeftSinglePress",
            Self::RightSinglePress => "RightSinglePress",
            Self::LeftDoublePress => "LeftDoublePress",
            Self::RightDoublePress => "RightDoublePress",
            Self::LeftTriplePress => "LeftTriplePress",
            Self::RightTriplePress => "RightTriplePress",
            Self::LeftLongPress => "LeftLongPress",
            Self::RightLongPress => "RightLongPress",
            Self::LeftSlideUp => "LeftSlideUp",
            Self::RightSlideUp => "RightSlideUp",
            Self::LeftSlideDown => "LeftSlideDown",
            Self::RightSlideDown => "RightSlideDown",
        }
    }
}

/// One button entry reported by the family's shared state layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FamilyButtonStatus {
    /// The reported enabled flag of a layout that carries one flag per entry.
    pub enabled: Option<bool>,
    /// The per-TWS-half enabled flags of a layout that packs them, as the A3947
    /// and dual-battery registrations do.
    pub tws_enabled: Option<[bool; 2]>,
    /// The action id used while both earbuds are connected.
    pub connected_action: u8,
    /// The action id used while the earbuds are not connected together.
    pub disconnected_action: u8,
}

impl FamilyButtonStatus {
    /// Splits a TWS low-bits action byte into its two halves.
    pub(crate) const fn tws_low_bits(enabled: Option<bool>, byte: u8) -> Self {
        Self {
            enabled,
            tws_enabled: None,
            connected_action: byte & 0x0F,
            disconnected_action: byte >> 4,
        }
    }

    /// Builds an entry whose layout packs the enabled flags of both TWS halves
    /// into one byte, as the measured A3947 registration does.
    pub(crate) const fn tws_low_bits_with_flags(enabled: u8, byte: u8) -> Self {
        Self {
            enabled: None,
            tws_enabled: Some([enabled & 0x0F == 1, enabled >> 4 == 1]),
            connected_action: byte & 0x0F,
            disconnected_action: byte >> 4,
        }
    }

    /// The enabled flag the layout reports for the given TWS status.
    ///
    /// A layout that packs both halves answers for the selected half; a layout
    /// with one flag reports it unchanged; a layout that reports no flag leaves
    /// the flag unknown.
    pub const fn enabled(self, tws_connected: bool) -> Option<bool> {
        match (self.enabled, self.tws_enabled) {
            (Some(enabled), _) => Some(enabled),
            (None, Some(halves)) => Some(if tws_connected { halves[0] } else { halves[1] }),
            (None, None) => None,
        }
    }

    /// The action id the layout reports while both earbuds are connected, or
    /// while they are not connected together.
    pub const fn action(self, tws_connected: bool) -> u8 {
        if tws_connected {
            self.connected_action
        } else {
            self.disconnected_action
        }
    }

    /// Whether the entry reports the button as disabled.
    ///
    /// A layout with an enabled flag reports the disabled state there. A layout
    /// whose legacy registration ignores the flag encodes the disabled state in
    /// the action nibble instead: the measured disabled action id.
    pub const fn is_disabled(self, tws_connected: bool) -> bool {
        match self.enabled(tws_connected) {
            Some(enabled) => !enabled,
            None => self.action(tws_connected) == DISABLED_ACTION,
        }
    }
}

/// The family button entries a model's state reports, in canonical
/// [`FamilyButton`] order.
/// Number of button entries the canonical family layout can carry.
///
/// The shared layout lists the eight press kinds; the A3954 adds the two slide
/// gestures of each earbud, so the container has a slot for every button.
pub const FAMILY_BUTTON_COUNT: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FamilyButtonConfiguration {
    statuses: [Option<FamilyButtonStatus>; FAMILY_BUTTON_COUNT],
}

impl FamilyButtonConfiguration {
    /// An empty configuration; a model's decoder fills the entries it reports.
    pub(crate) fn new() -> Self {
        Self {
            statuses: [None; FAMILY_BUTTON_COUNT],
        }
    }

    /// Records one reported button entry.
    pub(crate) fn set(&mut self, button: FamilyButton, status: FamilyButtonStatus) {
        self.statuses[button.index()] = Some(status);
    }

    /// The reported status of one button.
    pub const fn status(self, button: FamilyButton) -> Option<FamilyButtonStatus> {
        self.statuses[button.index()]
    }
}

/// The value a fresh read-back must report for a family button write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FamilyButtonExpectation {
    /// The button the write changed.
    pub button: FamilyButton,
    /// The TWS status that selected the changed action half when the write was
    /// resolved. A read-back does not re-select the half from its own status.
    pub tws_connected: bool,
    /// The enabled flag the read-back must report for the changed TWS half, or
    /// `None` when the model's layout reports no flag. A write that enables a
    /// disabled button also carries the second `04 83` frame.
    pub enabled: Option<bool>,
    /// The expected action id in the half the write changed.
    pub action: Option<u8>,
}

/// A resolved family button write: its wire body and the value that confirms it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FamilyButtonWrite {
    pub(crate) body: Vec<u8>,
    pub(crate) enabled: Option<[u8; 3]>,
    pub(crate) expected: FamilyButtonExpectation,
}

impl FamilyButtonWrite {
    /// The `04 81` body.
    pub fn body(&self) -> &[u8] {
        &self.body
    }

    /// The optional three-byte `04 83` enabled body a layout with enabled flags
    /// needs after the action frame.
    pub const fn enabled(&self) -> Option<[u8; 3]> {
        self.enabled
    }

    /// The value a fresh state response must report for this write.
    pub const fn expected(&self) -> FamilyButtonExpectation {
        self.expected
    }
}

/// One control button of a dual-battery model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DualButton {
    /// Left earbud single press.
    LeftSinglePress,
    /// Right earbud single press.
    RightSinglePress,
    /// Left earbud double press.
    LeftDoublePress,
    /// Right earbud double press.
    RightDoublePress,
    /// Left earbud long press.
    LeftLongPress,
    /// Right earbud long press.
    RightLongPress,
}

impl DualButton {
    /// Every button in the order the state block stores them.
    pub const ALL: [Self; 6] = [
        Self::LeftSinglePress,
        Self::RightSinglePress,
        Self::LeftDoublePress,
        Self::RightDoublePress,
        Self::LeftLongPress,
        Self::RightLongPress,
    ];

    /// The button id the legacy per-button write carries.
    pub const fn button_id(self) -> u8 {
        match self {
            Self::LeftSinglePress | Self::RightSinglePress => 2,
            Self::LeftDoublePress | Self::RightDoublePress => 0,
            Self::LeftLongPress | Self::RightLongPress => 1,
        }
    }

    /// The legacy side byte: zero for the left earbud.
    pub const fn side(self) -> u8 {
        match self {
            Self::LeftSinglePress | Self::LeftDoublePress | Self::LeftLongPress => 0,
            Self::RightSinglePress | Self::RightDoublePress | Self::RightLongPress => 1,
        }
    }

    /// Whether this button reacts to a single press.
    pub const fn is_single_press(self) -> bool {
        matches!(self, Self::LeftSinglePress | Self::RightSinglePress)
    }

    pub(crate) const fn index(self) -> usize {
        match self {
            Self::LeftSinglePress => 0,
            Self::RightSinglePress => 1,
            Self::LeftDoublePress => 2,
            Self::RightDoublePress => 3,
            Self::LeftLongPress => 4,
            Self::RightLongPress => 5,
        }
    }
}

/// The TWS-aware enabled state and action ids of one dual-battery button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DualButtonStatus {
    /// Enabled flags for the connected and disconnected earbuds, when reported.
    enabled: Option<[bool; 2]>,
    /// Action ids for the connected and disconnected earbuds.
    actions: [u8; 2],
}

impl DualButtonStatus {
    pub(crate) fn decode(enabled: Option<u8>, action: u8) -> Self {
        Self {
            enabled: enabled.map(|byte| [byte & 0x0f == 1, byte >> 4 == 1]),
            actions: [action & 0x0f, action >> 4],
        }
    }

    /// The per-button write byte: the disconnected action in the high nibble.
    pub(crate) fn action_byte(self) -> u8 {
        (self.actions[1] << 4) | self.actions[0]
    }

    /// The action id for the reported TWS state.
    pub fn action(self, tws: TwsStatus) -> u8 {
        self.actions[Self::half(tws)]
    }

    /// Whether the button reacts in the reported TWS state.
    pub fn is_enabled(self, tws: TwsStatus) -> bool {
        self.enabled
            .map_or(self.action(tws) != ButtonAction::DISABLED, |enabled| {
                enabled[Self::half(tws)]
            })
    }

    /// The action the legacy reader reports, or `None` for a disabled button.
    pub fn reported_action(self, tws: TwsStatus) -> Option<u8> {
        self.is_enabled(tws)
            .then_some(self.action(tws))
            .filter(|action| *action != ButtonAction::DISABLED)
    }

    /// Sets the action for the reported TWS state, preserving the other half.
    pub(crate) fn with_current_action(self, tws: TwsStatus, action: u8) -> Self {
        let mut actions = self.actions;
        actions[Self::half(tws)] = action;
        Self { actions, ..self }
    }

    /// Sets the enabled flag for the reported TWS state, preserving the other half.
    pub(crate) fn with_current_enabled(self, tws: TwsStatus, enabled: bool) -> Self {
        let enabled_flags = self.enabled.map(|mut flags| {
            flags[Self::half(tws)] = enabled;
            flags
        });
        Self {
            enabled: enabled_flags,
            ..self
        }
    }

    /// The enabled byte the `04 83` command carries, when the model reports one.
    pub(crate) fn enabled_byte(self) -> Option<u8> {
        self.enabled
            .map(|enabled| ((enabled[1] as u8) << 4) | u8::from(enabled[0]))
    }

    fn half(tws: TwsStatus) -> usize {
        usize::from(tws.connected == Some(false))
    }
}

/// The TWS-aware button block of a dual-battery model, as decoded from its state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DualButtonConfiguration {
    /// The recorded bytes: enabled/action pairs or action bytes only.
    bytes: [u8; 12],
    /// Whether each button carries an enabled byte before its action byte.
    enabled_flags: bool,
}

impl DualButtonConfiguration {
    pub(crate) fn new(bytes: [u8; 12], enabled_flags: bool) -> Self {
        Self {
            bytes,
            enabled_flags,
        }
    }

    /// The decoded status of one button.
    pub fn status(self, button: DualButton) -> DualButtonStatus {
        let width = if self.enabled_flags { 2 } else { 1 };
        let bytes = &self.bytes[button.index() * width..][..width];
        if self.enabled_flags {
            DualButtonStatus::decode(Some(bytes[0]), bytes[1])
        } else {
            DualButtonStatus::decode(None, bytes[0])
        }
    }
}

/// One frame of a per-button write: the command and its three-byte body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonWriteFrame {
    /// The wire command that carries the body.
    pub command: [u8; 2],
    /// The three-byte body of the legacy per-button command.
    pub body: [u8; 3],
}

/// A per-button write of a dual-battery model and the status its read-back must
/// report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DualButtonWrite {
    /// The wire command that carries the first body.
    pub command: [u8; 2],
    /// The three-byte body of the first legacy per-button command.
    pub body: [u8; 3],
    /// The enabled-flag frame that follows the action frame, when the change
    /// also enables a disabled button.
    pub follow_up: Option<ButtonWriteFrame>,
    /// The complete button status, including the preserved other TWS half.
    pub expected: DualButtonStatus,
}

/// An ambient sound mode cycle write body and the value its read-back reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AmbientSoundModeCycleWrite {
    /// The one-byte body of the legacy cycle command.
    pub body: [u8; 1],
    /// The complete cycle, including the preserved other TWS variant.
    pub expected: AmbientSoundModeCycleState,
}

/// How a dual-battery model stores its ambient sound mode cycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AmbientSoundModeCycleState {
    /// One cycle shared by both TWS states.
    Shared(AmbientSoundModeCycle),
    /// Separate cycles for connected and disconnected earbuds.
    Tws {
        /// The cycle used while both earbuds are connected.
        enabled: AmbientSoundModeCycle,
        /// The cycle used while the earbuds are disconnected from each other.
        disconnected: AmbientSoundModeCycle,
    },
}
