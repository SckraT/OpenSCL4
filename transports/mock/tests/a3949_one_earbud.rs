//! The one-earbud A3949 virtual responder confirms the missing side and keeps
//! the gate that a single earbud cannot confirm a stereo-only write.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use openscl4_models::ModelDriver;
    use openscl4_protocol::{Direction, FrameDecoder, encode_frame};
    use openscl4_transport::{ConnectTarget, RedactedMac, TransportProvider};
    use openscl4_transport_mock::VirtualA3949OneEarbud;

    #[tokio::test]
    async fn the_one_earbud_responder_confirms_a_missing_right_earbud_and_left_battery() {
        let provider = VirtualA3949OneEarbud;
        let link = provider
            .connect(&ConnectTarget::from_mac(RedactedMac::from_octets([0; 6])))
            .await
            .expect("the virtual A3949 link opens");
        let (mut tx, mut rx) = link.split();
        tx.send(
            encode_frame(Direction::Outbound, ModelDriver::A3949.state_command(), &[])
                .expect("state request"),
        )
        .await
        .expect("state request sends");
        let mut decoder = FrameDecoder::default();
        let reply = loop {
            let bytes = rx.recv().await.expect("the state reply reads");
            decoder.push(&bytes);
            if let Some(frame) = decoder.next_frame().expect("valid state frame") {
                break frame;
            }
        };
        assert_eq!(reply.command, ModelDriver::A3949.state_command());
        assert_eq!(reply.direction, Direction::Inbound);
        let state = ModelDriver::A3949
            .decode_state(&reply.body)
            .expect("the one-earbud state decodes");
        assert_eq!(Some(false), state.tws_connected);
        assert!(
            state.battery.left.is_some(),
            "the remaining left earbud still reports its battery"
        );
        assert_eq!(
            None, state.battery.right,
            "the absent right earbud must not report a battery"
        );
        assert!(
            !state.equalizer_write_available(),
            "a single earbud cannot confirm a stereo equalizer write"
        );
    }
}
