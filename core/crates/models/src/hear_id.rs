//! Hear-id block encoding shared by the A3035 and A3040 equalizer writes.
//!
//! Both models carry optional ten-byte hear-id blocks in their measured state
//! and echo them in their equalizer write. The block offsets and the surrounding
//! write layout stay in each model: only the block encoding and the legacy
//! hear-id type mapping are identical.

/// Encodes an optional ten-byte hear-id block the way the legacy builder does:
/// the absent marker keeps nine `FF` bytes and a zero last byte.
pub fn hear_id_block(block: &[u8]) -> [u8; crate::EQUALIZER_BANDS] {
    let mut bytes = [0xff; crate::EQUALIZER_BANDS];
    if block.first() != Some(&0xff) {
        bytes.copy_from_slice(block);
    } else {
        bytes[crate::EQUALIZER_BANDS - 1] = 0;
    }
    bytes
}

/// The legacy parser maps an unknown hear-id type to its default, `Initial`.
pub const fn mapped_hear_id_type(byte: u8) -> u8 {
    match byte {
        0..=2 => byte,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_encoding_keeps_the_absent_marker_and_type_mapping() {
        let mut marked = [0xff; 10];
        marked[1..].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8, 9]);
        assert_eq!(
            hear_id_block(&marked),
            [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0]
        );
        let present = [143, 0, 1, 255, 5, 6, 7, 8, 9, 255];
        assert_eq!(hear_id_block(&present), present);
        for byte in 0..=255 {
            assert_eq!(mapped_hear_id_type(byte), if byte <= 2 { byte } else { 0 });
        }
    }
}
