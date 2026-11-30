//! Selection of the measured model drivers supported by the pilot.

use crate::{
    ModelDriver, ModelError, RedactedSerial, a3004, a3005, a3027, a3028, a3033, a3035, a3040,
    a3116, a3933, a3944, a3945, a3947, a3948, a3949, a3953, a3955, a3957, a3959, d1301, dual,
    dual_with_peers,
};

/// Models implemented by the new session.
pub const DRIVERS: [ModelDriver; 38] = [
    ModelDriver::A3004,
    ModelDriver::A3005,
    ModelDriver::A3027,
    ModelDriver::A3028,
    ModelDriver::A3029,
    ModelDriver::A3030,
    ModelDriver::A3031,
    ModelDriver::A3033,
    ModelDriver::A3035,
    ModelDriver::A3040,
    ModelDriver::A3062,
    ModelDriver::A3116,
    ModelDriver::A3330,
    ModelDriver::A3388,
    ModelDriver::A3876,
    ModelDriver::A3909,
    ModelDriver::A3926,
    ModelDriver::A3930,
    ModelDriver::A3931,
    ModelDriver::A3933,
    ModelDriver::A3935,
    ModelDriver::A3936,
    ModelDriver::A3939,
    ModelDriver::A3944,
    ModelDriver::A3945,
    ModelDriver::A3947,
    ModelDriver::A3948,
    ModelDriver::D1301,
    ModelDriver::A3949,
    ModelDriver::A3951,
    ModelDriver::A3952,
    ModelDriver::A3953,
    ModelDriver::A3954,
    ModelDriver::A3955,
    ModelDriver::A3957,
    ModelDriver::A3959,
    ModelDriver::A3968,
    ModelDriver::D1101,
];

/// Models whose state keeps the serial at body offset 16, in registry order.
const DUAL_BATTERY_DRIVERS: [ModelDriver; 3] =
    [ModelDriver::A3936, ModelDriver::A3952, ModelDriver::A3968];

/// Finds a registered driver by its stable model code.
pub fn by_code(code: &str) -> Option<ModelDriver> {
    DRIVERS.into_iter().find(|driver| driver.code() == code)
}

pub(crate) fn identify_identity(body: &[u8]) -> Result<ModelDriver, ModelError> {
    if !matches!(body.len(), 26 | 31) {
        return Err(ModelError::InvalidIdentity);
    }
    let model = from_serial(&RedactedSerial::parse(&body[10..26])?)?;
    if body.len() == 31 && model != ModelDriver::A3954 {
        return Err(ModelError::InvalidIdentity);
    }
    Ok(model)
}

/// Identifies a model from the serial at the offset in its measured state layout.
///
/// The A3027/A3030 pair shares the A3004 state length, so their serial is
/// checked first and a body that does not carry their prefix falls through.
/// The separate-identity family has no serial in its state body, so a state
/// response alone cannot select one of its models: the A3031 state carries no
/// serial and its public code comes from the separate `01 05` identity
/// response. A body that also matches a model with a measured serial is
/// identified from that serial first: the A3949 state is 88 bytes, the same
/// length as an A3951 state with its new battery fields. The remaining family
/// bodies are rejected here, and the session keeps the model from the `01 05`
/// identity response.
pub fn identify_state(body: &[u8]) -> Result<ModelDriver, ModelError> {
    if a3027::has_confirmed_layout(body) {
        if let Ok(serial) = a3027::state_serial(body)
            && let Ok(model @ (ModelDriver::A3027 | ModelDriver::A3030)) = from_serial(&serial)
        {
            return Ok(model);
        }
        // The 61-byte A3027 state shares its length with the captured A3004
        // state, whose serial sits at body offsets 7-22. Only that serial may
        // select the A3004; any other body of this length stays unidentified
        // instead of being reported as a malformed identity.
        if body.len() == a3004::STATE_LENGTH
            && let Ok(serial) = a3004::state_serial(body)
            && from_serial(&serial) == Ok(ModelDriver::A3004)
        {
            return Ok(ModelDriver::A3004);
        }
        return Err(ModelError::UnknownModel);
    }
    if d1301::has_confirmed_layout(body) {
        return match d1301::state_serial(body) {
            Ok(serial) if serial.identifies(ModelDriver::D1301) => Ok(ModelDriver::D1301),
            _ => Err(ModelError::UnknownModel),
        };
    }
    if a3028::has_confirmed_layout(body) {
        return match from_serial(&a3028::state_serial(body)?)? {
            model @ (ModelDriver::A3028 | ModelDriver::A3029) => Ok(model),
            _ => Err(ModelError::UnknownModel),
        };
    }
    // The Liberty 4 NC and P40i do not have a recorded identity response, so
    // their measured state length and serial select the driver.
    if body.len() == a3947::STATE_LENGTH {
        return match a3947::state_serial(body).and_then(|serial| from_serial(&serial)) {
            Ok(ModelDriver::A3947) => Ok(ModelDriver::A3947),
            Ok(_) | Err(_) => Err(ModelError::UnknownModel),
        };
    }
    if body.len() == a3955::STATE_LENGTH {
        return match a3955::state_serial(body).and_then(|serial| from_serial(&serial)) {
            Ok(ModelDriver::A3955) => Ok(ModelDriver::A3955),
            Ok(_) | Err(_) => Err(ModelError::UnknownModel),
        };
    }
    // The Liberty states have distinct measured lengths, so they cannot be
    // confused with each other or with the other pilot layouts.
    if a3953::has_confirmed_layout(body) {
        return match from_serial(&a3953::state_serial(body)?)? {
            model @ ModelDriver::A3953 => Ok(model),
            _ => Err(ModelError::UnknownModel),
        };
    }
    if a3957::has_confirmed_layout(body) {
        return match from_serial(&a3957::state_serial(body)?)? {
            model @ ModelDriver::A3957 => Ok(model),
            _ => Err(ModelError::UnknownModel),
        };
    }
    // The A3933 pair carries the model serial in its own state, at the offset
    // shared by the dual-state models. Its measured body lengths are unique, so
    // the layout selects the family before any other serial offset is tried.
    if a3933::has_confirmed_layout(body) {
        return match from_serial(&a3933::state_serial(body)?)? {
            model @ (ModelDriver::A3933 | ModelDriver::A3939) => Ok(model),
            _ => Err(ModelError::UnknownModel),
        };
    }
    // The paired layouts keep their serial at offset 14 and have unique measured
    // body lengths, so the shared decoder selects them before the other serial
    // offsets are tried with a body whose length does not match.
    if let Some(model) = dual_with_peers::identify_state(body) {
        return Ok(model);
    }
    // The single-battery models carry the serial at the same state offset, so
    // the measured body length selects the family before the serial decides the
    // public code.
    match body.len() {
        a3004::STATE_LENGTH => {
            return match from_serial(&a3004::state_serial(body)?)? {
                ModelDriver::A3004 => Ok(ModelDriver::A3004),
                _ => Err(ModelError::UnknownModel),
            };
        }
        a3005::STATE_LENGTH => {
            return match from_serial(&a3005::state_serial(body)?)? {
                ModelDriver::A3005 => Ok(ModelDriver::A3005),
                _ => Err(ModelError::UnknownModel),
            };
        }
        a3033::STATE_LENGTH => {
            return match from_serial(&a3033::state_serial(body)?)? {
                ModelDriver::A3033 => Ok(ModelDriver::A3033),
                _ => Err(ModelError::UnknownModel),
            };
        }
        _ => {}
    }
    // The dual-state models carry the serial and the model prefix at the same
    // offsets, so the prefix selects the driver and the layout has to match.
    if let Some(serial) = body.get(16..32)
        && let Ok(serial) = RedactedSerial::parse(serial)
        && let Ok(model) = from_serial(&serial)
        && has_confirmed_layout(model, body)
    {
        return Ok(model);
    }
    if a3116::has_confirmed_layout(body) {
        // The A3116 state is 36 bytes, the same length as the A3909 state,
        // which carries no serial. Only the measured serial selects the A3116;
        // a body that fails or contradicts it falls through so a family state
        // body is not reported as a malformed A3116.
        if let Ok(serial) = a3116::state_serial(body)
            && serial.identifies(ModelDriver::A3116)
        {
            return Ok(ModelDriver::A3116);
        }
    }
    // The dual-battery family keeps the serial at body offset 16. The models are
    // checked before the models whose serial sits at offset 7 because their
    // confirmed bodies are long enough for that read to succeed with unrelated
    // bytes; the serial prefix decides them.
    if let Ok(serial) = dual::state_serial(body)
        && let Some(model) = DUAL_BATTERY_DRIVERS
            .into_iter()
            .find(|driver| serial.identifies(*driver))
    {
        return Ok(model);
    }
    // A3035, A3040 and A3062 keep the serial at the same state offset.
    if let Ok(serial) = a3035::state_serial(body) {
        return match from_serial(&serial) {
            Ok(model @ (ModelDriver::A3035 | ModelDriver::A3040 | ModelDriver::A3062)) => Ok(model),
            Ok(_) => Err(ModelError::UnknownModel),
            Err(error) => Err(error),
        };
    }
    // The A3040 state is longer than the A3035 body; only its own length carries
    // the measured serial position.
    if let Ok(serial) = a3040::state_serial(body) {
        return match from_serial(&serial) {
            Ok(ModelDriver::A3040) => Ok(ModelDriver::A3040),
            Ok(_) => Err(ModelError::UnknownModel),
            Err(error) => Err(error),
        };
    }
    if a3949::state_serial(body).is_ok_and(|serial| serial.identifies(ModelDriver::A3949)) {
        return Ok(ModelDriver::A3949);
    }
    Err(ModelError::UnknownModel)
}

/// Whether the body carries the layout documented for a dual-state model.
///
/// A state body is selected by its serial prefix only when the length also
/// matches the measured layout of the model the prefix names; a body with an
/// unexpected length stays unidentified instead of admitting writes.
fn has_confirmed_layout(model: ModelDriver, body: &[u8]) -> bool {
    match model {
        ModelDriver::A3947 => body.len() == a3947::STATE_LENGTH,
        ModelDriver::D1301 => d1301::has_confirmed_layout(body),
        ModelDriver::A3944 => a3944::has_confirmed_layout(body),
        ModelDriver::A3945 => a3945::has_confirmed_layout(body),
        ModelDriver::A3948 => a3948::has_confirmed_layout(body),
        ModelDriver::A3949 => body.len() >= a3949::STATE_LENGTH,
        ModelDriver::A3955 => body.len() == a3955::STATE_LENGTH,
        ModelDriver::A3959 => a3959::has_confirmed_layout(body),
        ModelDriver::A3004
        | ModelDriver::A3005
        | ModelDriver::A3027
        | ModelDriver::A3028
        | ModelDriver::A3029
        | ModelDriver::A3030
        | ModelDriver::A3031
        | ModelDriver::A3033
        | ModelDriver::A3035
        | ModelDriver::A3040
        | ModelDriver::A3062
        | ModelDriver::A3116
        | ModelDriver::A3330
        | ModelDriver::A3388
        | ModelDriver::A3876
        | ModelDriver::A3909
        | ModelDriver::A3926
        | ModelDriver::A3930
        | ModelDriver::A3931
        | ModelDriver::A3933
        | ModelDriver::A3935
        | ModelDriver::A3936
        | ModelDriver::A3939
        | ModelDriver::A3951
        | ModelDriver::A3952
        | ModelDriver::A3953
        | ModelDriver::A3954
        | ModelDriver::A3957
        | ModelDriver::A3968
        | ModelDriver::D1101 => false,
    }
}

fn from_serial(serial: &RedactedSerial<'_>) -> Result<ModelDriver, ModelError> {
    DRIVERS
        .into_iter()
        .find(|driver| serial.identifies(*driver))
        .ok_or(ModelError::UnknownModel)
}
