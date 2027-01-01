package io.github.sckrat.openscl4.features.autoconnect

import io.github.sckrat.openscl4.lib.wrapper.PairedDevice
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class AutoConnectEventRouterTest {
    private val liberty = "F4:9D:8A:7C:99:06"
    private val q30 = "AC:12:2F:C8:6E:08"
    private val dispatched = mutableListOf<String>()

    private fun coordinator(
        autoConnect: Boolean = true,
        associated: List<String> = listOf("AA:BB:CC:DD:EE:FF"),
        saved: List<PairedDevice> = listOf(PairedDevice("AA:BB:CC:DD:EE:FF", "model", false)),
    ) = AutoConnectEventRouter(
        isAutoConnectEnabled = { autoConnect },
        associatedAddresses = { associated },
        savedDevices = { saved },
        observationSequence = { 0L },
        connect = { address, _ -> dispatched.add(address) },
    )

    @Test
    fun reconcileConnectsAlreadyConnectedAssociatedSavedDevice() = runTest {
        coordinator().reconcileConnectedDevices(listOf("AA:BB:CC:DD:EE:FF"))

        assertEquals(listOf("AA:BB:CC:DD:EE:FF"), dispatched)
    }

    @Test
    fun reconcileMatchesAddressesCaseInsensitively() = runTest {
        coordinator(
            associated = listOf("aa:bb:cc:dd:ee:ff"),
            saved = listOf(PairedDevice("Aa:Bb:Cc:Dd:Ee:Ff", "model", false)),
        ).reconcileConnectedDevices(listOf("AA:BB:CC:DD:EE:FF"))

        assertEquals(listOf("AA:BB:CC:DD:EE:FF"), dispatched)
    }

    @Test
    fun reconcileIgnoresDeviceThatIsNotAssociated() = runTest {
        coordinator(associated = listOf("11:22:33:44:55:66"))
            .reconcileConnectedDevices(listOf("AA:BB:CC:DD:EE:FF"))

        assertEquals(emptyList<String>(), dispatched)
    }

    @Test
    fun reconcileIgnoresDeviceThatIsNotSaved() = runTest {
        coordinator(saved = listOf(PairedDevice("11:22:33:44:55:66", "other", false)))
            .reconcileConnectedDevices(listOf("AA:BB:CC:DD:EE:FF"))

        assertEquals(emptyList<String>(), dispatched)
    }

    @Test
    fun reconcileIgnoresDemoDevices() = runTest {
        coordinator(saved = listOf(PairedDevice("AA:BB:CC:DD:EE:FF", "demo", true)))
            .reconcileConnectedDevices(listOf("AA:BB:CC:DD:EE:FF"))

        assertEquals(emptyList<String>(), dispatched)
    }

    @Test
    fun reconcileDeduplicatesSameDeviceCaseInsensitively() = runTest {
        coordinator().reconcileConnectedDevices(listOf("AA:BB:CC:DD:EE:FF", "aa:bb:cc:dd:ee:ff"))

        assertEquals(listOf("AA:BB:CC:DD:EE:FF"), dispatched)
    }

    @Test
    fun reconcileDoesNothingWhenAutoConnectIsDisabled() = runTest {
        coordinator(autoConnect = false).reconcileConnectedDevices(listOf("AA:BB:CC:DD:EE:FF"))

        assertEquals(emptyList<String>(), dispatched)
    }

    @Test
    fun reconcileDoesNothingWhenNoDevicesAreConnected() = runTest {
        coordinator().reconcileConnectedDevices(emptyList())

        assertEquals(emptyList<String>(), dispatched)
    }

    @Test
    fun reconcileStopsWhenAutoConnectIsDisabledWhileLoadingDevices() = runTest {
        var autoConnect = true
        val coordinator = AutoConnectEventRouter(
            isAutoConnectEnabled = { autoConnect },
            associatedAddresses = { listOf("AA:BB:CC:DD:EE:FF") },
            savedDevices = {
                autoConnect = false
                listOf(PairedDevice("AA:BB:CC:DD:EE:FF", "model", false))
            },
            observationSequence = { 0L },
            connect = { address, _ -> dispatched.add(address) },
        )

        coordinator.reconcileConnectedDevices(listOf("AA:BB:CC:DD:EE:FF"))

        assertEquals(emptyList<String>(), dispatched)
    }

    @Test
    fun aLaterReportConnectsDevicesThatAFailedConnectLeftUnconnected() = runTest {
        val saved = listOf(liberty, q30).map { PairedDevice(it, "model", false) }
        var connectFails = true
        val coordinator = AutoConnectEventRouter(
            isAutoConnectEnabled = { true },
            associatedAddresses = { listOf(liberty, q30) },
            savedDevices = { saved },
            observationSequence = { 0L },
            connect = { address, _ ->
                if (connectFails) throw IllegalStateException("startForegroundService not allowed")
                dispatched.add(address)
            },
        )
        try {
            coordinator.reconcileConnectedDevices(listOf(liberty, q30))
        } catch (_: IllegalStateException) {
        }

        connectFails = false
        coordinator.reconcileConnectedDevices(listOf(liberty, q30))

        assertEquals(listOf(liberty, q30), dispatched)
    }

    @Test
    fun broadcastUsesTheSameEligibilityRuleAsReconciliation() = runTest {
        coordinator().handleConnectedDevice("AA:BB:CC:DD:EE:FF")

        assertEquals(listOf("AA:BB:CC:DD:EE:FF"), dispatched)
    }

    @Test
    fun broadcastStartsADeviceAgainWhenItReconnects() = runTest {
        val coordinator = coordinator()

        coordinator.handleConnectedDevice("AA:BB:CC:DD:EE:FF")
        coordinator.handleConnectedDevice("AA:BB:CC:DD:EE:FF")

        assertEquals(listOf("AA:BB:CC:DD:EE:FF", "AA:BB:CC:DD:EE:FF"), dispatched)
    }

    @Test
    fun broadcastIgnoresUnwantedDevices() = runTest {
        coordinator(saved = listOf(PairedDevice("AA:BB:CC:DD:EE:FF", "demo", true)))
            .handleConnectedDevice("AA:BB:CC:DD:EE:FF")

        assertEquals(emptyList<String>(), dispatched)
    }

    @Test
    fun broadcastDoesNothingWhenAutoConnectIsDisabled() = runTest {
        coordinator(autoConnect = false).handleConnectedDevice("AA:BB:CC:DD:EE:FF")

        assertEquals(emptyList<String>(), dispatched)
    }

    @Test
    fun profileReportDoesNotStartADeviceTheReconcileStarted() = runTest {
        val coordinator = coordinator()

        coordinator.reconcileConnectedDevices(listOf("AA:BB:CC:DD:EE:FF"))
        coordinator.handleConnectedProfile("aa:bb:cc:dd:ee:ff")

        assertEquals(listOf("AA:BB:CC:DD:EE:FF"), dispatched)
    }

    @Test
    fun profileReportUsesTheSameEligibilityRuleAsReconciliation() = runTest {
        coordinator(saved = listOf(PairedDevice("AA:BB:CC:DD:EE:FF", "demo", true)))
            .handleConnectedProfile("AA:BB:CC:DD:EE:FF")

        assertEquals(emptyList<String>(), dispatched)
    }
}
