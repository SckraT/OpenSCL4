#![forbid(unsafe_code)]

#[cfg(test)]
#[allow(dead_code)]
#[path = "support/scripted_device.rs"]
mod scripted_device;

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use bytes::Bytes;
    use openscl4_models::{EQUALIZER_BANDS, EqualizerSetting, ModelDriver, STATE_COMMAND};
    use openscl4_protocol::{Direction, FrameDecoder, encode_frame};
    use openscl4_session::{
        CommandOutcome, ConnectionState, DeviceState, QuickPresetValues, SessionCommand,
        SessionHandle, SessionRunner, SessionView,
    };
    use openscl4_transport::{ConnectTarget, RedactedMac};

    use super::scripted_device::{LinkScript, Reply, ScriptedDevice};

    const A3909_IDENTITY: &[u8] = include_bytes!("../../../data/a3909-identity.bin");
    const A3909_STATE: &[u8] = include_bytes!("../../../data/a3909-state.bin");
    const TWS_CONNECTED: usize = 1;
    const LEFT_LEVEL: usize = 2;
    const RIGHT_LEVEL: usize = 3;
    const PRESET_OFFSET: usize = 6;
    const LEVEL_ABSENT: u8 = 0xFF;
    const A3909_EQUALIZER_COMMAND: [u8; 2] = [0x02, 0x81];

    /// Literal legacy `dual_battery(5)` table: raw 0..=5 -> 0..=100 percent in
    /// twenty-point steps, raw 255 -> absent. Independent of the production decoder.
    fn expected_percent(raw: u8) -> Option<u8> {
        match raw {
            0 => Some(0),
            1 => Some(20),
            2 => Some(40),
            3 => Some(60),
            4 => Some(80),
            5 => Some(100),
            LEVEL_ABSENT => None,
            other => panic!("unexpected raw battery step {other}"),
        }
    }

    fn fixture_frame_body(fixture: &[u8]) -> Vec<u8> {
        let mut decoder = FrameDecoder::default();
        decoder.push(fixture);
        let frame = decoder
            .next_frame()
            .expect("valid fixture")
            .expect("complete fixture");
        frame.body.to_vec()
    }

    /// A reconstructed A3909 state frame: only the captured body's TWS flag,
    /// DualBattery level bytes and equalizer preset id change; the checksum is
    /// recomputed by the shared encoder. This is not a hardware capture.
    fn state_frame(tws_connected: bool, left: u8, right: u8, preset_id: u16) -> Bytes {
        let mut body = fixture_frame_body(A3909_STATE);
        body[TWS_CONNECTED] = u8::from(tws_connected);
        body[LEFT_LEVEL] = left;
        body[RIGHT_LEVEL] = right;
        body[PRESET_OFFSET..PRESET_OFFSET + 2].copy_from_slice(&preset_id.to_le_bytes());
        encode_frame(Direction::Inbound, STATE_COMMAND, &body).expect("a reconstructed state frame")
    }

    fn target() -> ConnectTarget {
        ConnectTarget {
            service: None,
            mac: RedactedMac::from_octets([0; 6]),
        }
    }

    async fn session_view(handle: &SessionHandle) -> Arc<SessionView> {
        tokio::time::timeout(Duration::from_secs(5), handle.confirmed_view())
            .await
            .expect("sync deadline")
            .expect("a confirmed session view")
    }

    async fn wait(pending: openscl4_session::PendingCommand) -> openscl4_session::CommandResult {
        tokio::time::timeout(Duration::from_secs(10), pending.wait())
            .await
            .expect("command deadline")
    }

    fn quick_equalizer(setting: EqualizerSetting) -> SessionCommand {
        SessionCommand::ApplyQuickPreset(QuickPresetValues {
            equalizer: Some(setting),
            ..QuickPresetValues::default()
        })
    }

    fn assert_ready_battery(
        view: &SessionView,
        context: &str,
        tws_connected: bool,
        left: u8,
        right: u8,
    ) -> DeviceState {
        let ConnectionState::Ready(state) = &view.connection else {
            panic!(
                "{context}: expected a confirmed SessionView, got {:?}",
                view.connection
            );
        };
        assert_eq!(ModelDriver::A3909, state.model, "{context}: model");
        assert_eq!(
            expected_percent(left),
            state.battery.left,
            "{context}: left percentage"
        );
        assert_eq!(
            expected_percent(right),
            state.battery.right,
            "{context}: right percentage"
        );
        assert_eq!(
            None, state.battery.device,
            "{context}: no single device battery"
        );
        assert_eq!(None, state.battery.case, "{context}: no case battery");
        assert_eq!(
            Some(tws_connected),
            state.tws_connected,
            "{context}: the TWS flag is separate from battery presence"
        );
        *state
    }

    /// The raw session-level `SessionView` carries the reconstructed battery
    /// levels and absence markers on the legacy scale, with no copied side.
    #[tokio::test(start_paused = true)]
    async fn a3909_session_view_reports_reconstructed_battery_scale_sides_and_absence() {
        let cases = [
            ("both different", true, 1, 4),
            ("swapped sides", true, 4, 1),
            ("right only with connected TWS", true, LEVEL_ABSENT, 3),
            ("left only", true, 2, LEVEL_ABSENT),
            ("both absent", false, LEVEL_ABSENT, LEVEL_ABSENT),
            ("actual zero left", true, 0, 2),
            ("disconnected TWS with both levels", false, 4, 1),
            (
                "connected TWS with both levels absent",
                true,
                LEVEL_ABSENT,
                LEVEL_ABSENT,
            ),
        ];
        for (context, tws_connected, left, right) in cases {
            let initial = state_frame(tws_connected, left, right, 0xFEFE);
            let provider = ScriptedDevice::new(vec![LinkScript::new(
                Some(Bytes::copy_from_slice(A3909_IDENTITY)),
                vec![Reply::now(initial.clone()), Reply::now(initial)],
                vec![],
            )]);
            let handle = SessionRunner::start(provider, target());
            let view = session_view(&handle).await;
            assert_ready_battery(&view, context, tws_connected, left, right);
            handle.close().await.expect("close the scripted link");
        }
    }

    /// Within one session the raw `SessionView` moves both -> one side absent ->
    /// both again on fresh read-backs, with no stale value, no invented 0% and
    /// no swapped side. The two explicit preset writes are the only write frames.
    #[tokio::test(start_paused = true)]
    async fn a3909_session_view_transitions_both_one_both_without_stale_battery() {
        let initial = state_frame(true, 1, 4, 0xFEFE);
        let middle = state_frame(true, LEVEL_ABSENT, 2, 0);
        let restored = state_frame(true, 5, 2, 1);
        let preset_zero = EqualizerSetting {
            preset_id: 0,
            volume_adjustments: [0; EQUALIZER_BANDS],
        };
        let preset_acoustic = EqualizerSetting {
            preset_id: 1,
            volume_adjustments: [40, 10, 20, 20, 40, 40, 40, 20, 0, 0],
        };
        let ack = encode_frame(Direction::Inbound, A3909_EQUALIZER_COMMAND, &[])
            .expect("equalizer acknowledgement");
        let provider = ScriptedDevice::new(vec![LinkScript::new(
            Some(Bytes::copy_from_slice(A3909_IDENTITY)),
            vec![
                Reply::now(initial.clone()),
                Reply::now(initial.clone()),
                Reply::now(middle.clone()),
                Reply::now(middle.clone()),
                Reply::now(restored.clone()),
            ],
            vec![Some(Reply::now(ack.clone())), Some(Reply::now(ack))],
        )]);
        let handle = SessionRunner::start(provider, target());

        let first = session_view(&handle).await;
        assert_ready_battery(&first, "initial both", true, 1, 4);

        let first_outcome = wait(
            handle
                .dispatch(quick_equalizer(preset_zero))
                .expect("queue SoundcoreSignature"),
        )
        .await;
        let Ok(CommandOutcome::Applied(first_state)) = first_outcome else {
            panic!("the first preset write is confirmed by fresh state: {first_outcome:?}");
        };
        assert_eq!(Some(40), first_state.battery.right, "middle right is 40%");
        assert_eq!(
            None, first_state.battery.left,
            "middle left raw 0xFF is absent"
        );
        let middle_view = session_view(&handle).await;
        assert_ready_battery(
            &middle_view,
            "published middle SessionView",
            true,
            LEVEL_ABSENT,
            2,
        );

        let second_outcome = wait(
            handle
                .dispatch(quick_equalizer(preset_acoustic))
                .expect("queue Acoustic"),
        )
        .await;
        let Ok(CommandOutcome::Applied(second_state)) = second_outcome else {
            panic!("the second preset write is confirmed by fresh state: {second_outcome:?}");
        };
        assert_eq!(
            Some(100),
            second_state.battery.left,
            "restored left is 100%"
        );
        assert_eq!(
            Some(40),
            second_state.battery.right,
            "restored right is 40%"
        );
        let final_view = session_view(&handle).await;
        assert_ready_battery(&final_view, "published final SessionView", true, 5, 2);
        handle.close().await.expect("close the scripted link");
    }
}
