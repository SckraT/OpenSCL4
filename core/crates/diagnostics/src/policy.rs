//! Reviewed state layouts for the diagnostic export.
//!
//! The model decoders know which state layouts the protocol currently accepts.
//! That is a format fact and may grow for a new firmware or packet shape; it is
//! not an export decision. This module owns the separate decision of which
//! state bodies may keep their bytes in a diagnostic archive. Each row names
//! one model, the exact body lengths reviewed for publication and the
//! identifier ranges cleared beside the model's state serial.
//!
//! A decoder change that admits a new length or format does not add a row here,
//! so the capture keeps only metadata until the layout is reviewed and listed
//! explicitly. The decoder is still asked to accept the body afterwards: it can
//! narrow an export of a reviewed layout, never widen the reviewed set.

use std::ops::Range;

use openscl4_models::{ModelDriver, registry};

/// One state layout reviewed for publication in the diagnostic capture.
struct ReviewedStateLayout {
    model: ModelDriver,
    /// Exact state body lengths approved for export.
    lengths: &'static [usize],
    /// Identifier ranges cleared in addition to the model's state serial.
    extra_masks: &'static [(usize, usize)],
}

/// The reviewed state layouts, in registry order.
///
/// The lengths are literals of the diagnostics policy, not model constants: a
/// decoder that starts accepting another length must not widen the export by
/// itself. The serial offsets remain the model's layout facts
/// (`registry::state_serial_range`); the reviewed variant check below requires
/// that serial to name the confirmed model.
const REVIEWED_STATE_LAYOUTS: &[ReviewedStateLayout] = &[
    ReviewedStateLayout {
        model: ModelDriver::A3004,
        lengths: &[61],
        extra_masks: &[],
    },
    ReviewedStateLayout {
        model: ModelDriver::A3005,
        lengths: &[55],
        extra_masks: &[],
    },
    ReviewedStateLayout {
        model: ModelDriver::A3027,
        lengths: &[61, 62],
        extra_masks: &[],
    },
    ReviewedStateLayout {
        model: ModelDriver::A3030,
        lengths: &[61, 62],
        extra_masks: &[],
    },
    ReviewedStateLayout {
        model: ModelDriver::A3031,
        lengths: &[44],
        extra_masks: &[],
    },
    ReviewedStateLayout {
        model: ModelDriver::A3033,
        lengths: &[34],
        extra_masks: &[],
    },
    ReviewedStateLayout {
        model: ModelDriver::A3062,
        lengths: &[95],
        extra_masks: &[],
    },
    ReviewedStateLayout {
        model: ModelDriver::A3116,
        lengths: &[36],
        extra_masks: &[],
    },
    ReviewedStateLayout {
        model: ModelDriver::A3330,
        lengths: &[70],
        extra_masks: &[],
    },
    ReviewedStateLayout {
        model: ModelDriver::A3388,
        lengths: &[66],
        extra_masks: &[],
    },
    ReviewedStateLayout {
        model: ModelDriver::A3876,
        lengths: &[94],
        extra_masks: &[],
    },
    ReviewedStateLayout {
        model: ModelDriver::D1101,
        lengths: &[69],
        extra_masks: &[],
    },
    ReviewedStateLayout {
        model: ModelDriver::A3944,
        lengths: &[88],
        extra_masks: &[],
    },
    ReviewedStateLayout {
        model: ModelDriver::A3945,
        lengths: &[72],
        extra_masks: &[],
    },
    ReviewedStateLayout {
        model: ModelDriver::A3947,
        lengths: &[159],
        extra_masks: &[],
    },
    ReviewedStateLayout {
        model: ModelDriver::A3948,
        lengths: &[88],
        extra_masks: &[],
    },
    ReviewedStateLayout {
        model: ModelDriver::A3949,
        lengths: &[88],
        extra_masks: &[],
    },
    ReviewedStateLayout {
        model: ModelDriver::A3953,
        lengths: &[158],
        extra_masks: &[],
    },
    ReviewedStateLayout {
        model: ModelDriver::A3954,
        lengths: &[165],
        // The state also carries the six-byte case serial after the device
        // serial at 16..32.
        extra_masks: &[(38, 44)],
    },
    ReviewedStateLayout {
        model: ModelDriver::A3955,
        lengths: &[155],
        extra_masks: &[],
    },
    ReviewedStateLayout {
        model: ModelDriver::A3957,
        lengths: &[154],
        extra_masks: &[],
    },
    ReviewedStateLayout {
        model: ModelDriver::A3959,
        lengths: &[91],
        extra_masks: &[],
    },
    ReviewedStateLayout {
        model: ModelDriver::D1202,
        lengths: &[152],
        extra_masks: &[],
    },
    ReviewedStateLayout {
        model: ModelDriver::D1202C,
        lengths: &[152],
        extra_masks: &[],
    },
    ReviewedStateLayout {
        model: ModelDriver::D1301,
        lengths: &[150],
        // The six unidentified bytes that follow the serial have the width of
        // a Bluetooth address, so the export masks them as well.
        extra_masks: &[(30, 36)],
    },
];

/// Returns the mask ranges of a reviewed state body, or `None` to keep only
/// metadata.
///
/// The reviewed table is the independent export permission: a model outside
/// the table, a length outside its reviewed lengths or a serial variant that
/// does not name the confirmed model is rejected without consulting the
/// decoder. The caller still validates the body's fields with the decoder; its
/// acceptance alone never grants an export.
pub fn reviewed_state_masks(model: ModelDriver, body: &[u8]) -> Option<Vec<(usize, usize)>> {
    let layout = REVIEWED_STATE_LAYOUTS
        .iter()
        .find(|layout| layout.model == model)?;
    if !layout.lengths.contains(&body.len()) {
        return None;
    }
    let mut masks = Vec::with_capacity(1 + layout.extra_masks.len());
    if let Some(serial) = registry::state_serial_range(model) {
        if !state_serial_matches(model, body, &serial) {
            return None;
        }
        masks.push((serial.start, serial.end));
    } else if model != ModelDriver::A3031 {
        // The only reviewed state without a serial is the A3031, which is
        // selected by the separate identity response and carries no state
        // identifier. Another serial-less model needs an explicit review.
        return None;
    }
    masks.extend_from_slice(layout.extra_masks);
    Some(masks)
}

/// Whether the state serial at the model's reviewed offset names this model.
///
/// This is part of the reviewed variant rather than the decoder decision: a
/// body of the right length with another model's serial stays metadata-only
/// even if a decoder later loosens its serial check. A3954 additionally allows
/// the all-zero placeholder of the published capture, and the D1202 family
/// shares its `1202` family serial between both public codes.
fn state_serial_matches(model: ModelDriver, body: &[u8], range: &Range<usize>) -> bool {
    let Some(serial) = body.get(range.clone()) else {
        return false;
    };
    let Ok(serial) = <&[u8; 16]>::try_from(serial) else {
        return false;
    };
    if !serial.iter().all(u8::is_ascii_alphanumeric) {
        return false;
    }
    match model {
        ModelDriver::A3954 => {
            serial.iter().all(|byte| *byte == b'0')
                || serial.starts_with(b"3954")
                || serial.starts_with(b"A3954")
        }
        ModelDriver::D1202 | ModelDriver::D1202C => serial.starts_with(b"1202"),
        _ => {
            let code = model.code().as_bytes();
            serial.starts_with(code) || serial.starts_with(&code[1..])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body_for(model: ModelDriver, length: usize, serial: &[u8; 16]) -> Vec<u8> {
        let mut body = vec![0u8; length];
        let range = registry::state_serial_range(model).expect("state serial range");
        body[range].copy_from_slice(serial);
        body
    }

    #[test]
    fn policy_decides_the_reviewed_length_without_the_decoder() {
        let serial = b"3944TEST00000000";
        assert_eq!(
            reviewed_state_masks(
                ModelDriver::A3944,
                &body_for(ModelDriver::A3944, 88, serial)
            ),
            Some(vec![(16, 32)])
        );
        assert_eq!(
            reviewed_state_masks(
                ModelDriver::A3944,
                &body_for(ModelDriver::A3944, 89, serial)
            ),
            None
        );
        assert_eq!(
            reviewed_state_masks(
                ModelDriver::A3944,
                &body_for(ModelDriver::A3944, 87, serial)
            ),
            None
        );
    }

    #[test]
    fn policy_checks_the_reviewed_serial_variant() {
        assert_eq!(
            reviewed_state_masks(
                ModelDriver::A3944,
                &body_for(ModelDriver::A3944, 88, b"3948TEST00000000")
            ),
            None
        );
        assert_eq!(
            reviewed_state_masks(
                ModelDriver::A3944,
                &body_for(ModelDriver::A3944, 88, b"0000000000000000")
            ),
            None
        );
        assert_eq!(
            reviewed_state_masks(
                ModelDriver::A3948,
                &body_for(ModelDriver::A3948, 88, b"3948TEST00000000")
            ),
            Some(vec![(16, 32)])
        );
        assert_eq!(
            reviewed_state_masks(
                ModelDriver::A3954,
                &body_for(ModelDriver::A3954, 165, b"0000000000000000")
            ),
            Some(vec![(16, 32), (38, 44)])
        );
        assert_eq!(
            reviewed_state_masks(
                ModelDriver::A3954,
                &body_for(ModelDriver::A3954, 165, b"3954TEST00000000")
            ),
            Some(vec![(16, 32), (38, 44)])
        );
        let family = body_for(ModelDriver::D1202, 152, b"1202TEST00000000");
        assert_eq!(
            reviewed_state_masks(ModelDriver::D1202, &family),
            Some(vec![(16, 32)])
        );
        assert_eq!(
            reviewed_state_masks(ModelDriver::D1202C, &family),
            Some(vec![(16, 32)])
        );
    }

    #[test]
    fn policy_rejects_non_alphanumeric_short_and_foreign_serials() {
        assert_eq!(
            reviewed_state_masks(
                ModelDriver::A3944,
                &body_for(ModelDriver::A3944, 88, b"3944-TEST-000000")
            ),
            None
        );
        assert_eq!(
            reviewed_state_masks(
                ModelDriver::A3944,
                &body_for(ModelDriver::A3944, 88, b"3948TEST00000000")
            ),
            None
        );
        let reviewed = body_for(ModelDriver::A3944, 88, b"3944TEST00000000");
        assert_eq!(
            reviewed_state_masks(ModelDriver::A3944, &reviewed[..20]),
            None
        );
    }

    #[test]
    fn policy_refuses_a_model_without_a_reviewed_row() {
        assert_eq!(
            reviewed_state_masks(
                ModelDriver::A3035,
                &body_for(ModelDriver::A3035, 95, b"3035TEST00000000")
            ),
            None
        );
        assert_eq!(
            reviewed_state_masks(
                ModelDriver::A3028,
                &body_for(ModelDriver::A3028, 70, b"3028TEST00000000")
            ),
            None
        );
    }
}
