package com.oppzippy.openscq30.features.migration

import com.oppzippy.openscq30.features.soundcoredevice.service.DeviceConnectionManager
import com.oppzippy.openscq30.lib.bindings.AndroidRfcommConnectionBackend
import com.oppzippy.openscq30.lib.bindings.ManualConnectionBackends
import com.oppzippy.openscq30.lib.bindings.ManualRfcommConnectionBox
import com.oppzippy.openscq30.lib.bindings.RfcommServiceSelectionStrategy
import com.oppzippy.openscq30.lib.bindings.SettingIdValuePair
import com.oppzippy.openscq30.lib.bindings.newSession
import com.oppzippy.openscq30.lib.wrapper.ConnectionDescriptor
import com.oppzippy.openscq30.lib.wrapper.ModifiableSelectCommandInner
import com.oppzippy.openscq30.lib.wrapper.PairedDevice
import com.oppzippy.openscq30.lib.wrapper.Setting
import com.oppzippy.openscq30.lib.wrapper.Value
import com.oppzippy.openscq30.lib.wrapper.toValue

/**
 * Builds the 1.x test database (never user data) through the 1.x session API.
 *
 * The update tests start from the same 1.x data: a saved demo A3954, one
 * equalizer profile and one quick preset that enables the sound mode and the
 * curve. The screen-level and Robolectric tests use it as the pre-update state.
 */
internal object LegacyProfileFixture {
    const val MODEL = "SoundcoreA3954"
    const val PRESET = "В дороге"
    const val PROFILE = "В дороге"

    /** The curve the test stores in the 1.x profile and quick preset. */
    val CURVE: List<Short> = listOf(-120, 0, 30, -30, 0, 0, 0, 0)

    private val unusedBackend = object : AndroidRfcommConnectionBackend {
        override suspend fun devices(): List<ConnectionDescriptor> = error("the demo device uses no Bluetooth backend")

        override suspend fun connect(
            macAddress: String,
            serviceSelectionStrategy: RfcommServiceSelectionStrategy,
            outputBox: ManualRfcommConnectionBox,
        ) = error("the demo device uses no Bluetooth backend")
    }

    /** The 1.x data one test database holds. */
    data class Data(val device: PairedDevice, val model: String, val preset: String, val curve: List<Short>) {
        /**
         * The curve the modular session should confirm: the model's measured
         * ten bands, with the 1.x visible bands first and the remaining bands at
         * zero, exactly as the legacy handler normalized an imported curve.
         */
        fun expectedModularGains(): List<Int> {
            val bands = curve.take(10).map { it.toInt() } + List((10 - curve.size).coerceAtLeast(0)) { 0 }
            return bands
        }
    }

    /** Creates the 1.x test database and returns the data it holds. */
    suspend fun create(source: String): Data = newSession(source).use { session ->
        val model = MODEL
        val address = session.listDemoDevices(model).first().macAddress
        session.pair(PairedDevice(address, model, true))
        ManualConnectionBackends(unusedBackend).use { backends ->
            val device = session.connectWithBackends(backends, address)
            DeviceConnectionManager(device).use { manager ->
                val handle = manager.device
                handle.setSettingValues(
                    listOf(
                        SettingIdValuePair("ambientSoundMode", "Normal".toValue()),
                        SettingIdValuePair("volumeAdjustments", CURVE.toValue()),
                    ),
                )
                val curve =
                    (handle.setting("volumeAdjustments") as Setting.EqualizerSetting).value
                handle.setSettingValues(
                    listOf(
                        SettingIdValuePair(
                            "customEqualizerProfile",
                            Value.ModifiableSelectCommand(
                                ModifiableSelectCommandInner.Add(PROFILE),
                            ),
                        ),
                    ),
                )
                val quickPresets = session.quickPresetHandler()
                quickPresets.save(handle, PRESET)
                quickPresets.toggleField(handle, PRESET, "ambientSoundMode", true)
                quickPresets.toggleField(handle, PRESET, "volumeAdjustments", true)
                Data(
                    device = PairedDevice(address, model, true),
                    model = model,
                    preset = PRESET,
                    curve = curve,
                )
            }
        }
    }
}
