//! Selection of the measured model drivers supported by the pilot.

use std::ops::Range;

use crate::{
    ModelDriver, ModelError, RedactedSerial, a3004, a3005, a3027, a3028, a3033, a3035, a3040,
    a3062, a3116, a3933, a3944, a3945, a3947, a3948, a3949, a3953, a3954_constants, a3955, a3957,
    a3959, d1202, d1301, dual, dual_with_peers,
};

/// Body offsets of the serial in a measured `01 05` identity response.
pub const IDENTITY_SERIAL: Range<usize> = 10..26;

/// Models implemented by the new session.
pub const DRIVERS: [ModelDriver; 40] = [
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
    ModelDriver::D1202,
    ModelDriver::D1202C,
];

/// Models whose state keeps the serial at body offset 16, in registry order.
const DUAL_BATTERY_DRIVERS: [ModelDriver; 3] =
    [ModelDriver::A3936, ModelDriver::A3952, ModelDriver::A3968];

/// Finds a registered driver by its stable model code.
///
/// The two public codes of the D1202 family are compared as whole strings, so
/// `D1202` never resolves to `D1202C` or the reverse.
pub fn by_code(code: &str) -> Option<ModelDriver> {
    DRIVERS.into_iter().find(|driver| driver.code() == code)
}

/// Returns the recorded connection metadata that selects a public code.
pub fn service_id(model: ModelDriver) -> Option<[u8; 16]> {
    model.service_id()
}

/// Selects a public code from recorded connection metadata.
pub fn identify_service(service: &[u8; 16]) -> Option<ModelDriver> {
    d1202::identify_service(service)
}

/// Body range that carries the model serial in its measured state layout.
///
/// Returns `None` for layouts whose state carries no serial (the
/// separate-identity family and the models without a state serial). This is a
/// layout fact used by state parsing and redaction, not an export allowlist:
/// some models with a state serial have no reviewed export layout, and an
/// export can mask extra identifier bytes next to the serial.
pub fn state_serial_range(model: ModelDriver) -> Option<Range<usize>> {
    Some(match model {
        ModelDriver::A3004 => a3004::SERIAL,
        ModelDriver::A3005 => a3005::SERIAL,
        ModelDriver::A3027 | ModelDriver::A3030 => a3027::SERIAL,
        ModelDriver::A3028 | ModelDriver::A3029 => a3028::SERIAL,
        ModelDriver::A3033 => a3033::SERIAL,
        ModelDriver::A3035 => a3035::SERIAL,
        ModelDriver::A3040 => a3040::SERIAL,
        ModelDriver::A3062 => a3062::SERIAL,
        ModelDriver::A3116 => a3116::SERIAL,
        ModelDriver::A3330 | ModelDriver::A3388 | ModelDriver::A3876 | ModelDriver::D1101 => {
            dual_with_peers::SERIAL
        }
        ModelDriver::A3933 | ModelDriver::A3939 => a3933::SERIAL,
        ModelDriver::A3936 | ModelDriver::A3952 | ModelDriver::A3968 => dual::SERIAL,
        ModelDriver::A3944 => a3944::SERIAL,
        ModelDriver::A3945 => a3945::SERIAL,
        ModelDriver::A3947 => a3947::SERIAL,
        ModelDriver::A3948 => a3948::SERIAL,
        ModelDriver::A3949 => a3949::SERIAL,
        ModelDriver::A3953 => a3953::SERIAL,
        ModelDriver::A3954 => a3954_constants::A3954_STATE_SERIAL,
        ModelDriver::A3955 => a3955::SERIAL,
        ModelDriver::A3957 => a3957::SERIAL,
        ModelDriver::A3959 => a3959::SERIAL,
        ModelDriver::D1202 | ModelDriver::D1202C => d1202::SERIAL,
        ModelDriver::D1301 => d1301::STATE_SERIAL,
        ModelDriver::A3031
        | ModelDriver::A3909
        | ModelDriver::A3926
        | ModelDriver::A3930
        | ModelDriver::A3931
        | ModelDriver::A3935
        | ModelDriver::A3951 => return None,
    })
}

pub(crate) fn identify_identity(body: &[u8]) -> Result<ModelDriver, ModelError> {
    identify_identity_hinted(body, None)
}

/// Selects a driver from a validated identity response and connection metadata.
///
/// The serial of the D1202 family names the family but not the public code, so
/// the recorded RFCOMM service UUID is required to choose between `D1202` and
/// `D1202C`. Without a discriminating feature the result stays ambiguous and
/// the caller must keep the connection read-only.
pub fn identify_identity_hinted(
    body: &[u8],
    hint: Option<ModelDriver>,
) -> Result<ModelDriver, ModelError> {
    if !matches!(body.len(), 26 | 31) {
        return Err(ModelError::InvalidIdentity);
    }
    let model = from_serial(
        &RedactedSerial::parse(&body[IDENTITY_SERIAL.start..IDENTITY_SERIAL.end])?,
        hint,
    )?;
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
    identify_state_hinted(body, None)
}

/// Identifies a model from a measured state body and connection metadata.
///
/// The D1202 family reports one state serial for both public codes, so the
/// recorded connection metadata selects the code. Without it the family is
/// reported as [`ModelError::AmbiguousModel`] and the session stays read-only.
pub fn identify_state_hinted(
    body: &[u8],
    hint: Option<ModelDriver>,
) -> Result<ModelDriver, ModelError> {
    // Both public codes of the D1202 family report one 152-byte layout and one
    // state serial, so the recorded connection metadata selects the code.
    if d1202::has_confirmed_layout(body)
        && d1202::state_serial(body).is_ok_and(|serial| d1202::serial_is_family(&serial))
    {
        return family_code(hint);
    }
    if a3027::has_confirmed_layout(body) {
        if let Ok(serial) = a3027::state_serial(body)
            && let Ok(model @ (ModelDriver::A3027 | ModelDriver::A3030)) =
                from_serial(&serial, hint)
        {
            return Ok(model);
        }
        // The 61-byte A3027 state shares its length with the captured A3004
        // state, whose serial sits at body offsets 7-22. Only that serial may
        // select the A3004; any other body of this length stays unidentified
        // instead of being reported as a malformed identity.
        if body.len() == a3004::STATE_LENGTH
            && let Ok(serial) = a3004::state_serial(body)
            && from_serial(&serial, hint) == Ok(ModelDriver::A3004)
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
        // The 70-byte layout is shared with the paired A3330 capture: only a
        // body whose serial names the A3028/A3029 family is selected here, and
        // any other body of that length falls through to the paired layouts
        // instead of being reported as a malformed A3028.
        let shares_paired_length = body.len() == a3028::STATE_LENGTH_FROM_FLATHUB_ISSUE_34
            && !a3028::state_serial(body).is_ok_and(|serial| {
                serial.identifies(ModelDriver::A3028) || serial.identifies(ModelDriver::A3029)
            });
        if !shares_paired_length {
            return match from_serial(&a3028::state_serial(body)?, hint)? {
                model @ (ModelDriver::A3028 | ModelDriver::A3029) => Ok(model),
                _ => Err(ModelError::UnknownModel),
            };
        }
    }
    // The Liberty 4 NC and P40i do not have a recorded identity response, so
    // their measured state length and serial select the driver.
    if body.len() == a3947::STATE_LENGTH {
        return match a3947::state_serial(body).and_then(|serial| from_serial(&serial, hint)) {
            Ok(ModelDriver::A3947) => Ok(ModelDriver::A3947),
            Ok(_) | Err(_) => Err(ModelError::UnknownModel),
        };
    }
    if body.len() == a3955::STATE_LENGTH {
        return match a3955::state_serial(body).and_then(|serial| from_serial(&serial, hint)) {
            Ok(ModelDriver::A3955) => Ok(ModelDriver::A3955),
            Ok(_) | Err(_) => Err(ModelError::UnknownModel),
        };
    }
    // The Liberty states have distinct measured lengths, so they cannot be
    // confused with each other or with the other pilot layouts.
    if a3953::has_confirmed_layout(body) {
        return match from_serial(&a3953::state_serial(body)?, hint)? {
            model @ ModelDriver::A3953 => Ok(model),
            _ => Err(ModelError::UnknownModel),
        };
    }
    if a3957::has_confirmed_layout(body) {
        return match from_serial(&a3957::state_serial(body)?, hint)? {
            model @ ModelDriver::A3957 => Ok(model),
            _ => Err(ModelError::UnknownModel),
        };
    }
    // The A3933 pair carries the model serial in its own state, at the offset
    // shared by the dual-state models. Its measured body lengths are unique, so
    // the layout selects the family before any other serial offset is tried.
    if a3933::has_confirmed_layout(body) {
        return match from_serial(&a3933::state_serial(body)?, hint)? {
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
            return match from_serial(&a3004::state_serial(body)?, hint)? {
                ModelDriver::A3004 => Ok(ModelDriver::A3004),
                _ => Err(ModelError::UnknownModel),
            };
        }
        a3005::STATE_LENGTH => {
            return match from_serial(&a3005::state_serial(body)?, hint)? {
                ModelDriver::A3005 => Ok(ModelDriver::A3005),
                _ => Err(ModelError::UnknownModel),
            };
        }
        a3033::STATE_LENGTH => {
            return match from_serial(&a3033::state_serial(body)?, hint)? {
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
        && let Ok(model) = from_serial(&serial, hint)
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
        return match from_serial(&serial, hint) {
            Ok(model @ (ModelDriver::A3035 | ModelDriver::A3040 | ModelDriver::A3062)) => Ok(model),
            Ok(_) => Err(ModelError::UnknownModel),
            Err(error) => Err(error),
        };
    }
    // The A3040 state is longer than the A3035 body; only its own length carries
    // the measured serial position.
    if let Ok(serial) = a3040::state_serial(body) {
        return match from_serial(&serial, hint) {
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
        ModelDriver::D1202 | ModelDriver::D1202C => d1202::has_confirmed_layout(body),
    }
}

fn from_serial(
    serial: &RedactedSerial<'_>,
    hint: Option<ModelDriver>,
) -> Result<ModelDriver, ModelError> {
    if d1202::serial_is_family(serial) {
        return family_code(hint);
    }
    DRIVERS
        .into_iter()
        .find(|driver| serial.identifies(*driver))
        .ok_or(ModelError::UnknownModel)
}

/// The public code of the D1202 family selected by the connection metadata.
///
/// Only the two recorded service UUIDs are confirmed discriminators. A missing
/// or unrelated hint leaves the family ambiguous instead of defaulting to the
/// canonical code.
fn family_code(hint: Option<ModelDriver>) -> Result<ModelDriver, ModelError> {
    match hint {
        Some(ModelDriver::D1202) => Ok(ModelDriver::D1202),
        Some(ModelDriver::D1202C) => Ok(ModelDriver::D1202C),
        _ => Err(ModelError::AmbiguousModel),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_public_codes_resolve_whole_strings() {
        assert_eq!(by_code("D1202"), Some(ModelDriver::D1202));
        assert_eq!(by_code("D1202C"), Some(ModelDriver::D1202C));
        assert_eq!(by_code("D120"), None);
    }

    #[test]
    fn overlapping_serials_need_a_discriminator() {
        let serial = RedactedSerial::parse(b"1202TEST00000000").expect("family serial");
        assert_eq!(
            from_serial(&serial, None),
            Err(ModelError::AmbiguousModel),
            "the shared serial alone must not select a public code"
        );
        assert_eq!(
            from_serial(&serial, Some(ModelDriver::D1202C)),
            Ok(ModelDriver::D1202C)
        );
        // A hint for another model is not a family discriminator.
        assert_eq!(
            from_serial(&serial, Some(ModelDriver::A3949)),
            Err(ModelError::AmbiguousModel)
        );
    }

    #[test]
    fn recorded_services_select_the_public_codes() {
        assert_eq!(
            identify_service(&d1202::D1202_SERVICE_ID),
            Some(ModelDriver::D1202)
        );
        assert_eq!(
            identify_service(&d1202::D1202C_SERVICE_ID),
            Some(ModelDriver::D1202C)
        );
        assert_eq!(identify_service(&[0; 16]), None);
        assert_eq!(
            service_id(ModelDriver::D1202C),
            Some(d1202::D1202C_SERVICE_ID)
        );
        assert_eq!(service_id(ModelDriver::A3954), None);
    }

    #[test]
    fn a_family_state_without_metadata_stays_ambiguous() {
        let body = include_bytes!("../../../data/d1202-pilot-state.bin");
        let body = &body[9..body.len() - 1];
        assert_eq!(
            identify_state(body),
            Err(ModelError::AmbiguousModel),
            "the shared family layout alone must not select a public code"
        );
        assert_eq!(
            identify_state_hinted(body, Some(ModelDriver::D1202)),
            Ok(ModelDriver::D1202)
        );
        assert_eq!(
            identify_state_hinted(body, Some(ModelDriver::D1202C)),
            Ok(ModelDriver::D1202C)
        );
    }
}
