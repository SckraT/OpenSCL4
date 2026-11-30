use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use bytes::{Bytes, BytesMut};
use openscl4_models::{
    A3028_AUTO_POWER_OFF, A3028_EQUALIZER_BANDS, A3028_EQUALIZER_COMMAND, A3028_EQUALIZER_PRESET,
    A3028_SOUND_MODE_FIELDS, A3062_EQUALIZER_BANDS, A3062_EQUALIZER_PRESET,
    A3062_SOUND_MODE_FIELDS, A3949_GAMING_MODE, AUTO_POWER_OFF_COMMAND, D1202_AUTO_POWER_OFF,
    D1202_DUAL_CONNECTIONS, D1202_EQUALIZER_BANDS, D1202_EQUALIZER_COMMAND, D1202_EQUALIZER_PRESET,
    D1202_LDAC, D1202_LIMIT_HIGH_VOLUME, D1202_LOW_BATTERY_PROMPT, D1202_SOUND_MODE_FIELDS,
    D1202_SPATIAL_AUDIO, D1202_TOUCH_TONE, DUAL_CONNECTIONS_FORGET_COMMAND,
    DUAL_CONNECTIONS_WRITE_COMMAND, EQUALIZER_COMMAND, GAMING_MODE_COMMAND, IDENTITY_COMMAND,
    LDAC_COMMAND, LDAC_STATE_COMMAND, LIMIT_HIGH_VOLUME_COMMAND,
    LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND, LOW_BATTERY_PROMPT_COMMAND, ModelDriver, PEERS_COMMAND,
    SOUND_MODE_COMMAND, SPATIAL_AUDIO_COMMAND, STATE_COMMAND, SoundModeWrite, TOUCH_TONE_COMMAND,
};
use openscl4_protocol::{Direction, FrameDecoder, encode_frame};
use openscl4_transport::{ConnectTarget, TransportError, TransportLink, TransportProvider};

use crate::{MockDisconnect, WithoutSoundModeAck, open_link};

const IDENTITY_REPLY: &[u8] = b"\x09\xff\0\0\x01\x01\x05\x24\x0004.2904.29A3954DEMO0000000\xb8";
const A3949_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3949-pilot-state.bin");
const D1202_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/d1202-pilot-state.bin");
const D1202C_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/d1202c-pilot-state.bin");
const A3949_GAMING_REPLIES: [&[u8]; 2] = [
    include_bytes!("../../../core/data/a3949-gaming-off.bin"),
    include_bytes!("../../../core/data/a3949-gaming-on.bin"),
];
const A3954_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3954-pilot-state.bin");
const A3062_MODE_REPLIES: [&[u8]; 3] = [
    include_bytes!("../../../core/data/a3062-mode-noise-canceling.bin"),
    include_bytes!("../../../core/data/a3062-mode-transparency.bin"),
    include_bytes!("../../../core/data/a3062-mode-normal.bin"),
];
/// A3028 and A3029 state bodies from `core/data/a3028-a3029-mode-reference.json`.
/// The reference starts from one legacy example with an A3029 serial prefix and
/// replaces the full serial at body offsets 44–59 with the synthetic
/// model-specific value `3028TEST00000000` or `3029TEST00000000`, then
/// recomputes the checksum. Neither body carries the optional extra fields.
const A3028_STATE_BODY: &[u8] = &[
    0x05, 0x00, 0xfe, 0xfe, 0x3c, 0xb4, 0x8f, 0xa0, 0x8e, 0xb4, 0x74, 0x88, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x02, 0x00, 0x01, 0x00, 0x30, 0x32, 0x2e, 0x33, 0x30, 0x33, 0x30, 0x32, 0x38,
    0x54, 0x45, 0x53, 0x54, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30,
];
const A3029_STATE_BODY: &[u8] = &[
    0x05, 0x00, 0xfe, 0xfe, 0x3c, 0xb4, 0x8f, 0xa0, 0x8e, 0xb4, 0x74, 0x88, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x02, 0x00, 0x01, 0x00, 0x30, 0x32, 0x2e, 0x33, 0x30, 0x33, 0x30, 0x32, 0x39,
    0x54, 0x45, 0x53, 0x54, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30,
];
/// The documented extra fields appended to the same state body: unknown1, touch
/// control, dual connections, auto power off (enabled, duration index 1) and the
/// ambient and battery alert prompt tones. The matrix lists this block as
/// derived from the known layout, not a separate capture.
const AUTO_POWER_OFF_EXTRA_FIELDS: [u8; 7] = [0x00, 0x00, 0x00, 0x01, 0x01, 0x01, 0x01];
const DUAL_CONNECTIONS_PEERS_COMMAND: [u8; 2] = PEERS_COMMAND;
const SOUND_MODE_ACK: &[u8] = b"\x09\xff\0\0\x01\x06\x81\x0a\0\x9a";

/// One remembered dual-connections peer of the virtual D1202 family.
///
/// The addresses and names are synthetic. The virtual device only proves the
/// conditional page read, the masking and the per-position actions; it is not a
/// capture.
#[derive(Clone)]
struct VirtualPeer {
    connected: bool,
    address: [u8; 6],
    name: &'static str,
}

/// The synthetic remembered peers the virtual D1202 family starts with.
const D1202_PEERS: [VirtualPeer; 2] = [
    VirtualPeer {
        connected: true,
        address: [0x02, 0x11, 0x22, 0x33, 0x44, 0x55],
        name: "Synthetic Peer One",
    },
    VirtualPeer {
        connected: false,
        address: [0x02, 0x11, 0x22, 0x33, 0x44, 0x66],
        name: "Synthetic Peer Two",
    },
];

/// A virtual Soundcore Liberty 4 Pro with per-connection sound-mode state.
pub struct VirtualSoundcoreDevice;

impl VirtualSoundcoreDevice {
    /// Applies writes and answers state requests while withholding the write ACK.
    pub fn without_sound_mode_ack() -> impl TransportProvider {
        WithoutSoundModeAck
    }

    /// Creates a virtual device that retains its settings across links.
    pub fn with_shared_state() -> SharedVirtualSoundcoreDevice {
        SharedVirtualSoundcoreDevice {
            state: initial_state(ModelDriver::A3954),
        }
    }
}

/// A virtual Space One Pro that responds with independently captured state frames.
pub struct VirtualA3062;

impl VirtualA3062 {
    /// Continues to answer state reads while ignoring equalizer writes.
    pub fn without_equalizer_write() -> impl TransportProvider {
        WithoutEqualizerWrite
    }
}

/// Opens a virtual A3062 link with the given responder options.
fn a3062_link(options: ResponderOptions) -> Box<dyn TransportLink> {
    let model = ModelDriver::A3062;
    open_link(Some(Responder::with_state(
        model,
        options,
        initial_state(model),
    )))
    .0
}

#[async_trait]
impl TransportProvider for VirtualA3062 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(a3062_link(ResponderOptions {
            acknowledge_writes: true,
            apply_equalizer: true,
        }))
    }
}

/// A virtual Space One Pro that never applies an equalizer write.
struct WithoutEqualizerWrite;

#[async_trait]
impl TransportProvider for WithoutEqualizerWrite {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(a3062_link(ResponderOptions {
            acknowledge_writes: true,
            apply_equalizer: false,
        }))
    }
}

/// A virtual P20i with a gaming-mode flag backed by measured responses.
pub struct VirtualA3949;

/// A virtual P31i that answers state reads from the measured family capture.
pub struct VirtualD1202;

/// A virtual R60i NC that answers state reads from the measured family capture.
pub struct VirtualD1202C;

fn d1202_link(model: ModelDriver) -> Box<dyn TransportLink> {
    open_link(Some(Responder::with_state(
        model,
        ResponderOptions {
            acknowledge_writes: true,
            apply_equalizer: true,
        },
        initial_state(model),
    )))
    .0
}

#[async_trait]
impl TransportProvider for VirtualD1202 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(d1202_link(ModelDriver::D1202))
    }
}

#[async_trait]
impl TransportProvider for VirtualD1202C {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(d1202_link(ModelDriver::D1202C))
    }
}

/// A virtual A3028 that answers state reads from the family reference.
pub struct VirtualA3028;

impl VirtualA3028 {
    /// Serves the same state with the documented auto power off extra fields.
    pub fn with_auto_power_off() -> impl TransportProvider {
        FamilyWithAutoPowerOff(ModelDriver::A3028)
    }
}

/// A virtual A3029 that answers state reads from the family reference.
pub struct VirtualA3029;

fn family_link(model: ModelDriver) -> Box<dyn TransportLink> {
    family_link_with_state(model, initial_state(model))
}

fn family_link_with_state(
    model: ModelDriver,
    state: Arc<Mutex<Vec<u8>>>,
) -> Box<dyn TransportLink> {
    open_link(Some(Responder::with_state(
        model,
        ResponderOptions {
            acknowledge_writes: true,
            apply_equalizer: true,
        },
        state,
    )))
    .0
}

#[async_trait]
impl TransportProvider for VirtualA3028 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(family_link(ModelDriver::A3028))
    }
}

#[async_trait]
impl TransportProvider for VirtualA3029 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(family_link(ModelDriver::A3029))
    }
}

struct FamilyWithAutoPowerOff(ModelDriver);

#[async_trait]
impl TransportProvider for FamilyWithAutoPowerOff {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let mut body = initial_state(self.0)
            .lock()
            .expect("virtual state lock")
            .clone();
        body.extend_from_slice(&AUTO_POWER_OFF_EXTRA_FIELDS);
        Ok(family_link_with_state(self.0, Arc::new(Mutex::new(body))))
    }
}

#[async_trait]
impl TransportProvider for VirtualA3949 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let model = ModelDriver::A3949;
        Ok(open_link(Some(Responder::with_state(
            model,
            ResponderOptions {
                acknowledge_writes: true,
                apply_equalizer: false,
            },
            initial_state(model),
        )))
        .0)
    }
}

/// A virtual device whose state is shared by successive connections.
pub struct SharedVirtualSoundcoreDevice {
    state: Arc<Mutex<Vec<u8>>>,
}

impl SharedVirtualSoundcoreDevice {
    /// Opens a link with fault injection and no sound-mode ACK.
    pub fn connect_with_fault_injection(&self) -> (Box<dyn TransportLink>, MockDisconnect) {
        open_link(Some(Responder::with_state(
            ModelDriver::A3954,
            ResponderOptions {
                acknowledge_writes: false,
                apply_equalizer: false,
            },
            Arc::clone(&self.state),
        )))
    }
}

/// How the virtual responder treats device writes.
#[derive(Clone, Copy)]
struct ResponderOptions {
    /// Whether a successful write is answered with an empty ACK.
    acknowledge_writes: bool,
    /// Whether an A3062 equalizer write changes the virtual device's curve.
    apply_equalizer: bool,
}

pub struct Responder {
    inner: ResponderKind,
}

enum ResponderKind {
    Device(DeviceResponder),
    ReadOnly(ReadOnlyResponder),
}

impl Responder {
    pub fn new(acknowledge_writes: bool) -> Self {
        Self {
            inner: ResponderKind::Device(DeviceResponder::new(acknowledge_writes)),
        }
    }

    fn with_state(
        model: ModelDriver,
        options: ResponderOptions,
        state: Arc<Mutex<Vec<u8>>>,
    ) -> Self {
        Self {
            inner: ResponderKind::Device(DeviceResponder::with_state(model, options, state)),
        }
    }

    fn read_only(identity: Bytes, state: Vec<u8>) -> Self {
        Self {
            inner: ResponderKind::ReadOnly(ReadOnlyResponder::new(identity, state)),
        }
    }

    pub fn reply(&mut self, chunk: &[u8]) -> Option<Bytes> {
        match &mut self.inner {
            ResponderKind::Device(responder) => responder.reply(chunk),
            ResponderKind::ReadOnly(responder) => responder.reply(chunk),
        }
    }
}

struct DeviceResponder {
    model: ModelDriver,
    decoder: FrameDecoder,
    state: Arc<Mutex<Vec<u8>>>,
    options: ResponderOptions,
    /// Remembered dual-connections peers of the virtual D1202 family.
    peers: Option<Vec<VirtualPeer>>,
}

impl DeviceResponder {
    fn new(acknowledge_writes: bool) -> Self {
        let model = ModelDriver::A3954;
        Self::with_state(
            model,
            ResponderOptions {
                acknowledge_writes,
                apply_equalizer: false,
            },
            initial_state(model),
        )
    }

    fn with_state(
        model: ModelDriver,
        options: ResponderOptions,
        state: Arc<Mutex<Vec<u8>>>,
    ) -> Self {
        let peers =
            matches!(model, ModelDriver::D1202 | ModelDriver::D1202C).then(|| D1202_PEERS.to_vec());
        Self {
            model,
            decoder: FrameDecoder::default(),
            state,
            options,
            peers,
        }
    }

    fn reply(&mut self, chunk: &[u8]) -> Option<Bytes> {
        self.decoder.push(chunk);
        let mut replies = BytesMut::new();
        loop {
            let frame = match self.decoder.next_frame() {
                Ok(Some(frame)) => frame,
                Ok(None) => break,
                Err(_) => continue,
            };
            if frame.direction != Direction::Outbound {
                continue;
            }
            if frame.command == IDENTITY_COMMAND && frame.body.is_empty() {
                if self.model == ModelDriver::A3954 {
                    replies.extend_from_slice(IDENTITY_REPLY);
                }
            } else if frame.command == self.model.state_command() && frame.body.is_empty() {
                let state = self.state.lock().expect("virtual state lock");
                if let Ok(state) = encode_frame(Direction::Inbound, frame.command, &state) {
                    replies.extend_from_slice(&state);
                }
            } else if matches!(self.model, ModelDriver::D1202 | ModelDriver::D1202C)
                && frame.command == DUAL_CONNECTIONS_PEERS_COMMAND
                && frame.body.is_empty()
            {
                if let Some(peers) = &self.peers {
                    replies.extend_from_slice(&d1202_peer_pages(peers));
                }
            } else if matches!(self.model, ModelDriver::D1202 | ModelDriver::D1202C)
                && frame.command == DUAL_CONNECTIONS_WRITE_COMMAND
                && self.d1202_flag_applied(D1202_DUAL_CONNECTIONS, &frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) =
                    encode_frame(Direction::Inbound, DUAL_CONNECTIONS_WRITE_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if matches!(self.model, ModelDriver::D1202 | ModelDriver::D1202C)
                && frame.command == DUAL_CONNECTIONS_FORGET_COMMAND
                && self.d1202_peer_forgotten(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) =
                    encode_frame(Direction::Inbound, DUAL_CONNECTIONS_FORGET_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if matches!(self.model, ModelDriver::D1202 | ModelDriver::D1202C)
                && (frame.command == LDAC_COMMAND
                    && self.d1202_flag_applied(D1202_LDAC, &frame.body)
                    || frame.command == TOUCH_TONE_COMMAND
                        && self.d1202_flag_applied(D1202_TOUCH_TONE, &frame.body)
                    || frame.command == LOW_BATTERY_PROMPT_COMMAND
                        && self.d1202_flag_applied(D1202_LOW_BATTERY_PROMPT, &frame.body)
                    || frame.command == LIMIT_HIGH_VOLUME_COMMAND
                        && self.d1202_limit_applied(&frame.body)
                    || frame.command == LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND
                        && self.d1202_refresh_rate_applied(&frame.body))
            {
                // The legacy flag writes are fire-and-forget; the dedicated
                // LDAC read or a fresh state read confirms them.
            } else if matches!(self.model, ModelDriver::D1202 | ModelDriver::D1202C)
                && frame.command == LDAC_STATE_COMMAND
                && frame.body.is_empty()
            {
                let state = self.state.lock().expect("virtual state lock");
                if let Ok(reply) =
                    encode_frame(Direction::Inbound, LDAC_STATE_COMMAND, &[state[D1202_LDAC]])
                {
                    replies.extend_from_slice(&reply);
                }
            } else if self.model == ModelDriver::A3954
                && frame.command == DUAL_CONNECTIONS_PEERS_COMMAND
                && frame.body.is_empty()
            {
                // The fixture has no stored peers. Reply with one empty list segment.
                if let Ok(peers) = encode_frame(Direction::Inbound, frame.command, &[1, 1]) {
                    replies.extend_from_slice(&peers);
                }
            } else if frame.command == SOUND_MODE_COMMAND
                && self.apply_sound_mode(&frame.body)
                && self.options.acknowledge_writes
            {
                replies.extend_from_slice(SOUND_MODE_ACK);
            } else if matches!(self.model, ModelDriver::D1202 | ModelDriver::D1202C)
                && frame.command == SPATIAL_AUDIO_COMMAND
                && self.spatial_audio_applied(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(Direction::Inbound, SPATIAL_AUDIO_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if self.model == ModelDriver::A3062
                && frame.command == EQUALIZER_COMMAND
                && self.options.acknowledge_writes
                && self.equalizer_applied(&frame.body)
                && let Ok(ack) = encode_frame(Direction::Inbound, EQUALIZER_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if matches!(self.model, ModelDriver::A3028 | ModelDriver::A3029)
                && frame.command == A3028_EQUALIZER_COMMAND
                && self.options.acknowledge_writes
                && self.equalizer_applied(&frame.body)
                && let Ok(ack) = encode_frame(Direction::Inbound, A3028_EQUALIZER_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if matches!(self.model, ModelDriver::D1202 | ModelDriver::D1202C)
                && frame.command == D1202_EQUALIZER_COMMAND
                && self.options.acknowledge_writes
                && self.equalizer_applied(&frame.body)
                && let Ok(ack) = encode_frame(Direction::Inbound, D1202_EQUALIZER_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if self.model == ModelDriver::A3949
                && frame.command == GAMING_MODE_COMMAND
                && self.apply_gaming_mode(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(Direction::Inbound, GAMING_MODE_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if matches!(
                self.model,
                ModelDriver::A3028 | ModelDriver::A3029 | ModelDriver::D1202 | ModelDriver::D1202C
            ) && frame.command == AUTO_POWER_OFF_COMMAND
                && self.auto_power_off_applied(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(Direction::Inbound, AUTO_POWER_OFF_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            }
        }
        (!replies.is_empty()).then(|| replies.freeze())
    }

    /// Applies a one-byte on/off flag of the virtual D1202 family.
    fn d1202_flag_applied(&self, offset: usize, body: &[u8]) -> bool {
        let [enabled @ 0..=1] = body else {
            return false;
        };
        let mut state = self.state.lock().expect("virtual state lock");
        let Some(field) = state.get_mut(offset) else {
            return false;
        };
        *field = *enabled;
        true
    }

    /// Applies the `20 82` enable flag and decibel limit of the limiter.
    fn d1202_limit_applied(&self, body: &[u8]) -> bool {
        let [enabled @ 0..=1, db_limit] = body else {
            return false;
        };
        let mut state = self.state.lock().expect("virtual state lock");
        let Some(fields) = state.get_mut(D1202_LIMIT_HIGH_VOLUME) else {
            return false;
        };
        fields[0] = *enabled;
        fields[1] = *db_limit;
        true
    }

    /// Applies the `20 81` refresh rate of the limiter.
    fn d1202_refresh_rate_applied(&self, body: &[u8]) -> bool {
        let [refresh_rate @ 0..=2] = body else {
            return false;
        };
        let mut state = self.state.lock().expect("virtual state lock");
        let Some(field) = state.get_mut(D1202_LIMIT_HIGH_VOLUME.start + 2) else {
            return false;
        };
        *field = *refresh_rate;
        true
    }

    /// Forgets the remembered peer whose address the `0B 83` body carries.
    fn d1202_peer_forgotten(&mut self, body: &[u8]) -> bool {
        let Ok(address) = <[u8; 6]>::try_from(body) else {
            return false;
        };
        let Some(peers) = &mut self.peers else {
            return false;
        };
        let Some(index) = peers.iter().position(|peer| peer.address == address) else {
            return false;
        };
        peers.remove(index);
        true
    }

    fn apply_gaming_mode(&self, body: &[u8]) -> bool {
        let [enabled @ 0..=1] = body else {
            return false;
        };
        let captured = fixture_body(self.model, A3949_GAMING_REPLIES[usize::from(*enabled)]);
        let mut state = self.state.lock().expect("virtual state lock");
        state[A3949_GAMING_MODE] = captured[A3949_GAMING_MODE];
        true
    }

    fn apply_sound_mode(&self, body: &[u8]) -> bool {
        let mut state = self.state.lock().expect("virtual state lock");
        match self.model {
            ModelDriver::A3954 => SoundModeWrite::decode(body)
                .and_then(|write| write.apply_to_state(&mut state))
                .is_ok(),
            ModelDriver::A3062 => {
                // The outgoing golden fixtures and the measured responses use this control profile.
                let [mode @ 0..=2, 0x51, 1, 1, 0, 5] = body else {
                    return false;
                };
                let captured = fixture_body(self.model, A3062_MODE_REPLIES[usize::from(*mode)]);
                state[A3062_SOUND_MODE_FIELDS].copy_from_slice(&captured[A3062_SOUND_MODE_FIELDS]);
                true
            }
            ModelDriver::A3028 | ModelDriver::A3029 => {
                let [_mode @ 0..=2, _nc @ 0..=3, _transparency @ 0..=1, _custom] = body else {
                    return false;
                };
                state[A3028_SOUND_MODE_FIELDS].copy_from_slice(body);
                true
            }
            ModelDriver::D1202 | ModelDriver::D1202C => {
                let [_mode @ 0..=2, ..] = body else {
                    return false;
                };
                if body.len() != D1202_SOUND_MODE_FIELDS.len() {
                    return false;
                }
                state[D1202_SOUND_MODE_FIELDS].copy_from_slice(body);
                true
            }
            ModelDriver::A3949 => false,
        }
    }

    /// Applies an equalizer write; a withheld application answers nothing.
    fn equalizer_applied(&self, body: &[u8]) -> bool {
        if !self.options.apply_equalizer {
            return false;
        }
        let mut state = self.state.lock().expect("virtual state lock");
        match self.model {
            ModelDriver::A3062 => {
                // The write body starts with the preset, the hear-id genre, and the bands.
                let (Some(preset), Some(bands)) = (body.get(0..2), body.get(4..14)) else {
                    return false;
                };
                // The state carries the curve at the offsets the models crate measured.
                state[A3062_EQUALIZER_PRESET].copy_from_slice(preset);
                state[A3062_EQUALIZER_BANDS].copy_from_slice(bands);
                true
            }
            ModelDriver::A3028 | ModelDriver::A3029 => {
                // The family write is the preset followed directly by eight bands.
                let (Some(preset), Some(bands)) = (body.get(0..2), body.get(2..10)) else {
                    return false;
                };
                state[A3028_EQUALIZER_PRESET].copy_from_slice(preset);
                state[A3028_EQUALIZER_BANDS].copy_from_slice(bands);
                true
            }
            ModelDriver::D1202 | ModelDriver::D1202C => {
                // The write is the preset, the hear-id genre, then both channels.
                let (Some(preset), Some(left), Some(right)) =
                    (body.get(0..2), body.get(4..14), body.get(14..24))
                else {
                    return false;
                };
                state[D1202_EQUALIZER_PRESET].copy_from_slice(preset);
                state[D1202_EQUALIZER_BANDS].copy_from_slice(left);
                state[openscl4_models::D1202_EQUALIZER_RIGHT_BANDS].copy_from_slice(right);
                // The legacy path disables spatial audio with the equalizer write.
                state[D1202_SPATIAL_AUDIO.start] = 0;
                true
            }
            ModelDriver::A3949 | ModelDriver::A3954 => false,
        }
    }

    /// Applies an enabled spatial audio write.
    fn spatial_audio_applied(&self, body: &[u8]) -> bool {
        let [enabled @ 0..=1, 0, mode] = body else {
            return false;
        };
        let mut state = self.state.lock().expect("virtual state lock");
        let start = D1202_SPATIAL_AUDIO.start;
        state[start] = *enabled;
        state[start + 1] = *mode;
        true
    }

    /// Applies an auto power off write only when the state carries the value.
    fn auto_power_off_applied(&self, body: &[u8]) -> bool {
        let [_enabled @ 0..=1, _duration] = body else {
            return false;
        };
        let offset = if matches!(self.model, ModelDriver::D1202 | ModelDriver::D1202C) {
            D1202_AUTO_POWER_OFF.start
        } else {
            A3028_AUTO_POWER_OFF.start
        };
        let mut state = self.state.lock().expect("virtual state lock");
        let Some(value) = state.get_mut(offset..offset + 2) else {
            return false;
        };
        value.copy_from_slice(body);
        true
    }
}

/// A virtual device whose identity is outside the measured registry.
pub struct VirtualUnknownIdentity;

#[async_trait]
impl TransportProvider for VirtualUnknownIdentity {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let identity = encode_frame(
            Direction::Inbound,
            IDENTITY_COMMAND,
            b"04.3004.309999UNKNOWN00000",
        )
        .expect("valid unknown identity frame");
        let state = fixture_body(ModelDriver::A3954, A3954_STATE_REPLY);
        Ok(open_link(Some(Responder::read_only(identity, state))).0)
    }
}

/// A virtual A3954 that answers its state request with an unconfirmed layout.
pub struct VirtualIncompatibleA3954;

#[async_trait]
impl TransportProvider for VirtualIncompatibleA3954 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let mut state = fixture_body(ModelDriver::A3954, A3954_STATE_REPLY);
        state.extend_from_slice(b"UNTRUSTED-STATE");
        Ok(open_link(Some(Responder::read_only(
            Bytes::from_static(IDENTITY_REPLY),
            state,
        )))
        .0)
    }
}

struct ReadOnlyResponder {
    identity: Bytes,
    state: Vec<u8>,
    decoder: FrameDecoder,
}

impl ReadOnlyResponder {
    fn new(identity: Bytes, state: Vec<u8>) -> Self {
        Self {
            identity,
            state,
            decoder: FrameDecoder::default(),
        }
    }

    fn reply(&mut self, chunk: &[u8]) -> Option<Bytes> {
        self.decoder.push(chunk);
        let mut replies = BytesMut::new();
        loop {
            let frame = match self.decoder.next_frame() {
                Ok(Some(frame)) => frame,
                Ok(None) => break,
                Err(_) => continue,
            };
            if frame.direction != Direction::Outbound {
                continue;
            }
            if frame.command == IDENTITY_COMMAND && frame.body.is_empty() {
                replies.extend_from_slice(&self.identity);
            } else if frame.command == STATE_COMMAND
                && frame.body.is_empty()
                && let Ok(state) = encode_frame(Direction::Inbound, STATE_COMMAND, &self.state)
            {
                replies.extend_from_slice(&state);
            }
        }
        (!replies.is_empty()).then(|| replies.freeze())
    }
}

/// Builds the fixed `0B 01` page responses of the virtual D1202 family.
///
/// One page carries one remembered peer in the legacy container layout: the
/// page count, the one-based page index, then the record length, the connection
/// flag, the synthetic address and the zero-padded synthetic name.
fn d1202_peer_pages(peers: &[VirtualPeer]) -> Vec<u8> {
    let total = u8::try_from(peers.len().max(1)).expect("virtual peer count");
    let mut bytes = Vec::new();
    for (index, peer) in peers.iter().enumerate() {
        let mut body = vec![total, (index + 1) as u8, 0x28, u8::from(peer.connected)];
        body.extend_from_slice(&peer.address);
        let mut name = [0u8; 32];
        name[..peer.name.len()].copy_from_slice(peer.name.as_bytes());
        body.extend_from_slice(&name);
        if let Ok(frame) = encode_frame(Direction::Inbound, DUAL_CONNECTIONS_PEERS_COMMAND, &body) {
            bytes.extend_from_slice(&frame);
        }
    }
    if peers.is_empty()
        && let Ok(frame) = encode_frame(Direction::Inbound, DUAL_CONNECTIONS_PEERS_COMMAND, &[1, 1])
    {
        bytes.extend_from_slice(&frame);
    }
    bytes
}

fn initial_state(model: ModelDriver) -> Arc<Mutex<Vec<u8>>> {
    let bytes = match model {
        ModelDriver::A3028 => A3028_STATE_BODY.to_vec(),
        ModelDriver::A3029 => A3029_STATE_BODY.to_vec(),
        ModelDriver::A3062 => fixture_body(model, A3062_MODE_REPLIES[2]),
        ModelDriver::A3949 => fixture_body(model, A3949_STATE_REPLY),
        ModelDriver::A3954 => fixture_body(model, A3954_STATE_REPLY),
        ModelDriver::D1202 => fixture_body(model, D1202_STATE_REPLY),
        ModelDriver::D1202C => fixture_body(model, D1202C_STATE_REPLY),
    };
    Arc::new(Mutex::new(bytes))
}

fn fixture_body(model: ModelDriver, bytes: &[u8]) -> Vec<u8> {
    let mut decoder = FrameDecoder::default();
    decoder.push(bytes);
    let state = decoder
        .next_frame()
        .expect("valid virtual state fixture")
        .expect("complete virtual state fixture");
    assert_eq!(state.command, model.state_command());
    assert_eq!(state.direction, Direction::Inbound);
    state.body.to_vec()
}
