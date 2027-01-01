package io.github.sckrat.openscl4.features.modular

import io.github.sckrat.openscl4.R
import io.github.sckrat.openscl4.lib.bindings.ModularAvailability
import io.github.sckrat.openscl4.lib.bindings.ModularAvailabilityReason
import io.github.sckrat.openscl4.lib.bindings.ModularBattery
import io.github.sckrat.openscl4.lib.bindings.ModularCommandFailure
import io.github.sckrat.openscl4.lib.bindings.ModularConnection
import io.github.sckrat.openscl4.lib.bindings.ModularEqualizer
import io.github.sckrat.openscl4.lib.bindings.ModularIoStage
import io.github.sckrat.openscl4.lib.bindings.ModularModeCycle
import io.github.sckrat.openscl4.lib.bindings.ModularPeer
import io.github.sckrat.openscl4.lib.bindings.ModularPeerAction
import io.github.sckrat.openscl4.lib.bindings.ModularPresetStopReason
import io.github.sckrat.openscl4.lib.bindings.ModularProfileStoreFailure
import io.github.sckrat.openscl4.lib.bindings.ModularReadOnlyReason
import io.github.sckrat.openscl4.lib.bindings.ModularRejection
import io.github.sckrat.openscl4.lib.bindings.ModularServiceException
import io.github.sckrat.openscl4.lib.bindings.ModularSessionFailure
import io.github.sckrat.openscl4.lib.bindings.ModularSessionView
import io.github.sckrat.openscl4.lib.bindings.ModularSnapshot
import io.github.sckrat.openscl4.lib.bindings.ModularSoundMode
import io.github.sckrat.openscl4.lib.bindings.ModularSoundModeSetting
import io.github.sckrat.openscl4.lib.bindings.ModularToggleSetting
import io.github.sckrat.openscl4.lib.bindings.ModularTransportFailure
import io.github.sckrat.openscl4.lib.bindings.ModularWriteResult
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Mapping tests: every typed bridge value renders through the session vocabulary. */
class SessionMappingTest {
    @Test
    fun readyViewMapsBatteryFirmwareAndMode() {
        val view = ModularSessionView(
            sessionToken = 2uL,
            revision = 7uL,
            generation = 2uL,
            connection = ModularConnection.Ready(snapshot()),
        ).toSessionView()

        assertEquals(7L, view.revision)
        assertEquals(2L, view.generation)
        val ready = view.connection as SessionConnection.Ready
        assertEquals("A3954", ready.snapshot.model)
        assertEquals("04.29", ready.snapshot.firmware)
        assertEquals(96, ready.snapshot.battery.left)
        assertEquals(98, ready.snapshot.battery.right)
        assertEquals(100, ready.snapshot.battery.case)
        assertNull(ready.snapshot.battery.device)
        assertEquals(SessionMode.NOISE_CANCELING, ready.snapshot.mode)
        assertEquals(11, ready.snapshot.modePosition)
    }

    @Test
    fun transportFailureMapsEveryStageAndClassification() {
        val failure = ModularSessionFailure.Transport(
            stage = ModularIoStage.RECEIVE,
            failure = ModularTransportFailure.DISCONNECTED,
        ).toSessionFailure()

        assertEquals(
            SessionFailure.Transport(
                stage = SessionIoStage.RECEIVE,
                failure = SessionTransportFailure.DISCONNECTED,
            ),
            failure,
        )
    }

    @Test
    fun failedConnectionRetainsLastConfirmedSnapshot() {
        val view = ModularSessionView(
            sessionToken = 1uL,
            revision = 3uL,
            generation = 1uL,
            connection = ModularConnection.Failed(
                failure = ModularSessionFailure.Transport(
                    stage = ModularIoStage.RECEIVE,
                    failure = ModularTransportFailure.DISCONNECTED,
                ),
                lastConfirmed = snapshot(),
            ),
        ).toSessionView()

        val failed = view.connection as SessionConnection.Failed
        assertEquals(
            SessionFailure.Transport(
                stage = SessionIoStage.RECEIVE,
                failure = SessionTransportFailure.DISCONNECTED,
            ),
            failed.failure,
        )
        assertEquals(SessionMode.NOISE_CANCELING, failed.lastConfirmed?.mode)
    }

    @Test
    fun readOnlyConnectionKeepsTheMaskedModel() {
        val view = ModularSessionView(
            sessionToken = 1uL,
            revision = 1uL,
            generation = 1uL,
            connection = ModularConnection.ReadOnly(
                reason = ModularReadOnlyReason.INCOMPATIBLE_STATE,
                model = "A3954",
                lastConfirmed = null,
            ),
        ).toSessionView()

        val readOnly = view.connection as SessionConnection.ReadOnly
        assertEquals(SessionReadOnlyReason.INCOMPATIBLE_STATE, readOnly.reason)
        assertEquals("A3954", readOnly.model)
        assertNull(readOnly.lastConfirmed)
    }

    @Test
    fun writeCycleMapsAppliedAndTypedFailures() {
        val cycle = ModularModeCycle(
            changed = ModularWriteResult.Applied(snapshot(mode = ModularSoundMode.NORMAL, position = 6)),
            restored = ModularWriteResult.Failed(
                failure = ModularCommandFailure.Disconnected,
            ),
        ).toSessionCycle()

        val changed = cycle.changed as SessionWriteOutcome.Applied
        assertEquals(SessionMode.NORMAL, changed.snapshot.mode)
        val restored = cycle.restored as SessionWriteOutcome.Failed
        assertEquals(SessionCommandFailure.Disconnected, restored.failure)
    }

    @Test
    fun rejectionAndServiceErrorsKeepTheirTypedVariant() {
        assertEquals(
            SessionWriteOutcome.Rejected(SessionRejection.NOT_READY),
            ModularWriteResult.Rejected(ModularRejection.NOT_READY).toSessionWriteOutcome(),
        )
        assertEquals(
            SessionOperationError.ALREADY_OPEN,
            ModularServiceException.AlreadyOpen().toSessionOperationError(),
        )
        assertEquals(
            SessionOperationError.SOUND_MODE_UNSUPPORTED,
            ModularServiceException.SoundModeUnsupported().toSessionOperationError(),
        )
        assertEquals(
            SessionOperationError.PROFILE_STORE_REVISION_EXHAUSTED,
            ModularServiceException.ProfileStoreRevisionExhausted().toSessionOperationError(),
        )
        val openState = DemoSessionUiState(
            view = SessionView(0, 0, SessionConnection.Ready(snapshot().toSessionSnapshot())),
        )
        assertTrue(openState.canChangeMode)
        assertFalse(openState.isClosed)
        assertTrue(DemoSessionUiState().isClosed)
        assertFalse(DemoSessionUiState().canChangeMode)
    }

    @Test
    fun readyViewMapsAvailabilityEqualizerAndLdac() {
        val view = ModularSessionView(
            sessionToken = 1uL,
            revision = 9uL,
            generation = 1uL,
            connection = ModularConnection.Ready(snapshot(ldac = true)),
        ).toSessionView()

        val ready = view.connection as SessionConnection.Ready
        assertEquals(SessionAvailability.Available, ready.snapshot.modeAvailability)
        assertEquals(
            listOf(
                SessionModeOption(SessionMode.NORMAL, 6),
                SessionModeOption(SessionMode.NOISE_CANCELING, 11),
            ),
            ready.snapshot.modeOptions,
        )
        val equalizer = requireNotNull(ready.snapshot.equalizer)
        assertEquals(10, equalizer.gainsTenths.size)
        assertEquals(-120, equalizer.minGainTenths)
        assertEquals(134, equalizer.maxGainTenths)
        assertEquals(SessionAvailability.Available, equalizer.availability)
        assertEquals(true, requireNotNull(ready.snapshot.ldac).enabled)
    }

    @Test
    fun readOnlyAndUnavailableAvailabilityKeepTheirReason() {
        val equalizer = ModularEqualizer(
            presetId = 0xfefe.toUShort(),
            gainsTenths = List(10) { 0 },
            minGainTenths = -120,
            maxGainTenths = 134,
            availability = ModularAvailability.ReadOnly(ModularAvailabilityReason.WRITE_NOT_ADMITTED),
        )
        val view = ModularSessionView(
            sessionToken = 1uL,
            revision = 10uL,
            generation = 1uL,
            connection = ModularConnection.Ready(snapshot(equalizer = equalizer)),
        ).toSessionView()

        val ready = view.connection as SessionConnection.Ready
        assertEquals(
            SessionAvailability.ReadOnly(SessionAvailabilityReason.WRITE_NOT_ADMITTED),
            ready.snapshot.equalizer?.availability,
        )
    }

    @Test
    fun sourcesKeepTheirOpaqueTokenConnectedFlagAndCurrentMarker() {
        val ready = ModularSessionView(
            sessionToken = 1uL,
            revision = 11uL,
            generation = 1uL,
            connection = ModularConnection.Ready(
                snapshot(
                    peers = listOf(
                        ModularPeer(7uL, true, true, "My Phone"),
                        ModularPeer(9uL, false, false, null),
                    ),
                ),
            ),
        ).toSessionView().connection as SessionConnection.Ready

        assertEquals(
            listOf(
                SessionPeer(
                    id = 7L,
                    connected = true,
                    controlsThisDevice = true,
                    sourceName = "My Phone",
                ),
                SessionPeer(
                    id = 9L,
                    connected = false,
                    controlsThisDevice = false,
                    sourceName = null,
                ),
            ),
            ready.snapshot.peers,
        )

        val unresolved = ModularSessionView(
            sessionToken = 1uL,
            revision = 14uL,
            generation = 1uL,
            connection = ModularConnection.Ready(
                snapshot(peers = listOf(ModularPeer(10uL, true, null, "Phone"))),
            ),
        ).toSessionView().connection as SessionConnection.Ready
        assertEquals(
            listOf(SessionPeer(id = 10L, connected = true, controlsThisDevice = null, sourceName = "Phone")),
            unresolved.snapshot.peers,
        )

        val withoutList = ModularSessionView(
            sessionToken = 1uL,
            revision = 12uL,
            generation = 1uL,
            connection = ModularConnection.Ready(snapshot(peers = null)),
        ).toSessionView().connection as SessionConnection.Ready
        assertNull("an unavailable source list stays distinct from an empty list", withoutList.snapshot.peers)

        val emptyList = ModularSessionView(
            sessionToken = 1uL,
            revision = 13uL,
            generation = 1uL,
            connection = ModularConnection.Ready(snapshot(peers = emptyList())),
        ).toSessionView().connection as SessionConnection.Ready
        assertEquals(listOf<SessionPeer>(), emptyList.snapshot.peers)
    }

    @Test
    fun sourceReadRecoverySurvivesMappingAndClearsWithTheNewRevision() {
        val initial = ModularSessionView(
            sessionToken = 1uL,
            revision = 1uL,
            generation = 1uL,
            connection = ModularConnection.Ready(snapshot(peers = null)),
        )
        val blocked = initial.copy(revision = 2uL, peerReadRequiresReconnect = true)
        val recovered = initial.copy(revision = 3uL, generation = 2uL)

        assertFalse(initial.toSessionView().peerReadRequiresReconnect)
        assertTrue(blocked.toSessionView().peerReadRequiresReconnect)
        assertFalse(recovered.toSessionView().peerReadRequiresReconnect)
    }

    @Test
    fun peerToStringRedactsTheDisplayLabel() {
        val peer = SessionPeer(
            id = 1L,
            connected = true,
            controlsThisDevice = null,
            sourceName = "Pixel 8 Pro",
        )

        val rendered = peer.toString()

        assertFalse("the display label stays out of Kotlin toString", rendered.contains("Pixel"))
        assertTrue(rendered.contains("SessionPeer"))
    }

    @Test
    fun sourceActionsMapToTheBoundaryVocabulary() {
        assertEquals(ModularPeerAction.FORGET, SessionPeerAction.FORGET.toBinding())
        assertEquals(ModularPeerAction.CONNECT, SessionPeerAction.CONNECT.toBinding())
        assertEquals(ModularPeerAction.DISCONNECT, SessionPeerAction.DISCONNECT.toBinding())
    }

    @Test
    fun peerListFailuresKeepTheirOwnTypes() {
        assertEquals(
            SessionCommandFailure.PeerListChanged,
            ModularCommandFailure.PeerListChanged.toSessionCommandFailure(),
        )
        assertEquals(
            SessionCommandFailure.PeerListMismatch,
            ModularCommandFailure.PeerListMismatch.toSessionCommandFailure(),
        )
        assertEquals(
            SessionCommandFailure.PeerListUnavailable,
            ModularCommandFailure.PeerListUnavailable.toSessionCommandFailure(),
        )
    }

    @Test
    fun aRejectedCommandFailureKeepsItsTypedReason() {
        val failure = ModularCommandFailure.Rejected(ModularRejection.INVALID_VALUE).toSessionCommandFailure()
        assertEquals(
            SessionCommandFailure.Rejected(SessionRejection.INVALID_VALUE),
            failure,
        )
    }

    @Test
    fun writeSettingPreservesInterruptedConfirmationEvenWithTheSameUnconfirmedMessage() {
        val interrupted = ModularCommandFailure.ConfirmationInterrupted(ModularSessionFailure.Closed)
            .toSessionCommandFailure()
        val unconfirmed = ModularCommandFailure.Unconfirmed.toSessionCommandFailure()

        assertEquals(SessionCommandFailure.ConfirmationInterrupted(SessionFailure.Closed), interrupted)
        assertEquals(SessionCommandFailure.Unconfirmed, unconfirmed)
        assertEquals(R.string.session_write_unconfirmed, interrupted.summaryRes())
        assertEquals(R.string.session_write_unconfirmed, unconfirmed.summaryRes())
    }

    @Test
    fun acknowledgementAmbiguityIsADistinctTypedFailureWithItsOwnMessage() {
        val failure = ModularCommandFailure.AcknowledgementAmbiguous.toSessionCommandFailure()
        assertEquals(SessionCommandFailure.AcknowledgementAmbiguous, failure)
        assertEquals(
            R.string.session_write_acknowledgement_ambiguous,
            failure.summaryRes(),
        )
        assertNotEquals(
            "an ambiguity refusal is not the generic unconfirmed-write message",
            R.string.session_write_unconfirmed,
            failure.summaryRes(),
        )
    }

    @Test
    fun anEqualizerReadBackMismatchIsNotAStoppedPreset() {
        val failure = ModularCommandFailure.EqualizerMismatch.toSessionCommandFailure()
        assertEquals(SessionCommandFailure.EqualizerMismatch, failure)
        assertEquals(
            R.string.modular_equalizer_read_back_mismatch,
            failure.summaryRes(),
        )
        assertNotEquals(
            R.string.session_write_unconfirmed,
            failure.summaryRes(),
        )
    }

    @Test
    fun aStoppedPresetAndAProfileStoreFailureKeepTheirTypedCause() {
        val confirmed = snapshot().copy(profileStoreFailure = ModularProfileStoreFailure.UNREADABLE)
        val view = confirmed.toSessionSnapshot()
        assertEquals(SessionProfileStoreFailure.UNREADABLE, view.profileStoreFailure)

        val stopped = ModularCommandFailure.PresetStopped(
            confirmed = snapshot(),
            reason = ModularPresetStopReason.ReadBackMismatch,
        ).toSessionCommandFailure()
        val current = stopped as SessionCommandFailure.PresetStopped
        assertEquals(SessionPresetStopReason.ReadBackMismatch, current.reason)
        assertEquals("A3954", current.confirmed.model)

        val interrupted = ModularCommandFailure.PresetStopped(
            confirmed = snapshot(),
            reason = ModularPresetStopReason.ConfirmationInterrupted(
                mayHaveWritten = true,
                failure = ModularSessionFailure.Closed,
            ),
        ).toSessionCommandFailure() as SessionCommandFailure.PresetStopped
        assertEquals(
            SessionPresetStopReason.ConfirmationInterrupted(
                mayHaveWritten = true,
                failure = SessionFailure.Closed,
            ),
            interrupted.reason,
        )
        assertEquals(
            SessionProfileStoreFailure.INVALID_DATA,
            ModularProfileStoreFailure.INVALID_DATA.toSessionProfileStoreFailure(),
        )
    }

    private fun snapshot(
        mode: ModularSoundMode = ModularSoundMode.NOISE_CANCELING,
        position: Int = 11,
        ldac: Boolean = false,
        equalizer: ModularEqualizer? = defaultEqualizer(),
        peers: List<ModularPeer>? = null,
    ) = ModularSnapshot(
        model = "A3954",
        firmware = "04.29",
        battery = ModularBattery(device = null, left = 96, right = 98, case = 100),
        charging = false,
        mode = mode,
        modePosition = position,
        modeAvailability = ModularAvailability.Available,
        modeOptions = listOf(
            ModularSoundModeSetting(ModularSoundMode.NORMAL, 6),
            ModularSoundModeSetting(ModularSoundMode.NOISE_CANCELING, 11),
        ),
        equalizer = equalizer,
        ldac = ModularToggleSetting(enabled = ldac, availability = ModularAvailability.Available),
        peers = peers,
        catalog = emptyList(),
        profileStoreFailure = null,
    )

    private fun defaultEqualizer(): ModularEqualizer = ModularEqualizer(
        presetId = 0xfefe.toUShort(),
        gainsTenths = List(10) { 0 },
        minGainTenths = -120,
        maxGainTenths = 134,
        availability = ModularAvailability.Available,
    )
}
