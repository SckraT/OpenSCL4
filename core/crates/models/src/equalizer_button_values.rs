//! The equalizer constants and the button value types shared by the model drivers.

use crate::{BUTTON_COUNT, DeviceState, HostDevice, band_byte, band_gain};

/// Number of equalizer band gains in the measured models' curves.
pub const EQUALIZER_BANDS: usize = 10;

/// Lowest measured band gain, in tenths of a decibel.
pub const EQUALIZER_MIN_GAIN: i16 = -120;

/// Highest measured band gain, in tenths of a decibel.
pub const EQUALIZER_MAX_GAIN: i16 = 134;

/// An equalizer curve: the preset it belongs to and the gain of every band.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EqualizerSetting {
    /// The preset the curve belongs to, such as the custom profile marker.
    pub preset_id: u16,
    /// Band gains from the lowest band, in tenths of a decibel.
    pub volume_adjustments: [i16; EQUALIZER_BANDS],
}

impl EqualizerSetting {
    /// Whether every band gain can be sent without changing its value.
    pub fn is_writable(self) -> bool {
        self.volume_adjustments
            .iter()
            .all(|gain| (EQUALIZER_MIN_GAIN..=EQUALIZER_MAX_GAIN).contains(gain))
    }

    /// Encodes one band gain in the measured wire scale.
    pub(crate) fn band_byte(gain: i16) -> u8 {
        band_byte(gain)
    }

    /// Decodes one band gain from the measured wire scale.
    pub(crate) fn band_gain(byte: u8) -> i16 {
        band_gain(byte)
    }
}

/// One earbud side whose button is configured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// The left earbud's button.
    Left,
    /// The right earbud's button.
    Right,
}

impl Button {
    /// The legacy side byte of the per-button write: zero for the left earbud.
    pub const fn side(self) -> u8 {
        match self {
            Self::Left => 0,
            Self::Right => 1,
        }
    }

    /// The stable CLI identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Right => "Right",
        }
    }
}

/// One press gesture of a button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    /// A single press.
    Single,
    /// A double press.
    Double,
    /// A triple press.
    Triple,
    /// A long press.
    Long,
}

impl Gesture {
    /// The legacy button id byte of the per-button write.
    pub const fn button_id(self) -> u8 {
        match self {
            Self::Double => 0,
            Self::Long => 1,
            Self::Single => 2,
            Self::Triple => 5,
        }
    }

    /// The stable CLI identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Single => "Single",
            Self::Double => "Double",
            Self::Triple => "Triple",
            Self::Long => "Long",
        }
    }
}

/// Reported state of one modeled button entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonStatus {
    enabled: Option<bool>,
    action: u8,
    packed: bool,
}

impl ButtonStatus {
    /// Builds one entry from the state layout.
    ///
    /// `enabled` is `None` when the flag byte is not recognized; `packed` tells
    /// whether the action byte holds the connected and disconnected halves.
    pub(crate) const fn new(enabled: Option<bool>, action: u8, packed: bool) -> Self {
        Self {
            enabled,
            action,
            packed,
        }
    }

    /// The reported enabled flag, or `None` when the state does not report one
    /// or carries an unrecognized value.
    pub const fn enabled(self) -> Option<bool> {
        self.enabled
    }

    /// Whether the action byte packs both TWS halves.
    pub const fn packed(self) -> bool {
        self.packed
    }

    /// The action id for the reported TWS status.
    ///
    /// A single-action entry returns its one id; a packed entry returns the
    /// selected half.
    pub const fn action(self, tws_connected: bool) -> u8 {
        if !self.packed {
            return self.action;
        }
        if tws_connected {
            self.action & 0x0F
        } else {
            self.action >> 4
        }
    }

    /// The reported action byte before the TWS halves are split.
    pub const fn raw_action(self) -> u8 {
        self.action
    }
}

/// The button entries a family state reports, in the legacy press order.
///
/// The order is left double, left long, right double, right long, then left and
/// right single. The A3909 state carries only the first four entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonConfiguration {
    statuses: [Option<ButtonStatus>; BUTTON_COUNT],
}

impl ButtonConfiguration {
    /// An empty configuration; a model's decoder fills the entries it reports.
    pub(crate) const fn empty() -> Self {
        Self {
            statuses: [None; BUTTON_COUNT],
        }
    }

    /// Records one reported button entry.
    pub(crate) fn set(&mut self, button: Button, gesture: Gesture, status: ButtonStatus) {
        if let Some(index) = gesture.index(button) {
            self.statuses[index] = Some(status);
        }
    }

    /// The reported status of one button gesture.
    ///
    /// A gesture the six-entry family layout does not carry, such as the triple
    /// press of the paired layouts, reports no entry.
    pub const fn status(self, button: Button, gesture: Gesture) -> Option<ButtonStatus> {
        match gesture.index(button) {
            Some(index) => self.statuses[index],
            None => None,
        }
    }

    /// Whether the reported enabled flag of one button gesture is on.
    ///
    /// `None` means the state does not report a recognized enabled flag.
    pub fn enabled(self, button: Button, gesture: Gesture) -> Option<bool> {
        self.status(button, gesture)?.enabled()
    }

    /// The action id the device reports for one button gesture.
    ///
    /// The selected half follows the given TWS state for gestures whose legacy
    /// byte carries both halves. `None` means the state does not report a
    /// recognized action for it.
    pub fn action(self, button: Button, gesture: Gesture, tws_connected: bool) -> Option<u8> {
        let status = self.status(button, gesture)?;
        if status.enabled() == Some(false) {
            return None;
        }
        Some(status.action(tws_connected))
    }
}

impl Gesture {
    /// The entry index of this gesture in the legacy press order.
    ///
    /// The six-entry family layout has no triple press, so that gesture has no
    /// index in this order.
    pub(crate) const fn index(self, button: Button) -> Option<usize> {
        Some(match (button, self) {
            (Button::Left, Self::Double) => 0,
            (Button::Left, Self::Long) => 1,
            (Button::Right, Self::Double) => 2,
            (Button::Right, Self::Long) => 3,
            (Button::Left, Self::Single) => 4,
            (Button::Right, Self::Single) => 5,
            (_, Self::Triple) => return None,
        })
    }
}

/// A resolved button action write and the value a read-back must report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonWrite {
    pub(crate) body: [u8; 3],
    pub(crate) enabled: Option<[u8; 3]>,
    pub(crate) expected: ButtonExpectation,
}

impl ButtonWrite {
    /// The `04 81` body: the side, the button id and the action byte.
    pub const fn body(self) -> [u8; 3] {
        self.body
    }

    /// The `04 83` body that enables a disabled button after the action frame.
    ///
    /// The legacy state modifier sends the enabled flag as its own frame only
    /// when the reported flag has to change, so enabling a disabled button is
    /// this second frame and a write of an enabled button has none.
    pub const fn enabled(self) -> Option<[u8; 3]> {
        self.enabled
    }

    /// The value a fresh state response must report for this write.
    pub const fn expected(self) -> ButtonExpectation {
        self.expected
    }
}

/// The value a fresh read-back must report for a button action write.
///
/// The TWS status is the one that selected the changed action half when the
/// write was built; the read-back never re-selects a half from its own status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonExpectation {
    pub(crate) button: Button,
    pub(crate) gesture: Gesture,
    pub(crate) tws_connected: Option<bool>,
    pub(crate) action: u8,
    pub(crate) enabled: Option<bool>,
    /// The present earbud whose disconnected half was written, when the
    /// registration packs both halves and only one earbud is present.
    pub(crate) host_device: Option<HostDevice>,
}

impl ButtonExpectation {
    /// The button the write changed.
    pub const fn button(self) -> Button {
        self.button
    }

    /// The press gesture the write changed.
    pub const fn gesture(self) -> Gesture {
        self.gesture
    }

    /// The TWS status that selected the changed half, if the entry packs halves.
    pub const fn tws_connected(self) -> Option<bool> {
        self.tws_connected
    }

    /// The action id the changed half must report.
    pub const fn action(self) -> u8 {
        self.action
    }

    /// The enabled flag the read-back must report, when the write depends on it.
    ///
    /// `None` for a registration whose entries carry no enabled flag; the
    /// action byte alone then confirms the write.
    pub const fn enabled(self) -> Option<bool> {
        self.enabled
    }

    /// The action id a state reports in the changed half, if it reports it.
    pub fn observed_action(self, state: DeviceState) -> Option<u8> {
        let status = state.buttons?.status(self.button, self.gesture)?;
        Some(match self.tws_connected {
            Some(tws_connected) => status.action(tws_connected),
            None => status.raw_action(),
        })
    }

    /// Whether the state reports the requested action in the changed half.
    ///
    /// Only the half selected when the write was built is compared, matching
    /// the legacy read-back of the button the user changed.
    pub fn matches(self, state: DeviceState) -> bool {
        state.button_write_matches(self)
    }
}

/// The equalizer channels a write is confirmed against.
///
/// `left` is the requested first channel. `right` is `Some` only for a model
/// whose second channel is independently reported and required; a model whose
/// second block may be absent, is derived by the decoder, or is never reported
/// leaves it `None` and confirms through the measured first channel alone. A
/// second channel that the decoder does report must still match the request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StereoEqualizer {
    /// The curve the first equalizer channel must report, when it is confirmed.
    pub left: Option<EqualizerSetting>,
    /// The curve the second equalizer channel must report, when it is required.
    pub right: Option<EqualizerSetting>,
}

/// How a model's equalizer read-back reports its second channel.
///
/// The first channel is always required for a writable curve. This category
/// decides whether a fresh read-back must carry the second channel and whether
/// a channel the decoder derives can serve as independent evidence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EqualizerRightChannel {
    /// The model decodes a second, independently reported channel; a fresh
    /// read-back must carry the requested curve on both channels.
    Required,
    /// The state layout has a second channel block that may carry the absent
    /// marker (`FF`). Its absence does not block confirmation, but a channel
    /// that is present must carry the requested curve.
    Optional,
    /// The decoder builds the second channel from the first curve or from the
    /// preset id; it is not independent read-back evidence and does not gate
    /// confirmation.
    Derived,
    /// The model's state layout reports one channel and never fills the
    /// second one.
    NotReported,
}
