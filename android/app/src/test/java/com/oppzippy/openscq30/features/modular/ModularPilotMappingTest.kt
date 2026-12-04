package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.lib.bindings.ModularBattery
import com.oppzippy.openscq30.lib.bindings.ModularCommandFailure
import com.oppzippy.openscq30.lib.bindings.ModularConnection
import com.oppzippy.openscq30.lib.bindings.ModularIoStage
import com.oppzippy.openscq30.lib.bindings.ModularModeCycle
import com.oppzippy.openscq30.lib.bindings.ModularReadOnlyReason
import com.oppzippy.openscq30.lib.bindings.ModularRejection
import com.oppzippy.openscq30.lib.bindings.ModularServiceException
import com.oppzippy.openscq30.lib.bindings.ModularSessionFailure
import com.oppzippy.openscq30.lib.bindings.ModularSessionView
import com.oppzippy.openscq30.lib.bindings.ModularSnapshot
import com.oppzippy.openscq30.lib.bindings.ModularSoundMode
import com.oppzippy.openscq30.lib.bindings.ModularTransportFailure
import com.oppzippy.openscq30.lib.bindings.ModularWriteResult
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Mapping tests: every typed bridge value renders through the pilot vocabulary. */
class ModularPilotMappingTest {
    @Test
    fun readyViewMapsBatteryFirmwareAndMode() {
        val view = ModularSessionView(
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
        val openState = ModularPilotUiState(
            view = ModularPilotView(0, 0, ModularPilotConnection.Ready(snapshot().toPilotSnapshot())),
        )
        assertTrue(openState.canChangeMode)
        assertFalse(openState.isClosed)
        assertTrue(ModularPilotUiState().isClosed)
        assertFalse(ModularPilotUiState().canChangeMode)
    }

    private fun snapshot(mode: ModularSoundMode = ModularSoundMode.NOISE_CANCELING, position: Int = 11) =
        ModularSnapshot(
            model = "A3954",
            firmware = "04.29",
            battery = ModularBattery(device = null, left = 96, right = 98, case = 100),
            charging = false,
            mode = mode,
            modePosition = position,
        )
}
