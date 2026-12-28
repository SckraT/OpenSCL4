//! The exported modular-session service.
//!
//! One service owns at most one active session and one foreign listener. The
//! session is created with [`ReconnectPolicy::External`], so a lost link ends
//! in a typed failure instead of an internal retry loop; the platform owns
//! reconnection. Closing a screen leaves the session and its listener intact;
//! closing the service releases the link and the listener.
//!
//! Every lifecycle transition and the whole mode cycle are serialized on the
//! service. Opening waits for a previous close to release the old link, so a
//! re-entered screen can never observe two sessions. Listener delivery is
//! serialized too: a registration receives the revision current at the moment
//! it subscribes before any later revision, a revision published by a replaced
//! session is ignored, and a listener may release its own registration from
//! inside the callback. An explicit close ends the session's command queue
//! before it waits for an accepted cycle, so the cycle cannot send its restore
//! frame after the close; leaving a screen only releases the registration and
//! leaves the accepted operation running.

use std::{
    str::FromStr,
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    thread::ThreadId,
    time::Duration,
};

use openscl4_session::{
    CommandOutcome, ConnectionState, ModelDriver, ReconnectPolicy, SessionCommand, SessionHandle,
    SessionRunner, SessionView, SoundMode, SoundModeSetting, registry,
};
use openscl4_transport::{ConnectTarget, RedactedMac, TransportProvider};
use openscl4_transport_mock::VirtualSoundcoreDevice;
use openscq30_lib::{
    client::catalog::{
        self, CatalogWriteFailure, Command, Readout, RememberedStrengths, SleepAudioWriteError,
    },
    settings::{SettingId, Value},
};
use tokio::{
    runtime::Runtime,
    sync::{oneshot, watch},
    task::JoinHandle,
};
use tracing::warn;

use openscl4_models::{
    DeviceState, DualConnectionsPeer, PeerId, SourceControlIdentity, source_control_identities,
};

#[cfg(test)]
use super::types::view_from_session;
use super::{
    catalog::{ModularSettingKind, catalog_from_state},
    profiles::{self, ProfileWriteError},
    rfcomm::{AndroidRfcommConnector, AndroidRfcommTransportProvider, ModularRfcommTarget},
    types::{
        ModularCommandFailure, ModularConnection, ModularListenerError,
        ModularLiveEqualizerOutcome, ModularModeCycle, ModularPeer, ModularPeerAction,
        ModularPostSleepAudio, ModularProfileStoreFailure, ModularQuickPreset, ModularRejection,
        ModularServiceError, ModularSessionView, ModularSleepAudio, ModularSnapshot,
        ModularSoundModeSetting, ModularStoredPresetApply, ModularWriteResult,
        command_failure_with_readout_and_failure, quick_preset_values, session_failure,
        snapshot_from_state_with_readout_and_failure,
        snapshot_from_state_with_readout_failure_and_peers, sound_mode_setting,
        view_from_session_with_readout_failure_and_peers,
    },
};

/// The delay in which the view mirror delivers the final revision after a close.
const MIRROR_DRAIN_TIMEOUT: Duration = Duration::from_secs(1);

/// Receives confirmed session revisions for the platform.
///
/// A registration is called from the bridge's own threads. `subscribe`
/// delivers the cached revision before it returns, and later revisions then
/// arrive in publication order; a listener does not have to block and only
/// publishes the value to its own state flow. The bridge does not hold its
/// state lock while the callback runs, so a listener may release its own
/// subscription from inside [`ModularSessionListener::on_view`].
#[uniffi::export(with_foreign)]
pub trait ModularSessionListener: Send + Sync {
    /// Delivers one published session revision.
    fn on_view(&self, view: ModularSessionView) -> Result<(), ModularListenerError>;
}

/// A handle to one listener registration on a service.
///
/// The service owns the listener; this handle only releases the registration.
/// Closing it is idempotent and never closes the session itself. It may be
/// called from inside the listener callback: the registration is released
/// before the call returns instead of waiting for the callback that made it.
#[derive(uniffi::Object)]
pub struct ModularSessionSubscription {
    inner: Arc<Inner>,
    id: u64,
}

#[uniffi::export]
impl ModularSessionSubscription {
    /// Releases the listener registration of this subscription.
    pub fn unsubscribe(&self) {
        release_listener(&self.inner, self.id);
    }
}

impl Drop for ModularSessionSubscription {
    fn drop(&mut self) {
        release_listener(&self.inner, self.id);
    }
}

/// Bridge service that owns the modular session of the Android pilot.
#[derive(uniffi::Object)]
pub struct ModularSessionService {
    inner: Arc<Inner>,
}

struct Inner {
    runtime: Mutex<Option<Arc<Runtime>>>,
    state: Mutex<ServiceState>,
    /// Serializes listener callbacks and every registration change.
    ///
    /// A callback runs without the state lock, so it may release its own
    /// subscription; the gate is reentrant for that thread so the nested
    /// `unsubscribe` takes the same right instead of deadlocking. Every other
    /// thread waits for an in-flight callback before it installs or releases a
    /// registration, so revisions reach one registration in publication order
    /// and a released registration is not called after `unsubscribe` returns.
    callbacks: CallbackGate,
    /// Serializes open and close, including the time a close spends waiting
    /// for the link to be released.
    lifecycle: Mutex<()>,
    /// Serializes every session write: the mode cycle and the single-setting
    /// writes share one execution right, so two submitted writes never
    /// interleave their frames and the cycle's original mode is read only when
    /// no other write can change it.
    writes: Mutex<()>,
    /// The sound-mode strengths the shared catalog command remembers for the
    /// current session.
    ///
    /// The first element is the session token the memory belongs to: a new
    /// session starts from its own confirmed state instead of inheriting the
    /// strengths of a previous one. Access is serialized by `writes`, like the
    /// catalog command itself.
    strengths: Mutex<(u64, RememberedStrengths)>,
    /// Stable opaque identities and the last confirmed source projection seen
    /// by this service. Tokens are process-unique and never reused by another
    /// service instance.
    ///
    /// The session addresses a peer by its private [`PeerId`]; a client only
    /// sees the token allocated here. The token stays with the same remembered
    /// peer when the device reorders its list, and an unknown token is refused
    /// before a frame instead of falling back to a position.
    peer_projection: Mutex<PeerProjection>,
}

#[derive(Default)]
struct PeerTokens {
    entries: Vec<(PeerId, u64)>,
}

#[derive(Default)]
struct PeerProjection {
    tokens: PeerTokens,
    /// The confirmed peer list of the last Ready revision.
    ///
    /// The session drops its private peer list on a link loss, but a client
    /// keeps the last confirmed snapshot available read-only during recovery.
    /// Retaining the sanitized peers lets that snapshot keep its source tokens
    /// while recomputing the control marker against the current local name
    /// instead of trusting an older snapshot flag.
    last_confirmed: Option<Vec<DualConnectionsPeer>>,
    /// The phone's own Bluetooth adapter name, used only to mark its connected
    /// source row. It never leaves this projection or crosses the UniFFI boundary.
    local_source_name: Option<String>,
}

impl PeerProjection {
    /// Projects the confirmed Ready list, keeping only tokens of sources that
    /// are still remembered by this revision.
    fn project_ready(
        &mut self,
        peers: Option<&[DualConnectionsPeer]>,
        multipoint_enabled: bool,
    ) -> Option<Vec<ModularPeer>> {
        match peers {
            Some(peers) => {
                self.tokens
                    .entries
                    .retain(|(known, _)| peers.iter().any(|peer| peer.id == *known));
                self.last_confirmed = Some(peers.to_vec());
                Some(
                    self.tokens
                        .project(peers, self.local_source_name.as_deref()),
                )
            }
            // While multipoint is confirmed enabled, a state revision can be
            // published before its refreshed peer list completes. Keep the
            // tokens and last confirmed list so that completion (and a link
            // loss in the meantime) never swaps identities or loses the list.
            None if multipoint_enabled => None,
            // A confirmed state without multipoint cannot own remembered peers;
            // its previous list and private identities are no longer needed.
            None => {
                self.clear();
                None
            }
        }
    }

    /// Returns the projection for a session revision: fresh confirmed list for
    /// Ready, cached last confirmed list for the snapshots of a lost link.
    fn project_view(
        &mut self,
        ready: bool,
        multipoint_enabled: bool,
        peers: Option<&[DualConnectionsPeer]>,
    ) -> Option<Vec<ModularPeer>> {
        if ready {
            self.project_ready(peers, multipoint_enabled)
        } else {
            let confirmed = self.last_confirmed.clone()?;
            Some(
                self.tokens
                    .project(&confirmed, self.local_source_name.as_deref()),
            )
        }
    }

    fn clear(&mut self) {
        self.tokens.entries.clear();
        self.last_confirmed = None;
    }
}

/// Opaque source tokens are allocated for the whole process so a token from a
/// replaced service instance can never name another remembered source.
static NEXT_PEER_TOKEN: AtomicU64 = AtomicU64::new(1);

impl PeerTokens {
    /// Projects the session's opaque peer ids onto the client tokens of this
    /// service, allocating one token the first time a remembered peer is seen.
    fn project(
        &mut self,
        peers: &[DualConnectionsPeer],
        local_source_name: Option<&str>,
    ) -> Vec<ModularPeer> {
        let identities = source_control_identities(peers, local_source_name);
        assert!(
            identities
                .iter()
                .filter(|identity| matches!(identity, SourceControlIdentity::ThisDevice))
                .count()
                <= 1,
            "the bridge must publish at most one controlling source for a confirmed list"
        );
        peers
            .iter()
            .zip(identities)
            .map(|(peer, identity)| {
                let id = if let Some((_, token)) =
                    self.entries.iter().find(|(known, _)| *known == peer.id)
                {
                    *token
                } else {
                    let token = NEXT_PEER_TOKEN.fetch_add(1, Ordering::Relaxed);
                    self.entries.push((peer.id, token));
                    token
                };
                ModularPeer {
                    id,
                    connected: peer.connected,
                    controls_this_device: match identity {
                        SourceControlIdentity::ThisDevice => Some(true),
                        SourceControlIdentity::OtherDevice => Some(false),
                        SourceControlIdentity::Unknown => None,
                    },
                    source_name: peer.source_name().map(str::to_owned),
                }
            })
            .collect()
    }

    fn peer_id(&self, token: u64) -> Option<PeerId> {
        self.entries
            .iter()
            .find(|(_, known)| *known == token)
            .map(|(peer, _)| *peer)
    }
}

struct ServiceState {
    session: Option<Session>,
    subscription: Option<Subscription>,
    next_subscription_id: u64,
    next_session_epoch: u64,
    /// Epoch whose revisions may still be published. It stays set while a close
    /// drains the mirror so the terminal revision reaches the listener.
    accepted_epoch: Option<u64>,
    /// Last raw session revision represented by `view`.
    ///
    /// `view.revision` is the service's displayed revision and advances when a
    /// local profile publication or a targeted D1301 write changes the catalog
    /// without a new raw session state revision. This field is the raw session
    /// revision the displayed snapshot was built from, used to detect a stale
    /// write.
    raw_revision: u64,
    /// Confirmed local profile and targeted D1301 timer/alarm read-out.
    ///
    /// The targeted report is bound to `raw_revision` and travels with the
    /// snapshot it was read for. The profile fields are refreshed from the
    /// configured versioned store for the confirmed model. A new connection
    /// starts from an empty report rather than inheriting values of the
    /// previous device.
    readout: Readout,
    view: ModularSessionView,
    /// The migrated profile store the local profile commands operate on.
    profile_store: Option<String>,
    /// Why the configured store exists but its read-out is unavailable.
    profile_store_failure: Option<ModularProfileStoreFailure>,
    /// The model the profile fields of `readout` were read for.
    profile_model: Option<ModelDriver>,
    /// The last confirmed device state of the active session.
    last_confirmed: Option<DeviceState>,
}

struct Session {
    handle: SessionHandle,
    mirror: JoinHandle<()>,
}

struct Subscription {
    id: u64,
    listener: Arc<dyn ModularSessionListener>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Serializes foreign listener callbacks and registration changes.
///
/// The owning thread is recorded, so a listener that calls back into the
/// service from inside `on_view` (for example `unsubscribe`) takes the same
/// right again instead of deadlocking on a second, non-reentrant lock. Every
/// other thread waits until the callback returns. The gate is held while the
/// callback runs but the service state lock is not, so the listener never runs
/// under the lock that guards the registration it may release.
struct CallbackGate {
    state: Mutex<CallbackGateState>,
    available: Condvar,
}

#[derive(Default)]
struct CallbackGateState {
    owner: Option<ThreadId>,
    depth: usize,
}

struct CallbackRight<'a> {
    gate: &'a CallbackGate,
}

impl CallbackGate {
    const fn new() -> Self {
        Self {
            state: Mutex::new(CallbackGateState {
                owner: None,
                depth: 0,
            }),
            available: Condvar::new(),
        }
    }

    fn enter(&self) -> CallbackRight<'_> {
        let current = std::thread::current().id();
        let mut state = lock(&self.state);
        loop {
            match state.owner {
                None => {
                    state.owner = Some(current);
                    state.depth = 1;
                    return CallbackRight { gate: self };
                }
                Some(owner) if owner == current => {
                    state.depth += 1;
                    return CallbackRight { gate: self };
                }
                Some(_) => {
                    state = self
                        .available
                        .wait(state)
                        .unwrap_or_else(PoisonError::into_inner);
                }
            }
        }
    }
}

impl Default for CallbackGate {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for CallbackRight<'_> {
    fn drop(&mut self) {
        let mut state = lock(&self.gate.state);
        state.depth -= 1;
        if state.depth == 0 {
            state.owner = None;
            drop(state);
            self.gate.available.notify_one();
        }
    }
}

fn closed_view() -> ModularSessionView {
    ModularSessionView {
        session_token: 0,
        revision: 0,
        generation: 0,
        connection: ModularConnection::Closed,
        peer_read_requires_reconnect: false,
    }
}

/// The view of a session that has been opened but has not published yet.
fn opening_view(session_token: u64) -> ModularSessionView {
    ModularSessionView {
        session_token,
        revision: 0,
        generation: 0,
        connection: ModularConnection::Connecting,
        peer_read_requires_reconnect: false,
    }
}

pub fn virtual_a3954_target() -> ConnectTarget {
    ConnectTarget {
        mac: RedactedMac::from_octets([0; 6]),
        service: registry::service_id(ModelDriver::A3954),
    }
}

#[uniffi::export]
impl ModularSessionService {
    /// Creates a closed service without starting a session or a runtime.
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: Arc::new(Inner {
                runtime: Mutex::new(None),
                state: Mutex::new(ServiceState {
                    session: None,
                    subscription: None,
                    next_subscription_id: 1,
                    next_session_epoch: 1,
                    accepted_epoch: None,
                    raw_revision: 0,
                    readout: Readout::default(),
                    view: closed_view(),
                    profile_store: None,
                    profile_store_failure: None,
                    profile_model: None,
                    last_confirmed: None,
                }),
                callbacks: CallbackGate::new(),
                lifecycle: Mutex::new(()),
                writes: Mutex::new(()),
                strengths: Mutex::new((0, RememberedStrengths::default())),
                peer_projection: Mutex::new(PeerProjection::default()),
            }),
        })
    }

    /// Opens the explicitly selected virtual A3954 demo session.
    ///
    /// This is the only place the virtual A3954 is opened outside tests. A
    /// real target never falls back to it: [`Self::open_real`] opens only the
    /// platform connector it was given.
    pub fn open_demo(&self) -> Result<(), ModularServiceError> {
        self.open_with(VirtualSoundcoreDevice, virtual_a3954_target())
    }

    /// Opens a real Android RFCOMM session for the selected target.
    ///
    /// The target carries the paired device address and the RFCOMM service
    /// UUID selected for it; two devices of one model are different targets.
    /// The caller (#422) picks that UUID from `BluetoothDevice.uuids`.
    /// Kotlin's [`AndroidRfcommConnector`] opens the `BluetoothSocket`, pushes
    /// the received chunks into the bounded Rust queue and reports the
    /// metadata of the connected socket: its remote address and the selected
    /// service UUID (Android does not expose the opened UUID independently).
    /// The session runs with `ReconnectPolicy::External`: a transport failure
    /// ends in a typed `Failed` revision and is never replaced by the virtual
    /// A3954 or the legacy client path. One service owns at most one session;
    /// close it before opening another target.
    pub fn open_real(
        &self,
        target: ModularRfcommTarget,
        connector: Arc<dyn AndroidRfcommConnector>,
    ) -> Result<(), ModularServiceError> {
        let service_bytes = target.service_uuid.0.into_bytes();
        let connect_target = target.connect_target();
        let provider = if target.ambiguous_model {
            AndroidRfcommTransportProvider::with_pinned_service(connector, service_bytes)
        } else {
            AndroidRfcommTransportProvider::new(connector)
        };
        self.open_with(provider, connect_target)
    }

    /// Returns the latest published revision without waiting.
    pub fn current_view(&self) -> ModularSessionView {
        lock(&self.inner.state).view.clone()
    }

    /// Supplies the local Bluetooth adapter name used to mark the controlling source row.
    ///
    /// The projection compares it against the whole confirmed list and marks a
    /// source as this phone only when it is the unique connected match; a
    /// mismatch is unknown because the phone may have been renamed after
    /// pairing. The name is compared only while projecting the opaque peer list
    /// and is never published in a snapshot, error or log.
    pub fn set_local_source_name(&self, name: Option<String>) {
        lock(&self.inner.peer_projection).local_source_name = name;
    }

    /// Whether a session is currently open.
    pub fn is_open(&self) -> bool {
        lock(&self.inner.state).session.is_some()
    }

    /// Registers the one listener of this service.
    ///
    /// A previous registration is replaced; its handle becomes inert. The
    /// current revision is delivered before this call returns and later
    /// revisions follow in publication order, so a re-entered screen receives
    /// the session state it missed without opening a second session. The
    /// listener may release the returned subscription from inside the callback.
    pub fn subscribe(
        &self,
        listener: Arc<dyn ModularSessionListener>,
    ) -> Arc<ModularSessionSubscription> {
        // The callback right keeps every later revision waiting until the cached
        // one has been delivered, so the caller never misses an update between
        // installing the registration and reading the snapshot. The state lock
        // itself is released before the foreign call.
        let _callbacks = self.inner.callbacks.enter();
        let (id, view) = {
            let mut state = lock(&self.inner.state);
            let id = state.next_subscription_id;
            state.next_subscription_id += 1;
            state.subscription = Some(Subscription {
                id,
                listener: Arc::clone(&listener),
            });
            (id, state.view.clone())
        };
        if let Err(error) = listener.on_view(view) {
            warn!(
                ?error,
                "the foreign modular session listener rejected the current revision"
            );
        }
        Arc::new(ModularSessionSubscription {
            inner: Arc::clone(&self.inner),
            id,
        })
    }

    /// Changes the sound mode and restores the confirmed original mode.
    ///
    /// The whole cycle is one execution right: a second caller waits, and the
    /// original mode is read from the confirmed state only after the right is
    /// held, so an intermediate mode of another cycle can never become the
    /// original. Both writes run through the session; the restore is attempted
    /// even when the change was not confirmed, because its frame may have
    /// reached the device. Each result is the session's own typed outcome.
    pub fn cycle_sound_mode(&self) -> Result<ModularModeCycle, ModularServiceError> {
        let runtime = self
            .inner
            .existing_runtime()
            .ok_or(ModularServiceError::NotOpen)?;
        let _write = lock(&self.inner.writes);
        let (session_token, handle, readout, profile_failure) = {
            let state = lock(&self.inner.state);
            let session = state.session.as_ref().ok_or(ModularServiceError::NotOpen)?;
            (
                state.accepted_epoch.unwrap_or(0),
                session.handle.clone(),
                state.readout.clone(),
                state.profile_store_failure,
            )
        };
        let original = confirmed_mode(&handle)?;
        let target = next_mode(original)?;
        let changed = apply_mode(&runtime, &handle, target, &readout, profile_failure);
        let restored = apply_mode(&runtime, &handle, original, &readout, profile_failure);
        remember_confirmed_strengths(&self.inner, session_token, &handle);
        Ok(ModularModeCycle { changed, restored })
    }

    /// Changes the confirmed sound mode to one of the snapshot's mode options.
    ///
    /// The submitted position is one [`super::types::ModularSnapshot::mode_options`]
    /// offered for that mode; the session validates the write against its own
    /// confirmed state and returns its typed result. Unlike [`Self::cycle_sound_mode`]
    /// this is one user action: no restore frame is sent. A request outside the
    /// boundary vocabulary is a typed rejection, not a service error.
    pub fn set_sound_mode(
        &self,
        setting: ModularSoundModeSetting,
    ) -> Result<ModularWriteResult, ModularServiceError> {
        let setting = match sound_mode_setting(setting) {
            Ok(setting) => setting,
            Err(reason) => return Ok(ModularWriteResult::Rejected { reason }),
        };
        self.write(SessionCommand::SetSoundMode(setting))
    }

    /// Applies the enabled fields of one quick preset.
    ///
    /// The session writes the fields one at a time in its acceptance order and
    /// returns the last confirmed snapshot or its typed interruption, so the
    /// client displays the result the session produced instead of assuming the
    /// requested values. A preset without enabled fields confirms the current
    /// state without a frame, as the session contract defines.
    pub fn apply_quick_preset(
        &self,
        preset: ModularQuickPreset,
    ) -> Result<ModularWriteResult, ModularServiceError> {
        // A curve must carry exactly the bands the connected model measures: the
        // projection publishes that many, and the shared setting pads the tail by
        // the core's rule. This keeps a curve for another model from being
        // silently padded into a value this model did not publish.
        if let Some(expected_bands) = self.confirmed_equalizer_bands()
            && let Some(equalizer) = &preset.equalizer
            && equalizer.gains_tenths.len() != expected_bands
        {
            return Ok(ModularWriteResult::Rejected {
                reason: ModularRejection::InvalidValue,
            });
        }
        let values = match quick_preset_values(&preset) {
            Ok(values) => values,
            Err(reason) => return Ok(ModularWriteResult::Rejected { reason }),
        };
        self.write(SessionCommand::ApplyQuickPreset(values))
    }

    /// Applies one quick preset stored by the 1.x migration.
    ///
    /// The preset is resolved by model and exact name from the migrated profile
    /// store, so a Room slot keeps resolving with the model and name it stored.
    /// Only the fields the pilot projection expresses are written: the stored
    /// sound mode and equalizer. Every other enabled 1.x field stays in the
    /// store and is counted in [`ModularStoredPresetApply::omitted_fields`].
    /// A preset of another model than the confirmed connection is refused before
    /// any frame. The dispatch shares the execution right with every other
    /// write, so two submitted writes never interleave.
    ///
    /// The request carries the session token, the confirmed revision and the
    /// version of the stored record the surface was built from. All three are
    /// checked again under the write lock before any frame can leave: a token
    /// naming another session is [`ModularRejection::StaleSession`], a revision
    /// that is no longer the current confirmed revision is
    /// [`ModularRejection::StaleRevision`], and a record whose version is not
    /// the one the request was formed from is
    /// [`ModularRejection::StaleStoredPreset`]. Every one of those refusals is
    /// reported as a typed rejection with no omitted fields and no frame.
    ///
    /// The returned [`ModularStoredPresetApply::preset_revision`] names the
    /// record version this result belongs to only when the session confirmed
    /// the write; every other outcome reports `0`, so a caller never reads a
    /// version out of a refusal.
    ///
    /// The record and its version are read once, in the same critical section
    /// that decides the request, so an accepted request applies exactly the
    /// version it was validated against and never switches to a newer one.
    pub fn apply_stored_quick_preset(
        &self,
        session_token: u64,
        revision: u64,
        store: String,
        model: String,
        name: String,
        preset_revision: u64,
    ) -> Result<ModularStoredPresetApply, ModularServiceError> {
        let runtime = self
            .inner
            .existing_runtime()
            .ok_or(ModularServiceError::NotOpen)?;
        let _write = lock(&self.inner.writes);
        let (
            current_token,
            handle,
            presented_revision,
            based_on_raw_revision,
            readout,
            profile_failure,
        ) = {
            let state = lock(&self.inner.state);
            let session = state.session.as_ref().ok_or(ModularServiceError::NotOpen)?;
            (
                state.accepted_epoch.unwrap_or(0),
                session.handle.clone(),
                state.view.revision,
                state.raw_revision,
                state.readout.clone(),
                state.profile_store_failure,
            )
        };
        if session_token != current_token {
            return Ok(ModularStoredPresetApply {
                result: ModularWriteResult::Rejected {
                    reason: ModularRejection::StaleSession,
                },
                omitted_fields: 0,
                preset_revision: 0,
            });
        }
        let confirmed = {
            let raw_view = handle.subscribe();
            let raw = raw_view.borrow().clone();
            if revision != presented_revision || raw.revision != based_on_raw_revision {
                return Ok(ModularStoredPresetApply {
                    result: ModularWriteResult::Rejected {
                        reason: ModularRejection::StaleRevision,
                    },
                    omitted_fields: 0,
                    preset_revision: 0,
                });
            }
            match &raw.connection {
                ConnectionState::Ready(state) => *state,
                _ => return Err(ModularServiceError::NotReady),
            }
        };
        let stored = profiles::stored_quick_preset(&store, &model, &name)
            .map_err(|_| ModularServiceError::ProfileStoreUnavailable)?
            .ok_or(ModularServiceError::StoredPresetNotFound)?;
        if stored.revision != preset_revision {
            return Ok(ModularStoredPresetApply {
                result: ModularWriteResult::Rejected {
                    reason: ModularRejection::StaleStoredPreset,
                },
                omitted_fields: 0,
                preset_revision: 0,
            });
        }
        let validated_revision = stored.revision;
        let preset = stored.preset;
        if !profiles::models_match(&preset.key.model, confirmed.model.code()) {
            return Err(ModularServiceError::StoredPresetModelMismatch);
        }
        let (values, omitted_fields) = profiles::quick_preset_values(&preset, confirmed.model);
        let result = if values.sound_mode.is_some()
            || values.ambient_sound_mode.is_some()
            || values.equalizer.is_some()
        {
            dispatch_write(
                &runtime,
                &handle,
                SessionCommand::ApplyQuickPreset(values),
                &readout,
                profile_failure,
            )
        } else if omitted_fields > 0 {
            // Every enabled field is outside the pilot projection; reporting the
            // refusal is better than confirming the current state as if the
            // preset had been applied.
            ModularWriteResult::Rejected {
                reason: ModularRejection::UnsupportedSetting,
            }
        } else {
            // A preset without enabled fields confirms the current state without
            // a frame, exactly as the session contract defines.
            dispatch_write(
                &runtime,
                &handle,
                SessionCommand::ApplyQuickPreset(values),
                &readout,
                profile_failure,
            )
        };
        remember_confirmed_strengths(&self.inner, current_token, &handle);
        // Only a confirmed outcome names the record version it applied. A
        // refusal or a failure reports `0`, so the version is never read out
        // of a result that did not apply a record.
        let applied_revision = match &result {
            ModularWriteResult::Applied { .. } | ModularWriteResult::AlreadyInState { .. } => {
                validated_revision
            }
            _ => 0,
        };
        Ok(ModularStoredPresetApply {
            result,
            omitted_fields,
            preset_revision: applied_revision,
        })
    }

    /// Enables or disables LDAC and returns the session's typed result.
    pub fn set_ldac(&self, enabled: bool) -> Result<ModularWriteResult, ModularServiceError> {
        self.write(SessionCommand::SetLdac(enabled))
    }

    /// Applies one action to a remembered multipoint source of the displayed
    /// snapshot.
    ///
    /// The peer is addressed by the opaque token in [`ModularSnapshot::peers`]
    /// and the action is bound to the service session token and snapshot
    /// revision, exactly like a catalog write. A stale token or revision is a
    /// typed refusal before any frame. A current token resolves to the same
    /// remembered peer through a reordered list; when that identity has been
    /// replaced or removed the session refuses before addressing any position.
    /// The result is the session's typed outcome (`Applied`, `AlreadyInState`,
    /// `Rejected`, or a typed failure).
    pub fn write_peer(
        &self,
        session_token: u64,
        revision: u64,
        peer_id: u64,
        action: ModularPeerAction,
    ) -> Result<ModularWriteResult, ModularServiceError> {
        let runtime = self
            .inner
            .existing_runtime()
            .ok_or(ModularServiceError::NotOpen)?;
        let _write = lock(&self.inner.writes);
        let (
            current_token,
            handle,
            presented_revision,
            based_on_raw_revision,
            readout,
            profile_failure,
        ) = {
            let state = lock(&self.inner.state);
            let session = state.session.as_ref().ok_or(ModularServiceError::NotOpen)?;
            (
                state.accepted_epoch.unwrap_or(0),
                session.handle.clone(),
                state.view.revision,
                state.raw_revision,
                state.readout.clone(),
                state.profile_store_failure,
            )
        };
        if session_token != current_token {
            return Ok(ModularWriteResult::Rejected {
                reason: ModularRejection::StaleSession,
            });
        }
        let raw_view = handle.subscribe();
        let raw = raw_view.borrow().clone();
        if revision != presented_revision || raw.revision != based_on_raw_revision {
            return Ok(ModularWriteResult::Rejected {
                reason: ModularRejection::StaleRevision,
            });
        }
        match &raw.connection {
            ConnectionState::Ready(_) => {}
            ConnectionState::Unidentified(_) => {
                return Ok(ModularWriteResult::Rejected {
                    reason: ModularRejection::ReadOnly,
                });
            }
            connection if connection.is_terminal() => {
                return Ok(ModularWriteResult::Rejected {
                    reason: ModularRejection::Closed,
                });
            }
            _ => {
                return Ok(ModularWriteResult::Rejected {
                    reason: ModularRejection::NotReady,
                });
            }
        }
        let Some(peer) = self.inner.peer_id_for_token(peer_id) else {
            return Ok(ModularWriteResult::Rejected {
                reason: ModularRejection::PeerNotFound,
            });
        };
        let command = match action {
            ModularPeerAction::Forget => SessionCommand::ForgetPeer { id: peer },
            ModularPeerAction::Connect => SessionCommand::ConnectPeer { id: peer },
            ModularPeerAction::Disconnect => SessionCommand::DisconnectPeer { id: peer },
        };
        Ok(dispatch_write(
            &runtime,
            &handle,
            command,
            &readout,
            profile_failure,
        ))
    }

    /// Re-reads the remembered multipoint source list of the displayed
    /// snapshot.
    ///
    /// The refresh is bound to the service session token and snapshot
    /// revision like a catalog write. The previous confirmed list stays
    /// visible while the read is in flight; a complete fresh list replaces it
    /// and advances the view revision. The session returns its typed outcome;
    /// a stale token or revision is refused before any frame.
    pub fn refresh_peers(
        &self,
        session_token: u64,
        revision: u64,
    ) -> Result<ModularWriteResult, ModularServiceError> {
        let runtime = self
            .inner
            .existing_runtime()
            .ok_or(ModularServiceError::NotOpen)?;
        let _write = lock(&self.inner.writes);
        let (
            current_token,
            handle,
            presented_revision,
            based_on_raw_revision,
            readout,
            profile_failure,
        ) = {
            let state = lock(&self.inner.state);
            let session = state.session.as_ref().ok_or(ModularServiceError::NotOpen)?;
            (
                state.accepted_epoch.unwrap_or(0),
                session.handle.clone(),
                state.view.revision,
                state.raw_revision,
                state.readout.clone(),
                state.profile_store_failure,
            )
        };
        if session_token != current_token {
            return Ok(ModularWriteResult::Rejected {
                reason: ModularRejection::StaleSession,
            });
        }
        let raw_view = handle.subscribe();
        let raw = raw_view.borrow().clone();
        if revision != presented_revision || raw.revision != based_on_raw_revision {
            return Ok(ModularWriteResult::Rejected {
                reason: ModularRejection::StaleRevision,
            });
        }
        match &raw.connection {
            ConnectionState::Ready(_) => {}
            ConnectionState::Unidentified(_) => {
                return Ok(ModularWriteResult::Rejected {
                    reason: ModularRejection::ReadOnly,
                });
            }
            connection if connection.is_terminal() => {
                return Ok(ModularWriteResult::Rejected {
                    reason: ModularRejection::Closed,
                });
            }
            _ => {
                return Ok(ModularWriteResult::Rejected {
                    reason: ModularRejection::NotReady,
                });
            }
        }
        Ok(dispatch_write(
            &runtime,
            &handle,
            SessionCommand::RefreshPeers,
            &readout,
            profile_failure,
        ))
    }

    /// Writes one setting from the confirmed catalog against its snapshot.
    ///
    /// The caller submits the setting id and the shared catalog's JSON value
    /// together with the session token and revision of the snapshot the action
    /// was decided from. Before a frame can leave, the boundary checks that the
    /// token names the active session, the revision is the current confirmed
    /// revision, the setting is a reported control or action whose shared
    /// availability admits a write, and the value has the reported type and
    /// fits its range, options or gain bounds. The shared
    /// `openscq30_lib::client::catalog::command` then translates the value into
    /// the typed `SessionCommand` the session dispatches.
    ///
    /// The result keeps the session's own typed outcomes: `Applied` from a fresh
    /// read-back, `Accepted` from a device acknowledgement, `AlreadyInState`
    /// from the fresh pre-read, a typed refusal before any frame, and a typed
    /// failure when the link or its confirmation was lost. The D1301 sleep-audio
    /// choice runs the shared two-command orchestration
    /// (`openscq30_lib::client::catalog::write_sleep_audio`) and reports its
    /// `SleepAudioPartial` and `SleepAudioMismatch` results as themselves. A
    /// JSON value that cannot be decoded is a typed
    /// [`ModularRejection::InvalidValue`] before any frame, never a panic.
    /// Local profile operations run against the configured versioned store and
    /// publish a new displayed revision without touching the device. The
    /// targeted D1301 timer/alarm reads and writes use the same shared catalog
    /// above; their confirmed outcomes publish a new displayed revision of this
    /// session even when the link drops after the report was read.
    ///
    /// A stale token is [`ModularRejection::StaleSession`] while another
    /// session is open in this service, and a stale revision is
    /// [`ModularRejection::StaleRevision`]. An explicit close removes the
    /// session, so a later write is [`ModularServiceError::NotOpen`]; `Closed`
    /// is the typed refusal of a session object that is still attached in a
    /// terminal (failed or powered-off) state. Before the first confirmed state
    /// a write is [`ModularRejection::NotReady`], and an unknown identity is
    /// [`ModularRejection::ReadOnly`].
    pub fn write_setting(
        &self,
        session_token: u64,
        revision: u64,
        setting_id: String,
        value_json: String,
    ) -> Result<ModularWriteResult, ModularServiceError> {
        let runtime = self
            .inner
            .existing_runtime()
            .ok_or(ModularServiceError::NotOpen)?;
        let _write = lock(&self.inner.writes);
        let (
            current_token,
            handle,
            presented_revision,
            based_on_raw_revision,
            mut readout,
            profile_failure,
        ) = {
            let state = lock(&self.inner.state);
            let session = state.session.as_ref().ok_or(ModularServiceError::NotOpen)?;
            (
                state.accepted_epoch.unwrap_or(0),
                session.handle.clone(),
                state.view.revision,
                state.raw_revision,
                state.readout.clone(),
                state.profile_store_failure,
            )
        };
        if session_token != current_token {
            return Ok(ModularWriteResult::Rejected {
                reason: ModularRejection::StaleSession,
            });
        }
        let raw_view = handle.subscribe();
        let raw = raw_view.borrow().clone();
        if revision != presented_revision || raw.revision != based_on_raw_revision {
            return Ok(ModularWriteResult::Rejected {
                reason: ModularRejection::StaleRevision,
            });
        }
        let state = match &raw.connection {
            ConnectionState::Ready(state) => *state,
            ConnectionState::Unidentified(_) => {
                return Ok(ModularWriteResult::Rejected {
                    reason: ModularRejection::ReadOnly,
                });
            }
            connection if connection.is_terminal() => {
                return Ok(ModularWriteResult::Rejected {
                    reason: ModularRejection::Closed,
                });
            }
            _ => {
                return Ok(ModularWriteResult::Rejected {
                    reason: ModularRejection::NotReady,
                });
            }
        };
        let Ok(setting_id) = SettingId::from_str(&setting_id) else {
            return Ok(ModularWriteResult::Rejected {
                reason: ModularRejection::UnsupportedSetting,
            });
        };
        let Ok(value) = serde_json::from_str::<Value>(&value_json) else {
            return Ok(ModularWriteResult::Rejected {
                reason: ModularRejection::InvalidValue,
            });
        };
        let entries = catalog_from_state(&state, &readout);
        let Some(entry) = entries
            .iter()
            .find(|entry| entry.setting_id.0 == setting_id)
        else {
            return Ok(ModularWriteResult::Rejected {
                reason: ModularRejection::UnsupportedSetting,
            });
        };
        if entry.kind == ModularSettingKind::Information {
            return Ok(ModularWriteResult::Rejected {
                reason: ModularRejection::UnsupportedSetting,
            });
        }
        if entry.availability != crate::client::ClientSettingAvailability::Available {
            return Ok(ModularWriteResult::Rejected {
                reason: ModularRejection::UnavailableSetting,
            });
        }
        if !catalog::value_is_valid(&entry.setting.0, &value) {
            return Ok(ModularWriteResult::Rejected {
                reason: ModularRejection::InvalidValue,
            });
        }
        let strengths = strengths_for(&self.inner, current_token, &state);
        let command = match catalog::command(&state, &readout, setting_id, &value, &strengths) {
            Ok(command) => command,
            Err(_) => {
                return Ok(ModularWriteResult::Rejected {
                    reason: ModularRejection::UnsupportedSetting,
                });
            }
        };
        let result = match command {
            Command::Session(command) => {
                let outcome =
                    match dispatch_outcome(&runtime, &handle, command, &readout, profile_failure) {
                        Ok(outcome) => outcome,
                        Err(result) => {
                            remember_confirmed_strengths(&self.inner, current_token, &handle);
                            return Ok(*result);
                        }
                    };
                match outcome {
                    CommandOutcome::AutoStopTimer(timer) => {
                        readout.auto_stop_timer = Some(timer);
                        readout.auto_stop_timer_error = None;
                        let snapshot = confirm_targeted_write(
                            &self.inner,
                            current_token,
                            &handle,
                            &readout,
                            &state,
                        );
                        ModularWriteResult::Applied { snapshot }
                    }
                    CommandOutcome::Alarms(alarms) => {
                        readout.alarms = Some(alarms);
                        readout.alarms_error = None;
                        let snapshot = confirm_targeted_write(
                            &self.inner,
                            current_token,
                            &handle,
                            &readout,
                            &state,
                        );
                        ModularWriteResult::Applied { snapshot }
                    }
                    // A diagnostic probe is not a catalog write. No catalog
                    // command submits one, so an unexpected probe reports the
                    // typed unsupported outcome instead of inventing a value.
                    outcome => write_result_from_outcome(outcome, &readout, profile_failure),
                }
            }
            Command::SleepAudio(action) => {
                let mut sleep_state = state;
                match runtime.block_on(catalog::write_sleep_audio(
                    &handle,
                    &mut sleep_state,
                    action,
                )) {
                    Ok(outcome) => write_result_from_outcome(outcome, &readout, profile_failure),
                    Err(SleepAudioWriteError::Failed(cause)) => {
                        write_result_from_catalog_failure(cause, &readout, profile_failure)
                    }
                    Err(SleepAudioWriteError::Partial { observed, cause }) => {
                        ModularWriteResult::SleepAudioPartial {
                            observed: observed.map(ModularSleepAudio::from),
                            failure: command_failure_from_catalog_failure(
                                cause,
                                &readout,
                                profile_failure,
                            ),
                        }
                    }
                    Err(SleepAudioWriteError::Mismatch {
                        requested,
                        observed,
                    }) => ModularWriteResult::SleepAudioMismatch {
                        requested: requested.map(ModularPostSleepAudio::from),
                        observed: observed.map(ModularSleepAudio::from),
                    },
                }
            }
            Command::Local(local) => self.apply_local_write(current_token, &state, local)?,
        };
        remember_confirmed_strengths(&self.inner, current_token, &handle);
        Ok(result)
    }

    /// Publishes the latest live equalizer position for the displayed snapshot.
    ///
    /// The value is the shared catalog `volumeAdjustments` value (the `i16Vec`
    /// the snapshot published) bound to the same session token and confirmed
    /// revision as [`Self::write_setting`]. The shared catalog translation
    /// decides the model's band count, scale, bounds, discreteness and custom
    /// curve rule; the resulting measured setting goes to the session's own
    /// live equalizer channel ([`SessionHandle::set_eq_live_in_generation`]),
    /// which coalesces rapid positions and orders them against the accepted
    /// commands. There is no completion handle: `Queued` never confirms the
    /// curve, and the confirmed result is a later confirmed snapshot that
    /// reports the curve.
    pub fn set_equalizer_live(
        &self,
        session_token: u64,
        revision: u64,
        value_json: String,
    ) -> Result<ModularLiveEqualizerOutcome, ModularServiceError> {
        let _write = lock(&self.inner.writes);
        let (current_token, handle, presented_revision, based_on_raw_revision, readout) = {
            let state = lock(&self.inner.state);
            let session = state.session.as_ref().ok_or(ModularServiceError::NotOpen)?;
            (
                state.accepted_epoch.unwrap_or(0),
                session.handle.clone(),
                state.view.revision,
                state.raw_revision,
                state.readout.clone(),
            )
        };
        if session_token != current_token {
            return Ok(ModularLiveEqualizerOutcome::Rejected {
                reason: ModularRejection::StaleSession,
            });
        }
        let raw_view = handle.subscribe();
        let raw = raw_view.borrow().clone();
        if revision != presented_revision || raw.revision != based_on_raw_revision {
            return Ok(ModularLiveEqualizerOutcome::Rejected {
                reason: ModularRejection::StaleRevision,
            });
        }
        let state = match &raw.connection {
            ConnectionState::Ready(state) => *state,
            ConnectionState::Unidentified(_) => {
                return Ok(ModularLiveEqualizerOutcome::Rejected {
                    reason: ModularRejection::ReadOnly,
                });
            }
            connection if connection.is_terminal() => {
                return Ok(ModularLiveEqualizerOutcome::Rejected {
                    reason: ModularRejection::Closed,
                });
            }
            _ => {
                return Ok(ModularLiveEqualizerOutcome::Rejected {
                    reason: ModularRejection::NotReady,
                });
            }
        };
        let generation = raw.generation;
        let Ok(value) = serde_json::from_str::<Value>(&value_json) else {
            return Ok(ModularLiveEqualizerOutcome::Rejected {
                reason: ModularRejection::InvalidValue,
            });
        };
        let entries = catalog_from_state(&state, &readout);
        let Some(entry) = entries
            .iter()
            .find(|entry| entry.setting_id.0 == SettingId::VolumeAdjustments)
        else {
            return Ok(ModularLiveEqualizerOutcome::Rejected {
                reason: ModularRejection::UnsupportedSetting,
            });
        };
        if entry.kind == ModularSettingKind::Information {
            return Ok(ModularLiveEqualizerOutcome::Rejected {
                reason: ModularRejection::UnsupportedSetting,
            });
        }
        if entry.availability != crate::client::ClientSettingAvailability::Available {
            return Ok(ModularLiveEqualizerOutcome::Rejected {
                reason: ModularRejection::UnavailableSetting,
            });
        }
        if !catalog::value_is_valid(&entry.setting.0, &value) {
            return Ok(ModularLiveEqualizerOutcome::Rejected {
                reason: ModularRejection::InvalidValue,
            });
        }
        let strengths = strengths_for(&self.inner, current_token, &state);
        let setting = match catalog::command(
            &state,
            &readout,
            SettingId::VolumeAdjustments,
            &value,
            &strengths,
        ) {
            Ok(Command::Session(SessionCommand::ApplyQuickPreset(preset))) => preset.equalizer,
            Ok(_) | Err(_) => None,
        };
        let Some(setting) = setting else {
            return Ok(ModularLiveEqualizerOutcome::Rejected {
                reason: ModularRejection::UnsupportedSetting,
            });
        };
        match handle.set_eq_live_in_generation(setting, generation) {
            Ok(()) => Ok(ModularLiveEqualizerOutcome::Queued),
            Err(error) => Ok(ModularLiveEqualizerOutcome::Rejected {
                reason: error.into(),
            }),
        }
    }

    /// Closes the session and releases its listener and link.
    ///
    /// An explicit close ends the session's queue before it collects an
    /// accepted cycle: a cycle that is still running observes the close at
    /// its next dispatch and reports the typed `Closed` rejection instead of
    /// sending its restore frame after the click. The cancelled cycle then
    /// returns and releases the execution right. The final revision is
    /// delivered to the registered listener before the listener is released. An
    /// open call waits for this whole close to finish, so the next session never
    /// shares the link of the previous one. Calling close on a closed service is
    /// a no-op; releasing a screen subscription is not a close.
    pub fn close_session(&self) -> Result<(), ModularServiceError> {
        let _lifecycle = lock(&self.inner.lifecycle);
        // Removing the session first makes a new cycle report `NotOpen`; the
        // accepted cycle keeps its own cloned handle.
        let session = {
            let mut state = lock(&self.inner.state);
            state.session.take()
        };
        let Some(session) = session else {
            let mut state = lock(&self.inner.state);
            state.accepted_epoch = None;
            state.subscription = None;
            self.inner.clear_peer_projection();
            return Ok(());
        };
        let session_token = lock(&self.inner.state).accepted_epoch.unwrap_or(0);
        let Some(runtime) = self.inner.existing_runtime() else {
            session.mirror.abort();
            let mut state = lock(&self.inner.state);
            state.accepted_epoch = None;
            state.subscription = None;
            self.inner.clear_peer_projection();
            return Err(ModularServiceError::RuntimeUnavailable);
        };
        let Session { handle, mirror, .. } = session;
        // The explicit close comes before the cycle right on purpose. It sets
        // the close request and waits for the terminal state, which ends the
        // command queue and completes the replies; a cycle blocked on a mode
        // confirmation therefore returns, and its restore dispatch is a typed
        // `Closed` rejection instead of another frame. Waiting for the cycle
        // right only afterwards collects the cancelled cycle without keeping
        // its restore write admissible.
        let close_result = runtime.block_on(handle.close());
        // The cancelled cycle still holds the execution right while it unwinds;
        // waiting for it before the final state is published keeps its tail
        // (and a reopen's fresh session) strictly after the explicit close.
        let _write = lock(&self.inner.writes);
        drain_mirror(&runtime, mirror);
        let (readout, profile_failure) = {
            let state = lock(&self.inner.state);
            (state.readout.clone(), state.profile_store_failure)
        };
        let final_raw = {
            let view = handle.subscribe();
            view.borrow().clone()
        };
        {
            let mut state = lock(&self.inner.state);
            state.raw_revision = final_raw.revision;
            let revision = state.view.revision.saturating_add(1);
            state.view = self.inner.mapped_view(
                &final_raw,
                session_token,
                revision,
                &readout,
                profile_failure,
            );
            state.accepted_epoch = None;
            // Closing the service releases the subscription with the link.
            state.subscription = None;
        }
        // The final revision owns its projected source snapshot; the service
        // no longer keeps any private peer addresses once the session is closed.
        self.inner.clear_peer_projection();
        match close_result {
            Ok(()) => Ok(()),
            Err(error) => Err(ModularServiceError::CloseFailed {
                failure: session_failure(error),
            }),
        }
    }
}

impl ModularSessionService {
    /// Number of private remembered-peer identities retained by this service.
    #[cfg(test)]
    pub(super) fn tracked_peer_entries(&self) -> usize {
        self.inner.tracked_peer_entries()
    }

    /// The number of equalizer bands the connected model measures, when the session is ready.
    fn confirmed_equalizer_bands(&self) -> Option<usize> {
        let handle = {
            let state = lock(&self.inner.state);
            state.session.as_ref()?.handle.clone()
        };
        let view = handle.subscribe();
        let view = view.borrow();
        match &view.connection {
            ConnectionState::Ready(device) => Some(device.model.equalizer_bands()),
            _ => None,
        }
    }

    /// Validates a session-bound local quick-preset action and reads its confirmed state.
    #[allow(clippy::type_complexity)]
    fn action_state(
        &self,
        session_token: u64,
        revision: u64,
    ) -> Result<
        Result<
            (
                u64,
                SessionHandle,
                DeviceState,
                Readout,
                Option<ModularProfileStoreFailure>,
            ),
            ModularWriteResult,
        >,
        ModularServiceError,
    > {
        let (
            current_token,
            handle,
            presented_revision,
            based_on_raw_revision,
            readout,
            profile_failure,
        ) = {
            let state = lock(&self.inner.state);
            let session = state.session.as_ref().ok_or(ModularServiceError::NotOpen)?;
            (
                state.accepted_epoch.unwrap_or(0),
                session.handle.clone(),
                state.view.revision,
                state.raw_revision,
                state.readout.clone(),
                state.profile_store_failure,
            )
        };
        if session_token != current_token {
            return Ok(Err(ModularWriteResult::Rejected {
                reason: ModularRejection::StaleSession,
            }));
        }
        let raw_view = handle.subscribe();
        let raw = raw_view.borrow().clone();
        if revision != presented_revision || raw.revision != based_on_raw_revision {
            return Ok(Err(ModularWriteResult::Rejected {
                reason: ModularRejection::StaleRevision,
            }));
        }
        let device = match &raw.connection {
            ConnectionState::Ready(device) => *device,
            ConnectionState::Unidentified(_) => {
                return Ok(Err(ModularWriteResult::Rejected {
                    reason: ModularRejection::ReadOnly,
                }));
            }
            connection if connection.is_terminal() => {
                return Ok(Err(ModularWriteResult::Rejected {
                    reason: ModularRejection::Closed,
                }));
            }
            _ => {
                return Ok(Err(ModularWriteResult::Rejected {
                    reason: ModularRejection::NotReady,
                }));
            }
        };
        Ok(Ok((
            current_token,
            handle,
            device,
            readout,
            profile_failure,
        )))
    }

    /// Executes one local profile command against the migrated versioned store.
    ///
    /// The caller holds the write execution right and has already validated the
    /// session token, revision and catalog value. A successful change updates the
    /// read-out and publishes one new boundary revision carrying the refreshed
    /// catalog, so the screen reloads saved profiles, export choices and output.
    fn apply_local_write(
        &self,
        current_token: u64,
        state: &DeviceState,
        local: openscq30_lib::client::catalog::LocalWrite,
    ) -> Result<ModularWriteResult, ModularServiceError> {
        use openscq30_lib::client::catalog::LocalWrite;
        let epoch = lock(&self.inner.state)
            .accepted_epoch
            .unwrap_or(current_token);
        match local {
            LocalWrite::SaveProfile(name) => {
                let store = self.profile_store_path()?;
                if let Err(error) = profiles::save_equalizer_profile(&store, state, &name) {
                    return local_write_error(error);
                }
            }
            LocalWrite::DeleteProfile(name) => {
                let store = self.profile_store_path()?;
                if let Err(error) =
                    profiles::delete_equalizer_profile(&store, state.model.code(), &name)
                {
                    return local_write_error(error);
                }
            }
            LocalWrite::ImportProfiles(document) => {
                let store = self.profile_store_path()?;
                if let Err(error) = profiles::import_equalizer_profiles(&store, state, &document) {
                    return local_write_error(error);
                }
            }
            LocalWrite::SelectExportProfiles(names) => {
                let mut service_state = lock(&self.inner.state);
                let Some(profiles) = service_state.readout.profiles.as_ref() else {
                    return Err(ModularServiceError::ProfileStoreUnavailable);
                };
                if names
                    .iter()
                    .any(|name| !profiles.iter().any(|(stored, _)| stored == name))
                {
                    return Ok(ModularWriteResult::Rejected {
                        reason: ModularRejection::InvalidValue,
                    });
                }
                service_state.readout.export_selection = names;
            }
        }
        {
            let mut service_state = lock(&self.inner.state);
            refresh_readout_locked(&mut service_state, state.model);
        }
        let snapshot =
            publish_local_revision(&self.inner, epoch).ok_or(ModularServiceError::NotReady)?;
        Ok(ModularWriteResult::Applied { snapshot })
    }

    fn profile_store_path(&self) -> Result<String, ModularServiceError> {
        lock(&self.inner.state)
            .profile_store
            .clone()
            .ok_or(ModularServiceError::ProfileStoreUnavailable)
    }

    /// Dispatches one write under the shared execution right and maps its result.
    ///
    /// The write shares the execution right with [`Self::cycle_sound_mode`], so
    /// two submitted writes never interleave and a cycle's original mode is
    /// read only when no other write can change it. Every admission and
    /// confirmation failure is the session's typed result; only a service
    /// without an open session or runtime is a service error.
    fn write(&self, command: SessionCommand) -> Result<ModularWriteResult, ModularServiceError> {
        let runtime = self
            .inner
            .existing_runtime()
            .ok_or(ModularServiceError::NotOpen)?;
        let _write = lock(&self.inner.writes);
        let (session_token, handle, readout, profile_failure) = {
            let state = lock(&self.inner.state);
            let session = state.session.as_ref().ok_or(ModularServiceError::NotOpen)?;
            (
                state.accepted_epoch.unwrap_or(0),
                session.handle.clone(),
                state.readout.clone(),
                state.profile_store_failure,
            )
        };
        let result = dispatch_write(&runtime, &handle, command, &readout, profile_failure);
        remember_confirmed_strengths(&self.inner, session_token, &handle);
        Ok(result)
    }

    /// Starts a session for an explicit transport provider.
    ///
    /// [`Self::open_demo`] and [`Self::open_real`] build their providers here;
    /// tests use this seam for fault injection, scripted transports and
    /// providers that fail to open the link.
    pub fn open_with(
        &self,
        provider: impl TransportProvider + 'static,
        target: ConnectTarget,
    ) -> Result<(), ModularServiceError> {
        // A close in progress holds this right until the old link and listener
        // are released; the reopened session therefore never overlaps it.
        let _lifecycle = lock(&self.inner.lifecycle);
        if lock(&self.inner.state).session.is_some() {
            return Err(ModularServiceError::AlreadyOpen);
        }
        self.inner.clear_peer_projection();
        let runtime = self.inner.runtime()?;
        let handle = {
            let _entered = runtime.enter();
            SessionRunner::start_with_policy(provider, target, ReconnectPolicy::External)
        };
        let watcher = handle.subscribe();
        let (started, wait_for_start) = oneshot::channel();
        let epoch = {
            let mut state = lock(&self.inner.state);
            let epoch = state.next_session_epoch;
            state.next_session_epoch += 1;
            state.accepted_epoch = Some(epoch);
            // A new session restarts its revision count, so the cached revision
            // of the previous session must not gate the first one of this one.
            state.raw_revision = 0;
            state.readout = Readout::default();
            state.view = opening_view(epoch);
            state.profile_store_failure = None;
            state.profile_model = None;
            state.last_confirmed = None;
            epoch
        };
        // The mirror waits for the session handle to be stored before it reads
        // the first revision, so the opening view cannot overtake a Ready one.
        let mirror = runtime.spawn(mirror_views(
            Arc::clone(&self.inner),
            epoch,
            watcher,
            wait_for_start,
            handle.clone(),
        ));
        {
            let mut state = lock(&self.inner.state);
            state.session = Some(Session { handle, mirror });
        }
        let _ = started.send(());
        Ok(())
    }
}

impl Drop for ModularSessionService {
    fn drop(&mut self) {
        self.inner.clear_peer_projection();
        let session = {
            let mut state = lock(&self.inner.state);
            state.accepted_epoch = None;
            // The service owns the session, so the listener is released with it.
            state.subscription = None;
            state.session.take()
        };
        let Some(session) = session else {
            return;
        };
        session.mirror.abort();
        if let Some(runtime) = self.inner.existing_runtime()
            && tokio::runtime::Handle::try_current().is_err()
        {
            // Dropping a handle alone ends the session asynchronously; closing
            // explicitly releases the socket before the runtime goes away.
            let _ = runtime.block_on(session.handle.close());
        }
    }
}

/// Runs the local profile mutations on the configured migrated store.
///
/// These methods take the profile-store path explicitly, just like
/// [`Self::apply_stored_quick_preset`], and bind every action to the displayed
/// session token and boundary revision. They never touch the device transport:
/// saving, editing or deleting a stored preset or profile is local storage,
/// while applying one remains a session write through
/// [`Self::apply_stored_quick_preset`] or [`Self::write_setting`].
#[uniffi::export]
impl ModularSessionService {
    /// Selects the versioned profile store local profile commands read and write.
    ///
    /// The service keeps the path across sessions. Setting it before opening a
    /// session makes its first confirmed snapshot publish the saved profiles of
    /// the connected model; changing it while a confirmed state is displayed
    /// publishes a fresh revision carrying the refreshed read-out.
    pub fn set_profile_store(&self, store: String) {
        let publish = {
            let mut state = lock(&self.inner.state);
            state.profile_store = if store.is_empty() { None } else { Some(store) };
            state.readout.profiles = None;
            state.readout.export_selection.clear();
            state.profile_store_failure = None;
            state.profile_model = None;
            if let Some(confirmed) = state.last_confirmed {
                refresh_readout_locked(&mut state, confirmed.model);
            }
            let has_confirmed = state.last_confirmed.is_some();
            state
                .accepted_epoch
                .filter(|_| has_confirmed && state.session.is_some())
        };
        if let Some(epoch) = publish {
            let _ = publish_local_revision(&self.inner, epoch);
        }
    }

    /// Saves the confirmed settings under `name` as a stored quick preset.
    ///
    /// The fields are captured from the confirmed catalog of the displayed
    /// revision; saving over an existing preset keeps its enabled flags and
    /// stored fields the current state did not report. The action is refused
    /// before changing the store when the session token or revision is stale.
    pub fn save_stored_quick_preset(
        &self,
        store: String,
        session_token: u64,
        revision: u64,
        name: String,
    ) -> Result<ModularWriteResult, ModularServiceError> {
        let _write = lock(&self.inner.writes);
        let (_, _, device, readout, profile_failure) =
            match self.action_state(session_token, revision)? {
                Ok(state) => state,
                Err(rejected) => return Ok(rejected),
            };
        let entries = catalog_from_state(&device, &readout);
        let fields = profiles::quick_preset_fields_from_catalog(&entries);
        if let Err(error) = profiles::save_quick_preset(&store, device.model.code(), &name, fields)
        {
            return local_write_error(error);
        }
        Ok(ModularWriteResult::Applied {
            snapshot: snapshot_from_state_with_readout_and_failure(
                device,
                &readout,
                profile_failure,
            ),
        })
    }

    /// Toggles one stored field of a quick preset of the confirmed model.
    #[allow(clippy::too_many_arguments)]
    pub fn toggle_stored_quick_preset_field(
        &self,
        store: String,
        session_token: u64,
        revision: u64,
        model: String,
        name: String,
        setting_id: String,
        is_enabled: bool,
    ) -> Result<ModularWriteResult, ModularServiceError> {
        let _write = lock(&self.inner.writes);
        let (_, _, device, readout, profile_failure) =
            match self.action_state(session_token, revision)? {
                Ok(state) => state,
                Err(rejected) => return Ok(rejected),
            };
        if !profiles::models_match(&model, device.model.code()) {
            return Err(ModularServiceError::StoredPresetModelMismatch);
        }
        if let Err(error) =
            profiles::toggle_quick_preset_field(&store, &model, &name, &setting_id, is_enabled)
        {
            return local_write_error(error);
        }
        Ok(ModularWriteResult::Applied {
            snapshot: snapshot_from_state_with_readout_and_failure(
                device,
                &readout,
                profile_failure,
            ),
        })
    }

    /// Deletes one stored quick preset of the confirmed model.
    pub fn delete_stored_quick_preset(
        &self,
        store: String,
        session_token: u64,
        revision: u64,
        model: String,
        name: String,
    ) -> Result<ModularWriteResult, ModularServiceError> {
        let _write = lock(&self.inner.writes);
        let (_, _, device, readout, profile_failure) =
            match self.action_state(session_token, revision)? {
                Ok(state) => state,
                Err(rejected) => return Ok(rejected),
            };
        if !profiles::models_match(&model, device.model.code()) {
            return Err(ModularServiceError::StoredPresetModelMismatch);
        }
        if let Err(error) = profiles::delete_quick_preset(&store, &model, &name) {
            return local_write_error(error);
        }
        Ok(ModularWriteResult::Applied {
            snapshot: snapshot_from_state_with_readout_and_failure(
                device,
                &readout,
                profile_failure,
            ),
        })
    }
}

/// Maps a local profile store failure onto the boundary result vocabulary.
fn local_write_error(error: ProfileWriteError) -> Result<ModularWriteResult, ModularServiceError> {
    match error {
        ProfileWriteError::InvalidValue => Ok(ModularWriteResult::Rejected {
            reason: ModularRejection::InvalidValue,
        }),
        ProfileWriteError::StoreUnavailable => Err(ModularServiceError::ProfileStoreUnavailable),
        ProfileWriteError::RevisionExhausted => {
            Err(ModularServiceError::ProfileStoreRevisionExhausted)
        }
        ProfileWriteError::PresetNotFound => Err(ModularServiceError::StoredPresetNotFound),
    }
}

impl Inner {
    /// Maps a session revision with its local profile read-out and projects its
    /// opaque peer identities onto this service's stable client tokens.
    fn mapped_view(
        &self,
        view: &SessionView,
        session_token: u64,
        revision: u64,
        readout: &Readout,
        profile_store_failure: Option<ModularProfileStoreFailure>,
    ) -> ModularSessionView {
        let (ready, multipoint_enabled) = match &view.connection {
            ConnectionState::Ready(state) => (true, state.dual_connections_enabled() == Some(true)),
            _ => (false, false),
        };
        let peers = lock(&self.peer_projection).project_view(
            ready,
            multipoint_enabled,
            view.peers.as_deref(),
        );
        view_from_session_with_readout_failure_and_peers(
            view,
            session_token,
            revision,
            readout,
            profile_store_failure,
            peers,
        )
    }

    fn peer_id_for_token(&self, token: u64) -> Option<PeerId> {
        lock(&self.peer_projection).tokens.peer_id(token)
    }

    fn clear_peer_projection(&self) {
        lock(&self.peer_projection).clear();
    }

    /// Number of private peer identities currently retained by this service.
    #[cfg(test)]
    fn tracked_peer_entries(&self) -> usize {
        lock(&self.peer_projection).tokens.entries.len()
    }

    fn runtime(&self) -> Result<Arc<Runtime>, ModularServiceError> {
        let mut guard = lock(&self.runtime);
        if let Some(runtime) = guard.as_ref() {
            return Ok(Arc::clone(runtime));
        }
        let runtime = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .thread_name("openscl4-modular")
                .build()
                .map_err(|_| ModularServiceError::RuntimeUnavailable)?,
        );
        *guard = Some(Arc::clone(&runtime));
        Ok(runtime)
    }

    fn existing_runtime(&self) -> Option<Arc<Runtime>> {
        lock(&self.runtime).as_ref().map(Arc::clone)
    }
}

/// Publishes every session revision of one epoch to the active registration.
async fn mirror_views(
    inner: Arc<Inner>,
    epoch: u64,
    mut watcher: watch::Receiver<Arc<SessionView>>,
    wait_for_start: oneshot::Receiver<()>,
    handle: SessionHandle,
) {
    if wait_for_start.await.is_err() {
        return;
    }
    loop {
        let view = Arc::clone(&watcher.borrow_and_update());
        publish_if_new(&inner, epoch, &view, &handle, &watcher).await;
        if watcher.changed().await.is_err() {
            break;
        }
    }
    // A final revision can be published in the same step the sender is dropped;
    // deliver it before the mirror ends so the terminal state is never skipped.
    let view = Arc::clone(&watcher.borrow());
    publish_if_new(&inner, epoch, &view, &handle, &watcher).await;
}

/// Reads the targeted reports of one confirmed D1301 state.
///
/// The timer (`15 03`) and alarm list (`14 01`) are separate reads from the
/// bulk state response. Their results travel with the same session revision as
/// the state that caused the read; a failed report leaves its rows absent
/// rather than guessing a value or reusing a previous connection's report.
async fn read_targeted(handle: &SessionHandle, state: &DeviceState) -> Readout {
    let mut readout = Readout::default();
    let capabilities = state.model.capabilities();
    if capabilities.auto_stop_timer {
        match read_targeted_command(handle, SessionCommand::ReadAutoStopTimer).await {
            Ok(CommandOutcome::AutoStopTimer(timer)) => {
                readout.auto_stop_timer = Some(timer);
            }
            Ok(_) => {
                readout.auto_stop_timer_error =
                    Some("unexpected auto-stop timer response".to_owned());
            }
            Err(error) => readout.auto_stop_timer_error = Some(error),
        }
    }
    if capabilities.alarms {
        match read_targeted_command(handle, SessionCommand::ReadAlarms).await {
            Ok(CommandOutcome::Alarms(alarms)) => {
                readout.alarms = Some(alarms);
            }
            Ok(_) => {
                readout.alarms_error = Some("unexpected alarm list response".to_owned());
            }
            Err(error) => readout.alarms_error = Some(error),
        }
    }
    readout
}

async fn read_targeted_command(
    handle: &SessionHandle,
    command: SessionCommand,
) -> Result<CommandOutcome, String> {
    let pending = handle
        .dispatch(command)
        .map_err(|error| error.to_string())?;
    pending.wait().await.map_err(|error| error.to_string())
}

/// Publishes a new raw session view after reading its targeted reports.
///
/// If the session moved to another revision while the targeted reports were
/// being read, the older view is skipped; the mirror loop then reads and
/// publishes the latest one. This keeps every published snapshot, its catalog
/// and its targeted rows on one revision.
async fn publish_if_new(
    inner: &Inner,
    epoch: u64,
    view: &SessionView,
    handle: &SessionHandle,
    watcher: &watch::Receiver<Arc<SessionView>>,
) {
    let needs_publication = {
        let state = lock(&inner.state);
        state.accepted_epoch == Some(epoch) && view.revision > state.raw_revision
    };
    if !needs_publication {
        return;
    }
    let readout = match &view.connection {
        ConnectionState::Ready(state) => read_targeted(handle, state).await,
        _ => lock(&inner.state).readout.clone(),
    };
    if watcher.borrow().revision != view.revision {
        return;
    }
    publish(inner, epoch, view, &readout);
}

/// Completes a raw session view with the fallback state for a targeted
/// confirmation that raced a link loss.
///
/// The session normally keeps `last_confirmed` on `Reconnecting`/`Failed`.
/// The fallback covers the narrow case where the loss precedes that retention;
/// it is the confirmed state the targeted write was admitted from.
fn targeted_confirmation_view(raw: &SessionView, fallback: &DeviceState) -> SessionView {
    let mut view = raw.clone();
    if !matches!(view.connection, ConnectionState::Ready(_)) && view.last_confirmed.is_none() {
        view.last_confirmed = Some(*fallback);
    }
    view
}

/// Maps the confirmed state and targeted report of one confirmation view.
///
/// A targeted outcome is confirmed even when the link dropped immediately
/// after its report read. The `last_confirmed` state is still the state the
/// report belongs to, so it receives the new readout instead of reviving the
/// previous timer or alarm list.
fn targeted_confirmation_snapshot(
    view: &SessionView,
    readout: &Readout,
    fallback: &DeviceState,
    profile_store_failure: Option<ModularProfileStoreFailure>,
) -> ModularSnapshot {
    match &view.connection {
        ConnectionState::Ready(state) => {
            snapshot_from_state_with_readout_and_failure(*state, readout, profile_store_failure)
        }
        ConnectionState::Reconnecting { last_confirmed, .. } => {
            snapshot_from_state_with_readout_and_failure(
                *last_confirmed,
                readout,
                profile_store_failure,
            )
        }
        ConnectionState::Failed(_) => snapshot_from_state_with_readout_and_failure(
            view.last_confirmed.unwrap_or(*fallback),
            readout,
            profile_store_failure,
        ),
        _ => snapshot_from_state_with_readout_and_failure(
            view.last_confirmed.unwrap_or(*fallback),
            readout,
            profile_store_failure,
        ),
    }
}

/// Applies one confirmed targeted report to the service's cached session state.
///
/// This is the state transition used both when the link is still `Ready` and
/// when it already dropped to `Reconnecting`/`Failed` after the report read.
/// The displayed revision advances on the same session token while the bulk
/// raw revision follows the view actually confirmed.
fn apply_targeted_confirmation(
    state: &mut ServiceState,
    raw: &SessionView,
    session_token: u64,
    readout: &Readout,
    fallback: &DeviceState,
) -> (Option<ModularSessionView>, ModularSnapshot) {
    let view = targeted_confirmation_view(raw, fallback);
    let snapshot =
        targeted_confirmation_snapshot(&view, readout, fallback, state.profile_store_failure);
    if state.accepted_epoch != Some(session_token) {
        return (None, snapshot);
    }
    let peers = match &state.view.connection {
        ModularConnection::Ready { snapshot } => snapshot.peers.clone(),
        ModularConnection::Reconnecting {
            last_confirmed: snapshot,
            ..
        } => snapshot.peers.clone(),
        ModularConnection::ReadOnly {
            last_confirmed: Some(snapshot),
            ..
        }
        | ModularConnection::Failed {
            last_confirmed: Some(snapshot),
            ..
        } => snapshot.peers.clone(),
        _ => None,
    };
    state.raw_revision = view.revision;
    state.readout = readout.clone();
    state.last_confirmed = match &view.connection {
        ConnectionState::Ready(device) => Some(*device),
        ConnectionState::Reconnecting { last_confirmed, .. } => Some(*last_confirmed),
        _ => view.last_confirmed.or(state.last_confirmed),
    };
    let revision = state.view.revision.saturating_add(1);
    let mapped = view_from_session_with_readout_failure_and_peers(
        &view,
        session_token,
        revision,
        readout,
        state.profile_store_failure,
        peers,
    );
    state.view = mapped.clone();
    (Some(mapped), snapshot)
}

/// Confirms a targeted D1301 write with its own fresh report.
///
/// Targeted writes do not change the bulk state revision. The report returned
/// by the session is applied to the cached readout and published as a new
/// displayed revision of the same session, so the screen sees the confirmed
/// timer or alarm list without waiting for a state write that will never
/// happen. If the link dropped after the report was read, the update is
/// attached to the retained last-confirmed state of that same revision rather
/// than lost with a Ready-only check.
fn confirm_targeted_write(
    inner: &Inner,
    session_token: u64,
    handle: &SessionHandle,
    readout: &Readout,
    fallback: &DeviceState,
) -> ModularSnapshot {
    let _callbacks = inner.callbacks.enter();
    let (listener, mapped, snapshot) = {
        let mut state = lock(&inner.state);
        let raw = {
            let view = handle.subscribe();
            view.borrow().clone()
        };
        let (mapped, snapshot) =
            apply_targeted_confirmation(&mut state, &raw, session_token, readout, fallback);
        let listener = mapped.as_ref().and_then(|_| {
            state
                .subscription
                .as_ref()
                .map(|subscription| Arc::clone(&subscription.listener))
        });
        (listener, mapped, snapshot)
    };
    if let (Some(listener), Some(mapped)) = (listener, mapped)
        && let Err(error) = listener.on_view(mapped)
    {
        warn!(
            ?error,
            "the foreign modular session listener rejected a targeted update"
        );
    }
    snapshot
}

/// Caches one revision and delivers it to the registration that is active now.
///
/// The callback right makes the listener call and the registration swap atomic:
/// a replaced listener never receives a revision, and revisions reach one
/// registration in publication order. Only the cached revision is updated under
/// the state lock; the foreign call runs without it, so a listener may release
/// its own registration from inside `on_view`.
///
/// Every confirmed snapshot also refreshes the session's remembered sound-mode
/// strengths, so a strength changed outside a service write (on the device or
/// by an adaptive mode) is remembered when the state is next published.
fn publish(inner: &Inner, epoch: u64, view: &SessionView, readout: &Readout) {
    let _callbacks = inner.callbacks.enter();
    let (mapped, listener) = {
        let mut state = lock(&inner.state);
        if state.accepted_epoch != Some(epoch) {
            // A revision of a session that has already been replaced or closed.
            return;
        }
        if view.revision <= state.raw_revision {
            // Raw revisions of one session only move forward; a repeated or
            // stale value must not overwrite the cached one or reach the listener.
            return;
        }
        let model = match &view.connection {
            ConnectionState::Ready(device) => Some(device.model),
            ConnectionState::Reconnecting { last_confirmed, .. } => Some(last_confirmed.model),
            _ => view.last_confirmed.map(|device| device.model),
        };
        state.readout.auto_stop_timer = readout.auto_stop_timer;
        state.readout.auto_stop_timer_error = readout.auto_stop_timer_error.clone();
        state.readout.alarms = readout.alarms.clone();
        state.readout.alarms_error = readout.alarms_error.clone();
        if let Some(model) = model {
            refresh_readout_locked(&mut state, model);
        }
        state.raw_revision = view.revision;
        let revision = state.view.revision.saturating_add(1);
        // Project peers only for a revision this service accepts, so a late
        // revision of a replaced session cannot replace the last confirmed
        // source projection or allocate tokens in the new session.
        let mapped = inner.mapped_view(
            view,
            epoch,
            revision,
            &state.readout,
            state.profile_store_failure,
        );
        state.view = mapped.clone();
        state.last_confirmed = match &view.connection {
            ConnectionState::Ready(device) => Some(*device),
            _ => view.last_confirmed,
        };
        let listener = state
            .subscription
            .as_ref()
            .map(|subscription| Arc::clone(&subscription.listener));
        (mapped, listener)
    };
    if let ConnectionState::Ready(device) = &view.connection {
        remember_strengths(inner, epoch, device);
    }
    if let Some(listener) = listener
        && let Err(error) = listener.on_view(mapped)
    {
        warn!(
            ?error,
            "the foreign modular session listener rejected an update"
        );
    }
}

/// Refreshes the local profile read-out of one confirmed model from the profile store.
fn refresh_readout_locked(state: &mut ServiceState, model: ModelDriver) {
    let Some(store) = state.profile_store.clone() else {
        state.readout.profiles = None;
        state.profile_store_failure = None;
        state.readout.export_selection.clear();
        state.profile_model = None;
        return;
    };
    if state.profile_model != Some(model) {
        state.readout.export_selection.clear();
        state.profile_model = Some(model);
    }
    match profiles::load_profile_readout(&store, model.code()) {
        Ok(profiles) => {
            state
                .readout
                .export_selection
                .retain(|name| profiles.iter().any(|(stored, _)| stored == name));
            state.readout.profiles = Some(profiles);
            state.profile_store_failure = None;
        }
        Err(error) => {
            state.readout.profiles = None;
            state.profile_store_failure = Some(match error {
                profiles::ModularProfileStoreError::UnsupportedVersion { .. } => {
                    ModularProfileStoreFailure::UnsupportedVersion
                }
                profiles::ModularProfileStoreError::InvalidData => {
                    ModularProfileStoreFailure::InvalidData
                }
                profiles::ModularProfileStoreError::Missing
                | profiles::ModularProfileStoreError::Unreadable => {
                    ModularProfileStoreFailure::Unreadable
                }
            });
            state.readout.export_selection.clear();
        }
    }
}

/// Publishes a new displayed revision for a local profile change without touching the device.
///
/// The device state is unchanged, so the displayed revision advances on the same
/// session token; later device revisions stay strictly newer.
fn publish_local_revision(inner: &Inner, epoch: u64) -> Option<super::types::ModularSnapshot> {
    let _callbacks = inner.callbacks.enter();
    let (mapped, snapshot, listener) = {
        let mut state = lock(&inner.state);
        if state.accepted_epoch != Some(epoch) {
            return None;
        }
        let confirmed = state.last_confirmed?;
        let next_revision = state.view.revision.checked_add(1)?;
        let peers = match &state.view.connection {
            ModularConnection::Ready { snapshot } => snapshot.peers.clone(),
            ModularConnection::Reconnecting {
                last_confirmed: snapshot,
                ..
            } => snapshot.peers.clone(),
            ModularConnection::ReadOnly {
                last_confirmed: Some(snapshot),
                ..
            }
            | ModularConnection::Failed {
                last_confirmed: Some(snapshot),
                ..
            } => snapshot.peers.clone(),
            _ => None,
        };
        let snapshot = snapshot_from_state_with_readout_failure_and_peers(
            confirmed,
            &state.readout,
            state.profile_store_failure,
            peers,
        );
        let connection = match &state.view.connection {
            ModularConnection::Ready { .. } => ModularConnection::Ready {
                snapshot: snapshot.clone(),
            },
            ModularConnection::Reconnecting { failure, .. } => ModularConnection::Reconnecting {
                last_confirmed: snapshot.clone(),
                failure: *failure,
            },
            ModularConnection::ReadOnly { reason, model, .. } => ModularConnection::ReadOnly {
                reason: *reason,
                model: model.clone(),
                last_confirmed: Some(snapshot.clone()),
            },
            ModularConnection::Failed { failure, .. } => ModularConnection::Failed {
                failure: *failure,
                last_confirmed: Some(snapshot.clone()),
            },
            other => other.clone(),
        };
        let mapped = ModularSessionView {
            session_token: state.view.session_token,
            revision: next_revision,
            generation: state.view.generation,
            connection,
            peer_read_requires_reconnect: state.view.peer_read_requires_reconnect,
        };
        state.view = mapped.clone();
        let listener = state
            .subscription
            .as_ref()
            .map(|subscription| Arc::clone(&subscription.listener));
        (mapped, snapshot, listener)
    };
    if let Some(listener) = listener
        && let Err(error) = listener.on_view(mapped)
    {
        warn!(
            ?error,
            "the foreign modular session listener rejected a local profile revision"
        );
    }
    Some(snapshot)
}

fn release_listener(inner: &Inner, id: u64) {
    // The callback right lets an in-flight callback finish and prevents a later
    // revision from reaching a listener whose registration is being released.
    // The right is reentrant, so a listener may release its own registration.
    let _callbacks = inner.callbacks.enter();
    let mut state = lock(&inner.state);
    if state
        .subscription
        .as_ref()
        .is_some_and(|subscription| subscription.id == id)
    {
        state.subscription = None;
    }
}

/// Waits briefly for the mirror to deliver the terminal revision, then aborts it.
///
/// The accepted epoch is cleared only after the mirror has stopped, so no
/// revision of the closing session can be published afterwards.
fn drain_mirror(runtime: &Runtime, mut mirror: JoinHandle<()>) {
    let drained =
        runtime.block_on(async { tokio::time::timeout(MIRROR_DRAIN_TIMEOUT, &mut mirror).await });
    if drained.is_err() {
        mirror.abort();
    }
}

/// Reads the sound-mode strengths the shared catalog command remembers.
///
/// The legacy handler remembered the strength of every confirmed state across
/// a run: the confirmed state reports only the active mode's position, so
/// selecting a mode again restores the strength last confirmed for it. The
/// memory is keyed by the session token, so a new session starts from its own
/// state and never inherits the previous session's strengths.
fn strengths_for(inner: &Inner, session_token: u64, state: &DeviceState) -> RememberedStrengths {
    let mut strengths = lock(&inner.strengths);
    if strengths.0 != session_token {
        *strengths = (session_token, RememberedStrengths::from_state(state));
    }
    // The confirmed state may have changed outside a service write (the device
    // or an adaptive mode changed the strength). Remember the state the command
    // is built from before selecting the target position, so a later mode switch
    // restores the strength last reported, not a stale one.
    strengths.1.remember_state(state);
    strengths.1
}

/// Remembers the strengths of the confirmed state after one write.
fn remember_confirmed_strengths(inner: &Inner, session_token: u64, handle: &SessionHandle) {
    let view = handle.subscribe();
    let view = view.borrow();
    let ConnectionState::Ready(state) = &view.connection else {
        return;
    };
    remember_strengths(inner, session_token, state);
}

/// Remembers the strength of one confirmed state for the session token.
fn remember_strengths(inner: &Inner, session_token: u64, state: &DeviceState) {
    let mut strengths = lock(&inner.strengths);
    if strengths.0 != session_token {
        *strengths = (session_token, RememberedStrengths::from_state(state));
    }
    strengths.1.remember_state(state);
}

/// Dispatches one command and maps its typed outcome.
fn dispatch_outcome(
    runtime: &Runtime,
    handle: &SessionHandle,
    command: SessionCommand,
    readout: &Readout,
    profile_store_failure: Option<ModularProfileStoreFailure>,
) -> Result<CommandOutcome, Box<ModularWriteResult>> {
    let pending = match handle.dispatch(command) {
        Ok(pending) => pending,
        Err(error) => {
            return Err(Box::new(ModularWriteResult::Rejected {
                reason: ModularRejection::from(error),
            }));
        }
    };
    match runtime.block_on(pending.wait()) {
        Ok(outcome) => Ok(outcome),
        Err(error) => Err(Box::new(ModularWriteResult::Failed {
            failure: command_failure_with_readout_and_failure(
                error,
                readout,
                profile_store_failure,
            ),
        })),
    }
}

/// Dispatches one command that writes the bulk state and maps its typed result.
fn dispatch_write(
    runtime: &Runtime,
    handle: &SessionHandle,
    command: SessionCommand,
    readout: &Readout,
    profile_store_failure: Option<ModularProfileStoreFailure>,
) -> ModularWriteResult {
    match dispatch_outcome(runtime, handle, command, readout, profile_store_failure) {
        Ok(outcome) => write_result_from_outcome(outcome, readout, profile_store_failure),
        Err(result) => *result,
    }
}

/// Maps one command outcome with the local profile read-out for the result snapshot.
fn write_result_from_outcome(
    outcome: CommandOutcome,
    readout: &Readout,
    profile_store_failure: Option<ModularProfileStoreFailure>,
) -> ModularWriteResult {
    match outcome {
        CommandOutcome::Applied(state) => ModularWriteResult::Applied {
            snapshot: snapshot_from_state_with_readout_and_failure(
                state,
                readout,
                profile_store_failure,
            ),
        },
        CommandOutcome::AlreadyInState(state) => ModularWriteResult::AlreadyInState {
            snapshot: snapshot_from_state_with_readout_and_failure(
                state,
                readout,
                profile_store_failure,
            ),
        },
        CommandOutcome::Accepted(state) => ModularWriteResult::Accepted {
            snapshot: snapshot_from_state_with_readout_and_failure(
                state,
                readout,
                profile_store_failure,
            ),
        },
        CommandOutcome::AutoStopTimer(_) | CommandOutcome::Alarms(_) | CommandOutcome::Probe(_) => {
            ModularWriteResult::UnsupportedOutcome
        }
    }
}

/// Maps a shared catalog step failure into the boundary's existing result.
fn write_result_from_catalog_failure(
    failure: CatalogWriteFailure,
    readout: &Readout,
    profile_store_failure: Option<ModularProfileStoreFailure>,
) -> ModularWriteResult {
    match failure {
        CatalogWriteFailure::Dispatch(error) => ModularWriteResult::Rejected {
            reason: error.into(),
        },
        CatalogWriteFailure::Command(error) => ModularWriteResult::Failed {
            failure: command_failure_with_readout_and_failure(
                error,
                readout,
                profile_store_failure,
            ),
        },
    }
}

/// Maps a step failure that happened after the accepted write into the
/// boundary's command-failure vocabulary.
fn command_failure_from_catalog_failure(
    failure: CatalogWriteFailure,
    readout: &Readout,
    profile_store_failure: Option<ModularProfileStoreFailure>,
) -> ModularCommandFailure {
    match failure {
        CatalogWriteFailure::Dispatch(error) => ModularCommandFailure::Rejected {
            reason: error.into(),
        },
        CatalogWriteFailure::Command(error) => {
            command_failure_with_readout_and_failure(error, readout, profile_store_failure)
        }
    }
}

/// Reads the confirmed original mode of the active connection.
///
/// The caller holds the cycle execution right, so no other cycle can have left
/// an intermediate mode in the confirmed state.
fn confirmed_mode(handle: &SessionHandle) -> Result<SoundModeSetting, ModularServiceError> {
    let view = handle.subscribe();
    let view = view.borrow();
    let ConnectionState::Ready(device) = &view.connection else {
        return Err(ModularServiceError::NotReady);
    };
    device
        .sound_mode_setting()
        .ok_or(ModularServiceError::SoundModeUnavailable)
}

/// The mode opposite the confirmed one on the measured scale.
fn next_mode(original: SoundModeSetting) -> Result<SoundModeSetting, ModularServiceError> {
    match original.mode {
        // The measured scale offers normal at 6 and noise canceling at 11;
        // transparency models cycle through normal on the same scale.
        SoundMode::NoiseCanceling | SoundMode::Transparency => Ok(SoundModeSetting::NORMAL),
        SoundMode::Normal => Ok(SoundModeSetting::NOISE_CANCELING),
        SoundMode::AirplaneMode => Err(ModularServiceError::SoundModeUnsupported),
    }
}

/// Dispatches one measured sound-mode write and maps its typed result.
fn apply_mode(
    runtime: &Runtime,
    handle: &SessionHandle,
    setting: SoundModeSetting,
    readout: &Readout,
    profile_store_failure: Option<ModularProfileStoreFailure>,
) -> ModularWriteResult {
    dispatch_write(
        runtime,
        handle,
        SessionCommand::SetSoundMode(setting),
        readout,
        profile_store_failure,
    )
}

#[cfg(test)]
mod tests {
    use openscl4_models::{Alarm, AlarmWakeUpTune, AutoStopTimer, ModelDriver};
    use openscl4_protocol::FrameDecoder;
    use openscl4_session::{IoStage, SessionError};

    use super::*;
    use super::{ModularPeer, PeerProjection};
    use openscl4_models::decode_dual_connections_page;

    fn d1301_state() -> DeviceState {
        let bytes = include_bytes!("../../../core/data/d1301-post-sleep-pause.bin");
        let mut decoder = FrameDecoder::default();
        decoder.push(bytes);
        let frame = decoder
            .next_frame()
            .expect("the D1301 fixture decodes")
            .expect("a complete frame");
        ModelDriver::D1301
            .decode_state(&frame.body)
            .expect("the D1301 state fixture is valid")
    }

    fn timer(enabled: bool, duration_minutes: i16) -> AutoStopTimer {
        AutoStopTimer {
            enabled: Some(enabled),
            duration_minutes,
            unknown: 1,
            time_left_seconds: 60,
        }
    }

    fn alarm(id: u8) -> Alarm {
        let mut alarm = Alarm::default_with_id(id);
        alarm.enabled = true;
        alarm.time = 450;
        alarm.wake_up_tune = AlarmWakeUpTune::Glow;
        alarm
    }

    fn old_readout() -> Readout {
        Readout {
            auto_stop_timer: Some(timer(false, 30)),
            alarms: Some(vec![alarm(0), alarm(1)]),
            ..Readout::default()
        }
    }

    fn service_state_with_old_ready(state: DeviceState) -> ServiceState {
        let readout = old_readout();
        let ready = SessionView {
            revision: 2,
            generation: 1,
            connection: ConnectionState::Ready(state),
            last_confirmed: Some(state),
            peers: None,
            peer_read_requires_reconnect: false,
        };
        let view = view_from_session(&ready, 7, 5, &readout);
        ServiceState {
            session: None,
            subscription: None,
            next_subscription_id: 1,
            next_session_epoch: 1,
            accepted_epoch: Some(7),
            raw_revision: 2,
            readout,
            view,
            profile_store: None,
            profile_store_failure: None,
            profile_model: None,
            last_confirmed: Some(state),
        }
    }

    fn catalog_toggle(snapshot: &ModularSnapshot, id: &str) -> Option<bool> {
        let entry = snapshot
            .catalog
            .iter()
            .find(|entry| entry.setting_id.0.to_string() == id)?;
        let openscq30_lib::settings::Setting::Toggle { value } = entry.setting.0 else {
            return None;
        };
        Some(value)
    }

    #[test]
    fn confirmed_timer_readout_survives_a_link_loss_after_the_15_03_report() {
        let state = d1301_state();
        let mut service_state = service_state_with_old_ready(state);
        let updated = Readout {
            auto_stop_timer: Some(timer(true, 45)),
            ..old_readout()
        };
        let raw = SessionView {
            revision: 3,
            generation: 1,
            connection: ConnectionState::Reconnecting {
                last_confirmed: state,
                reason: SessionError::Timeout(IoStage::Receive),
            },
            last_confirmed: Some(state),
            peers: None,
            peer_read_requires_reconnect: false,
        };

        let (mapped, snapshot) =
            apply_targeted_confirmation(&mut service_state, &raw, 7, &updated, &state);
        let mapped = mapped.expect("the same session token accepts the confirmation");

        assert_eq!(service_state.raw_revision, 3);
        assert_eq!(service_state.readout.auto_stop_timer, Some(timer(true, 45)));
        assert_eq!(mapped.revision, 6);
        assert_eq!(mapped.session_token, 7);
        assert_eq!(service_state.view, mapped);
        assert_eq!(catalog_toggle(&snapshot, "autoStopTimer"), Some(true));
        assert_eq!(
            catalog_toggle(&service_state.view.snapshot(), "autoStopTimer"),
            Some(true),
            "the cached displayed snapshot retains the confirmed timer"
        );
        let ModularConnection::Reconnecting {
            last_confirmed: last,
            ..
        } = &mapped.connection
        else {
            panic!("the display remains Reconnecting with its last confirmed snapshot");
        };
        assert_eq!(catalog_toggle(last, "autoStopTimer"), Some(true));
        assert_eq!(
            service_state
                .readout
                .auto_stop_timer
                .map(|timer| timer.duration_minutes),
            Some(45)
        );
    }

    #[test]
    fn confirmed_alarm_list_survives_a_failed_link_after_the_14_01_report() {
        let state = d1301_state();
        let mut service_state = service_state_with_old_ready(state);
        let updated = Readout {
            alarms: Some(vec![alarm(0), alarm(1), alarm(2)]),
            ..old_readout()
        };
        let raw = SessionView {
            revision: 3,
            generation: 1,
            connection: ConnectionState::Failed(SessionError::Closed),
            // Exercise the fallback: the link report arrived before the session
            // retained its last confirmed state on the view.
            last_confirmed: None,
            peers: None,
            peer_read_requires_reconnect: false,
        };

        let (mapped, snapshot) =
            apply_targeted_confirmation(&mut service_state, &raw, 7, &updated, &state);
        let mapped = mapped.expect("the same session token accepts the confirmation");

        assert_eq!(service_state.raw_revision, 3);
        assert_eq!(service_state.readout.alarms.as_ref().map(Vec::len), Some(3));
        assert_eq!(mapped.revision, 6);
        assert_eq!(service_state.view, mapped);
        assert!(
            snapshot
                .catalog
                .iter()
                .any(|entry| entry.setting_id.0.to_string() == "alarm3Time")
        );
        let ModularConnection::Failed {
            last_confirmed: Some(last),
            ..
        } = &mapped.connection
        else {
            panic!("the failed view retains the last confirmed snapshot");
        };
        assert!(
            last.catalog
                .iter()
                .any(|entry| entry.setting_id.0.to_string() == "alarm3Time"),
            "the failed last-confirmed snapshot carries the newly confirmed alarm"
        );
        assert_eq!(catalog_toggle(last, "autoStopTimer"), Some(false));
    }

    trait SnapshotOf {
        fn snapshot(&self) -> ModularSnapshot;
    }

    impl SnapshotOf for ModularSessionView {
        fn snapshot(&self) -> ModularSnapshot {
            match &self.connection {
                ModularConnection::Ready { snapshot } => snapshot.clone(),
                ModularConnection::Reconnecting {
                    last_confirmed: snapshot,
                    ..
                } => snapshot.clone(),
                other => panic!("no confirmed snapshot in {other:?}"),
            }
        }
    }

    fn remembered_peers() -> Vec<openscl4_models::DualConnectionsPeer> {
        decode_dual_connections_page(&[
            1, 1, // one page, index one
            8, 1, 1, 2, 3, 4, 5, 6, // active remembered peer, no name
            8, 0, 1, 2, 3, 4, 5, 7, // remembered inactive peer, no name
        ])
        .expect("a complete page")
        .peers()
    }

    #[test]
    fn a_lost_link_and_refresh_keep_the_last_confirmed_projection_without_swapping_tokens() {
        let peers = remembered_peers();
        let mut projection = PeerProjection::default();
        let ready = projection
            .project_view(true, true, Some(&peers))
            .expect("the confirmed list");
        assert_eq!(ready.len(), 2);
        assert!(ready[0].connected && !ready[1].connected);

        // A Ready revision while multipoint is still enabled can be published
        // before a refreshed list completes. It exposes no unconfirmed list and
        // must keep both the tokens and the last confirmed projection.
        assert_eq!(projection.project_view(true, true, None), None);
        assert_eq!(
            projection.project_view(false, false, None),
            Some(ready.clone()),
            "Reconnecting and ReadOnly last-confirmed snapshots retain the projected list"
        );

        let reversed = [peers[1], peers[0]];
        let reordered = projection
            .project_view(true, true, Some(&reversed))
            .expect("the reordered list");
        assert_eq!(
            reordered,
            vec![
                ModularPeer {
                    id: ready[1].id,
                    connected: false,
                    controls_this_device: Some(false),
                    source_name: None,
                },
                ModularPeer {
                    id: ready[0].id,
                    connected: true,
                    controls_this_device: None,
                    source_name: None,
                },
            ],
            "a reorder keeps each remembered peer's opaque token"
        );
        assert_eq!(projection.tokens.entries.len(), 2);

        assert_eq!(
            projection.project_view(true, false, None),
            None,
            "a state that confirms multipoint disabled exposes no list"
        );
        assert_eq!(projection.project_view(false, false, None), None);
        assert!(
            projection.tokens.entries.is_empty(),
            "disabling multipoint releases the private identities"
        );
    }

    fn named_peer_records(records: &[(bool, &str)]) -> Vec<openscl4_models::DualConnectionsPeer> {
        let mut body = vec![1, 1];
        for (index, (connected, name)) in records.iter().enumerate() {
            body.push((8 + name.len()) as u8);
            body.push(u8::from(*connected));
            body.extend_from_slice(&[1, 2, 3, 4, 5, (index + 6) as u8]);
            body.extend_from_slice(name.as_bytes());
        }
        decode_dual_connections_page(&body)
            .expect("a complete named page")
            .peers()
    }

    #[test]
    fn a_renamed_phone_does_not_make_the_only_connected_source_foreign() {
        let peers = named_peer_records(&[(true, "Phone")]);
        let mut projection = PeerProjection {
            local_source_name: Some("Renamed phone".to_owned()),
            ..PeerProjection::default()
        };
        let ready = projection
            .project_view(true, true, Some(&peers))
            .expect("the confirmed list");
        assert_eq!(
            ready[0].controls_this_device, None,
            "the phone may have been renamed after pairing; a name mismatch is not proof of another source"
        );
    }

    #[test]
    fn two_connected_sources_matching_the_local_name_are_both_unknown() {
        let peers = named_peer_records(&[(true, "Phone"), (true, "phone")]);
        let mut projection = PeerProjection {
            local_source_name: Some("Phone".to_owned()),
            ..PeerProjection::default()
        };
        let ready = projection
            .project_view(true, true, Some(&peers))
            .expect("the confirmed list");
        assert_eq!(ready[0].controls_this_device, None);
        assert_eq!(ready[1].controls_this_device, None);
        assert_eq!(ready[0].source_name.as_deref(), Some("Phone"));
        assert_eq!(ready[1].source_name.as_deref(), Some("phone"));
    }

    #[test]
    fn a_unique_local_match_confirms_other_connected_sources_as_foreign() {
        let peers = named_peer_records(&[(true, "Phone"), (true, "Tablet"), (false, "Phone")]);
        let mut projection = PeerProjection {
            local_source_name: Some("  PHONE ".to_owned()),
            ..PeerProjection::default()
        };
        let ready = projection
            .project_view(true, true, Some(&peers))
            .expect("the confirmed list");
        assert_eq!(ready[0].controls_this_device, Some(true));
        assert_eq!(
            ready[1].controls_this_device,
            Some(false),
            "once the unique local source is known, the other connected source is confirmed foreign"
        );
        assert_eq!(ready[2].controls_this_device, Some(false));
    }

    #[test]
    fn the_projection_drops_display_labels_carrying_private_identifiers() {
        let peers = named_peer_records(&[
            (true, "Phone AA:BB:CC:DD:EE:FF"),
            (true, "Phone AA-BB-CC-DD-EE-FF"),
            (false, "AABBCCDDEEFF"),
            (false, "3944TEST00000000"),
            (false, "Pixel 8 Pro"),
        ]);
        let mut projection = PeerProjection::default();
        let ready = projection
            .project_view(true, true, Some(&peers))
            .expect("the confirmed list");
        assert_eq!(ready[0].source_name, None);
        assert_eq!(ready[1].source_name, None);
        assert_eq!(ready[2].source_name, None);
        assert_eq!(ready[3].source_name, None);
        assert_eq!(ready[4].source_name.as_deref(), Some("Pixel 8 Pro"));
        let debug = format!("{ready:?}");
        for needle in ["AA:BB", "AA-BB", "AABBCCDDEEFF", "3944TEST", "Pixel"] {
            assert!(!debug.contains(needle), "label leaked in Debug: {debug}");
        }
    }

    #[test]
    fn the_projection_marks_only_the_connected_source_named_like_the_local_adapter() {
        let peers = decode_dual_connections_page(&[
            1, 1, // one page, index one
            13, 1, 1, 2, 3, 4, 5, 6, b'P', b'h', b'o', b'n', b'e', 13, 0, 1, 2, 3, 4, 5, 7, b'O',
            b't', b'h', b'e', b'r',
        ])
        .expect("a complete named page")
        .peers();
        let mut projection = PeerProjection {
            local_source_name: Some("  PHONE ".to_owned()),
            ..PeerProjection::default()
        };

        let ready = projection
            .project_view(true, true, Some(&peers))
            .expect("the confirmed list");
        assert!(ready[0].connected && ready[0].controls_this_device == Some(true));
        assert!(!ready[1].connected && ready[1].controls_this_device == Some(false));
        assert_eq!(ready[0].source_name.as_deref(), Some("Phone"));
        assert_eq!(ready[1].source_name.as_deref(), Some("Other"));
        let debug = format!("{ready:?}");
        assert!(
            !debug.contains("Phone") && !debug.contains("Other"),
            "display labels stay out of Debug: {debug}"
        );
        assert_eq!(
            projection.project_view(false, false, None),
            Some(ready),
            "the lost-link snapshot keeps the current-device marker"
        );

        let reversed = [peers[1], peers[0]];
        let reordered = projection
            .project_view(true, true, Some(&reversed))
            .expect("the reordered list");
        assert_eq!(reordered[0].controls_this_device, Some(false));
        assert_eq!(reordered[1].controls_this_device, Some(true));

        // An unavailable local name cannot identify the controlling source; the
        // marker becomes unknown instead of assuming every connected source is safe.
        projection.local_source_name = None;
        let unknown = projection
            .project_view(true, true, Some(&peers))
            .expect("the confirmed list");
        assert_eq!(unknown[0].controls_this_device, None);
        assert_eq!(unknown[1].controls_this_device, Some(false));
    }

    #[test]
    fn the_bridge_projection_confirms_at_most_one_controlling_source() {
        type Case<'a> = (&'a [(bool, &'a str)], Option<&'a str>, usize);
        let cases: &[Case<'_>] = &[
            (
                &[(true, "Phone"), (true, "Tablet"), (false, "Phone")],
                Some(" phone "),
                1,
            ),
            (&[(true, "Phone"), (true, "phone")], Some("Phone"), 0),
            (&[(true, "Phone")], Some("Renamed phone"), 0),
            (&[(true, "Phone")], None, 0),
            (&[(true, "Phone"), (false, "Tablet")], Some("Phone"), 1),
        ];
        for (records, local_name, expected_claims) in cases {
            let peers = named_peer_records(records);
            let mut projection = PeerProjection {
                local_source_name: local_name.map(str::to_owned),
                ..PeerProjection::default()
            };
            let ready = projection
                .project_view(true, true, Some(&peers))
                .expect("the confirmed list");
            let claims = ready
                .iter()
                .filter(|peer| peer.controls_this_device == Some(true))
                .count();
            assert_eq!(
                claims, *expected_claims,
                "at most one projected source may claim control for {records:?}"
            );
        }
    }
}
