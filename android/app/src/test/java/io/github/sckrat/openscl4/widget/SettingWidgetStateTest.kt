package io.github.sckrat.openscl4.widget

import androidx.datastore.preferences.core.mutablePreferencesOf
import androidx.datastore.preferences.core.stringSetPreferencesKey
import io.github.sckrat.openscl4.features.modular.legacyDeviceModelKey
import io.github.sckrat.openscl4.lib.wrapper.Setting
import io.github.sckrat.openscl4.widget.MODULAR_CONNECTION_LOST
import io.github.sckrat.openscl4.widget.MODULAR_CONNECTION_READY
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class SettingWidgetStateTest {
    private fun fixture(name: String): String = requireNotNull(javaClass.getResource("/widget/$name.json")).readText()

    @Test
    fun directAndTransitionUpdatesNeverTreatOldProjectionAsCurrentState() {
        assertEquals(
            SettingWidgetState.Disconnected(),
            decodeWidgetState(fixture("legacy-connected"), "current-process"),
        )
        assertEquals(SettingWidgetState.Disconnected(), decodeWidgetState(fixture("legacy-modular"), "current-process"))
        val current = decodeWidgetState(fixture("stable-modular"), "current-process") as SettingWidgetState.Modular
        assertEquals(1L, current.openId)
        assertEquals(4L, current.snapshotRevision)
        assertEquals(listOf(WidgetSetting.Editable("ldac", Setting.ToggleSetting(true))), current.rows)
        assertEquals(SettingWidgetState.Disconnected(), decodeWidgetState(fixture("stable-modular"), "next-process"))
        val encoded = Json.encodeToString<SettingWidgetState>(current)
        val fields = Json.parseToJsonElement(encoded).jsonObject
        assertEquals(JsonPrimitive(1), fields["sessionTokenGeneration"])
        assertEquals(JsonPrimitive(4), fields["viewRevision"])
        assertFalse("openId" in fields)
        assertFalse("snapshotRevision" in fields)
        assertFalse(encoded.contains("com.oppzippy"))
        assertFalse(encoded.contains("SettingWidgetState"))
        assertFalse(encoded.contains("WidgetSetting"))
        assertTrue(encoded.contains("\"type\":\"modular\""))
        assertTrue(encoded.contains("\"type\":\"editable\""))
        for (invalid in listOf(
            fixture("stable-modular").replace("editable", "new-row-type"),
            fixture("stable-modular").replace("current-process", "other-process"),
            fixture("stable-modular").replace("\"sequence\": 7", "\"sequence\": 0"),
            "{damaged",
        )) {
            assertEquals(SettingWidgetState.Disconnected(), decodeWidgetState(invalid, "current-process"))
        }
    }

    @Test
    fun disconnectedProjectionCanMintAnActionOnlyAfterCurrentPublication() {
        val current = SettingWidgetState.Disconnected(sequence = 0L, publicationProcess = "current")
        val encoded = Json.encodeToString<SettingWidgetState>(current)
        assertEquals(current, decodeWidgetState(encoded, "current"))
        assertEquals(SettingWidgetState.Disconnected(), decodeWidgetState(encoded, "next"))
        assertEquals(SettingWidgetState.Disconnected(), decodeWidgetState("""{"type":"disconnected"}""", "current"))
    }

    @Test
    fun cachedProjectionResetDoesNotTouchPerModelConfigurationOrCompactLayout() = runTest {
        val model = SettingWidget.settingIdsKey("SoundcoreA3954")
        val other = SettingWidget.settingIdsKey("SoundcoreA3955")
        val preferences = mutablePreferencesOf(
            SettingWidget.STATE_KEY to fixture("legacy-modular"),
            model to setOf("ldac", "ambientSoundMode"),
            other to setOf("batteryLevelLeft"),
            SettingWidget.COMPACT_LAYOUT_KEY to true,
        )
        var renders = 0
        publishModularWidgetState(
            localeTags = "en",
            edit = { change -> change(preferences) },
            render = { renders++ },
            replacement = { Json.encodeToString<SettingWidgetState>(SettingWidgetState.Disconnected()) },
        )
        assertEquals(SettingWidgetState.Disconnected(), decodeWidgetState(preferences[SettingWidget.STATE_KEY]))
        assertEquals(setOf("ldac", "ambientSoundMode"), preferences[model])
        assertEquals(setOf("batteryLevelLeft"), preferences[other])
        assertEquals(true, preferences[SettingWidget.COMPACT_LAYOUT_KEY])
        assertEquals(1, renders)
    }

    @Test
    fun oldPendingWorkerNameMapsAfterSkippingTheTransitionBuild() {
        val old = "com.oppzippy.openscq30.widget.InitializePinnedSettingWidget"
        val renamed = "io.github.sckrat.openscl4.widget.InitializePinnedSettingWidget"
        assertTrue(isPinnedWidgetWorker(old, renamed))
        assertTrue(isPinnedWidgetWorker(renamed, renamed))
        assertFalse(isPinnedWidgetWorker("other.InitializePinnedSettingWidget", renamed))
    }

    @Test
    fun aPinRetryMarksCompletionOnlyAfterItRenderedAndNeverRestoresRemovedWidget() = runTest {
        var bound = true
        var complete = false
        var publications = 0
        var marks = 0
        suspend fun initialize() = initializePinnedWidgetOnce(
            isBound = { bound },
            isComplete = { complete },
            publish = { ++publications > 1 },
            markComplete = {
                complete = true
                marks++
            },
        )
        assertFalse(initialize())
        assertFalse(complete)
        assertTrue(initialize())
        assertTrue(complete)
        assertTrue(initialize())
        assertEquals(2, publications)
        assertEquals(1, marks)
        bound = false
        complete = false
        assertTrue(initialize())
        assertEquals(2, publications)
        assertEquals(1, marks)
    }

    @Test
    fun widgetRemovalDuringPublicationLeavesNoCompletionState() = runTest {
        var bound = true
        assertTrue(
            initializePinnedWidgetOnce(
                isBound = { bound },
                isComplete = { false },
                publish = {
                    bound = false
                    true
                },
                markComplete = { error("removed widget must not be written") },
            ),
        )
    }

    @Test
    fun modularWidgetsReadTheSelectionsPersistedByVersion102ForEachModel() {
        val selectedIds = setOf("ambientSoundMode", "ldac")
        val otherModelIds = setOf("batteryLevelLeft")
        val preferences = mutablePreferencesOf(
            stringSetPreferencesKey("settingIds-SoundcoreA3954") to selectedIds,
            stringSetPreferencesKey("settingIds-SoundcoreA3955") to otherModelIds,
        )

        assertEquals(selectedIds, preferences[SettingWidget.settingIdsKey(legacyDeviceModelKey("A3954"))])
        assertEquals(otherModelIds, preferences[SettingWidget.settingIdsKey(legacyDeviceModelKey("A3955"))])
    }

    @Test
    fun changingLanguagesRefreshesTheSameWidgetSnapshotOnlyOncePerChange() = runTest {
        val preferences = mutablePreferencesOf()
        val snapshot = Json.encodeToString<SettingWidgetState>(
            SettingWidgetState.Modular(
                deviceName = "A3954",
                sequence = 7,
                snapshotRevision = 4,
                rows = listOf(
                    WidgetSetting.Information("windNoiseDetected", Setting.InformationSetting("false", "No")),
                ),
            ),
        )
        val renders = mutableListOf<String>()
        for (locale in listOf("en", "en", "ru", "ru", "en")) {
            publishModularWidgetState(
                localeTags = locale,
                edit = { change -> change(preferences) },
                render = { renders.add(locale) },
                replacement = { snapshot },
            )
        }

        assertEquals(listOf("en", "ru", "en"), renders)
        assertEquals(snapshot, preferences[SettingWidget.STATE_KEY])
    }

    @Test
    fun aFailedLanguageRefreshIsRetriedWithoutAnotherDeviceRevision() = runTest {
        val preferences = mutablePreferencesOf()
        val snapshot = fixture("stable-modular")
        val failure = IllegalStateException("the launcher update failed")
        val attempts = mutableListOf<String>()
        suspend fun publish(locale: String) = publishModularWidgetState(
            localeTags = locale,
            edit = { change -> change(preferences) },
            render = {
                attempts.add(locale)
                if (attempts.size == 2) throw failure
            },
            replacement = { snapshot },
        )

        assertTrue(publish("en"))
        assertSame(failure, runCatching { publish("ru") }.exceptionOrNull())
        assertTrue(publish("ru"))
        assertTrue(publish("ru"))
        assertEquals(listOf("en", "ru", "ru"), attempts)
    }

    @Test
    fun retryRendersAnAlreadyPersistedReadyWidget() = runTest {
        val ready = SettingWidgetState.Modular(deviceName = "A3954", connection = MODULAR_CONNECTION_READY)
        assertWidgetRenderRetried(initial = null, expected = ready) { ready }
    }

    @Test
    fun retryRendersAnAlreadyPersistedWidgetReset() = runTest {
        val ready = SettingWidgetState.Modular(deviceName = "A3954", connection = MODULAR_CONNECTION_READY)
        assertWidgetRenderRetried(
            initial = ready,
            expected = SettingWidgetState.Disconnected(),
            replacement = { SettingWidgetState.Disconnected() },
        )
    }

    private suspend fun assertWidgetRenderRetried(
        initial: SettingWidgetState?,
        expected: SettingWidgetState,
        replacement: (SettingWidgetState?) -> SettingWidgetState?,
    ) {
        val preferences = mutablePreferencesOf()
        val failure = IllegalStateException("the launcher update failed")
        var rendered: SettingWidgetState? = initial
        var attempts = 0

        initial?.let { preferences[SettingWidget.STATE_KEY] = Json.encodeToString<SettingWidgetState>(it) }
        suspend fun publish() = publishModularWidgetState(
            localeTags = "en",
            edit = { change -> change(preferences) },
            render = {
                if (attempts++ == 0) throw failure
                val json = requireNotNull(preferences[SettingWidget.STATE_KEY])
                rendered = Json.decodeFromString<SettingWidgetState>(json)
            },
            replacement = { json ->
                val current = json?.let { Json.decodeFromString<SettingWidgetState>(it) }
                replacement(current)?.let { Json.encodeToString<SettingWidgetState>(it) }
            },
        )

        assertSame(failure, runCatching { publish() }.exceptionOrNull())
        assertEquals(initial, rendered)
        assertEquals(
            expected,
            Json.decodeFromString<SettingWidgetState>(requireNotNull(preferences[SettingWidget.STATE_KEY])),
        )
        assertTrue(publish())
        assertEquals(expected, rendered)

        assertTrue(publish())
        assertEquals(2, attempts)
    }

    @Test
    fun modularStateSurvivesWidgetStateSerialization() {
        val state: SettingWidgetState = SettingWidgetState.Modular(
            deviceName = "A3954",
            firmware = "04.29",
            mode = "NORMAL",
            equalizerGains = listOf(0, 10, -10, 0, 0, 0, 0, 0, 0, 0),
            ldac = true,
        )
        assertEquals(state, Json.decodeFromString<SettingWidgetState>(Json.encodeToString(state)))
    }

    @Test
    fun aModularStateWithoutADeviceNameCarriesNoIdentifier() {
        val modular = SettingWidgetState.Modular(deviceName = null, mode = "NOISE_CANCELING", ldac = false)
        val state: SettingWidgetState = modular
        val json = Json.encodeToString<SettingWidgetState>(state)
        assertNull("the widget renders its localized fallback name", modular.deviceName)
        assertEquals(state, Json.decodeFromString<SettingWidgetState>(json))
        assertFalse(
            "the cached modular widget state must not carry an identifier: $json",
            Regex("([0-9A-Fa-f]{2}:){5}[0-9A-Fa-f]{2}").containsMatchIn(json) || json.contains("DEMO"),
        )
    }

    @Test
    fun modularWidgetStateKeepsTheSurfaceRevisionAndTheTypedFailureCode() {
        val modular = SettingWidgetState.Modular(
            deviceName = "A3954",
            connection = MODULAR_CONNECTION_LOST,
            sequence = 42L,
            failureCode = "TRANSPORT_DISCONNECTED",
        )
        val state: SettingWidgetState = modular
        val decoded = Json.decodeFromString<SettingWidgetState>(Json.encodeToString(state))
        assertEquals(state, decoded)
        val json = Json.encodeToString<SettingWidgetState>(state)
        assertFalse("the widget state must not carry an identifier: $json", json.contains("AA:BB"))
        assertFalse(json.contains("DEMO"))
    }

    @Test
    fun onlyTheDeviceCatalogOwnsTheListOfSavedAddressesAfterAnUpgrade() {
        val old = """{"type":"com.oppzippy.openscq30.widget.SettingWidgetState.Disconnected","pairedDevices":[{}]}"""
        assertEquals(SettingWidgetState.Disconnected(), decodeWidgetState(old))
        assertEquals(SettingWidgetState.Disconnected(), decodeWidgetState("malformed"))
        assertFalse(Json.encodeToString<SettingWidgetState>(decodeWidgetState(old)).contains("pairedDevices"))
    }
}
