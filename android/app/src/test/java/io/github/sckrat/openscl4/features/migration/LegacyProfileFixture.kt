package io.github.sckrat.openscl4.features.migration

import io.github.sckrat.openscl4.lib.wrapper.PairedDevice
import java.io.File

/**
 * Copies a synthetic 1.x database into the app's pre-update data directory.
 *
 * The fixture uses migration `lib/src/storage/migrations/0.sql` at 0e6dbe25f
 * (user_version 1). It contains a demo A3954, one eight-band equalizer profile
 * and a JSONB quick preset with enabled ambient sound mode and equalizer fields.
 */
internal object LegacyProfileFixture {
    const val PROFILE = "В дороге"

    private val savedDevice = PairedDevice("00:00:00:00:00:1C", "SoundcoreA3954", true)

    /** The records in the fixture and the expected result of applying the preset. */
    data class Data(val device: PairedDevice, val model: String, val preset: String) {
        /** The stored eight-band curve with zero gains for the remaining two bands. */
        fun expectedModularGains(): List<Int> = listOf(-120, 0, 30, -30, 0, 0, 0, 0, 0, 0)
    }

    /** Creates the 1.x test database and returns the data it holds. */
    fun create(source: String): Data {
        check(!File(source).exists())
        checkNotNull(javaClass.getResourceAsStream("/legacy-profile.sqlite")).use { input ->
            File(source).outputStream().use { output -> input.copyTo(output) }
        }
        return Data(device = savedDevice, model = savedDevice.model, preset = PROFILE)
    }
}
