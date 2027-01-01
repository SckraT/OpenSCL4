//! The virtual A3062 keeps its peer list live after a forget: the remaining
//! record still reports the flag that later connect and disconnect actions
//! change, so a control read confirms them instead of replaying a fixed
//! capture. Scripted scenarios move, replace or withhold the remembered list so
//! the desktop client and session replay tests can model a device whose peer order
//! is not stable and whose confirmation read can be lost.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bytes::Bytes;
    use openscl4_protocol::{Direction, FrameDecoder, encode_frame};
    use openscl4_transport::{ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportProvider};
    use openscl4_transport_mock::VirtualA3062;
    use tokio::time::timeout;

    const STATE_COMMAND: [u8; 2] = [0x01, 0x01];
    const PEERS_COMMAND: [u8; 2] = [0x0b, 0x01];
    const DISCONNECT_COMMAND: [u8; 2] = [0x0b, 0x81];
    const FORGET_COMMAND: [u8; 2] = [0x0b, 0x83];
    /// The synthetic addresses of the masked `a3062-dual-connections` capture.
    const FIRST_PEER: [u8; 6] = [0x02, 0x00, 0x00, 0x00, 0x00, 0x01];
    const SECOND_PEER: [u8; 6] = [0x02, 0x00, 0x00, 0x00, 0x00, 0x02];
    /// The documented third placeholder the capture does not hold.
    const THIRD_PEER: [u8; 6] = [0x02, 0x00, 0x00, 0x00, 0x00, 0x03];

    fn target() -> ConnectTarget {
        ConnectTarget {
            mac: RedactedMac::from_octets([0; 6]),
            service: None,
        }
    }

    fn request(command: [u8; 2], body: &[u8]) -> Bytes {
        encode_frame(Direction::Outbound, command, body).expect("outbound frame")
    }

    /// One decoded inbound frame.
    async fn receive(rx: &mut Box<dyn LinkRx>) -> openscl4_protocol::Frame {
        let received = timeout(Duration::from_secs(5), rx.recv())
            .await
            .expect("receive before deadline")
            .expect("read mock link");
        let mut decoder = FrameDecoder::default();
        decoder.push(&received);
        decoder
            .next_frame()
            .expect("decode valid bytes")
            .expect("receive a complete frame")
    }

    /// The body of one `0B 01` response.
    async fn read_peer_page(tx: &mut Box<dyn LinkTx>, rx: &mut Box<dyn LinkRx>) -> Vec<u8> {
        tx.send(request(PEERS_COMMAND, &[]))
            .await
            .expect("send the list read");
        let frame = receive(rx).await;
        assert_eq!(frame.command, PEERS_COMMAND);
        frame.body.to_vec()
    }

    /// The connection flags of the records in one `0B 01` response body.
    fn peer_flags(body: &[u8]) -> Vec<bool> {
        // The record layout is the masked capture: a two-byte page header,
        // then 40-byte records whose flag byte follows the length byte.
        assert_eq!(body[0..2], [1, 1], "the virtual list is a single page");
        (0..(body.len() - 2) / 40)
            .map(|slot| body[3 + 40 * slot] == 1)
            .collect()
    }

    /// The synthetic addresses of the records in one `0B 01` response body.
    fn peer_addresses(body: &[u8]) -> Vec<[u8; 6]> {
        (0..(body.len() - 2) / 40)
            .map(|slot| {
                let start = 4 + 40 * slot;
                body[start..start + 6]
                    .try_into()
                    .expect("six address bytes")
            })
            .collect()
    }

    #[tokio::test]
    async fn the_remaining_peer_keeps_its_live_flag_after_a_forget() {
        let link = VirtualA3062
            .connect(&target())
            .await
            .expect("open mock link");
        let (mut tx, mut rx) = link.split();

        let captured = read_peer_page(&mut tx, &mut rx).await;
        assert_eq!(
            peer_flags(&captured),
            vec![true, false],
            "the capture starts with its first peer connected"
        );

        tx.send(request(FORGET_COMMAND, &SECOND_PEER))
            .await
            .expect("send the forget");
        let acknowledged = receive(&mut rx).await;
        assert_eq!(acknowledged.command, FORGET_COMMAND);

        let remaining = read_peer_page(&mut tx, &mut rx).await;
        assert_eq!(
            peer_flags(&remaining),
            vec![true],
            "the list shrinks to the remaining peer with its live flag"
        );

        // The disconnect has no response of its own; the next list read is
        // its confirmation. A fixed after-forget capture would still report
        // the peer connected and the action would stay unconfirmed.
        tx.send(request(DISCONNECT_COMMAND, &FIRST_PEER))
            .await
            .expect("send the disconnect");
        assert_eq!(
            peer_flags(&read_peer_page(&mut tx, &mut rx).await),
            vec![false],
            "the remaining peer reports the disconnection the action set"
        );

        tx.close().await;
    }

    #[tokio::test]
    async fn the_reordered_scenario_serves_the_same_peers_in_reverse_order() {
        let link = VirtualA3062::with_reordered_peers()
            .connect(&target())
            .await
            .expect("open mock link");
        let (mut tx, mut rx) = link.split();

        let first = read_peer_page(&mut tx, &mut rx).await;
        assert_eq!(peer_flags(&first), vec![true, false]);
        assert_eq!(peer_addresses(&first), vec![FIRST_PEER, SECOND_PEER]);

        let reordered = read_peer_page(&mut tx, &mut rx).await;
        assert_eq!(
            peer_addresses(&reordered),
            vec![SECOND_PEER, FIRST_PEER],
            "the same identities are served in the other order"
        );
        assert_eq!(
            peer_flags(&reordered),
            vec![false, true],
            "each record keeps its own connection flag when the order changes"
        );

        tx.close().await;
    }

    #[tokio::test]
    async fn the_replaced_scenario_puts_another_identity_at_the_selected_position() {
        let link = VirtualA3062::replacing_the_selected_peer()
            .connect(&target())
            .await
            .expect("open mock link");
        let (mut tx, mut rx) = link.split();

        let first = read_peer_page(&mut tx, &mut rx).await;
        assert_eq!(peer_addresses(&first), vec![FIRST_PEER, SECOND_PEER]);

        let replaced = read_peer_page(&mut tx, &mut rx).await;
        assert_eq!(
            peer_addresses(&replaced),
            vec![FIRST_PEER, THIRD_PEER],
            "the position now holds a different remembered identity"
        );
        assert_eq!(peer_flags(&replaced), vec![true, false]);

        tx.close().await;
    }

    #[tokio::test]
    async fn the_unconfirmed_scenario_withholds_the_list_after_the_pre_read() {
        let link = VirtualA3062::without_peer_list_confirmation()
            .connect(&target())
            .await
            .expect("open mock link");
        let (mut tx, mut rx) = link.split();

        // The startup read and the action pre-read are answered with the same
        // complete list, so an action frame is admitted and sent.
        assert_eq!(
            peer_flags(&read_peer_page(&mut tx, &mut rx).await),
            vec![true, false]
        );
        assert_eq!(
            peer_flags(&read_peer_page(&mut tx, &mut rx).await),
            vec![true, false]
        );

        // The confirmation read is not answered. The link stays alive, so the
        // next frame is the state reply and never a late peer list.
        tx.send(request(PEERS_COMMAND, &[]))
            .await
            .expect("send the confirmation read");
        tx.send(request(STATE_COMMAND, &[]))
            .await
            .expect("send a state read");
        assert_eq!(
            receive(&mut rx).await.command,
            STATE_COMMAND,
            "no list reply followed the withheld confirmation read"
        );

        tx.close().await;
    }
}
