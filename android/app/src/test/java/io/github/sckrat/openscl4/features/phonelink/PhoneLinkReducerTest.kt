package io.github.sckrat.openscl4.features.phonelink

import org.junit.Assert.assertEquals
import org.junit.Test

class PhoneLinkReducerTest {
    private val liberty = "F4:9D:8A:7C:99:06"
    private val q30 = "AC:12:2F:C8:6E:08"

    @Test
    fun profileAndAclLinksAreMerged() {
        val snapshot = reduce(profile = setOf(liberty), acl = setOf(q30))

        assertEquals(BluetoothAccess.Ready, snapshot.access)
        assertEquals(setOf("f4:9d:8a:7c:99:06", "ac:12:2f:c8:6e:08"), snapshot.linkedAddresses)
    }

    @Test
    fun macAddressesAreCaseFolded() {
        val snapshot = reduce(profile = setOf(liberty, liberty.lowercase()), acl = setOf(q30.lowercase()))

        assertEquals(setOf("f4:9d:8a:7c:99:06", "ac:12:2f:c8:6e:08"), snapshot.linkedAddresses)
        assertEquals(PhoneBluetoothLink.Linked, snapshot.linkOf("f4:9D:8a:7C:99:06"))
        assertEquals(PhoneBluetoothLink.NotLinked, snapshot.linkOf("00:00:00:00:00:00"))
    }

    @Test
    fun anActiveSessionCorroboratesALinkWithoutClaimingItWasObserved() {
        val snapshot = reduce(profile = emptySet(), acl = emptySet(), controlled = liberty)

        assertEquals(emptySet<String>(), snapshot.linkedAddresses)
        assertEquals(PhoneBluetoothLink.Unknown, snapshot.linkOf(liberty))
        assertEquals(PhoneBluetoothLink.NotLinked, snapshot.linkOf(q30))
    }

    @Test
    fun accessOtherThanReadyMakesEveryLinkUnknown() {
        val inaccessible = listOf(
            BluetoothAccess.Off,
            BluetoothAccess.PermissionDenied,
            BluetoothAccess.Unsupported,
            BluetoothAccess.Unknown,
        )

        for (access in inaccessible) {
            val snapshot = reduce(access = access, profile = setOf(liberty), acl = setOf(q30), controlled = liberty)

            assertEquals(access, snapshot.access)
            assertEquals(emptySet<String>(), snapshot.linkedAddresses)
            assertEquals(PhoneBluetoothLink.Unknown, snapshot.linkOf(liberty))
            assertEquals(PhoneBluetoothLink.Unknown, snapshot.linkOf(q30))
        }
    }

    @Test
    fun theControlGateBlocksKnownLostLinksWithoutTreatingUnknownAsNotLinked() {
        val ready = PhoneLinkSignals(BluetoothAccess.Ready)
        assertEquals(
            "a transiently empty snapshot does not prove the link is gone",
            false,
            phoneLinkBlocksControl(ready, liberty),
        )
        assertEquals(
            false,
            phoneLinkBlocksControl(ready.copy(profileAddresses = setOf(liberty)), liberty),
        )
        assertEquals(
            true,
            phoneLinkBlocksControl(ready.copy(aclAddresses = setOf(q30)), liberty),
        )
        assertEquals(
            "a live RFCOMM session corroborates the link",
            false,
            phoneLinkBlocksControl(ready.copy(aclAddresses = setOf(q30)), liberty, liveSession = true),
        )
        assertEquals(
            false,
            phoneLinkBlocksControl(ready, liberty, liveSession = true),
        )
        for (access in listOf(
            BluetoothAccess.Off,
            BluetoothAccess.PermissionDenied,
            BluetoothAccess.Unsupported,
        )) {
            assertEquals(true, phoneLinkBlocksControl(PhoneLinkSignals(access), liberty))
            assertEquals(true, phoneLinkBlocksControl(PhoneLinkSignals(access), liberty, liveSession = true))
        }
        assertEquals(false, phoneLinkBlocksControl(PhoneLinkSignals(BluetoothAccess.Unknown), liberty))
        assertEquals(false, phoneLinkBlocksControl(ready, null))
        assertEquals(false, phoneLinkBlocksControl(ready, null, liveSession = true))
    }

    @Test
    fun aConfirmedDisconnectedAddressIsNotClaimedAsAnObservedLink() {
        val snapshot = PhoneLinkReducer.reduce(
            access = BluetoothAccess.Ready,
            profileAddresses = setOf(liberty),
            aclAddresses = setOf(liberty, q30),
            controlledAddress = null,
            disconnectedAddresses = setOf(liberty),
        )

        assertEquals(PhoneBluetoothLink.NotLinked, snapshot.linkOf(liberty))
        assertEquals(PhoneBluetoothLink.Linked, snapshot.linkOf(q30))

        // An explicit physical disconnect is NotLinked everywhere, including for an address the app
        // still controls; only an unobserved controlled address stays Unknown (see above).
        val controlledTarget = "synthetic-controlled-target"
        val controlled = PhoneLinkReducer.reduce(
            access = BluetoothAccess.Ready,
            profileAddresses = setOf(controlledTarget),
            aclAddresses = emptySet(),
            controlledAddress = controlledTarget,
            disconnectedAddresses = setOf(controlledTarget),
        )
        assertEquals(PhoneBluetoothLink.NotLinked, controlled.linkOf(controlledTarget))
    }

    @Test
    fun anUnknownObservationStillBlocksControlForAConfirmedDisconnectedTarget() {
        val target = "synthetic-controlled-target"
        val unknownLost = PhoneLinkSignals(
            access = BluetoothAccess.Unknown,
            disconnectedAddresses = setOf(target),
        )

        assertEquals(
            "the confirmed disconnect fact outlives an unobservable scan",
            true,
            phoneLinkBlocksControl(unknownLost, target, liveSession = true),
        )
        assertEquals(
            "an unknown scan without a confirmed disconnect still does not block control",
            false,
            phoneLinkBlocksControl(PhoneLinkSignals(BluetoothAccess.Unknown), target, liveSession = true),
        )
    }

    @Test
    fun aConfirmedAudioDisconnectOverridesObservedLinksAndActiveControlWhenBluetoothIsReady() {
        val signals = PhoneLinkSignals(
            access = BluetoothAccess.Ready,
            profileAddresses = setOf(liberty),
            aclAddresses = setOf(liberty, q30),
            audioDisconnectedAddresses = setOf(liberty.lowercase()),
        )
        val links = PhoneLinkReducer.reduce(
            access = signals.access,
            profileAddresses = signals.profileAddresses,
            aclAddresses = signals.aclAddresses,
            controlledAddress = liberty,
            audioDisconnectedAddresses = signals.audioDisconnectedAddresses,
        )

        assertEquals(PhoneBluetoothLink.NotLinked, links.linkOf(liberty))
        assertEquals(PhoneBluetoothLink.Linked, links.linkOf(q30))
    }

    private fun reduce(
        access: BluetoothAccess = BluetoothAccess.Ready,
        profile: Set<String>,
        acl: Set<String> = emptySet(),
        controlled: String? = null,
    ): PhoneLinkSnapshot = PhoneLinkReducer.reduce(
        access = access,
        profileAddresses = profile,
        aclAddresses = acl,
        controlledAddress = controlled,
    )
}
