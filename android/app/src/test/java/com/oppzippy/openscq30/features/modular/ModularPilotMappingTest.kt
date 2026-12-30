package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.R
import com.oppzippy.openscq30.lib.bindings.ModularAvailability
import com.oppzippy.openscq30.lib.bindings.ModularAvailabilityReason
import com.oppzippy.openscq30.lib.bindings.ModularBattery
import com.oppzippy.openscq30.lib.bindings.ModularCommandFailure
import com.oppzippy.openscq30.lib.bindings.ModularConnection
import com.oppzippy.openscq30.lib.bindings.ModularEqualizer
import com.oppzippy.openscq30.lib.bindings.ModularIoStage
import com.oppzippy.openscq30.lib.bindings.ModularModeCycle
import com.oppzippy.openscq30.lib.bindings.ModularPeer
import com.oppzippy.openscq30.lib.bindings.ModularPeerAction
import com.oppzippy.openscq30.lib.bindings.ModularPresetStopReason
import com.oppzippy.openscq30.lib.bindings.ModularProfileStoreFailure
import com.oppzippy.openscq30.lib.bindings.ModularReadOnlyReason
import com.oppzippy.openscq30.lib.bindings.ModularRejection
import com.oppzippy.openscq30.lib.bindings.ModularServiceException
import com.oppzippy.openscq30.lib.bindings.ModularSessionFailure
import com.oppzippy.openscq30.lib.bindings.ModularSessionView
import com.oppzippy.openscq30.lib.bindings.ModularSnapshot
import com.oppzippy.openscq30.lib.bindings.ModularSoundMode
import com.oppzippy.openscq30.lib.bindings.ModularSoundModeSetting
import com.oppzippy.openscq30.lib.bindings.ModularToggleSetting
import com.oppzippy.openscq30.lib.bindings.ModularTransportFailure
import com.oppzippy.openscq30.lib.bindings.ModularWriteResult
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Mapping tests: every typed bridge value renders through the pilot vocabulary. */
class ModularPilotMappingTest {
    @Test
    fun readyViewMapsBatteryFirmwareAndMode() {
        val view = ModularSessionView(
            sessionToken = 2uL,
            revision = 7uL,
            generation = 2uL,
            connection = ModularConnection.Ready(snapshot()),
        ).toPilotView()

        assertEquals(7L, view.revision)
        assertEquals(2L, view.generation)
        val ready = view.connection as ModularPilotConnection.Ready
        assertEquals("A3954", ready.snapshot.model)
        assertEquals("04.29", ready.snapshot.firmware)
        assertEquals(96, ready.snapshot.battery.left)
        assertEquals(98, ready.snapshot.battery.right)
        assertEquals(100, ready.snapshot.battery.case)
        assertNull(ready.snapshot.battery.device)
        assertEquals(ModularPilotMode.NOISE_CANCELING, ready.snapshot.mode)
        assertEquals(11, ready.snapshot.modePosition)
    }

    @Test
    fun transportFailureMapsEveryStageAndClassification() {
        val failure = ModularSessionFailure.Transport(
            stage = ModularIoStage.RECEIVE,
            failure = ModularTransportFailure.DISCONNECTED,
        ).toPilotFailure()

        assertEquals(
            ModularPilotFailure.Transport(
                stage = ModularPilotIoStage.RECEIVE,
                failure = ModularPilotTransportFailure.DISCONNECTED,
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
        ).toPilotView()

        val failed = view.connection as ModularPilotConnection.Failed
        assertEquals(
            ModularPilotFailure.Transport(
                stage = ModularPilotIoStage.RECEIVE,
                failure = ModularPilotTransportFailure.DISCONNECTED,
            ),
            failed.failure,
        )
        assertEquals(ModularPilotMode.NOISE_CANCELING, failed.lastConfirmed?.mode)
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
        ).toPilotView()

        val readOnly = view.connection as ModularPilotConnection.ReadOnly
        assertEquals(ModularPilotReadOnlyReason.INCOMPATIBLE_STATE, readOnly.reason)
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
        ).toPilotCycle()

        val changed = cycle.changed as ModularPilotWriteOutcome.Applied
        assertEquals(ModularPilotMode.NORMAL, changed.snapshot.mode)
        val restored = cycle.restored as ModularPilotWriteOutcome.Failed
        assertEquals(ModularPilotCommandFailure.Disconnected, restored.failure)
    }

    @Test
    fun rejectionAndServiceErrorsKeepTheirTypedVariant() {
        assertEquals(
            ModularPilotWriteOutcome.Rejected(ModularPilotRejection.NOT_READY),
            ModularWriteResult.Rejected(ModularRejection.NOT_READY).toPilotWriteOutcome(),
        )
        assertEquals(
            ModularPilotOperationError.ALREADY_OPEN,
            ModularServiceException.AlreadyOpen().toPilotOperationError(),
        )
        assertEquals(
            ModularPilotOperationError.SOUND_MODE_UNSUPPORTED,
            ModularServiceException.SoundModeUnsupported().toPilotOperationError(),
        )
        assertEquals(
            ModularPilotOperationError.PROFILE_STORE_REVISION_EXHAUSTED,
            ModularServiceException.ProfileStoreRevisionExhausted().toPilotOperationError(),
        )
        val openState = ModularPilotUiState(
            view = ModularPilotView(0, 0, ModularPilotConnection.Ready(snapshot().toPilotSnapshot())),
        )
        assertTrue(openState.canChangeMode)
        assertFalse(openState.isClosed)
        assertTrue(ModularPilotUiState().isClosed)
        assertFalse(ModularPilotUiState().canChangeMode)
    }

    @Test
    fun readyViewMapsAvailabilityEqualizerAndLdac() {
        val view = ModularSessionView(
            sessionToken = 1uL,
            revision = 9uL,
            generation = 1uL,
            connection = ModularConnection.Ready(snapshot(ldac = true)),
        ).toPilotView()

        val ready = view.connection as ModularPilotConnection.Ready
        assertEquals(ModularPilotAvailability.Available, ready.snapshot.modeAvailability)
        assertEquals(
            listOf(
                ModularPilotModeOption(ModularPilotMode.NORMAL, 6),
                ModularPilotModeOption(ModularPilotMode.NOISE_CANCELING, 11),
            ),
            ready.snapshot.modeOptions,
        )
        val equalizer = requireNotNull(ready.snapshot.equalizer)
        assertEquals(10, equalizer.gainsTenths.size)
        assertEquals(-120, equalizer.minGainTenths)
        assertEquals(134, equalizer.maxGainTenths)
        assertEquals(ModularPilotAvailability.Available, equalizer.availability)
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
        ).toPilotView()

        val ready = view.connection as ModularPilotConnection.Ready
        assertEquals(
            ModularPilotAvailability.ReadOnly(ModularPilotAvailabilityReason.WRITE_NOT_ADMITTED),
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
        ).toPilotView().connection as ModularPilotConnection.Ready

        assertEquals(
            listOf(
                ModularPilotPeer(
                    id = 7L,
                    connected = true,
                    controlsThisDevice = true,
                    sourceName = "My Phone",
                ),
                ModularPilotPeer(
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
        ).toPilotView().connection as ModularPilotConnection.Ready
        assertEquals(
            listOf(ModularPilotPeer(id = 10L, connected = true, controlsThisDevice = null, sourceName = "Phone")),
            unresolved.snapshot.peers,
        )

        val withoutList = ModularSessionView(
            sessionToken = 1uL,
            revision = 12uL,
            generation = 1uL,
            connection = ModularConnection.Ready(snapshot(peers = null)),
        ).toPilotView().connection as ModularPilotConnection.Ready
        assertNull("an unavailable source list stays distinct from an empty list", withoutList.snapshot.peers)

        val emptyList = ModularSessionView(
            sessionToken = 1uL,
            revision = 13uL,
            generation = 1uL,
            connection = ModularConnection.Ready(snapshot(peers = emptyList())),
        ).toPilotView().connection as ModularPilotConnection.Ready
        assertEquals(listOf<ModularPilotPeer>(), emptyList.snapshot.peers)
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

        assertFalse(initial.toPilotView().peerReadRequiresReconnect)
        assertTrue(blocked.toPilotView().peerReadRequiresReconnect)
        assertFalse(recovered.toPilotView().peerReadRequiresReconnect)
    }

    @Test
    fun peerToStringRedactsTheDisplayLabel() {
        val peer = ModularPilotPeer(
            id = 1L,
            connected = true,
            controlsThisDevice = null,
            sourceName = "Pixel 8 Pro",
        )

        val rendered = peer.toString()

        assertFalse("the display label stays out of Kotlin toString", rendered.contains("Pixel"))
        assertTrue(rendered.contains("ModularPilotPeer"))
    }

    @Test
    fun sourceActionsMapToTheBoundaryVocabulary() {
        assertEquals(ModularPeerAction.FORGET, ModularPilotPeerAction.FORGET.toBinding())
        assertEquals(ModularPeerAction.CONNECT, ModularPilotPeerAction.CONNECT.toBinding())
        assertEquals(ModularPeerAction.DISCONNECT, ModularPilotPeerAction.DISCONNECT.toBinding())
    }

    @Test
    fun peerListFailuresKeepTheirOwnTypes() {
        assertEquals(
            ModularPilotCommandFailure.PeerListChanged,
            ModularCommandFailure.PeerListChanged.toPilotCommandFailure(),
        )
        assertEquals(
            ModularPilotCommandFailure.PeerListMismatch,
            ModularCommandFailure.PeerListMismatch.toPilotCommandFailure(),
        )
        assertEquals(
            ModularPilotCommandFailure.PeerListUnavailable,
            ModularCommandFailure.PeerListUnavailable.toPilotCommandFailure(),
        )
    }

    @Test
    fun aRejectedCommandFailureKeepsItsTypedReason() {
        val failure = ModularCommandFailure.Rejected(ModularRejection.INVALID_VALUE).toPilotCommandFailure()
        assertEquals(
            ModularPilotCommandFailure.Rejected(ModularPilotRejection.INVALID_VALUE),
            failure,
        )
    }

    @Test
    fun writeSettingPreservesInterruptedConfirmationEvenWithTheSameUnconfirmedMessage() {
        val interrupted = ModularCommandFailure.ConfirmationInterrupted(ModularSessionFailure.Closed)
            .toPilotCommandFailure()
        val unconfirmed = ModularCommandFailure.Unconfirmed.toPilotCommandFailure()

        assertEquals(ModularPilotCommandFailure.ConfirmationInterrupted(ModularPilotFailure.Closed), interrupted)
        assertEquals(ModularPilotCommandFailure.Unconfirmed, unconfirmed)
        assertEquals(R.string.modular_pilot_write_unconfirmed, interrupted.summaryRes())
        assertEquals(R.string.modular_pilot_write_unconfirmed, unconfirmed.summaryRes())
    }

    @Test
    fun acknowledgementAmbiguityIsADistinctTypedFailureWithItsOwnMessage() {
        val failure = ModularCommandFailure.AcknowledgementAmbiguous.toPilotCommandFailure()
        assertEquals(ModularPilotCommandFailure.AcknowledgementAmbiguous, failure)
        assertEquals(
            R.string.modular_pilot_write_acknowledgement_ambiguous,
            failure.summaryRes(),
        )
        assertNotEquals(
            "an ambiguity refusal is not the generic unconfirmed-write message",
            R.string.modular_pilot_write_unconfirmed,
            failure.summaryRes(),
        )
    }

    @Test
    fun anEqualizerReadBackMismatchIsNotAStoppedPreset() {
        val failure = ModularCommandFailure.EqualizerMismatch.toPilotCommandFailure()
        assertEquals(ModularPilotCommandFailure.EqualizerMismatch, failure)
        assertEquals(
            R.string.modular_equalizer_read_back_mismatch,
            failure.summaryRes(),
        )
        assertNotEquals(
            R.string.modular_pilot_write_unconfirmed,
            failure.summaryRes(),
        )
    }

    @Test
    fun aStoppedPresetAndAProfileStoreFailureKeepTheirTypedCause() {
        val confirmed = snapshot().copy(profileStoreFailure = ModularProfileStoreFailure.UNREADABLE)
        val view = confirmed.toPilotSnapshot()
        assertEquals(ModularPilotProfileStoreFailure.UNREADABLE, view.profileStoreFailure)

        val stopped = ModularCommandFailure.PresetStopped(
            confirmed = snapshot(),
            reason = ModularPresetStopReason.ReadBackMismatch,
        ).toPilotCommandFailure()
        val pilot = stopped as ModularPilotCommandFailure.PresetStopped
        assertEquals(ModularPilotPresetStopReason.ReadBackMismatch, pilot.reason)
        assertEquals("A3954", pilot.confirmed.model)

        val interrupted = ModularCommandFailure.PresetStopped(
            confirmed = snapshot(),
            reason = ModularPresetStopReason.ConfirmationInterrupted(
                mayHaveWritten = true,
                failure = ModularSessionFailure.Closed,
            ),
        ).toPilotCommandFailure() as ModularPilotCommandFailure.PresetStopped
        assertEquals(
            ModularPilotPresetStopReason.ConfirmationInterrupted(
                mayHaveWritten = true,
                failure = ModularPilotFailure.Closed,
            ),
            interrupted.reason,
        )
        assertEquals(
            ModularPilotProfileStoreFailure.INVALID_DATA,
            ModularProfileStoreFailure.INVALID_DATA.toPilotProfileStoreFailure(),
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
