//! Identical control values in both desktop windows and their virtual A3954 links.
use async_trait::async_trait;
use bytes::Bytes;
use openscl4_protocol::{FrameDecoder, encode_frame};
use openscl4_transport::{
    ConnectTarget, LinkRx, LinkTx, TransportError, TransportLink, TransportProvider,
};
use openscl4_transport_mock::VirtualSoundcoreDevice;

/// The control device serial that only the virtual device's state may carry.
const CONTROL_DEVICE_SERIAL: &[u8; 16] = b"3954CTRL00000000";
/// The control case serial the virtual A3954 state carries in its identifier block.
const CONTROL_CASE_SERIAL: [u8; 6] = *b"CASER1";
/// The control MAC of the saved device entry that opens the virtual A3954.
pub const CONTROL_DEVICE_MAC: [u8; 6] = *b"MACDEV";
/// The four control peer addresses the virtual A3954 peer pages carry, one per remembered source.
pub const CONTROL_PEER_MACS: [[u8; 6]; 4] = [*b"MAC001", *b"MAC002", *b"MAC003", *b"MAC004"];
/// The synthetic addresses of the masked A3954 peer pages, so each record gets a stable control address.
const SYNTHETIC_PEER_ADDRESSES: [[u8; 6]; 4] = [
    [0x02, 0x11, 0x22, 0x33, 0x44, 0x55],
    [0x02, 0x11, 0x22, 0x33, 0x44, 0x66],
    [0x02, 0x11, 0x22, 0x33, 0x44, 0x77],
    [0x02, 0x11, 0x22, 0x33, 0x44, 0x88],
];

/// The virtual A3954 whose identifier fields carry the test's control values.
///
/// The state and the peer pages are patched on the inbound link before the session parses them, so the
/// session really holds the control serials and addresses while every published value must stay free of them.
pub struct ControlIdentifiers {
    /// Clears the TWS-connected byte, so the LDAC write cannot be confirmed in that state.
    pub one_earbud: bool,
}

#[async_trait]
impl TransportProvider for ControlIdentifiers {
    async fn connect(
        &self,
        target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let inner = VirtualSoundcoreDevice.connect(target).await?;
        Ok(Box::new(ControlLink {
            inner,
            one_earbud: self.one_earbud,
        }))
    }
}

struct ControlLink {
    inner: Box<dyn TransportLink>,
    one_earbud: bool,
}

impl TransportLink for ControlLink {
    fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
        let (tx, rx) = self.inner.split();
        (
            Box::new(ControlTx(tx)),
            Box::new(ControlRx {
                inner: rx,
                decoder: FrameDecoder::default(),
                one_earbud: self.one_earbud,
            }),
        )
    }
}

/// Rewrites the control peer addresses of the outbound peer actions back to the virtual device's synthetic
/// addresses, so the virtual responder applies and confirms the action.
///
/// The session captures every outbound frame before it reaches this link, so the archive still contains the
/// control address in the frame body; the diagnostics tap clears those six bytes before it retains the frame,
/// which is exactly what the archive assertion checks.
struct ControlTx(Box<dyn LinkTx>);

#[async_trait]
impl LinkTx for ControlTx {
    async fn send(&mut self, data: Bytes) -> Result<(), TransportError> {
        let translated = translated_peer_frame(&data).unwrap_or_else(|| data.clone());
        self.0.send(translated).await
    }

    async fn close(&mut self) {
        self.0.close().await;
    }
}

/// Replaces a control peer address in an outbound peer action with the virtual device's synthetic address.
fn translated_peer_frame(data: &[u8]) -> Option<Bytes> {
    let mut decoder = FrameDecoder::default();
    decoder.push(data);
    let frame = decoder.next_frame().ok().flatten()?;
    if !matches!(frame.command, [0x0B, 0x81..=0x83]) || frame.body.len() != 6 {
        return None;
    }
    let index = CONTROL_PEER_MACS
        .iter()
        .position(|address| frame.body.as_ref() == address)?;
    encode_frame(
        frame.direction,
        frame.command,
        &SYNTHETIC_PEER_ADDRESSES[index],
    )
    .ok()
}

struct ControlRx {
    inner: Box<dyn LinkRx>,
    /// Inbound frames may span reads, so one decoder follows the link for its whole life.
    decoder: FrameDecoder,
    one_earbud: bool,
}

#[async_trait]
impl LinkRx for ControlRx {
    async fn recv(&mut self) -> Result<Bytes, TransportError> {
        let data = self.inner.recv().await?;
        self.decoder.push(&data);
        let mut patched = Vec::with_capacity(data.len());
        loop {
            match self.decoder.next_frame() {
                Ok(Some(frame)) => {
                    let body = control_body(frame.command, &frame.body, self.one_earbud)
                        .unwrap_or_else(|| frame.body.to_vec());
                    let encoded = encode_frame(frame.direction, frame.command, &body)
                        .expect("an inbound virtual frame re-encodes");
                    patched.extend_from_slice(&encoded);
                }
                Ok(None) => break,
                // The virtual device only sends complete frames; a decode failure is forwarded unchanged so
                // the session reports it instead of the test hiding it.
                Err(_) => {
                    patched.extend_from_slice(&data);
                    break;
                }
            }
        }
        Ok(Bytes::from(patched))
    }
}

/// Replaces the measured identifier fields of an inbound virtual frame with the control values.
fn control_body(command: [u8; 2], body: &[u8], one_earbud: bool) -> Option<Vec<u8>> {
    match command {
        [0x01, 0x01] if body.len() == 165 => {
            let mut body = body.to_vec();
            body[16..32].copy_from_slice(CONTROL_DEVICE_SERIAL);
            body[38..44].copy_from_slice(&CONTROL_CASE_SERIAL);
            if one_earbud {
                // The A3954 state's TWS-connected byte.
                body[1] = 0;
            }
            Some(body)
        }
        [0x0B, 0x01] => {
            let mut body = body.to_vec();
            let mut position = 2;
            while position + 8 <= body.len() {
                let length = usize::from(body[position]);
                if length < 8 || position + length > body.len() {
                    break;
                }
                let address = &body[position + 2..position + 8];
                if let Some(index) = SYNTHETIC_PEER_ADDRESSES
                    .iter()
                    .position(|synthetic| synthetic == address)
                {
                    body[position + 2..position + 8].copy_from_slice(&CONTROL_PEER_MACS[index]);
                }
                position += length;
            }
            Some(body)
        }
        _ => None,
    }
}

/// The raw and hexadecimal forms of a marker, as a log, a window or an archive could contain them.
fn marker_forms(marker: &[u8]) -> Vec<String> {
    let raw = std::str::from_utf8(marker)
        .expect("the control marker is ASCII")
        .to_ascii_lowercase();
    let hex = marker
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>();
    vec![raw, hex.concat(), hex.join(":"), hex.join("-")]
}

/// Fails when a control identifier appears in the text in any raw or hexadecimal form.
pub fn assert_markers_absent(text: &str, context: &str) {
    let text = text.to_ascii_lowercase();
    for marker in [
        CONTROL_DEVICE_SERIAL.as_slice(),
        &CONTROL_CASE_SERIAL,
        &CONTROL_DEVICE_MAC,
    ]
    .into_iter()
    .chain(CONTROL_PEER_MACS.iter().map(<[u8; 6]>::as_slice))
    {
        for form in marker_forms(marker) {
            assert!(
                !text.contains(&form),
                "{context} contains the control identifier {form}"
            );
        }
    }
}
