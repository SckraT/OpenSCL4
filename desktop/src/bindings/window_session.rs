//! Selection, open attempt and snapshot ordering for the one window session.
//! The lifecycle worker owns the link. Neither the panel nor the settings
//! page acquires a session when it redraws.

use openscl4_session::SessionView;

use super::{AppDevices, Event, Lifecycle, SessionRef};
use crate::{
    app::tray::{TrayPanelConnection, TrayPanelStamp},
    bindings::{banner::CommandToken, sound_modes::TrayPendingMode},
};

pub(super) struct WindowSession {
    pub(super) devices: AppDevices,
    pub(super) session: SessionRef,
    pub(super) lifecycle: Lifecycle,
    pub(super) connection: TrayPanelConnection,
    pub(super) epoch: u64,
    pub(super) generation: u64,
    snapshot_revision: u64,
    pub(super) rejected: bool,
}

impl WindowSession {
    pub(super) fn new(devices: AppDevices, session: SessionRef, lifecycle: Lifecycle) -> Self {
        Self {
            devices,
            session,
            lifecycle,
            connection: TrayPanelConnection::NoDevice,
            epoch: 0,
            generation: 0,
            snapshot_revision: 0,
            rejected: false,
        }
    }

    pub(super) fn reset(&mut self) {
        self.epoch += 1;
        self.generation = 0;
        self.snapshot_revision = 0;
        self.rejected = false;
        self.connection = TrayPanelConnection::NoDevice;
        self.session.clear();
        self.devices.confirmed = None;
    }

    pub(super) fn stamp(&self) -> TrayPanelStamp {
        TrayPanelStamp::new(self.epoch, self.generation)
    }

    fn current(&self, epoch: u64) -> bool {
        !self.rejected && self.epoch == epoch
    }

    /// Check the selection before touching any surface, including its retry
    /// notice. Each library/settings submission has a distinct banner token,
    /// even for two consecutive clicks on the same saved record.
    pub(super) fn accepts(
        &self,
        event: &Event,
        audio: Option<&CommandToken>,
        setting: Option<&CommandToken>,
        mode: Option<&TrayPendingMode>,
    ) -> bool {
        match event {
            Event::Opening { epoch, entry }
            | Event::Opened { epoch, entry, .. }
            | Event::OpenFailed { epoch, entry, .. } => {
                self.current(*epoch) && self.devices.active == Some(entry.id)
            }
            Event::ViewChanged { epoch, .. } | Event::ProfileTransferFinished { epoch, .. } => {
                self.current(*epoch)
            }
            Event::ModeFinished { epoch, token, .. } => {
                *epoch == token.epoch() && self.accepts_command(token)
            }
            Event::FactoryPresetFinished { token, .. } => self.accepts_command(token),
            Event::TrayModeFinished { token, pending, .. } => {
                self.accepts_command(token) && mode == Some(pending.as_ref())
            }
            Event::AudioFinished { token, report, .. } => {
                audio == Some(token)
                    && self.accepts_command(token)
                    && report.generation == self.generation
            }
            Event::SettingsFinished { token, report } => {
                setting == Some(token)
                    && self.accepts_command(token)
                    && report.generation == self.generation
            }
            Event::ReadoutFinished { epoch, report } => {
                self.current(*epoch) && report.generation == self.generation
            }
            // Diagnostics, catalog and shell events carry their own request identities.
            Event::DiagnosticsProbe { .. }
            | Event::DiagnosticsRun { .. }
            | Event::DiagnosticsSaved { .. }
            | Event::DiscoveryFinished { .. }
            | Event::Paired { .. }
            | Event::RecordRemoved { .. }
            | Event::ForgottenForCatalog
            | Event::Cancelled
            | Event::TrayStatus(_) => true,
        }
    }

    fn accepts_command(&self, token: &CommandToken) -> bool {
        self.current(token.epoch()) && self.generation == token.generation()
    }

    /// A typed result may arrive first or after a later snapshot. Its own
    /// pending operation still settles, but older snapshots cannot roll back
    /// the confirmed device state.
    pub(super) fn observe_completion(&mut self, snapshot_revision: u64) {
        self.snapshot_revision = self.snapshot_revision.max(snapshot_revision);
    }

    pub(super) fn accept_snapshot(&mut self, view: &SessionView) -> bool {
        if self.rejected
            || (view.generation, view.revision) < (self.generation, self.snapshot_revision)
        {
            return false;
        }
        self.generation = view.generation;
        self.snapshot_revision = view.revision;
        true
    }
}
