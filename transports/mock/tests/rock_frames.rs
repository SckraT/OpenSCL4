#![forbid(unsafe_code)]

//! Reconstructed outbound Rock frames for the masked pilot states in core/data.
//! ID and gains are from presets.rs at c21232befddb64b595785837c6a867d760cdddca.
//! The DRC bytes were calculated separately with the legacy VolumeAdjustments::apply_drc
//! matrix at ce7b9725052a5eb54859ada28749911bbc4c8944. The two 03 87 layouts use
//! the session test vectors at c21232bef (a3954_parity::PILOT_EQUALIZER_WRITE
//! and dual_battery_family::A3952_EQUALIZER_WRITE), replacing the ID, both curves,
//! their interleaved or DRC copies and the checksum. These are not captures.

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bytes::Bytes;
    use openscl4_models::{EqualizerSetting, ModelDriver, factory_presets};
    use openscl4_protocol::{Direction, FrameDecoder, encode_frame};
    use openscl4_transport::{ConnectTarget, LinkRx, RedactedMac, TransportProvider};
    use openscl4_transport_mock::{VirtualA3004, VirtualA3952, VirtualSoundcoreDevice};
    use tokio::time::timeout;

    const A3004_ROCK: [u8; 32] = [
        0x08, 0xee, 0x00, 0x00, 0x00, 0x02, 0x83, 0x20, 0x00, 0x11, 0x00, 0x96, 0x8c, 0x6e, 0x6e,
        0x82, 0x96, 0x96, 0x96, 0x78, 0x00, 0x7a, 0x7a, 0x76, 0x77, 0x78, 0x7b, 0x7a, 0x7b, 0x78,
        0x00, 0xa7,
    ];

    const A3954_ROCK: [u8; 124] = [
        0x08, 0xee, 0x00, 0x00, 0x00, 0x03, 0x87, 0x7c, 0x00, 0x11, 0x00, 0x00, 0x00, 0x96, 0x8c,
        0x6e, 0x6e, 0x82, 0x96, 0xa0, 0xaa, 0x78, 0x00, 0x96, 0x8c, 0x6e, 0x6e, 0x82, 0x96, 0xa0,
        0xaa, 0x78, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x96, 0x00, 0x8c, 0x00, 0x6e, 0x00, 0x6e, 0x00, 0x82,
        0x00, 0x96, 0x00, 0xa0, 0x00, 0xaa, 0x00, 0x78, 0x00, 0x00, 0x00, 0x96, 0x00, 0x8c, 0x00,
        0x6e, 0x00, 0x6e, 0x00, 0x82, 0x00, 0x96, 0x00, 0xa0, 0x00, 0xaa, 0x00, 0x78, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x6d,
    ];

    const A3952_ROCK: [u8; 102] = [
        0x08, 0xee, 0x00, 0x00, 0x00, 0x03, 0x87, 0x66, 0x00, 0x11, 0x00, 0x00, 0x00, 0x8c, 0x78,
        0x5a, 0x5a, 0x6e, 0x78, 0x82, 0x8c, 0x78, 0x00, 0x8c, 0x78, 0x5a, 0x5a, 0x6e, 0x78, 0x82,
        0x8c, 0x78, 0x00, 0x00, 0x02, 0x00, 0x78, 0x96, 0xb4, 0xb4, 0x78, 0x78, 0x78, 0xb4, 0x00,
        0x00, 0x78, 0xb4, 0xb4, 0xb4, 0x78, 0x96, 0xb4, 0xb4, 0x00, 0x00, 0x65, 0x56, 0x8a, 0xf4,
        0x00, 0x78, 0x96, 0xb4, 0xb4, 0x78, 0x78, 0x78, 0xb4, 0x00, 0x00, 0x78, 0xb4, 0xb4, 0xb4,
        0x78, 0x96, 0xb4, 0xb4, 0x00, 0x00, 0x7a, 0x78, 0x75, 0x76, 0x78, 0x78, 0x78, 0x7a, 0x78,
        0x00, 0x7a, 0x78, 0x75, 0x76, 0x78, 0x78, 0x78, 0x7a, 0x78, 0x00, 0x20,
    ];

    async fn reply(rx: &mut dyn LinkRx, command: [u8; 2]) -> Bytes {
        let mut decoder = FrameDecoder::default();
        loop {
            let bytes = timeout(Duration::from_secs(5), rx.recv())
                .await
                .expect("reply deadline")
                .expect("virtual reply");
            decoder.push(&bytes);
            if let Some(frame) = decoder.next_frame().expect("valid frame") {
                assert_eq!(frame.direction, Direction::Inbound);
                assert_eq!(frame.command, command);
                return frame.body;
            }
        }
    }

    async fn check_rock(model: ModelDriver, device: impl TransportProvider, expected: &[u8]) {
        let preset = factory_presets(model)
            .expect("factory table")
            .iter()
            .find(|preset| preset.id == 17)
            .expect("preset 17");
        assert_eq!(preset.name, "Rock", "{model:?}");
        let setting = EqualizerSetting {
            preset_id: preset.id,
            volume_adjustments: preset.volume_adjustments,
        };

        let link = device
            .connect(&ConnectTarget::from_mac(RedactedMac::from_octets([0; 6])))
            .await
            .expect("virtual link");
        let (mut tx, mut rx) = link.split();
        let read =
            encode_frame(Direction::Outbound, model.state_command(), &[]).expect("state request");
        tx.send(read.clone()).await.expect("pre-read");
        let body = reply(&mut *rx, model.state_command()).await;
        let before = model.decode_confirmed_state(&body).expect("initial state");
        assert_ne!(before.equalizer, Some(setting), "{model:?}");
        assert!(before.equalizer_write_available(), "{model:?}");
        assert!(model.equalizer_is_writable(setting), "{model:?}");

        let write = model.equalizer_write(setting, &body).expect("Rock write");
        assert_eq!(
            write.body(),
            &expected[9..expected.len() - 1],
            "{model:?} body"
        );
        let actual = encode_frame(Direction::Outbound, write.command(), write.body())
            .expect("encoded Rock frame");
        assert_eq!(actual.as_ref(), expected, "{model:?} frame");
        tx.send(actual).await.expect("send Rock");
        // The dual-battery responder does not apply or acknowledge EQ writes.
        if model != ModelDriver::A3952 {
            let ack = reply(&mut *rx, write.command()).await;
            assert!(ack.is_empty(), "{model:?}");
        }
        tx.send(read).await.expect("read-back");
        let body = reply(&mut *rx, model.state_command()).await;
        let after = model.decode_confirmed_state(&body).expect("updated state");
        if model == ModelDriver::A3952 {
            assert_eq!(after.equalizer, before.equalizer, "{model:?}");
        } else {
            assert_eq!(after.equalizer, Some(setting), "{model:?}");
        }
    }

    #[tokio::test]
    async fn rock_by_id_sends_the_model_specific_curve() {
        check_rock(ModelDriver::A3004, VirtualA3004, &A3004_ROCK).await;
        check_rock(ModelDriver::A3954, VirtualSoundcoreDevice, &A3954_ROCK).await;
        check_rock(ModelDriver::A3952, VirtualA3952, &A3952_ROCK).await;
    }
}
