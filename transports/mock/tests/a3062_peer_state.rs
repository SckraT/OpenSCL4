//! The virtual A3062 keeps its peer list live after a forget: the remaining
//! record still reports the flag that later connect and disconnect actions
//! change, so a control read confirms them instead of replaying a fixed
//! capture.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bytes::Bytes;
    use openscl4_protocol::{Direction, FrameDecoder, encode_frame};
    use openscl4_transport::{ConnectTarget, RedactedMac, TransportProvider};
    use openscl4_transport_mock::VirtualA3062;
    use tokio::time::timeout;

    const PEERS_COMMAND: [u8; 2] = [0x0b, 0x01];
    const DISCONNECT_COMMAND: [u8; 2] = [0x0b, 0x81];
    const FORGET_COMMAND: [u8; 2] = [0x0b, 0x83];
    /// The synthetic addresses of the masked `a3062-dual-connections` capture.
    const FIRST_PEER: [u8; 6] = [0x02, 0x00, 0x00, 0x00, 0x00, 0x01];
    const SECOND_PEER: [u8; 6] = [0x02, 0x00, 0x00, 0x00, 0x00, 0x02];

    fn request(command: [u8; 2], body: &[u8]) -> Bytes {
        encode_frame(Direction::Outbound, command, body).expect("outbound frame")
    }

    /// The connection flags of the records in one `0B 01` response.
    async fn read_peer_flags(
        tx: &mut Box<dyn openscl4_transport::LinkTx>,
        rx: &mut Box<dyn openscl4_transport::LinkRx>,
    ) -> Vec<bool> {
        tx.send(request(PEERS_COMMAND, &[]))
            .await
            .expect("send the list read");
        let received = timeout(Duration::from_secs(5), rx.recv())
            .await
            .expect("receive before deadline")
            .expect("read mock link");
        let mut decoder = FrameDecoder::default();
        decoder.push(&received);
        let frame = decoder
            .next_frame()
            .expect("decode valid bytes")
            .expect("receive a complete frame");
        assert_eq!(frame.command, PEERS_COMMAND);
        // The record layout is the masked capture: a two-byte page header,
        // then 40-byte records whose flag byte follows the length byte.
        let body = frame.body;
        assert_eq!(body[0..2], [1, 1], "the virtual list is a single page");
        (0..(body.len() - 2) / 40)
            .map(|slot| body[3 + 40 * slot] == 1)
            .collect()
    }

    #[tokio::test]
    async fn the_remaining_peer_keeps_its_live_flag_after_a_forget() {
        let target = ConnectTarget {
            mac: RedactedMac::from_octets([0; 6]),
            service: None,
        };
        let link = VirtualA3062.connect(&target).await.expect("open mock link");
        let (mut tx, mut rx) = link.split();

        assert_eq!(
            read_peer_flags(&mut tx, &mut rx).await,
            vec![true, false],
            "the capture starts with its first peer connected"
        );

        tx.send(request(FORGET_COMMAND, &SECOND_PEER))
            .await
            .expect("send the forget");
        let acknowledged = timeout(Duration::from_secs(5), rx.recv())
            .await
            .expect("receive before deadline")
            .expect("read mock link");
        let mut decoder = FrameDecoder::default();
        decoder.push(&acknowledged);
        let ack = decoder
            .next_frame()
            .expect("decode valid bytes")
            .expect("receive a complete frame");
        assert_eq!(ack.command, FORGET_COMMAND);

        assert_eq!(
            read_peer_flags(&mut tx, &mut rx).await,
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
            read_peer_flags(&mut tx, &mut rx).await,
            vec![false],
            "the remaining peer reports the disconnection the action set"
        );

        tx.close().await;
    }
}
