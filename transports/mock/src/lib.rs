//! In-memory transport for testing byte exchange without Bluetooth.

#![forbid(unsafe_code)]

mod virtual_device;

use virtual_device::Responder;
pub use virtual_device::{
    SharedVirtualSoundcoreDevice, VirtualA3004, VirtualA3005, VirtualA3027, VirtualA3028,
    VirtualA3029, VirtualA3030, VirtualA3031, VirtualA3033, VirtualA3035, VirtualA3040,
    VirtualA3062, VirtualA3116, VirtualA3330, VirtualA3388, VirtualA3876, VirtualA3909,
    VirtualA3926, VirtualA3930, VirtualA3931, VirtualA3933, VirtualA3935, VirtualA3936,
    VirtualA3939, VirtualA3944, VirtualA3945, VirtualA3947, VirtualA3948, VirtualA3949,
    VirtualA3951, VirtualA3952, VirtualA3953, VirtualA3955, VirtualA3957, VirtualA3959,
    VirtualA3968, VirtualD1101, VirtualD1202, VirtualD1202C, VirtualD1301,
    VirtualIncompatibleA3954, VirtualSoundcoreDevice, VirtualUnknownIdentity, VirtualUnknownTws,
};

use async_trait::async_trait;
use bytes::Bytes;
use openscl4_transport::{
    ConnectTarget, LinkRx, LinkTx, TransportError, TransportLink, TransportProvider,
};
use tokio::sync::{mpsc, watch};

/// A bounded loopback that delivers each sent chunk to the receiver.
pub struct MockTransport;

impl MockTransport {
    /// Opens a loopback link with a handle for simulating loss of this connection.
    pub fn connect_with_fault_injection(&self) -> (Box<dyn TransportLink>, MockDisconnect) {
        open_link(None)
    }
}

fn open_link(responder: Option<Responder>) -> (Box<dyn TransportLink>, MockDisconnect) {
    let (tx, rx) = mpsc::channel(16);
    let (trigger, disconnected) = watch::channel(false);
    (
        Box::new(LoopbackLink {
            tx,
            rx,
            disconnected,
            responder,
        }),
        MockDisconnect(trigger),
    )
}

#[async_trait]
impl TransportProvider for VirtualSoundcoreDevice {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(open_link(Some(Responder::new(true))).0)
    }
}

struct WithoutSoundModeAck;

#[async_trait]
impl TransportProvider for WithoutSoundModeAck {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(open_link(Some(Responder::new(false))).0)
    }
}

#[async_trait]
impl TransportProvider for MockTransport {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let (link, _) = self.connect_with_fault_injection();
        Ok(link)
    }
}

/// Simulates unexpected loss of a single mock connection.
///
/// Dropping this handle leaves the connection open.
pub struct MockDisconnect(watch::Sender<bool>);

impl MockDisconnect {
    /// Disconnects the link and releases pending reads and sends.
    pub fn disconnect(&self) {
        self.0.send_replace(true);
    }
}

struct LoopbackLink {
    tx: mpsc::Sender<Bytes>,
    rx: mpsc::Receiver<Bytes>,
    disconnected: watch::Receiver<bool>,
    responder: Option<Responder>,
}

impl TransportLink for LoopbackLink {
    fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
        (
            Box::new(LoopbackTx {
                tx: Some(self.tx),
                disconnected: self.disconnected.clone(),
                responder: self.responder,
            }),
            Box::new(LoopbackRx {
                rx: self.rx,
                disconnected: self.disconnected,
            }),
        )
    }
}

struct LoopbackTx {
    tx: Option<mpsc::Sender<Bytes>>,
    disconnected: watch::Receiver<bool>,
    responder: Option<Responder>,
}

#[async_trait]
impl LinkTx for LoopbackTx {
    async fn send(&mut self, data: Bytes) -> Result<(), TransportError> {
        let tx = self.tx.as_ref().ok_or(TransportError::Closed)?;
        tokio::select! {
            biased;
            Ok(_) = self.disconnected.wait_for(|disconnected| *disconnected) => {
                Err(TransportError::Disconnected)
            }
            result = async {
                let data = match &mut self.responder {
                    Some(responder) => responder.reply(&data),
                    None => Some(data),
                };
                if let Some(data) = data {
                    tx.send(data).await.map_err(|_| TransportError::Closed)?;
                }
                Ok(())
            } => result,
        }
    }

    async fn close(&mut self) {
        self.tx = None;
    }
}

struct LoopbackRx {
    rx: mpsc::Receiver<Bytes>,
    disconnected: watch::Receiver<bool>,
}

#[async_trait]
impl LinkRx for LoopbackRx {
    async fn recv(&mut self) -> Result<Bytes, TransportError> {
        tokio::select! {
            biased;
            Ok(_) = self.disconnected.wait_for(|disconnected| *disconnected) => {
                Err(TransportError::Disconnected)
            }
            data = self.rx.recv() => data.ok_or(TransportError::Closed),
        }
    }
}
