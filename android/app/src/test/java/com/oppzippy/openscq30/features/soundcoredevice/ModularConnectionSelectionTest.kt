package com.oppzippy.openscq30.features.soundcoredevice

import com.oppzippy.openscq30.features.modular.ModularSessionTarget
import com.oppzippy.openscq30.lib.bindings.ModularIoStage
import com.oppzippy.openscq30.lib.bindings.ModularSessionFailure
import com.oppzippy.openscq30.lib.bindings.ModularTransportFailure
import com.oppzippy.openscq30.lib.bindings.newSessionWithInMemoryDb
import com.oppzippy.openscq30.lib.wrapper.PairedDevice
import java.util.UUID
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The backend, the physical target and the RFCOMM service UUID are chosen before a socket is opened.
 *
 * The UUIDs are the recorded Soundcore service IDs of the shared core: the D1202 and D1202C public
 * codes share one driver and are selected only by the vendor UUID the device reports, never by the
 * saved model code or the device name.
 */
class ModularConnectionSelectionTest {
    @Test
    fun closedModeOffKeepsTheLegacyBackendForRealAndDemoDevices() {
        assertEquals(
            ConnectionBackend.LEGACY,
            selectConnectionBackend(closedMode = false, savedDevice = PairedDevice(ADDRESS, "SoundcoreA3954", false)),
        )
        assertEquals(
            ConnectionBackend.LEGACY,
            selectConnectionBackend(closedMode = false, savedDevice = PairedDevice(ADDRESS, "SoundcoreA3954", true)),
        )
    }

    @Test
    fun pairingStorageDrivesClosedModeTargetSelectionAndUnpairingRemovesOnlyThatDevice() = runBlocking {
        newSessionWithInMemoryDb().use { session ->
            val model = "SoundcoreA3954"
            val demo = session.listDemoDevices(model).single()
            session.pair(PairedDevice(demo.macAddress, model, true))

            val saved = session.pairedDevices().single()
            assertEquals(demo.macAddress, saved.macAddress)
            assertEquals("SoundcoreA3954", saved.model)
            assertTrue(saved.isDemo)
            assertEquals(
                ConnectionBackend.MODULAR_DEMO,
                selectConnectionBackend(closedMode = true, savedDevice = saved),
            )

            val resolver = ModularTargetResolver(
                { session.pairedDevices() },
                { error("the explicit demo target must not read a Bluetooth UUID") },
            )
            assertEquals(
                ModularTargetResolution.Selected(ModularSessionTarget.DemoA3954),
                resolver.resolve(demo.macAddress),
            )

            session.unpair(demo.macAddress)
            assertTrue("unpairing removes the saved record", session.pairedDevices().isEmpty())
            assertTrue(
                "the removed device no longer resolves",
                resolver.resolve(demo.macAddress) is ModularTargetResolution.Failed,
            )
        }
    }

    @Test
    fun closedModeSelectsModularRealForARealRecordAndModularDemoForADemoRecord() {
        assertEquals(
            ConnectionBackend.MODULAR_REAL,
            selectConnectionBackend(closedMode = true, savedDevice = PairedDevice(ADDRESS, "SoundcoreA3954", false)),
        )
        assertEquals(
            ConnectionBackend.MODULAR_DEMO,
            selectConnectionBackend(closedMode = true, savedDevice = PairedDevice(ADDRESS, "SoundcoreA3954", true)),
        )
    }

    @Test
    fun aRealRecordResolvesToItsOwnRfcommTargetWithTheVendorServiceUuid() = runTest {
        val device = PairedDevice(ADDRESS, "SoundcoreA3954", false)
        val resolver = ModularTargetResolver({ listOf(device) }, discoveryOf(D1202C_SERVICE_UUID))
        val resolution = resolver.resolve(ADDRESS)

        assertEquals(
            ModularTargetResolution.Selected(ModularSessionTarget.Rfcomm(ADDRESS.lowercase(), D1202C_SERVICE_UUID)),
            resolution,
        )
    }

    @Test
    fun aDemoA3954IsTheExplicitDemoTargetAndReadsNoBluetoothUuid() = runTest {
        val resolver = ModularTargetResolver(
            { listOf(PairedDevice(ADDRESS, "SoundcoreA3954", true)) },
            { error("the explicit demo must not read Bluetooth service UUIDs") },
        )

        assertEquals(
            ModularTargetResolution.Selected(ModularSessionTarget.DemoA3954),
            resolver.resolve(ADDRESS),
        )
    }

    @Test
    fun aDemoRecordOfAnotherModelIsRefusedInsteadOfOpeningTheA3954OrLegacyPath() = runTest {
        val resolver = ModularTargetResolver(
            { listOf(PairedDevice(ADDRESS, "SoundcoreA3062", true)) },
            { error("a refused demo record must not open a socket") },
        )

        assertEquals(
            ModularTargetResolution.Failed(
                ModularSessionFailure.Transport(ModularIoStage.CONNECT, ModularTransportFailure.UNAVAILABLE),
            ),
            resolver.resolve(ADDRESS),
        )
    }

    @Test
    fun d1202AndD1202cAreChosenFromTheReportedUuidNotFromTheSavedModel() = runTest {
        // The saved record names the P31i (D1202) but the device reports the R60i NC service (D1202C):
        // the reported connection metadata selects the public code.
        val savedD1202 = PairedDevice(ADDRESS, "SoundcoreD1202", false)
        val discovered = listOf(OTHER_SERVICE_UUID, SERIAL_PORT_UUID, D1202C_SERVICE_UUID)
        val resolver = ModularTargetResolver({ listOf(savedD1202) }, discoveryOf(*discovered.toTypedArray()))

        assertEquals(
            ModularTargetResolution.Selected(ModularSessionTarget.Rfcomm(ADDRESS.lowercase(), D1202C_SERVICE_UUID)),
            resolver.resolve(ADDRESS),
        )

        val savedD1202c = PairedDevice(ADDRESS, "SoundcoreD1202C", false)
        val d1202Resolver = ModularTargetResolver(
            { listOf(savedD1202c) },
            discoveryOf(OTHER_SERVICE_UUID, D1202_SERVICE_UUID),
        )
        assertEquals(
            ModularTargetResolution.Selected(ModularSessionTarget.Rfcomm(ADDRESS.lowercase(), D1202_SERVICE_UUID)),
            d1202Resolver.resolve(ADDRESS),
        )
    }

    @Test
    fun aDeviceWithoutAVendorUuidFallsBackToTheSerialPortProfile() = runTest {
        val saved = { listOf(PairedDevice(ADDRESS, "SoundcoreA3954", false)) }
        val resolver = ModularTargetResolver(saved, discoveryOf(OTHER_SERVICE_UUID))

        assertEquals(
            ModularTargetResolution.Selected(ModularSessionTarget.Rfcomm(ADDRESS.lowercase(), SERIAL_PORT_UUID)),
            resolver.resolve(ADDRESS),
        )
    }

    @Test
    fun aMissingSavedRecordIsATypedRefusalBeforeAnySocketAndNeverARfcommTarget() = runTest {
        val resolver = ModularTargetResolver(
            { emptyList() },
            { error("a missing saved record must not read Bluetooth or open a real target") },
        )

        assertEquals(
            ModularTargetResolution.Failed(
                ModularSessionFailure.Transport(ModularIoStage.CONNECT, ModularTransportFailure.DEVICE_NOT_FOUND),
            ),
            resolver.resolve(ADDRESS),
        )
    }

    @Test
    fun anUnreadableSavedSelectionIsATypedRefusalAndNeverSilentlyARfcommTarget() = runTest {
        val resolver = ModularTargetResolver(
            { throw IllegalStateException("the saved-device store could not be read") },
            { error("an unreadable saved selection must not open a real target") },
        )

        assertEquals(
            ModularTargetResolution.Failed(
                ModularSessionFailure.Transport(ModularIoStage.CONNECT, ModularTransportFailure.UNAVAILABLE),
            ),
            resolver.resolve(ADDRESS),
        )
    }

    @Test
    fun theVendorUuidIsChosenOverTheSerialPortProfileAndOtherUuids() {
        assertEquals(
            D1202C_SERVICE_UUID,
            RfcommServiceUuid.select(listOf(OTHER_SERVICE_UUID, SERIAL_PORT_UUID, D1202C_SERVICE_UUID)),
        )
        assertTrue(RfcommServiceUuid.isSoundcoreVendor(D1202_SERVICE_UUID))
        assertTrue(RfcommServiceUuid.isSoundcoreVendor(D1202C_SERVICE_UUID))
        assertFalse(RfcommServiceUuid.isSoundcoreVendor(SERIAL_PORT_UUID))
        assertFalse(RfcommServiceUuid.isSoundcoreVendor(OTHER_SERVICE_UUID))
    }

    @Test
    fun contradictoryD1202FamilyUuidsUseTheRealServiceButMarkTheModelAmbiguous() = runTest {
        val discovered = listOf(D1202_SERVICE_UUID, D1202C_SERVICE_UUID, SERIAL_PORT_UUID)

        assertTrue(RfcommServiceUuid.isAmbiguousFamily(discovered))
        assertEquals(D1202_SERVICE_UUID, RfcommServiceUuid.select(discovered))
        val resolver = ModularTargetResolver(
            { listOf(PairedDevice(ADDRESS, "SoundcoreD1202", false)) },
            discoveryOf(*discovered.toTypedArray()),
        )
        assertEquals(
            "the saved D1202 model must not break contradictory connection metadata",
            ModularTargetResolution.Selected(
                ModularSessionTarget.Rfcomm(ADDRESS.lowercase(), D1202_SERVICE_UUID, ambiguousModel = true),
            ),
            resolver.resolve(ADDRESS),
        )
    }

    @Test
    fun contradictoryFamilyUuidsWithoutAnyOtherServiceStillSelectTheRealService() {
        assertTrue(RfcommServiceUuid.isAmbiguousFamily(listOf(D1202_SERVICE_UUID, D1202C_SERVICE_UUID)))
        assertTrue(
            RfcommServiceUuid.isAmbiguousFamily(listOf(D1202_SERVICE_UUID, D1202C_SERVICE_UUID, D1202_SERVICE_UUID)),
        )
        assertFalse(RfcommServiceUuid.isAmbiguousFamily(listOf(D1202C_SERVICE_UUID, SERIAL_PORT_UUID)))
        // No SPP or unrelated vendor service exists to open instead: the real family service is used,
        // and the ambiguity flag suppresses the model hint in Rust so the session stays read-only.
        assertEquals(
            D1202C_SERVICE_UUID,
            RfcommServiceUuid.select(listOf(D1202C_SERVICE_UUID, D1202_SERVICE_UUID)),
        )
    }

    @Test
    fun refreshingARealTargetReadsTheCurrentServiceUuidAgain() = runTest {
        var reported = listOf(D1202C_SERVICE_UUID)
        val resolver = ModularTargetResolver(
            { listOf(PairedDevice(ADDRESS, "SoundcoreD1202", false)) },
            { RfcommServiceDiscovery.Discovered(reported) },
        )

        assertEquals(
            ModularTargetResolution.Selected(
                ModularSessionTarget.Rfcomm(ADDRESS.lowercase(), D1202C_SERVICE_UUID),
            ),
            resolver.refreshRfcommTarget(ADDRESS),
        )
        reported = listOf(D1202_SERVICE_UUID)
        assertEquals(
            "a refreshed real target uses the current connection metadata, not the old UUID",
            ModularTargetResolution.Selected(
                ModularSessionTarget.Rfcomm(ADDRESS.lowercase(), D1202_SERVICE_UUID),
            ),
            resolver.refreshRfcommTarget(ADDRESS),
        )
    }

    @Test
    fun twoDevicesOfOneModelResolveToTheirOwnAddresses() = runTest {
        val devices = listOf(
            PairedDevice(ADDRESS, "SoundcoreA3954", false),
            PairedDevice(OTHER_ADDRESS, "SoundcoreA3954", false),
        )
        val resolver = ModularTargetResolver({ devices }, discoveryOf(D1202_SERVICE_UUID))

        assertEquals(
            ModularTargetResolution.Selected(ModularSessionTarget.Rfcomm(ADDRESS.lowercase(), D1202_SERVICE_UUID)),
            resolver.resolve(ADDRESS.lowercase()),
        )
        assertEquals(
            ModularTargetResolution.Selected(
                ModularSessionTarget.Rfcomm(OTHER_ADDRESS.lowercase(), D1202_SERVICE_UUID),
            ),
            resolver.resolve(OTHER_ADDRESS),
        )
    }

    @Test
    fun aDeniedPermissionBecomesATypedAccessDeniedFailureBeforeAnySocket() = runTest {
        val resolver = ModularTargetResolver(
            { listOf(PairedDevice(ADDRESS, "SoundcoreA3954", false)) },
            { RfcommServiceDiscovery.PermissionDenied },
        )

        assertEquals(
            ModularTargetResolution.Failed(
                ModularSessionFailure.Transport(ModularIoStage.CONNECT, ModularTransportFailure.ACCESS_DENIED),
            ),
            resolver.resolve(ADDRESS),
        )
    }

    @Test
    fun unavailableAndMissingDevicesKeepTheirOwnTypedCauses() = runTest {
        val saved = { listOf(PairedDevice(ADDRESS, "SoundcoreA3954", false)) }

        assertEquals(
            ModularTargetResolution.Failed(
                ModularSessionFailure.Transport(ModularIoStage.CONNECT, ModularTransportFailure.UNAVAILABLE),
            ),
            ModularTargetResolver(saved, { RfcommServiceDiscovery.Unavailable }).resolve(ADDRESS),
        )
        assertEquals(
            ModularTargetResolution.Failed(
                ModularSessionFailure.Transport(ModularIoStage.CONNECT, ModularTransportFailure.DEVICE_NOT_FOUND),
            ),
            ModularTargetResolver(saved, { RfcommServiceDiscovery.DeviceNotFound }).resolve(ADDRESS),
        )
    }

    @Test
    fun onlyTheVirtualA3954CanBeAnExplicitDemo() {
        assertTrue(isVirtualA3954Demo("SoundcoreA3954"))
        assertTrue(isVirtualA3954Demo("A3954"))
        assertFalse(isVirtualA3954Demo("SoundcoreA3062"))
        assertFalse(isVirtualA3954Demo("SoundcoreA3949"))
    }

    @Test
    fun aRfcommTargetNeverPrintsItsAddress() {
        val target = ModularSessionTarget.Rfcomm(ADDRESS.lowercase(), D1202_SERVICE_UUID)

        assertFalse(target.toString().contains(ADDRESS, ignoreCase = true))
    }

    private fun discoveryOf(vararg uuids: UUID): RfcommServiceDiscoverySource =
        RfcommServiceDiscoverySource { RfcommServiceDiscovery.Discovered(uuids.toList()) }

    private companion object {
        const val ADDRESS = "AA:BB:CC:DD:EE:FF"
        const val OTHER_ADDRESS = "AA:BB:CC:DD:EE:11"

        val SERIAL_PORT_UUID: UUID = UUID.fromString("00001101-0000-1000-8000-00805f9b34fb")
        val OTHER_SERVICE_UUID: UUID = UUID.fromString("11111111-2222-3333-4444-555555555555")

        /** Recorded service ID of the P31i (`D1202_SERVICE_ID` in the shared core). */
        val D1202_SERVICE_UUID: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e7d1202")

        /** Recorded service ID of the R60i NC (`D1202C_SERVICE_ID` in the shared core). */
        val D1202C_SERVICE_UUID: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e71202c")
    }
}
