package io.github.sckrat.openscl4.features.soundcoredevice

import android.Manifest
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothManager
import android.content.Context
import android.os.Build
import android.os.ParcelUuid
import io.mockk.clearAllMocks
import io.mockk.every
import io.mockk.junit4.MockKRule
import io.mockk.mockk
import java.util.UUID
import kotlinx.coroutines.test.runTest
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test

/**
 * The Android discovery of `BluetoothDevice.uuids` that feeds the real RFCOMM target.
 *
 * The permission switch and the adapter state are typed: a denied permission, an off adapter or an
 * unreadable UUID list is never turned into another target or a socket.
 */
class AndroidRfcommServiceDiscoveryTest {
    @get:Rule
    val mockkRule = MockKRule(this)

    @After
    fun tearDown() {
        clearAllMocks()
    }

    @Test
    fun missingBluetoothConnectOnAndroid12AndNewerIsPermissionDenied() = runTest {
        val mocks = BluetoothMocks()
        mocks.granted.remove(Manifest.permission.BLUETOOTH_CONNECT)

        assertEquals(RfcommServiceDiscovery.PermissionDenied, mocks.discovery.serviceUuids(ADDRESS))
    }

    @Test
    fun android10And11NeedTheLocationPermission() = runTest {
        val mocks = BluetoothMocks(sdkInt = Build.VERSION_CODES.Q)
        mocks.granted.remove(Manifest.permission.ACCESS_FINE_LOCATION)

        assertEquals(RfcommServiceDiscovery.PermissionDenied, mocks.discovery.serviceUuids(ADDRESS))

        mocks.granted += Manifest.permission.ACCESS_FINE_LOCATION
        assertEquals(
            RfcommServiceDiscovery.Discovered(listOf(SERVICE_UUID, OTHER_UUID)),
            mocks.discovery.serviceUuids(ADDRESS),
        )
    }

    @Test
    fun olderAndroidNeedsNoRuntimePermission() = runTest {
        val mocks = BluetoothMocks(sdkInt = Build.VERSION_CODES.P)
        mocks.granted.clear()

        assertEquals(
            RfcommServiceDiscovery.Discovered(listOf(SERVICE_UUID, OTHER_UUID)),
            mocks.discovery.serviceUuids(ADDRESS),
        )
    }

    @Test
    fun anOffOrMissingAdapterIsUnavailable() = runTest {
        val off = BluetoothMocks()
        every { off.adapter.isEnabled } returns false
        assertEquals(RfcommServiceDiscovery.Unavailable, off.discovery.serviceUuids(ADDRESS))

        val missing = BluetoothMocks()
        every { missing.manager.adapter } returns null
        assertEquals(RfcommServiceDiscovery.Unavailable, missing.discovery.serviceUuids(ADDRESS))
    }

    @Test
    fun anUnreadableBondedDeviceListWithoutPermissionIsDenied() = runTest {
        val mocks = BluetoothMocks()
        every { mocks.adapter.bondedDevices } throws SecurityException("denied")

        assertEquals(RfcommServiceDiscovery.PermissionDenied, mocks.discovery.serviceUuids(ADDRESS))
    }

    @Test
    fun anUnknownBondedAddressIsDeviceNotFound() = runTest {
        val mocks = BluetoothMocks()

        assertEquals(
            RfcommServiceDiscovery.DeviceNotFound,
            mocks.discovery.serviceUuids("11:22:33:44:55:66"),
        )
    }

    @Test
    fun theBondedDeviceIsFoundCaseInsensitivelyAndItsUuidsAreMappedInOrder() = runTest {
        val mocks = BluetoothMocks()

        assertEquals(
            RfcommServiceDiscovery.Discovered(listOf(SERVICE_UUID, OTHER_UUID)),
            mocks.discovery.serviceUuids(ADDRESS.lowercase()),
        )
    }

    @Test
    fun aNullOrUnreadableUuidListIsTyped() = runTest {
        val empty = BluetoothMocks()
        every { empty.device.uuids } returns null
        assertEquals(RfcommServiceDiscovery.Unavailable, empty.discovery.serviceUuids(ADDRESS))

        val denied = BluetoothMocks()
        every { denied.device.uuids } throws SecurityException("revoked")
        assertEquals(RfcommServiceDiscovery.PermissionDenied, denied.discovery.serviceUuids(ADDRESS))
    }

    private inner class BluetoothMocks(sdkInt: Int = Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
        val context: Context = mockk()
        val manager: BluetoothManager = mockk()
        val adapter: BluetoothAdapter = mockk()
        val device: BluetoothDevice = mockk()
        val granted = mutableSetOf(
            Manifest.permission.BLUETOOTH_CONNECT,
            Manifest.permission.ACCESS_FINE_LOCATION,
        )
        val discovery = AndroidRfcommServiceDiscovery(
            context = context,
            sdkInt = sdkInt,
            hasPermission = { it in granted },
        )

        init {
            every { context.getSystemService(BluetoothManager::class.java) } returns manager
            every { manager.adapter } returns adapter
            every { adapter.isEnabled } returns true
            every { adapter.bondedDevices } returns setOf(device)
            every { device.address } returns ADDRESS
            every { device.uuids } returns arrayOf(parcelUuid(SERVICE_UUID), parcelUuid(OTHER_UUID))
        }

        private fun parcelUuid(uuid: UUID): ParcelUuid = mockk<ParcelUuid>().also { parcelUuid ->
            every { parcelUuid.uuid } returns uuid
        }
    }

    private companion object {
        const val ADDRESS = "AA:BB:CC:DD:EE:FF"
        val SERVICE_UUID: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e7d1202")
        val OTHER_UUID: UUID = UUID.fromString("00001101-0000-1000-8000-00805f9b34fb")
    }
}
