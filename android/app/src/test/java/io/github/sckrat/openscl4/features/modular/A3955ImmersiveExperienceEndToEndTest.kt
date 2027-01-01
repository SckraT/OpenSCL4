package io.github.sckrat.openscl4.features.modular

import io.github.sckrat.openscl4.R
import io.github.sckrat.openscl4.lib.bindings.AndroidRfcommConnector
import io.github.sckrat.openscl4.lib.bindings.AndroidRfcommException
import io.github.sckrat.openscl4.lib.bindings.AndroidRfcommLink
import io.github.sckrat.openscl4.lib.bindings.ClientSettingAvailability
import io.github.sckrat.openscl4.lib.bindings.ModularCatalogEntry
import io.github.sckrat.openscl4.lib.bindings.ModularCommandFailure
import io.github.sckrat.openscl4.lib.bindings.ModularConnection
import io.github.sckrat.openscl4.lib.bindings.ModularIoStage
import io.github.sckrat.openscl4.lib.bindings.ModularRejection
import io.github.sckrat.openscl4.lib.bindings.ModularRfcommService
import io.github.sckrat.openscl4.lib.bindings.ModularRfcommTarget
import io.github.sckrat.openscl4.lib.bindings.ModularServiceException
import io.github.sckrat.openscl4.lib.bindings.ModularSessionFailure
import io.github.sckrat.openscl4.lib.bindings.ModularSessionListener
import io.github.sckrat.openscl4.lib.bindings.ModularSessionService
import io.github.sckrat.openscl4.lib.bindings.ModularSessionView
import io.github.sckrat.openscl4.lib.bindings.ModularSettingKind
import io.github.sckrat.openscl4.lib.bindings.ModularSnapshot
import io.github.sckrat.openscl4.lib.bindings.ModularTransportFailure
import io.github.sckrat.openscl4.lib.bindings.ModularWriteResult
import io.github.sckrat.openscl4.lib.bindings.translateValue
import io.github.sckrat.openscl4.lib.wrapper.Select
import io.github.sckrat.openscl4.lib.wrapper.Setting
import io.github.sckrat.openscl4.lib.wrapper.Value
import io.github.sckrat.openscl4.widget.SettingWidgetState
import io.github.sckrat.openscl4.widget.WidgetSetting
import io.github.sckrat.openscl4.widget.modularWidgetRows
import io.github.sckrat.openscl4.widget.toWidgetState
import java.util.UUID
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import kotlin.concurrent.thread
import kotlinx.serialization.json.Json
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The A3955 `immersiveExperience` flow across the real generated UniFFI bridge.
 *
 * Only the Android platform socket is scripted: the generated
 * `ModularSessionService.openReal` binding, the Rust Android bridge, the real
 * `SessionHandle`/`SessionRunner`/`SessionMachine`, the confirmed catalog, the
 * typed write result and the Kotlin surface projections all run for real. The
 * scripted RFCOMM connector plays the device side from committed reference
 * frames; it is not a parser and does not build expected outbound bytes with
 * the production encoder.
 *
 * Provenance of the device side:
 * - `A3955_STATE` is the complete masked frame of `core/data/a3955-state.bin`
 *   (165-byte frame, 155-byte body; firmware `01.61`, synthetic serial
 *   `3955TEST00000000`).
 * - `A3947_STATE` is the complete masked frame of `core/data/a3947-state.bin`
 *   (169-byte frame, 159-byte body; firmware `05.88`, synthetic serial
 *   `3947TEST00000000`).
 * - `A3954_PEER_PAGE_1`/`2` are the fixed masked pages the Rust virtual A3955
 *   serves for the enabled multipoint field of that same state (`core/data/a3954-peers-page-*.bin`).
 * - `ACK_IMMERSIVE` is the independently derived empty-body inbound `12 81`
 *   frame (`09 FF 00 00 01 12 81 0A 00 A6`).
 * - The outbound literals are the legacy protocol bodies (`12 81` with one-byte
 *   bodies `00` Disabled, `01` GamingMode, `02` MovieMode) in the complete
 *   11-byte A3955 outbound frame; they are not produced by the production encoder.
 * - Neither A3955 nor A3947 has a recorded separate-identity response, matching
 *   the Rust virtual devices: the scripted peer sends no `01 05` reply.
 */
class A3955ImmersiveExperienceEndToEndTest {
    @Test(timeout = 120_000)
    fun a3955CatalogAndThreeExplicitActionsCrossTheGeneratedBindings() {
        val service = ModularSessionService()
        val connector = ScriptedConnector(A3955_STATE)
        try {
            service.openReal(TARGET, connector)
            val ready = awaitSettledReady(service, connector)
            val baselineCatalog = ready.snapshot().catalog
            val baselineRows = catalogRows(ready.snapshot())
            assertEquals("A3955", ready.snapshot().model)
            assertActionSelectWithoutValue(
                baselineCatalog.single { it.settingId == "immersiveExperience" },
            )

            var view = ready
            for ((index, action) in IMMERSIVE_WRITES.withIndex()) {
                val result = service.writeSetting(
                    view.sessionToken,
                    view.revision,
                    "immersiveExperience",
                    valueJson(action.first),
                )
                val accepted = result as ModularWriteResult.Accepted
                assertEquals(
                    "${action.first}: an ACK leaves the confirmed catalog unchanged",
                    baselineRows,
                    catalogRows(accepted.snapshot),
                )
                assertActionSelectWithoutValue(
                    accepted.snapshot.catalog.single { it.settingId == "immersiveExperience" },
                )
                val frames = connector.immersiveWrites()
                assertEquals(
                    "${action.first}: explicit actions send exactly one frame per action in order",
                    index + 1,
                    frames.size,
                )
                for (sent in 0..index) {
                    assertArrayEquals(
                        "${IMMERSIVE_WRITES[sent].first}: independent outbound literal",
                        IMMERSIVE_WRITES[sent].second,
                        frames[sent],
                    )
                }
                assertProjectionsKeepActualModeUnknown(accepted.snapshot, action.first)
                view = awaitSettledReady(service, connector)
                assertEquals("A3955", view.snapshot().model)
                assertEquals(baselineRows, catalogRows(view.snapshot()))
            }
            assertEquals(
                "Disabled, GamingMode and MovieMode each sent their literal body once",
                listOf("00", "01", "02"),
                connector.immersiveWrites().map { frame -> hexOf(frame.copyOfRange(9, 10)) },
            )

            // Re-entering the screen means subscribing to the same service again: the cached
            // revision it receives carries the action row with no chosen current mode.
            val reenteredViews = CopyOnWriteArrayList<ModularSessionView>()
            val subscription = service.subscribe(
                object : ModularSessionListener {
                    override fun onView(view: ModularSessionView) {
                        reenteredViews += view
                    }
                },
            )
            try {
                assertEquals("the new registration receives the cached revision synchronously", 1, reenteredViews.size)
                val reentered = reenteredViews.single()
                assertTrue(reentered.connection is ModularConnection.Ready)
                assertEquals(baselineRows, catalogRows(reentered.snapshot()))
                assertActionSelectWithoutValue(
                    reentered.snapshot().catalog.single { it.settingId == "immersiveExperience" },
                )
                assertProjectionsKeepActualModeUnknown(reentered.snapshot(), "MovieMode")
            } finally {
                runCatching { subscription.unsubscribe() }
                runCatching { subscription.destroy() }
            }

            service.closeSession()
            assertFalse("the service session is closed", service.isOpen())
            assertTrue(
                "the final revision reports the closed session",
                service.currentView().connection is ModularConnection.Closed,
            )
            assertTrue("the virtual transport socket was closed", connector.closeCount.get() > 0)
        } finally {
            runCatching { service.closeSession() }
            runCatching { service.destroy() }
        }
    }

    @Test(timeout = 120_000)
    fun lostAcknowledgementIsUnconfirmedAndItsLateFrameCannotConfirmOrResendTheNextAction() {
        val service = ModularSessionService()
        val connector = ScriptedConnector(A3955_STATE, acknowledgeImmersive = false)
        try {
            service.openReal(TARGET, connector)
            val ready = awaitSettledReady(service, connector)
            val baselineRows = catalogRows(ready.snapshot())

            val lostAck = service.writeSetting(
                ready.sessionToken,
                ready.revision,
                "immersiveExperience",
                valueJson("MovieMode"),
            )
            assertEquals(
                "a sent action without its acknowledgement is a typed unconfirmed failure",
                ModularWriteResult.Failed(
                    ModularCommandFailure.ConfirmationInterrupted(
                        ModularSessionFailure.Timeout(ModularIoStage.RECEIVE),
                    ),
                ),
                lostAck,
            )
            connector.assertImmersiveFrames(MOVIE_FRAME)
            Thread.sleep(250)
            connector.assertImmersiveFrames(MOVIE_FRAME) // the session never retries automatically
            val afterTimeout = awaitSettledReady(service, connector)
            assertEquals(baselineRows, catalogRows(afterTimeout.snapshot()))

            // Hold only the first ACK and deliver it while an identical repeated 12 81 action
            // is being processed. On the old session the repeat reached the link and accepted
            // this stale frame; the current contract refuses the repeat before its write frame.
            val savedAckLink = connector.activeLink()
                ?: error("the scripted connector has no active link")
            val lateAckDelivered = AtomicBoolean(false)
            val lateAck = thread(name = "late-a3955-ack") {
                Thread.sleep(200)
                runCatching { savedAckLink.pushChunk(ACK_IMMERSIVE) }
                    .onSuccess { lateAckDelivered.set(true) }
            }
            val refused = service.writeSetting(
                afterTimeout.sessionToken,
                afterTimeout.revision,
                "immersiveExperience",
                valueJson("MovieMode"),
            )
            lateAck.join(10_000)
            assertTrue("the saved late ACK was delivered to the session", lateAckDelivered.get())
            assertEquals(
                "repeating the same value after the lost ACK is refused before its write frame",
                ModularWriteResult.Failed(ModularCommandFailure.AcknowledgementAmbiguous),
                refused,
            )
            connector.assertImmersiveFrames(MOVIE_FRAME)
            val afterRefusal = awaitSettledReady(service, connector)
            assertEquals(
                "the late ACK cannot turn the refused command into an accepted action",
                baselineRows,
                catalogRows(afterRefusal.snapshot()),
            )
            assertActionSelectWithoutValue(
                afterRefusal.snapshot().catalog.single { it.settingId == "immersiveExperience" },
            )
            assertProjectionsKeepActualModeUnknown(afterRefusal.snapshot(), "MovieMode")
            Thread.sleep(150)
            connector.assertImmersiveFrames(MOVIE_FRAME)
            assertEquals(
                "the late ACK leaves the confirmed state unchanged",
                baselineRows,
                catalogRows(awaitSettledReady(service, connector).snapshot()),
            )

            // A different value of the same 12 81 command is also refused before its frame:
            // the stale ACK belongs to the command's opcode, not to the requested value.
            val differentValue = service.writeSetting(
                afterRefusal.sessionToken,
                afterRefusal.revision,
                "immersiveExperience",
                valueJson("GamingMode"),
            )
            assertEquals(
                "a different value of the ambiguous 12 81 command is refused before its write frame",
                ModularWriteResult.Failed(ModularCommandFailure.AcknowledgementAmbiguous),
                differentValue,
            )
            connector.assertImmersiveFrames(MOVIE_FRAME)
            val afterDifferentValue = awaitSettledReady(service, connector)
            assertEquals(
                "the refused different value leaves the confirmed state unchanged",
                baselineRows,
                catalogRows(afterDifferentValue.snapshot()),
            )
            assertActionSelectWithoutValue(
                afterDifferentValue.snapshot().catalog.single { it.settingId == "immersiveExperience" },
            )
            assertProjectionsKeepActualModeUnknown(afterDifferentValue.snapshot(), "GamingMode")

            val failure = (refused as ModularWriteResult.Failed).failure
            val typed = failure.toSessionCommandFailure()
            assertEquals(SessionCommandFailure.AcknowledgementAmbiguous, typed)
            assertEquals(
                R.string.session_write_acknowledgement_ambiguous,
                typed.summaryRes(),
            )
            assertNotEquals(R.string.session_write_unconfirmed, typed.summaryRes())

            // Reconnecting is a new connection generation: the old ambiguity cannot block it.
            service.closeSession()
            assertFalse(service.isOpen())
            assertTrue(service.currentView().connection is ModularConnection.Closed)
            assertTrue("closing the failed session closes the virtual socket", connector.closeCount.get() > 0)

            val reconnectConnector = ScriptedConnector(A3955_STATE)
            service.openReal(TARGET, reconnectConnector)
            val reconnected = awaitSettledReady(service, reconnectConnector)
            assertNotEquals(
                "reconnecting creates a new service session token",
                ready.sessionToken,
                reconnected.sessionToken,
            )
            val accepted = service.writeSetting(
                reconnected.sessionToken,
                reconnected.revision,
                "immersiveExperience",
                valueJson("GamingMode"),
            ) as ModularWriteResult.Accepted
            assertEquals(baselineRows, catalogRows(accepted.snapshot))
            reconnectConnector.assertImmersiveFrames(GAMING_FRAME)
            service.closeSession()
            assertTrue(
                "the reconnected virtual socket is closed with the session",
                reconnectConnector.closeCount.get() > 0,
            )
        } finally {
            runCatching { service.closeSession() }
            runCatching { service.destroy() }
        }
    }

    @Test(timeout = 60_000)
    fun invalidActionValueIsRejectedBeforeAnyFrame() {
        val service = ModularSessionService()
        val connector = ScriptedConnector(A3955_STATE)
        try {
            service.openReal(TARGET, connector)
            val ready = awaitSettledReady(service, connector)
            val writesBefore = connector.writeCount()
            val rejected = service.writeSetting(
                ready.sessionToken,
                ready.revision,
                "immersiveExperience",
                valueJson("Adaptive"),
            )
            assertEquals(
                ModularWriteResult.Rejected(ModularRejection.INVALID_VALUE),
                rejected,
            )
            assertEquals(
                "an invalid action value sends no frame of any kind",
                writesBefore,
                connector.writeCount(),
            )
            assertTrue(connector.immersiveWrites().isEmpty())
            assertEquals(catalogRows(ready.snapshot()), catalogRows(service.currentView().snapshot()))
        } finally {
            runCatching { service.closeSession() }
            runCatching { service.destroy() }
        }
    }

    @Test(timeout = 120_000)
    fun endOfStreamAfterSendIsConfirmationInterruptedAndReconnectRestoresWrites() {
        val service = ModularSessionService()
        val connector = ScriptedConnector(A3955_STATE, endStreamOnImmersive = true)
        try {
            service.openReal(TARGET, connector)
            val ready = awaitSettledReady(service, connector)
            val baselineRows = catalogRows(ready.snapshot())

            val result = service.writeSetting(
                ready.sessionToken,
                ready.revision,
                "immersiveExperience",
                valueJson("Disabled"),
            )
            val expectedCause = ModularSessionFailure.Transport(
                ModularIoStage.RECEIVE,
                ModularTransportFailure.DISCONNECTED,
            )
            assertEquals(
                "EOF after the action frame is a possible transmission without confirmation",
                ModularWriteResult.Failed(
                    ModularCommandFailure.ConfirmationInterrupted(expectedCause),
                ),
                result,
            )
            connector.assertImmersiveFrames(DISABLED_FRAME)
            val failedView = awaitView(service) { it.connection is ModularConnection.Failed }
            val failed = failedView.connection as ModularConnection.Failed
            assertEquals(expectedCause, failed.failure)
            assertNotNull("the last confirmed snapshot survives the link loss", failed.lastConfirmed)
            val lastConfirmed = failed.lastConfirmed ?: error("the last confirmed snapshot survives the link loss")
            assertEquals(baselineRows, catalogRows(lastConfirmed))
            assertActionSelectWithoutValue(
                lastConfirmed.catalog.single { it.settingId == "immersiveExperience" },
            )
            assertTrue("EOF does not trigger an automatic repeat of 12 81", connector.immersiveWrites().size == 1)
            assertProjectionsKeepActualModeUnknown(lastConfirmed, "Disabled")

            val closeFailure = runCatching { service.closeSession() }.exceptionOrNull()
            assertTrue(
                "closing the EOF-failed link reports the typed close failure: $closeFailure",
                closeFailure is ModularServiceException.CloseFailed,
            )
            assertEquals(
                expectedCause,
                (closeFailure as ModularServiceException.CloseFailed).failure,
            )
            assertFalse("closing removes the failed session from the service", service.isOpen())
            val closedView = service.currentView().connection
            assertTrue("the terminal failed view is retained, got $closedView", closedView is ModularConnection.Failed)
            assertTrue("closing after EOF closes the virtual socket", connector.closeCount.get() > 0)

            val reconnectConnector = ScriptedConnector(A3955_STATE)
            service.openReal(TARGET, reconnectConnector)
            val reconnected = awaitSettledReady(service, reconnectConnector)
            assertEquals("A3955", reconnected.snapshot().model)
            val accepted = service.writeSetting(
                reconnected.sessionToken,
                reconnected.revision,
                "immersiveExperience",
                valueJson("MovieMode"),
            ) as ModularWriteResult.Accepted
            assertEquals(baselineRows, catalogRows(accepted.snapshot))
            reconnectConnector.assertImmersiveFrames(MOVIE_FRAME)
            service.closeSession()
            assertTrue(
                "the reconnected virtual socket is closed with the session",
                reconnectConnector.closeCount.get() > 0,
            )
        } finally {
            runCatching { service.closeSession() }
            runCatching { service.destroy() }
        }
    }

    @Test(timeout = 60_000)
    fun a3947CatalogDoesNotOfferImmersiveExperience() {
        val service = ModularSessionService()
        val connector = ScriptedConnector(A3947_STATE)
        try {
            service.openReal(TARGET, connector)
            val ready = awaitSettledReady(service, connector)
            assertEquals("A3947", ready.snapshot().model)
            assertNull(
                "A3947 does not gain the A3955 immersiveExperience action",
                ready.snapshot().catalog.firstOrNull { it.settingId == "immersiveExperience" },
            )
            val writesBefore = connector.writeCount()
            val rejected = service.writeSetting(
                ready.sessionToken,
                ready.revision,
                "immersiveExperience",
                valueJson("Disabled"),
            )
            assertEquals(
                "the absent action is refused as an unsupported setting",
                ModularWriteResult.Rejected(ModularRejection.UNSUPPORTED_SETTING),
                rejected,
            )
            assertEquals(
                "A3947 refuses the absent action before sending any frame",
                writesBefore,
                connector.writeCount(),
            )
            assertTrue(connector.immersiveWrites().isEmpty())
            service.closeSession()
            assertTrue(service.currentView().connection is ModularConnection.Closed)
            assertTrue(connector.closeCount.get() > 0)
        } finally {
            runCatching { service.closeSession() }
            runCatching { service.destroy() }
        }
    }

    /**
     * Comparable confirmed-catalog shape.
     *
     * [Setting.Action] is an identity-equality class, so two snapshots of the same
     * confirmed device state cannot be compared as raw Kotlin lists. Comparing the
     * typed JSON of each setting keeps every field value while ignoring that
     * identity-only marker.
     */
    private fun catalogRows(snapshot: ModularSnapshot): List<CatalogRow> = snapshot.catalog.map(::catalogRow)

    private fun catalogRow(entry: ModularCatalogEntry): CatalogRow = CatalogRow(
        settingId = entry.settingId,
        category = entry.category,
        kind = entry.kind,
        setting = Json.encodeToString<Setting>(entry.setting),
        availability = availabilityKey(entry.availability),
    )

    private fun availabilityKey(availability: ClientSettingAvailability): String = when (availability) {
        is ClientSettingAvailability.Available -> "available"
        is ClientSettingAvailability.ReadOnly -> "readOnly:${availability.reason}"
        is ClientSettingAvailability.Unavailable -> "unavailable:${availability.reason}"
    }

    private data class CatalogRow(
        val settingId: String,
        val category: String,
        val kind: ModularSettingKind,
        val setting: String,
        val availability: String,
    )

    private fun assertActionSelectWithoutValue(entry: ModularCatalogEntry) {
        assertEquals("immersiveExperience", entry.settingId)
        assertEquals("miscellaneous", entry.category)
        assertEquals(ModularSettingKind.ACTION, entry.kind)
        assertEquals(ClientSettingAvailability.Available, entry.availability)
        val setting = entry.setting
        assertTrue("the action row is an ActionSelect, got $setting", setting is Setting.ActionSelectSetting)
        val action = setting as Setting.ActionSelectSetting
        assertEquals(
            Select(
                options = listOf("Disabled", "GamingMode", "MovieMode"),
                localizedOptions = listOf("Disabled", "Gaming mode", "Movie mode"),
            ),
            action.setting,
        )
        assertEquals(
            "an action select carries no selected value",
            Value.OptionalStringValue(null),
            action.toValue(),
        )
        val json = Json.encodeToString<Setting>(action)
        assertTrue("the typed action row serializes as actionSelect: $json", json.contains("\"type\":\"actionSelect\""))
        assertFalse("no option is presented as the current value: $json", json.contains("\"value\""))
    }

    private fun assertProjectionsKeepActualModeUnknown(snapshot: ModularSnapshot, lastSubmitted: String) {
        val current = snapshot.toSessionSnapshot()
        val content = current.toDeviceSettingsContent()
        val row = content.byCategory.getValue("miscellaneous").single { it.first == "immersiveExperience" }
        assertEquals("immersiveExperience", row.first)
        assertTrue(row.second is Setting.ActionSelectSetting)
        val action = row.second as Setting.ActionSelectSetting
        assertEquals(
            Select(
                options = listOf("Disabled", "GamingMode", "MovieMode"),
                localizedOptions = listOf("Disabled", "Gaming mode", "Movie mode"),
            ),
            action.setting,
        )
        assertNotNull("the presentation keeps the action available", content.availability["immersiveExperience"])
        assertNull("the action has no directional dependency", content.controls["immersiveExperience"])
        val translated = translateValue(action, action.toValue())
        assertFalse(
            "the generated translation never echoes the submitted mode '$lastSubmitted': $translated",
            translated.contains(lastSubmitted) || translated.contains("Gaming mode") ||
                translated.contains("Movie mode"),
        )

        val surface = SessionView(
            revision = 1L,
            generation = 1L,
            connection = SessionConnection.Ready(snapshot.toSessionSnapshot()),
        ).toSurface()
        assertTrue("the live snapshot projects to a Ready surface, got $surface", surface is DeviceSurface.Ready)
        val ready = surface as DeviceSurface.Ready
        assertEquals("A3955", ready.deviceLabel)
        val rows = modularWidgetRows(listOf("immersiveExperience"), ready)
        val widgetRow = rows.single()
        assertTrue("the widget offers the available action as a control", widgetRow is WidgetSetting.Editable)
        val widgetSetting = (widgetRow as WidgetSetting.Editable).setting
        assertTrue(widgetSetting is Setting.ActionSelectSetting)
        assertEquals(action.setting, (widgetSetting as Setting.ActionSelectSetting).setting)
        val revision = DeviceSurfaceRevision(3L, ModularSessionToken(9L), 11L)
        val widget = ready.toWidgetState(revision, rows)
        val widgetJson = Json.encodeToString<SettingWidgetState>(widget)
        assertTrue(
            "the widget state carries the typed action row: $widgetJson",
            widgetJson.contains("\"actionSelect\""),
        )
        assertFalse(
            "the widget state never stores the last submitted mode as a value: $widgetJson",
            widgetJson.contains("\"value\""),
        )

        val notification = modularNotificationContent(
            surface = ready,
            featuredSettingIds = listOf("immersiveExperience"),
            slotNames = emptyList(),
            existingPresets = emptyMap(),
        )
        assertEquals(listOf("immersiveExperience"), notification.featuredSettingIds)
        assertTrue(notification.quickPresets.isEmpty())
    }

    private fun ModularSessionView.snapshot(): ModularSnapshot = (connection as ModularConnection.Ready).snapshot

    private fun awaitSettledReady(
        service: ModularSessionService,
        connector: ScriptedConnector,
        timeoutMillis: Long = 30_000,
    ): ModularSessionView {
        val deadline = System.nanoTime() + timeoutMillis * 1_000_000L
        var lastRevision: ULong? = null
        var lastWrites = -1
        var stableSince = System.nanoTime()
        while (System.nanoTime() < deadline) {
            val view = service.currentView()
            val writes = connector.writeCount()
            val now = System.nanoTime()
            if (view.connection is ModularConnection.Ready &&
                view.revision == lastRevision &&
                writes == lastWrites
            ) {
                if (now - stableSince >= 150_000_000L) return view
            } else {
                lastRevision = view.revision
                lastWrites = writes
                stableSince = now
            }
            Thread.sleep(10)
        }
        error("the session did not settle in a Ready state: ${service.currentView().connection}")
    }

    private fun awaitView(
        service: ModularSessionService,
        timeoutMillis: Long = 30_000,
        predicate: (ModularSessionView) -> Boolean,
    ): ModularSessionView {
        val deadline = System.nanoTime() + timeoutMillis * 1_000_000L
        while (true) {
            val view = service.currentView()
            if (predicate(view)) return view
            assertTrue("the session did not publish the expected view", System.nanoTime() < deadline)
            Thread.sleep(5)
        }
    }

    /**
     * Scripted device side of the Android RFCOMM connector, not a protocol parser.
     *
     * It replays complete committed state frames, the masked peer pages the Rust
     * virtual A3955 serves, and literal 12 81 acknowledgements or an EOF. Every
     * outbound write is recorded as the exact bytes the Rust bridge sent.
     */
    private class ScriptedConnector(
        private val stateFrame: ByteArray,
        private val acknowledgeImmersive: Boolean = true,
        private val endStreamOnImmersive: Boolean = false,
    ) : AndroidRfcommConnector {
        private val lock = Any()

        @Volatile
        private var link: AndroidRfcommLink? = null
        val writes = CopyOnWriteArrayList<ByteArray>()
        val closeCount = AtomicInteger()

        override suspend fun open(target: ModularRfcommTarget, link: AndroidRfcommLink): ModularRfcommService {
            synchronized(lock) { this.link = link }
            return ModularRfcommService(target.macAddress, target.serviceUuid)
        }

        override suspend fun write(data: ByteArray) {
            val bytes = data.copyOf()
            writes += bytes
            val active = link ?: return
            synchronized(lock) {
                when {
                    bytes.hasCommand(0x01, 0x05) -> {
                        // Neither A3955 nor A3947 has a recorded separate-identity response.
                    }

                    bytes.hasCommand(0x01, 0x01) -> active.pushChunk(stateFrame)

                    bytes.hasCommand(0x0B, 0x01) -> {
                        active.pushChunk(A3954_PEER_PAGE_1)
                        active.pushChunk(A3954_PEER_PAGE_2)
                    }

                    bytes.hasCommand(0x12, 0x81) -> when {
                        endStreamOnImmersive ->
                            active.readEnded(AndroidRfcommException.EndOfStream())

                        acknowledgeImmersive -> active.pushChunk(ACK_IMMERSIVE)
                    }

                    else -> error("unexpected outbound command ${commandKey(bytes)}")
                }
            }
        }

        override fun closeSocket() {
            closeCount.incrementAndGet()
        }

        fun activeLink(): AndroidRfcommLink? = link

        fun writeCount(): Int = writes.size

        fun immersiveWrites(): List<ByteArray> = writes.filter { it.hasCommand(0x12, 0x81) }.map { it.copyOf() }

        fun assertImmersiveFrames(vararg expected: ByteArray) {
            val frames = immersiveWrites()
            assertEquals("unexpected number of 12 81 frames", expected.size, frames.size)
            for (index in expected.indices) {
                assertArrayEquals(
                    "12 81 frame $index is the independent literal",
                    expected[index],
                    frames[index],
                )
            }
        }
    }

    private companion object {
        // Synthetic target; no real device identifier is used in this file.
        const val ADDRESS = "AA:BB:CC:DD:EE:55"
        val TEST_SERVICE_UUID: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e703954")
        val TARGET = ModularRfcommTarget(ADDRESS, TEST_SERVICE_UUID, false)

        // Committed masked A3955 state frame: 165 bytes, 155-byte body, synthetic serial.
        val A3955_STATE = hex(
            "09 FF 00 00 01 01 01 A5 00 00 01 05 05 00 01 30" +
                "31 2E 36 31 30 31 2E 36 31 33 39 35 35 54 45 53" +
                "54 30 30 30 30 30 30 30 30 30 2E 31 2E 38 03 08" +
                "00 96 8C 64 8C 82 8C 96 96 78 00 FF FF FF FF FF" +
                "FF FF FF FF FF FF 00 FF FF FF FF FF FF FF FF FF" +
                "00 FF FF FF FF FF FF FF FF FF 00 00 00 00 00 00" +
                "FF FF FF FF FF FF FF FF FF 00 FF FF FF FF FF FF" +
                "FF FF FF 00 00 00 0A FF FF 63 66 F4 FF 44 44 35" +
                "00 51 01 02 01 FF 01 00 00 00 00 FF FF 01 6F 00" +
                "01 01 5F 00 01 02 02 01 FF FF FF FF FF FF FF FF" +
                "FF FF 67 89 64",
        )

        // Committed masked A3947 state frame: 169 bytes, 159-byte body, synthetic serial.
        val A3947_STATE = hex(
            "09 FF 00 00 01 01 01 A9 00 01 01 02 04 00 00 30" +
                "35 2E 38 38 30 35 2E 38 38 33 39 34 37 54 45 53" +
                "54 30 30 30 30 30 30 30 30 30 30 2E 30 30 FE FE" +
                "78 78 78 78 78 78 78 78 78 78 FF FF FF FF FF FF" +
                "FF FF FF FF 00 01 70 75 8C 94 96 8E 86 83 3C 3C" +
                "70 75 8C 94 96 8E 86 83 3C 3C 68 64 22 40 00 70" +
                "75 8C 94 96 8E 86 83 3C 3C 70 75 8C 94 96 8E 86" +
                "83 3C 3C 00 00 12 11 66 11 65 11 32 11 33 11 44" +
                "11 44 00 21 00 20 35 00 50 01 00 01 01 03 00 00" +
                "00 00 FF 01 02 31 01 00 00 01 00 00 01 00 01 50" +
                "01 00 00 01 01 01 01 FF 47",
        )

        // The masked fixed peer pages served by the Rust virtual A3955 for its enabled multipoint field.
        val A3954_PEER_PAGE_1 = hex(
            "09 FF 00 00 01 0B 01 5C 00 02 01 28 01 02 11 22" +
                "33 44 55 53 79 6E 74 68 65 74 69 63 20 50 65 65" +
                "72 20 4F 6E 65 00 00 00 00 00 00 00 00 00 00 00" +
                "00 00 00 28 01 02 11 22 33 44 66 53 79 6E 74 68" +
                "65 74 69 63 20 50 65 65 72 20 54 77 6F 00 00 00" +
                "00 00 00 00 00 00 00 00 00 00 00 43",
        )
        val A3954_PEER_PAGE_2 = hex(
            "09 FF 00 00 01 0B 01 5C 00 02 02 28 00 02 11 22" +
                "33 44 77 53 79 6E 74 68 65 74 69 63 20 50 65 65" +
                "72 20 54 68 72 65 65 00 00 00 00 00 00 00 00 00" +
                "00 00 00 28 00 02 11 22 33 44 88 53 79 6E 74 68" +
                "65 74 69 63 20 50 65 65 72 20 46 6F 75 72 00 00" +
                "00 00 00 00 00 00 00 00 00 00 00 BE",
        )

        // Empty-body inbound 12 81 acknowledgement, derived independently of the encoder.
        val ACK_IMMERSIVE = hex("09 FF 00 00 01 12 81 0A 00 A6")

        // Complete 11-byte outbound frames from the legacy one-byte bodies 00/01/02.
        val DISABLED_FRAME = hex("08 EE 00 00 00 12 81 0B 00 00 94")
        val GAMING_FRAME = hex("08 EE 00 00 00 12 81 0B 00 01 95")
        val MOVIE_FRAME = hex("08 EE 00 00 00 12 81 0B 00 02 96")

        val IMMERSIVE_WRITES = listOf(
            "Disabled" to DISABLED_FRAME,
            "GamingMode" to GAMING_FRAME,
            "MovieMode" to MOVIE_FRAME,
        )

        fun valueJson(choice: String): String = """{"type":"string","value":"$choice"}"""

        fun hex(text: String): ByteArray {
            val digits = text.filter { it.isLetterOrDigit() }
            require(digits.length % 2 == 0) { "an even number of hexadecimal digits: $text" }
            return ByteArray(digits.length / 2) { index ->
                digits.substring(index * 2, index * 2 + 2).toInt(16).toByte()
            }
        }

        fun hexOf(bytes: ByteArray): String = bytes.joinToString(" ") { "%02X".format(it.toInt() and 0xFF) }

        fun ByteArray.hasCommand(group: Int, opcode: Int): Boolean =
            size >= 7 && this[5] == group.toByte() && this[6] == opcode.toByte()

        fun commandKey(frame: ByteArray): String =
            String.format(java.util.Locale.ROOT, "%02X %02X", frame[5].toInt() and 0xFF, frame[6].toInt() and 0xFF)
    }
}
