//! The button and call-button helpers of the setting catalog.

use openscl4_models::{
    Button, DeviceState, DualButton, FamilyButton, Gesture, HostDevice, ModelDriver,
};
use openscl4_session::SessionCommand;
use openscq30_lib::settings::{Setting, SettingId, Value};

use super::{ACTION_NAMES, CALL_ACTION_NAMES, CommandTranslationError, optional_select};

/// The button layout the state reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ButtonLayout {
    Family,
    Paired,
    Dual,
    Generic,
}

fn button_layout(state: &DeviceState) -> Option<ButtonLayout> {
    if state.family_buttons.is_some() {
        Some(ButtonLayout::Family)
    } else if state.paired.is_some_and(|paired| paired.buttons.is_some()) {
        Some(ButtonLayout::Paired)
    } else if state.dual_buttons.is_some() {
        // The dual-battery family reports the TWS-aware button block instead
        // of the per-side paired layout.
        Some(ButtonLayout::Dual)
    } else if state.buttons.is_some() {
        Some(ButtonLayout::Generic)
    } else {
        None
    }
}

fn button_and_gesture(setting_id: SettingId) -> Option<(Button, Gesture)> {
    use SettingId as Id;
    Some(match setting_id {
        Id::LeftSinglePress => (Button::Left, Gesture::Single),
        Id::RightSinglePress => (Button::Right, Gesture::Single),
        Id::LeftDoublePress => (Button::Left, Gesture::Double),
        Id::RightDoublePress => (Button::Right, Gesture::Double),
        Id::LeftTriplePress => (Button::Left, Gesture::Triple),
        Id::RightTriplePress => (Button::Right, Gesture::Triple),
        Id::LeftLongPress => (Button::Left, Gesture::Long),
        Id::RightLongPress => (Button::Right, Gesture::Long),
        _ => return None,
    })
}

fn family_button(setting_id: SettingId) -> Option<FamilyButton> {
    use SettingId as Id;
    Some(match setting_id {
        Id::LeftSinglePress => FamilyButton::LeftSinglePress,
        Id::RightSinglePress => FamilyButton::RightSinglePress,
        Id::LeftDoublePress => FamilyButton::LeftDoublePress,
        Id::RightDoublePress => FamilyButton::RightDoublePress,
        Id::LeftTriplePress => FamilyButton::LeftTriplePress,
        Id::RightTriplePress => FamilyButton::RightTriplePress,
        Id::LeftLongPress => FamilyButton::LeftLongPress,
        Id::RightLongPress => FamilyButton::RightLongPress,
        Id::LeftSlideUp => FamilyButton::LeftSlideUp,
        Id::RightSlideUp => FamilyButton::RightSlideUp,
        Id::LeftSlideDown => FamilyButton::LeftSlideDown,
        Id::RightSlideDown => FamilyButton::RightSlideDown,
        _ => return None,
    })
}

/// The dual-battery button of one per-button setting id.
fn dual_button(setting_id: SettingId) -> Option<DualButton> {
    use SettingId as Id;
    Some(match setting_id {
        Id::LeftSinglePress => DualButton::LeftSinglePress,
        Id::RightSinglePress => DualButton::RightSinglePress,
        Id::LeftDoublePress => DualButton::LeftDoublePress,
        Id::RightDoublePress => DualButton::RightDoublePress,
        Id::LeftLongPress => DualButton::LeftLongPress,
        Id::RightLongPress => DualButton::RightLongPress,
        _ => return None,
    })
}

/// The call-button entry of the A3330's second legacy table.
fn call_button_and_gesture(setting_id: SettingId) -> Option<(Button, Gesture)> {
    use SettingId as Id;
    Some(match setting_id {
        Id::LeftDoublePressDuringCall => (Button::Left, Gesture::Double),
        Id::RightDoublePressDuringCall => (Button::Right, Gesture::Double),
        Id::LeftLongPressDuringCall => (Button::Left, Gesture::Long),
        Id::RightLongPressDuringCall => (Button::Right, Gesture::Long),
        _ => return None,
    })
}

fn call_action_name(id: u8) -> Option<&'static str> {
    CALL_ACTION_NAMES
        .iter()
        .find(|(action_id, _)| *action_id == id)
        .map(|(_, name)| *name)
}

fn call_action_id(name: &str) -> Option<u8> {
    CALL_ACTION_NAMES
        .iter()
        .find(|(_, action_name)| action_name.eq_ignore_ascii_case(name))
        .map(|(id, _)| *id)
}

fn action_name(id: u8) -> Option<&'static str> {
    ACTION_NAMES
        .iter()
        .find(|(action_id, _)| *action_id == id)
        .map(|(_, name)| *name)
}

fn action_id(name: &str) -> Option<u8> {
    ACTION_NAMES
        .iter()
        .find(|(_, action_name)| action_name.eq_ignore_ascii_case(name))
        .map(|(id, _)| *id)
}

/// Whether the confirmed state admits a button write for this gesture.
///
/// The A3949 stores an independent action in the disconnected half of the
/// present earbud's entry, so its one-earbud writes require the confirmed host
/// side to match the gesture's side. Every other model ignores the host for
/// button writes, and with both earbuds connected the A3949 admits both sides.
/// Keeping the rule here makes the shared catalog omit the absent A3949 side
/// instead of each client guessing which rows are writable.
fn button_side_admitted(state: &DeviceState, setting_id: SettingId) -> bool {
    if state.model != ModelDriver::A3949 || state.tws_connected != Some(false) {
        return true;
    }
    let Some((button, _)) = button_and_gesture(setting_id) else {
        return true;
    };
    matches!(
        (state.host_device, button),
        (Some(HostDevice::Left), Button::Left) | (Some(HostDevice::Right), Button::Right)
    )
}

/// Builds the optional-select setting of one button action.
pub(super) fn button_setting(state: &DeviceState, setting_id: SettingId) -> Option<Setting> {
    // The A3330 call buttons are a second legacy table of the same paired
    // state, so they are read before the layout dispatch.
    if let Some(setting) = call_button_setting(state, setting_id) {
        return Some(setting);
    }
    if !button_side_admitted(state, setting_id) {
        return None;
    }
    let layout = button_layout(state)?;
    match layout {
        ButtonLayout::Family => {
            let button = family_button(setting_id)?;
            let buttons = state.family_buttons?;
            let status = buttons.status(button)?;
            let tws_connected = state.tws_connected?;
            let actions = state.model.family_button_actions(button)?;
            let options = ACTION_NAMES
                .iter()
                .filter(|(id, _)| actions.contains(id))
                .map(|(_, name)| *name)
                .collect::<Vec<_>>();
            let value = if status.is_disabled(tws_connected) {
                None
            } else {
                Some(action_name(status.action(tws_connected))?)
            };
            Some(optional_select(&options, value))
        }
        ButtonLayout::Paired => {
            let (button, gesture) = button_and_gesture(setting_id)?;
            let paired = state.paired?;
            let buttons = paired.buttons?;
            let status = buttons.status(button, gesture)?;
            let tws_connected = paired.tws.connected?;
            let options = ACTION_NAMES
                .iter()
                .filter(|(id, _)| {
                    state
                        .model
                        .paired_button_action_supported(button, gesture, *id)
                })
                .map(|(_, name)| *name)
                .collect::<Vec<_>>();
            let value = status.action(tws_connected).and_then(action_name);
            Some(optional_select(&options, value))
        }
        ButtonLayout::Dual => {
            let button = dual_button(setting_id)?;
            state.tws_status?;
            let options = state
                .model
                .dual_button_actions(button)
                .iter()
                .filter_map(|id| action_name(*id))
                .collect::<Vec<_>>();
            let value = state.dual_button_action(button).and_then(action_name);
            Some(optional_select(&options, value))
        }
        ButtonLayout::Generic => {
            let (button, gesture) = button_and_gesture(setting_id)?;
            let buttons = state.buttons?;
            let status = buttons.status(button, gesture)?;
            if status.enabled() == Some(false) {
                // The legacy command layer hides a disabled button; enabling
                // it needs the two-frame sequence of one session write.
                return None;
            }
            let tws_connected = if status.packed() {
                state.tws_connected?
            } else {
                state.tws_connected.unwrap_or(true)
            };
            let actions = state.model.button_actions()?;
            let options = ACTION_NAMES
                .iter()
                .filter(|(id, _)| actions.contains(id))
                .map(|(_, name)| *name)
                .collect::<Vec<_>>();
            let value = action_name(status.action(tws_connected));
            Some(optional_select(&options, value))
        }
    }
}

pub(super) fn button_command(
    state: &DeviceState,
    setting_id: SettingId,
    value: &Value,
) -> Result<Option<SessionCommand>, CommandTranslationError> {
    if !button_side_admitted(state, setting_id) {
        return Err(CommandTranslationError);
    }
    let Some(layout) = button_layout(state) else {
        return Ok(None);
    };
    let family = if layout == ButtonLayout::Family {
        family_button(setting_id)
    } else {
        None
    };
    let dual = if layout == ButtonLayout::Dual {
        dual_button(setting_id)
    } else {
        None
    };
    let generic = if layout == ButtonLayout::Family || layout == ButtonLayout::Dual {
        None
    } else {
        button_and_gesture(setting_id)
    };
    if family.is_none() && dual.is_none() && generic.is_none() {
        return Ok(None);
    }
    let action = match value.try_as_optional_str() {
        Ok(Some(name)) => Some(action_id(name).ok_or(CommandTranslationError)?),
        Ok(None) => None,
        Err(_) => return Err(CommandTranslationError),
    };
    Ok(Some(if let Some(button) = family {
        SessionCommand::SetFamilyButtonAction { button, action }
    } else if let Some(button) = dual {
        SessionCommand::SetDualButtonAction { button, action }
    } else if let Some((button, gesture)) = generic {
        SessionCommand::SetButtonAction {
            button,
            gesture,
            action,
        }
    } else {
        return Ok(None);
    }))
}

/// Builds the optional-select setting of one A3330 call-button action.
pub(super) fn call_button_setting(state: &DeviceState, setting_id: SettingId) -> Option<Setting> {
    let (button, gesture) = call_button_and_gesture(setting_id)?;
    let paired = state.paired?;
    let status = paired.call_buttons?.status(button, gesture)?;
    let tws_connected = paired.tws.connected?;
    let options = CALL_ACTION_NAMES
        .iter()
        .filter(|(id, _)| {
            state
                .model
                .call_button_action_supported(button, gesture, *id)
        })
        .map(|(_, name)| *name)
        .collect::<Vec<_>>();
    let value = status.action(tws_connected).and_then(call_action_name);
    Some(optional_select(&options, value))
}

pub(super) fn call_button_command(
    state: &DeviceState,
    setting_id: SettingId,
    value: &Value,
) -> Result<Option<SessionCommand>, CommandTranslationError> {
    let Some((button, gesture)) = call_button_and_gesture(setting_id) else {
        return Ok(None);
    };
    if call_button_setting(state, setting_id).is_none() {
        return Err(CommandTranslationError);
    }
    let action = match value.try_as_optional_str() {
        Ok(Some(name)) => Some(call_action_id(name).ok_or(CommandTranslationError)?),
        Ok(None) => None,
        Err(_) => return Err(CommandTranslationError),
    };
    Ok(Some(SessionCommand::SetCallButtonAction {
        button,
        gesture,
        action,
    }))
}
