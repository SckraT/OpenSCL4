package io.github.sckrat.openscl4.features.phonelink

import android.bluetooth.BluetoothProfile
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PhoneLinkMonitorCoreTest {
    private val liberty = "F4:9D:8A:7C:99:06"
    private val q30 = "AC:12:2F:C8:6E:08"
    private val core = PhoneLinkMonitorCore()

    @Test
    fun profileScansClassicProxiesAndAclEventsAreUnioned() {
        core.applyScan(BluetoothAccess.Ready, setOf(liberty.lowercase()))
        core.onProfileDevices(profile = 1, addresses = setOf(q30))
        core.onAclConnected("00:11:22:33:44:55")

        val signals = core.snapshot.value
        assertEquals(BluetoothAccess.Ready, signals.access)
        assertEquals(setOf("f4:9d:8a:7c:99:06", "ac:12:2f:c8:6e:08"), signals.profileAddresses)
        assertEquals(setOf("00:11:22:33:44:55"), signals.aclAddresses)
    }

    @Test
    fun aclEventsAddAndRemoveLinks() {
        core.applyScan(BluetoothAccess.Ready, emptySet())

        core.onAclConnected(q30)
        assertTrue(q30.lowercase() in core.snapshot.value.aclAddresses)

        core.onAclDisconnected(q30.uppercase())
        assertEquals(emptySet<String>(), core.snapshot.value.aclAddresses)
    }

    @Test
    fun aDisconnectedProfileDropsItsAddresses() {
        core.applyScan(BluetoothAccess.Ready, emptySet())
        core.onProfileDevices(profile = 1, addresses = setOf(liberty))
        core.onProfileDevices(profile = 2, addresses = setOf(q30))

        core.onProfileDisconnected(profile = 1)

        assertEquals(setOf(q30.lowercase()), core.snapshot.value.profileAddresses)
    }

    @Test
    fun turningTheAdapterOffClearsEveryAddressAndTurningItOnStartsEmpty() {
        core.applyScan(BluetoothAccess.Ready, setOf(liberty))
        core.onAclConnected(q30)

        core.onAdapterOff()
        assertEquals(BluetoothAccess.Off, core.snapshot.value.access)
        assertEquals(PhoneLinkSignals(BluetoothAccess.Off), core.snapshot.value)

        core.onAdapterOn()
        assertEquals(BluetoothAccess.Unknown, core.snapshot.value.access)
        assertEquals(PhoneLinkSignals(BluetoothAccess.Unknown), core.snapshot.value)
    }

    @Test
    fun revokingPermissionDropsAllEvidence() {
        core.applyScan(BluetoothAccess.Ready, setOf(liberty))
        core.onAclConnected(q30)

        core.applyScan(BluetoothAccess.PermissionDenied, emptySet())

        assertEquals(PhoneLinkSignals(BluetoothAccess.PermissionDenied), core.snapshot.value)
    }

    @Test
    fun anAclDisconnectOutlivesEmptyObservationsAndClearsOnReconnect() {
        core.applyScan(BluetoothAccess.Ready, setOf(liberty))
        core.onAclConnected(liberty)
        core.onAclDisconnected(liberty.uppercase())

        val lost = core.snapshot.value
        assertEquals(BluetoothAccess.Ready, lost.access)
        assertEquals(setOf(liberty.lowercase()), lost.disconnectedAddresses)
        assertEquals(emptySet<String>(), lost.profileAddresses)
        assertEquals(emptySet<String>(), lost.aclAddresses)

        core.onAclConnected(liberty)
        val returned = core.snapshot.value
        assertEquals(emptySet<String>(), returned.disconnectedAddresses)
        assertEquals(setOf(liberty.lowercase()), returned.aclAddresses)
    }

    @Test
    fun anUnknownScanAfterAnAclDisconnectKeepsTheConfirmedDisconnect() {
        core.applyScan(BluetoothAccess.Ready, setOf(liberty))
        core.onAclConnected(liberty)
        core.onAclDisconnected(liberty)

        core.applyScan(BluetoothAccess.Unknown, emptySet())

        val unknown = core.snapshot.value
        assertEquals(BluetoothAccess.Unknown, unknown.access)
        assertEquals(
            "an observation that could not run must not erase the confirmed physical disconnect",
            setOf(liberty.lowercase()),
            unknown.disconnectedAddresses,
        )
        assertEquals(emptySet<String>(), unknown.profileAddresses)
        assertEquals(emptySet<String>(), unknown.aclAddresses)
    }

    @Test
    fun onlyExplicitLossOfTheLastAudioProfileBlocksAnAddressWithoutAclEvents() {
        core.applyScan(BluetoothAccess.Ready, setOf(liberty))
        core.onProfileDevices(BluetoothProfile.A2DP, setOf(liberty))
        core.onProfileDevices(BluetoothProfile.HEADSET, setOf(liberty, q30))

        core.onProfileDevices(BluetoothProfile.A2DP, emptySet())
        core.onProfileDisconnected(BluetoothProfile.HEADSET)
        core.applyScan(BluetoothAccess.Unknown, emptySet())
        assertFalse(phoneLinkBlocksControl(core.snapshot.value, liberty, liveSession = true))

        core.applyScan(BluetoothAccess.Ready, setOf(liberty, q30))
        core.onAudioProfileDisconnected(BluetoothProfile.A2DP, liberty, previouslyConnected = false)
        assertFalse(phoneLinkBlocksControl(core.snapshot.value, liberty, liveSession = true))

        core.onAudioProfileDisconnected(BluetoothProfile.HEADSET, liberty.uppercase(), previouslyConnected = false)
        val lost = core.snapshot.value
        assertEquals(setOf(liberty.lowercase()), lost.audioDisconnectedAddresses)
        assertEquals(emptySet<String>(), lost.aclAddresses)
        assertTrue(phoneLinkBlocksControl(lost, liberty, liveSession = true))
        assertFalse(phoneLinkBlocksControl(lost, q30, liveSession = true))
    }

    @Test
    fun theFirstHeadsetObservationCanConfirmAStillConnectedProfileAfterA2dpDisconnects() {
        core.start()
        core.onNewProfileSubscription()
        core.applyScan(BluetoothAccess.Ready, emptySet())
        core.onAudioProfileDisconnected(BluetoothProfile.A2DP, liberty, previouslyConnected = true)

        core.onProfileDevices(BluetoothProfile.A2DP, setOf(liberty))
        assertTrue(phoneLinkBlocksControl(core.snapshot.value, liberty, liveSession = true))

        core.onProfileDevices(BluetoothProfile.HEADSET, setOf(liberty))
        val linked = core.snapshot.value
        assertFalse(phoneLinkBlocksControl(linked, liberty, liveSession = true))
        assertEquals(setOf(liberty.lowercase()), linked.profileAddresses)
    }

    @Test
    fun rereadingAHeadsetProxyThatAlreadyReportedCannotOverrideAnA2dpDisconnect() {
        core.start()
        core.onNewProfileSubscription()
        core.applyScan(BluetoothAccess.Ready, emptySet())
        core.onProfileDevices(BluetoothProfile.HEADSET, emptySet())
        core.onAudioProfileDisconnected(BluetoothProfile.A2DP, liberty, previouslyConnected = true)

        core.onProfileDevices(BluetoothProfile.HEADSET, setOf(liberty))

        assertTrue(phoneLinkBlocksControl(core.snapshot.value, liberty, liveSession = true))
    }

    @Test
    fun staleProxyReadsAclAndGattDoNotRestoreAnExplicitlyDisconnectedAudioLink() {
        core.applyScan(BluetoothAccess.Ready, setOf(liberty, q30))
        core.onAudioProfileDisconnected(BluetoothProfile.A2DP, liberty, previouslyConnected = true)
        core.onAudioProfileDisconnected(BluetoothProfile.A2DP, liberty, previouslyConnected = true)
        core.onAudioProfileDisconnected(BluetoothProfile.HEADSET, liberty, previouslyConnected = false)

        core.onAclConnected(liberty)
        core.onProfileDevices(BluetoothProfile.A2DP, setOf(liberty))
        core.onProfileDevices(BluetoothProfile.HEADSET, setOf(liberty))
        core.applyScan(BluetoothAccess.Unknown, emptySet())
        assertTrue(phoneLinkBlocksControl(core.snapshot.value, liberty, liveSession = true))

        core.applyScan(BluetoothAccess.Ready, setOf(liberty, q30))
        core.onAudioProfileConnected(BluetoothProfile.A2DP, q30)
        assertTrue(phoneLinkBlocksControl(core.snapshot.value, liberty, liveSession = true))

        core.onAudioProfileConnected(BluetoothProfile.HEADSET, liberty)
        assertEquals(emptySet<String>(), core.snapshot.value.audioDisconnectedAddresses)
        assertEquals(mapOf(liberty.lowercase() to 1L), core.snapshot.value.audioLossEpochs)
        assertFalse(phoneLinkBlocksControl(core.snapshot.value, liberty, liveSession = true))
    }

    @Test
    fun adapterOffPreservesAnExistingAudioDisconnectWithoutCreatingOne() {
        core.applyScan(BluetoothAccess.Ready, emptySet())
        core.onAudioProfileDisconnected(BluetoothProfile.A2DP, liberty, previouslyConnected = true)
        core.onAudioProfileConnected(BluetoothProfile.HEADSET, q30)

        core.onAdapterOff()
        core.onAudioProfileDisconnected(BluetoothProfile.HEADSET, q30, previouslyConnected = true)
        assertEquals(BluetoothAccess.Off, core.snapshot.value.access)
        assertEquals(setOf(liberty.lowercase()), core.snapshot.value.audioDisconnectedAddresses)
        assertEquals(mapOf(liberty.lowercase() to 1L), core.snapshot.value.audioLossEpochs)

        core.onAdapterOn()
        core.onAclConnected(liberty)
        core.applyScan(BluetoothAccess.Ready, setOf(liberty, q30))
        core.onProfileDevices(BluetoothProfile.A2DP, setOf(liberty))
        assertTrue(phoneLinkBlocksControl(core.snapshot.value, liberty, liveSession = true))
        assertFalse(phoneLinkBlocksControl(core.snapshot.value, q30, liveSession = true))

        core.onNewProfileSubscription()
        core.onProfileDevices(BluetoothProfile.A2DP, setOf(liberty))
        assertFalse(phoneLinkBlocksControl(core.snapshot.value, liberty, liveSession = true))
    }

    @Test
    fun aNewSubscriptionRestoresAudioFromItsOwnPositiveProfileObservation() {
        core.start()
        core.applyScan(BluetoothAccess.Ready, emptySet())
        core.onAudioProfileDisconnected(BluetoothProfile.A2DP, liberty, previouslyConnected = true)

        core.stop()
        core.start()
        core.onNewProfileSubscription()
        core.applyScan(BluetoothAccess.Ready, setOf(liberty, q30))
        core.onProfileDevices(BluetoothProfile.HEADSET, setOf(q30))
        assertTrue(phoneLinkBlocksControl(core.snapshot.value, liberty, liveSession = true))

        core.onProfileDevices(BluetoothProfile.A2DP, setOf(liberty))
        assertFalse(phoneLinkBlocksControl(core.snapshot.value, liberty, liveSession = true))
    }

    @Test
    fun terminalAudioLossIsStillRecognizedAfterAnInterveningAclDisconnect() {
        core.applyScan(BluetoothAccess.Ready, emptySet())
        core.onAudioProfileConnected(BluetoothProfile.A2DP, liberty)
        core.onAudioProfileConnected(BluetoothProfile.HEADSET, liberty)

        core.onAclDisconnected(liberty)
        core.onAudioProfileDisconnected(BluetoothProfile.A2DP, liberty, previouslyConnected = false)
        assertEquals(emptySet<String>(), core.snapshot.value.audioDisconnectedAddresses)

        core.onAudioProfileDisconnected(BluetoothProfile.HEADSET, liberty, previouslyConnected = false)
        core.onAclConnected(liberty)
        assertEquals(emptySet<String>(), core.snapshot.value.disconnectedAddresses)
        assertTrue(phoneLinkBlocksControl(core.snapshot.value, liberty, liveSession = true))
    }
}
