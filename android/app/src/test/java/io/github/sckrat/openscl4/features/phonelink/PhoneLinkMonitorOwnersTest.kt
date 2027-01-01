package io.github.sckrat.openscl4.features.phonelink

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PhoneLinkMonitorOwnersTest {
    @Test
    fun theMonitorKeepsObservingUntilTheLastOwnerStops() {
        val owners = PhoneLinkMonitorOwners()

        assertTrue("the first owner starts the monitor", owners.acquire())
        assertFalse("another owner joins the running monitor", owners.acquire())
        assertFalse("the first stop keeps the monitor alive", owners.release())
        assertTrue("the last stop releases the monitor", owners.release())

        assertTrue("an extra stop does not break the next start", owners.acquire())
    }

    @Test
    fun anExtraStopDoesNotConsumeAFutureOwner() {
        val owners = PhoneLinkMonitorOwners()

        assertTrue(owners.release())
        assertTrue(owners.acquire())
        assertTrue(owners.release())
    }
}
