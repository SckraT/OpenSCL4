package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.lib.bindings.ModularProfileStoreException
import org.junit.Assert.assertEquals
import org.junit.Test

/** The migrated preset library maps every typed store error of the bridge onto a client cause. */
class StoredQuickPresetMappingTest {
    @Test
    fun everyTypedStoreErrorMapsToAClientCause() {
        assertEquals(
            StoredQuickPresetFailure.MISSING,
            ModularProfileStoreException.Missing().toStoreFailure(),
        )
        assertEquals(
            StoredQuickPresetFailure.UNREADABLE,
            ModularProfileStoreException.Unreadable().toStoreFailure(),
        )
        assertEquals(
            StoredQuickPresetFailure.UNSUPPORTED_VERSION,
            ModularProfileStoreException.UnsupportedVersion(3u).toStoreFailure(),
        )
        assertEquals(
            StoredQuickPresetFailure.INVALID_DATA,
            ModularProfileStoreException.InvalidData().toStoreFailure(),
        )
    }
}
