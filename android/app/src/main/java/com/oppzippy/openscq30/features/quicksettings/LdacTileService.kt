package com.oppzippy.openscq30.features.quicksettings

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import android.widget.Toast
import com.oppzippy.openscq30.R
import com.oppzippy.openscq30.features.modular.ModularDeviceService
import com.oppzippy.openscq30.features.modular.ModularLdacTileState
import com.oppzippy.openscq30.features.modular.ModularPilotActionHandler
import com.oppzippy.openscq30.features.modular.ModularPilotSurfacePresenter
import com.oppzippy.openscq30.features.modular.ModularPilotTile
import com.oppzippy.openscq30.features.modular.summaryRes
import com.oppzippy.openscq30.features.phonelink.BluetoothAccess
import com.oppzippy.openscq30.features.phonelink.PhoneLinkGateReading
import com.oppzippy.openscq30.features.soundcoredevice.service.DeviceService
import com.oppzippy.openscq30.features.soundcoredevice.service.LdacTileState
import com.oppzippy.openscq30.lib.bindings.ModularWriteResult
import com.oppzippy.openscq30.lib.wrapper.blockedReason
import com.oppzippy.openscq30.lib.wrapper.isAvailable
import com.oppzippy.openscq30.lib.wrapper.toValue
import com.oppzippy.openscq30.ui.sound.availabilityReasonText
import dagger.hilt.android.AndroidEntryPoint
import javax.inject.Inject
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Reads the live phone-link gate within the same action budget the broadcast actions use.
 *
 * A gate read that does not finish in time cannot admit a write, so it counts as blocked.
 */
internal suspend fun phoneLinkGateBlockedWithinBudget(
    budgetMillis: Long = ModularPilotActionHandler.ACTION_BUDGET_MILLIS,
    read: suspend () -> Boolean,
): Boolean = withTimeoutOrNull(budgetMillis) { read() } ?: true

/**
 * Reads the live phone-link gate within the same action budget, returning null when the read does
 * not finish in time. The caller still admits no write, but can tell a timed-out read apart from a
 * gate that observed a reason to refuse.
 */
internal suspend fun phoneLinkGateReadingWithinBudget(
    budgetMillis: Long = ModularPilotActionHandler.ACTION_BUDGET_MILLIS,
    read: suspend () -> PhoneLinkGateReading,
): PhoneLinkGateReading? = withTimeoutOrNull(budgetMillis) { read() }

/**
 * The toast wording for a tile click refused before any frame was sent, or null when the gate admits
 * the click.
 *
 * A returned link that still waits for a fresh confirmed state is reported as syncing; a confirmed
 * loss (the gate observed the link not linked, or Bluetooth is off) is reported as not linked. A gate
 * read that exceeded the action budget and an access that cannot observe the link (permission denied,
 * unsupported or an unknown radio) do not establish a cause, so they keep the neutral refusal wording.
 */
internal fun phoneLinkRefusalTextRes(reading: PhoneLinkGateReading?): Int? = when {
    reading == null -> R.string.modular_pilot_operation_error

    !reading.freshness.blocked -> null

    reading.freshness.needsFreshSync -> R.string.modular_phone_link_syncing

    reading.access == BluetoothAccess.Ready || reading.access == BluetoothAccess.Off ->
        R.string.modular_phone_link_not_linked

    else -> R.string.modular_pilot_operation_error
}

/**
 * A Quick Settings tile that turns LDAC on and off on the connected device without opening the app. It is unavailable
 * while no device is connected or the device has no LDAC. With one earbud it shows the current value and the reason it
 * cannot be switched.
 *
 * The tile consumes the same shared state flow as the pilot screen, notification and widget: the modular pilot's
 * snapshot while a modular session is open, the legacy device service otherwise. While the modular session is the
 * source, a click submits the typed setting write through [ModularDeviceService]; the tile never opens a session or
 * holds its own native subscription.
 */
@AndroidEntryPoint
class LdacTileService : TileService() {
    companion object {
        /** Asks the system to refresh the tile, for example when the device's LDAC setting changes. */
        fun requestUpdate(context: Context) {
            requestListeningState(context, ComponentName(context, LdacTileService::class.java))
        }
    }

    @Inject
    lateinit var modularService: ModularDeviceService

    /** The shared surface gate: a click asks the same live phone-link gate as the screen and surfaces. */
    @Inject
    lateinit var presenter: ModularPilotSurfacePresenter

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var listening: Job? = null

    override fun onStartListening() {
        super.onStartListening()
        listening?.cancel()
        listening = scope.launch {
            combine(
                DeviceService.ldacState,
                ModularPilotTile.state,
                DeviceService.systemSurfaceOwnership,
            ) { legacy, modular, ownership -> Triple(legacy, modular, ownership.held) }
                .collect { (legacy, modular, legacyRunning) -> update(modular, legacy, legacyRunning) }
        }
    }

    override fun onStopListening() {
        listening?.cancel()
        listening = null
        super.onStopListening()
    }

    override fun onDestroy() {
        // calls onStopListening when the tile is still listening
        super.onDestroy()
        scope.cancel()
    }

    override fun onClick() {
        super.onClick()
        // The legacy service owns the device tile while it runs; the presenter suppresses the modular
        // surfaces then, so one rule decides who may act.
        val modular = if (DeviceService.systemSurfaceOwnership.value.held) null else ModularPilotTile.state.value
        if (modular != null) {
            if (!modular.writable) return
            val sessionToken = modular.sessionToken
            if (sessionToken == null) {
                // No session owns this tile value: a typed refusal, not a write to whatever is open now.
                Toast.makeText(applicationContext, R.string.modular_pilot_tile_rejected, Toast.LENGTH_SHORT).show()
                return
            }
            val revision = modular.viewRevision
            scope.launch {
                // The published tile state can lag the monitor: ask the same live phone-link gate as the
                // screen and the system surfaces before writing, and again before calling the result applied.
                val gate = phoneLinkGateReadingWithinBudget { presenter.controlGateReading() }
                val refusal = phoneLinkRefusalTextRes(gate)
                if (refusal != null) {
                    // The published tile can still show writable=true while the monitor already published
                    // the link loss, so this click sends nothing: refuse it and still tell the user instead
                    // of silently consuming the click. No frame was sent, so the wording names only the
                    // cause the gate observed, never a device rejection.
                    Toast.makeText(applicationContext, refusal, Toast.LENGTH_SHORT).show()
                    return@launch
                }
                val outcome = try {
                    // The write is bound to the displayed snapshot's revision as well as its session, like the
                    // standard screen: a tile value of an older revision is refused before any frame.
                    modularService.writeSetting(
                        settingId = "ldac",
                        value = (!modular.enabled).toValue(),
                        expectedRevision = revision,
                        expectedSession = sessionToken,
                    )
                } catch (_: Exception) {
                    null
                }
                val accepted = outcome is ModularWriteResult.Applied ||
                    outcome is ModularWriteResult.AlreadyInState ||
                    outcome is ModularWriteResult.Accepted
                if (!accepted || phoneLinkGateBlockedWithinBudget { presenter.isControlBlocked() }) {
                    Toast.makeText(applicationContext, R.string.modular_pilot_tile_rejected, Toast.LENGTH_SHORT).show()
                }
            }
            return
        }
        val state = DeviceService.ldacState.value ?: return
        if (!state.availability.isAvailable()) return
        sendBroadcast(
            Intent(DeviceService.ACTION_SET_SETTING_VALUE)
                .setPackage(packageName)
                .putExtra(DeviceService.INTENT_EXTRA_SETTING_ID, "ldac")
                .putExtra(DeviceService.INTENT_EXTRA_SETTING_VALUE, (!state.enabled).toValue()),
        )
    }

    private fun update(modular: ModularLdacTileState?, state: LdacTileState?, legacyRunning: Boolean) {
        val tile = qsTile ?: return
        tile.label = getString(R.string.sound_ldac_tile)
        val modularState = modular.takeUnless { legacyRunning }
        val enabled = modularState?.enabled ?: state?.enabled
        tile.state = when (enabled) {
            null -> Tile.STATE_UNAVAILABLE
            true -> Tile.STATE_ACTIVE
            false -> Tile.STATE_INACTIVE
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            tile.subtitle = when {
                modularState != null && modularState.reason != null ->
                    getString(modularState.reason.summaryRes())

                modularState != null && !modularState.writable ->
                    getString(R.string.modular_pilot_tile_unavailable)

                modularState != null -> null

                state == null -> getString(R.string.sound_ldac_tile_unavailable)

                else -> state.availability.blockedReason()?.let { getString(availabilityReasonText(it)) }
            }
        }
        tile.updateTile()
    }
}
