package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.features.equalizer.storage.LegacyEqualizerProfile
import com.oppzippy.openscq30.features.migration.LegacyProfileFixture
import com.oppzippy.openscq30.features.migration.LegacyProfilePaths
import com.oppzippy.openscq30.lib.bindings.ModularConnection
import com.oppzippy.openscq30.lib.bindings.ModularRejection
import com.oppzippy.openscq30.lib.bindings.ModularSessionService
import com.oppzippy.openscq30.lib.bindings.ModularStoredPresetTarget
import com.oppzippy.openscq30.lib.bindings.ModularWriteResult
import com.oppzippy.openscq30.lib.bindings.mergeLegacyProfileStore
import com.oppzippy.openscq30.lib.wrapper.ModifiableSelectCommandInner
import com.oppzippy.openscq30.lib.wrapper.Setting
import com.oppzippy.openscq30.lib.wrapper.Value
import com.oppzippy.openscq30.lib.wrapper.toValue
import com.oppzippy.openscq30.ui.sound.legacyProfilesImportDocument
import java.io.File
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/**
 * JVM tests of the local profile and stored quick-preset actions through the real generated bridge.
 *
 * The service opens the virtual A3954 with its profile store path configured to a temporary directory, so
 * saving, applying, exporting, importing and deleting profiles and quick presets exercise the actual
 * versioned store, the published boundary revisions and the generated bindings.
 */
class ModularStoredProfileActionsTest {
    @get:Rule
    val temporaryFolder = TemporaryFolder()

    private fun serviceWithStore(storePath: String): ModularDeviceService = ModularDeviceService(
        Dispatchers.IO,
        {
            val service = ModularSessionService()
            service.setProfileStore(storePath)
            UniFfiModularSessionBridge(service)
        },
        profileStorePath = storePath,
    )

    private suspend fun awaitReady(service: ModularDeviceService, afterRevision: Long = -1): ModularPublishedSession =
        withTimeout(30.seconds) {
            service.publishedSession.first { published ->
                published.token != null &&
                    (afterRevision < 0 || published.view.revision > afterRevision.toULong()) &&
                    published.view.connection is ModularConnection.Ready
            }
        }

    private fun ModularPublishedSession.snapshot() = (view.connection as ModularConnection.Ready).snapshot

    @Test
    fun localProfileWritesPublishFreshRevisionsAndApplyThroughTheSession() = runBlocking {
        val root = temporaryFolder.newFolder("profiles")
        val store = File(root, "profiles.json").path
        val service = serviceWithStore(store)
        try {
            service.openSession()
            val ready = awaitReady(service)
            val initialCatalog = ready.snapshot().catalog.map { it.settingId }
            assertTrue(initialCatalog.contains("customEqualizerProfile"))
            assertTrue(initialCatalog.contains("importCustomEqualizerProfiles"))
            assertTrue(initialCatalog.contains("exportCustomEqualizerProfiles"))

            val added = service.writeSetting(
                "customEqualizerProfile",
                Value.ModifiableSelectCommand(ModifiableSelectCommandInner.Add("Дом")),
                ready.view.revision.toLong(),
                requireNotNull(ready.token),
            )
            assertTrue("saving a local profile is applied: $added", added is ModularWriteResult.Applied)
            val saved = awaitReady(service, ready.view.revision.toLong())
            val custom = saved.snapshot().catalog
                .single { it.settingId == "customEqualizerProfile" }
                .setting as Setting.ModifiableSelectSetting
            assertTrue(custom.setting.options.contains("Дом"))

            val stale = service.writeSetting(
                "customEqualizerProfile",
                Value.ModifiableSelectCommand(ModifiableSelectCommandInner.Add("Другой")),
                ready.view.revision.toLong(),
                requireNotNull(ready.token),
            )
            assertEquals(ModularWriteResult.Rejected(ModularRejection.STALE_REVISION), stale)

            val applied = service.writeSetting(
                "customEqualizerProfile",
                "Дом".toValue(),
                saved.view.revision.toLong(),
                requireNotNull(saved.token),
            )
            assertTrue(
                "applying the saved profile is a session write: $applied",
                applied is ModularWriteResult.Applied || applied is ModularWriteResult.AlreadyInState,
            )
            val afterApply = awaitReady(service, saved.view.revision.toLong())

            val document =
                """[{"name":"Импорт","volumeAdjustments":[-12.0,0.0,3.0,-3.0,0.0,0.0,0.0,0.0]}]"""
            val imported = service.writeSetting(
                "importCustomEqualizerProfiles",
                document.toValue(),
                afterApply.view.revision.toLong(),
                requireNotNull(afterApply.token),
            )
            assertTrue("the profile document imports: $imported", imported is ModularWriteResult.Applied)
            val afterImport = awaitReady(service, afterApply.view.revision.toLong())
            val withImported = afterImport.snapshot().catalog
                .single { it.settingId == "customEqualizerProfile" }
                .setting as Setting.ModifiableSelectSetting
            assertTrue(withImported.setting.options.contains("Дом"))
            assertTrue(withImported.setting.options.contains("Импорт"))

            val selected = service.writeSetting(
                "exportCustomEqualizerProfiles",
                listOf("Дом", "Импорт").toValue(),
                afterImport.view.revision.toLong(),
                requireNotNull(afterImport.token),
            )
            assertTrue("export selection is applied: $selected", selected is ModularWriteResult.Applied)
            val exported = awaitReady(service, afterImport.view.revision.toLong())
            val output = exported.snapshot().catalog
                .single { it.settingId == "exportCustomEqualizerProfilesOutput" }
                .setting as Setting.InformationSetting
            assertTrue(output.value.contains("Дом"))
            assertTrue(output.value.contains("Импорт"))

            val deleted = service.writeSetting(
                "customEqualizerProfile",
                Value.ModifiableSelectCommand(ModifiableSelectCommandInner.Remove("Дом")),
                exported.view.revision.toLong(),
                requireNotNull(exported.token),
            )
            assertTrue("deleting the profile is applied: $deleted", deleted is ModularWriteResult.Applied)
            val afterDelete = awaitReady(service, exported.view.revision.toLong())
            val remaining = afterDelete.snapshot().catalog
                .single { it.settingId == "customEqualizerProfile" }
                .setting as Setting.ModifiableSelectSetting
            assertFalse(remaining.setting.options.contains("Дом"))
            assertTrue(remaining.setting.options.contains("Импорт"))
        } finally {
            runBlocking { runCatching { service.closeSession() } }
        }
    }

    @Test
    fun storedQuickPresetsRoundTripThroughJsonAndShareOneTypedLifecycle() = runBlocking {
        val root = temporaryFolder.newFolder("presets")
        val store = File(root, "profiles.json").path
        val service = serviceWithStore(store)
        val library = MigratedStoredQuickPresets(store, Dispatchers.IO, emptyFlow())
        try {
            service.openSession()
            val ready = awaitReady(service)
            val token = requireNotNull(ready.token)
            assertEquals(
                StoredQuickPresetsState.Available(emptyList()),
                library.presets("A3954"),
            )
            val saved = library.saveQuickPreset(service, "Новый", ready.view.revision.toLong(), token)
            assertTrue("saving a stored preset is applied: $saved", saved is ModularWriteResult.Applied)
            val loaded = library.presets("A3954")
            val presets = (loaded as StoredQuickPresetsState.Available).presets
            assertEquals(listOf("Новый"), presets.map { it.name })
            val fields = presets.single().fields
            assertTrue(fields.any { it.settingId == "ambientSoundMode" })
            assertTrue(fields.any { it.settingId == "volumeAdjustments" })
            assertTrue(fields.all { !it.isEnabled })

            var afterCurve: StoredQuickPresetsState.Available = loaded
            repeat(2) {
                val enabled = library.setQuickPresetFieldEnabled(
                    service,
                    ModularStoredPresetTarget(
                        "A3954",
                        "Новый",
                        afterCurve.presets.single().revision.toULong(),
                        ready.view.generation,
                    ),
                    "volumeAdjustments",
                    true,
                    ready.view.revision.toLong(),
                    token,
                )
                assertTrue(enabled is ModularWriteResult.Applied)
                afterCurve = library.presets("A3954") as StoredQuickPresetsState.Available
                assertTrue(
                    afterCurve.presets.single().fields
                        .single { it.settingId == "volumeAdjustments" }.isEnabled,
                )
            }
            library.setQuickPresetFieldEnabled(
                service,
                ModularStoredPresetTarget(
                    "A3954",
                    "Новый",
                    afterCurve.presets.single().revision.toULong(),
                    ready.view.generation,
                ),
                "presetEqualizerProfile",
                true,
                ready.view.revision.toLong(),
                token,
            )
            val afterFactory = library.presets("A3954") as StoredQuickPresetsState.Available
            val curve = afterFactory.presets.single().fields
                .single { it.settingId == "volumeAdjustments" }
            assertFalse(curve.isEnabled)

            library.setQuickPresetFieldEnabled(
                service,
                ModularStoredPresetTarget(
                    "A3954",
                    "Новый",
                    afterFactory.presets.single().revision.toULong(),
                    ready.view.generation,
                ),
                "ambientSoundMode",
                true,
                ready.view.revision.toLong(),
                token,
            )
            val identity = (library.identities("A3954") as StoredQuickPresetIdentities.Available)
                .identities.single { it.name == "Новый" }
            val applied = library.applyStoredQuickPreset(
                service,
                "A3954",
                "Новый",
                identity.revision,
                token,
                ready.view.revision.toLong(),
            )
            assertTrue(
                "applying the stored preset is the session's typed outcome: ${applied.outcome}",
                applied.outcome is ModularPilotWriteOutcome.Applied ||
                    applied.outcome is ModularPilotWriteOutcome.AlreadyInState,
            )
            assertEquals(identity.revision, applied.presetRevision)
            val afterApply = awaitReady(service, ready.view.revision.toLong())
            val deleted = library.deleteQuickPreset(
                service,
                ModularStoredPresetTarget("A3954", "Новый", identity.revision.toULong(), afterApply.view.generation),
                afterApply.view.revision.toLong(),
                requireNotNull(afterApply.token),
            )
            assertTrue(deleted is ModularWriteResult.Applied)
            assertEquals(
                StoredQuickPresetsState.Available(emptyList()),
                library.presets("A3954"),
            )
        } finally {
            runBlocking { runCatching { service.closeSession() } }
        }
    }

    @Test
    fun deletedMigratedRecordsStayDeletedWhenTheMergeRunsAgain() = runBlocking {
        val root = temporaryFolder.newFolder("idempotent")
        val paths = LegacyProfilePaths(
            source = File(root, "openscq30_lib.sqlite").path,
            backup = File(root, "legacy-profiles.sqlite").path,
            destination = File(root, "profiles.json").path,
            marker = File(root, "profiles-migration.json").path,
        )
        val fixture = LegacyProfileFixture.create(paths.source)
        assertEquals(
            2u,
            mergeLegacyProfileStore(paths.source, paths.backup, paths.destination).imported,
        )
        val service = serviceWithStore(paths.destination)
        val library = MigratedStoredQuickPresets(paths.destination, Dispatchers.IO, emptyFlow())
        try {
            service.openSession()
            val ready = awaitReady(service)
            val token = requireNotNull(ready.token)
            val legacyRevision = (library.identities(fixture.model) as StoredQuickPresetIdentities.Available)
                .identities.single { it.name == fixture.preset }.revision
            val deleted = library.deleteQuickPreset(
                service,
                ModularStoredPresetTarget(
                    fixture.model,
                    fixture.preset,
                    legacyRevision.toULong(),
                    ready.view.generation,
                ),
                ready.view.revision.toLong(),
                token,
            )
            assertTrue(deleted is ModularWriteResult.Applied)
            val profileDelete = service.writeSetting(
                "customEqualizerProfile",
                Value.ModifiableSelectCommand(
                    ModifiableSelectCommandInner.Remove(LegacyProfileFixture.PROFILE),
                ),
                ready.view.revision.toLong(),
                token,
            )
            assertTrue(profileDelete is ModularWriteResult.Applied)
        } finally {
            runBlocking { runCatching { service.closeSession() } }
        }

        assertEquals(0u, mergeLegacyProfileStore(paths.source, paths.backup, paths.destination).imported)
        val reopened = serviceWithStore(paths.destination)
        try {
            reopened.openSession()
            val ready = awaitReady(reopened)
            val custom = ready.snapshot().catalog
                .single { it.settingId == "customEqualizerProfile" }
                .setting as Setting.ModifiableSelectSetting
            assertFalse(custom.setting.options.contains(LegacyProfileFixture.PROFILE))
            assertEquals(
                StoredQuickPresetsState.Available(emptyList()),
                library.presets(fixture.model),
            )
            assertNotNull(ready.token)
        } finally {
            runBlocking { runCatching { reopened.closeSession() } }
        }
    }

    @Test
    fun storedPresetRecordsCarryRevisionsAndRecreatedRecordsNeverReuseThem() = runBlocking {
        val root = temporaryFolder.newFolder("preset-revisions")
        val store = File(root, "profiles.json").path
        val service = serviceWithStore(store)
        val library = MigratedStoredQuickPresets(store, Dispatchers.IO, emptyFlow())
        try {
            service.openSession()
            val ready = awaitReady(service)
            val token = requireNotNull(ready.token)
            val saved = library.saveQuickPreset(service, "Поездка", ready.view.revision.toLong(), token)
            assertTrue("saving the stored preset is applied: $saved", saved is ModularWriteResult.Applied)

            val first = library.identities("A3954") as StoredQuickPresetIdentities.Available
            assertEquals(library.names("A3954"), StoredQuickPresetNames.Available(listOf("Поездка")))
            val identity1 = first.identities.single { it.name == "Поездка" }
            assertNotEquals("a stored record has a non-zero revision", 0L, identity1.revision)
            val presets = library.presets("A3954") as StoredQuickPresetsState.Available
            assertEquals(
                "the JSON preset view exposes the same stored revision as the identity read",
                identity1.revision,
                presets.presets.single { it.name == "Поездка" }.revision,
            )

            val fieldEdit = library.setQuickPresetFieldEnabled(
                service,
                ModularStoredPresetTarget("A3954", "Поездка", identity1.revision.toULong(), ready.view.generation),
                "ambientSoundMode",
                true,
                ready.view.revision.toLong(),
                token,
            )
            assertTrue("editing the stored preset is applied: $fieldEdit", fieldEdit is ModularWriteResult.Applied)
            val identity2 = (library.identities("A3954") as StoredQuickPresetIdentities.Available)
                .identities.single { it.name == "Поездка" }
            assertNotEquals("editing the record changes its revision", identity1.revision, identity2.revision)

            val applied = library.applyStoredQuickPreset(
                service,
                "A3954",
                "Поездка",
                identity2.revision,
                token,
                ready.view.revision.toLong(),
            )
            assertTrue(
                "the current revision applies through the real bridge: ${applied.outcome}",
                applied.outcome is ModularPilotWriteOutcome.Applied ||
                    applied.outcome is ModularPilotWriteOutcome.AlreadyInState,
            )
            assertEquals(identity2.revision, applied.presetRevision)
            val afterApply = awaitReady(service, ready.view.revision.toLong())
            val afterApplyToken = requireNotNull(afterApply.token)

            val deleted = library.deleteQuickPreset(
                service,
                ModularStoredPresetTarget("A3954", "Поездка", identity2.revision.toULong(), afterApply.view.generation),
                afterApply.view.revision.toLong(),
                afterApplyToken,
            )
            assertTrue("deleting the stored preset is applied: $deleted", deleted is ModularWriteResult.Applied)
            assertTrue(
                "the deleted record is gone from the typed identities",
                (library.identities("A3954") as StoredQuickPresetIdentities.Available).identities.isEmpty(),
            )

            val recreated = library.saveQuickPreset(
                service,
                "Поездка",
                afterApply.view.revision.toLong(),
                afterApplyToken,
            )
            assertTrue("recreating the name is applied: $recreated", recreated is ModularWriteResult.Applied)
            val identity3 = (library.identities("A3954") as StoredQuickPresetIdentities.Available)
                .identities.single { it.name == "Поездка" }
            assertNotEquals(
                "a recreated record never reuses the first revision",
                identity1.revision,
                identity3.revision,
            )
            assertNotEquals(
                "a recreated record never reuses the edited revision",
                identity2.revision,
                identity3.revision,
            )

            val publishedBeforeStale = service.publishedSession.value.view.revision
            val stale = library.applyStoredQuickPreset(
                service,
                "A3954",
                "Поездка",
                identity1.revision,
                afterApplyToken,
                afterApply.view.revision.toLong(),
            )
            assertEquals(
                ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_STORED_PRESET),
                stale.outcome,
            )
            assertEquals("a refused apply reports no applied version", 0L, stale.presetRevision)
            assertEquals(0, stale.omittedFields)
            assertEquals(
                "a refused apply sends no frame and publishes no new session revision",
                publishedBeforeStale,
                service.publishedSession.value.view.revision,
            )

            val staleRecreated = library.applyStoredQuickPreset(
                service,
                "A3954",
                "Поездка",
                identity2.revision,
                afterApplyToken,
                afterApply.view.revision.toLong(),
            )
            assertEquals(
                ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_STORED_PRESET),
                staleRecreated.outcome,
            )
            assertEquals(0L, staleRecreated.presetRevision)

            val appliedRecreated = library.applyStoredQuickPreset(
                service,
                "A3954",
                "Поездка",
                identity3.revision,
                afterApplyToken,
                afterApply.view.revision.toLong(),
            )
            assertTrue(
                "the recreated record applies only with its new revision: ${appliedRecreated.outcome}",
                appliedRecreated.outcome is ModularPilotWriteOutcome.Applied ||
                    appliedRecreated.outcome is ModularPilotWriteOutcome.AlreadyInState,
            )
            assertEquals(identity3.revision, appliedRecreated.presetRevision)
        } finally {
            runBlocking { runCatching { service.closeSession() } }
        }
    }

    @Test
    fun editingAPresetOnOneSurfaceInvalidatesTheRevisionAnotherSurfacePrepared() = runBlocking {
        val root = temporaryFolder.newFolder("preset-surfaces")
        val store = File(root, "profiles.json").path
        val service = serviceWithStore(store)
        val library = MigratedStoredQuickPresets(store, Dispatchers.IO, emptyFlow())
        try {
            service.openSession()
            val ready = awaitReady(service)
            val token = requireNotNull(ready.token)
            val saved = library.saveQuickPreset(service, "Гонка", ready.view.revision.toLong(), token)
            assertTrue("saving the shared preset is applied: $saved", saved is ModularWriteResult.Applied)
            val surfaceARevision = (library.identities("A3954") as StoredQuickPresetIdentities.Available)
                .identities.single { it.name == "Гонка" }.revision

            // Surface B edits the record after surface A read it; surface A's queued request still carries
            // the old version and must be refused as a typed stale record instead of writing its values.
            val editedBySurfaceB = library.setQuickPresetFieldEnabled(
                service,
                ModularStoredPresetTarget("A3954", "Гонка", surfaceARevision.toULong(), ready.view.generation),
                "ambientSoundMode",
                true,
                ready.view.revision.toLong(),
                token,
            )
            assertTrue(
                "surface B's edit is applied: $editedBySurfaceB",
                editedBySurfaceB is ModularWriteResult.Applied,
            )
            val editedRevision = (library.identities("A3954") as StoredQuickPresetIdentities.Available)
                .identities.single { it.name == "Гонка" }.revision
            assertNotEquals(surfaceARevision, editedRevision)

            val publishedBefore = service.publishedSession.value.view.revision
            val previous = ModularStoredPresetTarget(
                "A3954",
                "Гонка",
                surfaceARevision.toULong(),
                ready.view.generation,
            )
            val differentConnection = previous.copy(
                presetRevision = editedRevision.toULong(),
                generation = ready.view.generation + 1uL,
            )
            assertEquals(
                ModularWriteResult.Rejected(ModularRejection.STALE_SESSION),
                library.deleteQuickPreset(service, differentConnection, ready.view.revision.toLong(), token),
            )
            val expected = ModularWriteResult.Rejected(ModularRejection.STALE_STORED_PRESET)
            assertEquals(
                expected,
                library.setQuickPresetFieldEnabled(
                    service,
                    previous,
                    "ambientSoundMode",
                    false,
                    ready.view.revision.toLong(),
                    token,
                ),
            )
            assertEquals(expected, library.deleteQuickPreset(service, previous, ready.view.revision.toLong(), token))
            assertEquals(
                editedRevision,
                (library.identities("A3954") as StoredQuickPresetIdentities.Available)
                    .identities.single { it.name == "Гонка" }.revision,
            )
            val staleFromSurfaceA = library.applyStoredQuickPreset(
                service,
                "A3954",
                "Гонка",
                surfaceARevision,
                token,
                ready.view.revision.toLong(),
            )
            assertEquals(
                ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_STORED_PRESET),
                staleFromSurfaceA.outcome,
            )
            assertEquals(0L, staleFromSurfaceA.presetRevision)
            assertEquals(
                "the refused surface A command did not publish a confirmed write",
                publishedBefore,
                service.publishedSession.value.view.revision,
            )

            // Re-reading the consistent version lets the same surface apply exactly that version.
            val consistent = library.applyStoredQuickPreset(
                service,
                "A3954",
                "Гонка",
                editedRevision,
                token,
                ready.view.revision.toLong(),
            )
            assertTrue(
                "the refreshed surface applies the consistent version: ${consistent.outcome}",
                consistent.outcome is ModularPilotWriteOutcome.Applied ||
                    consistent.outcome is ModularPilotWriteOutcome.AlreadyInState,
            )
            assertEquals(editedRevision, consistent.presetRevision)
        } finally {
            runBlocking { runCatching { service.closeSession() } }
        }
    }

    @Test
    fun legacyRoomProfilesDocumentImportsThroughTheSharedCatalogPath() = runBlocking {
        val root = temporaryFolder.newFolder("legacy-room-profiles")
        val store = File(root, "profiles.json").path
        val service = serviceWithStore(store)
        try {
            service.openSession()
            val ready = awaitReady(service)
            val document = legacyProfilesImportDocument(
                listOf(
                    LegacyEqualizerProfile(
                        "Старый",
                        10,
                        -20,
                        30,
                        -40,
                        50,
                        60,
                        70,
                        80,
                    ),
                ),
            )
            val imported = service.writeSetting(
                "importCustomEqualizerProfiles",
                document.toValue(),
                ready.view.revision.toLong(),
                requireNotNull(ready.token),
            )
            assertTrue("the legacy Room profile imports: $imported", imported is ModularWriteResult.Applied)
            val updated = awaitReady(service, ready.view.revision.toLong())
            val custom = updated.snapshot().catalog
                .single { it.settingId == "customEqualizerProfile" }
                .setting as Setting.ModifiableSelectSetting
            assertTrue(custom.setting.options.contains("Старый"))
        } finally {
            runBlocking { runCatching { service.closeSession() } }
        }
    }
}
