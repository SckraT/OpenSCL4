package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.lib.bindings.AndroidRfcommConnector
import com.oppzippy.openscq30.lib.bindings.ModularLiveEqualizerOutcome
import com.oppzippy.openscq30.lib.bindings.ModularModeCycle
import com.oppzippy.openscq30.lib.bindings.ModularPeerAction
import com.oppzippy.openscq30.lib.bindings.ModularQuickPreset
import com.oppzippy.openscq30.lib.bindings.ModularRfcommTarget
import com.oppzippy.openscq30.lib.bindings.ModularSessionListener
import com.oppzippy.openscq30.lib.bindings.ModularSessionService
import com.oppzippy.openscq30.lib.bindings.ModularSessionSubscription
import com.oppzippy.openscq30.lib.bindings.ModularSessionView
import com.oppzippy.openscq30.lib.bindings.ModularSoundModeSetting
import com.oppzippy.openscq30.lib.bindings.ModularStoredPresetApply
import com.oppzippy.openscq30.lib.bindings.ModularStoredPresetTarget
import com.oppzippy.openscq30.lib.bindings.ModularWriteResult

/**
 * The synchronous surface of the generated modular-session service.
 *
 * This is the seam between [ModularDeviceService] and the UniFFI binding. The generated class implements
 * it in production; JVM tests replace it with a controlled bridge that delivers listener revisions in an
 * exact order. The bridge follows the generated service's exported methods, including the RFCOMM
 * `openDemo`/`openReal` entry points.
 */
internal interface ModularSessionBridge {
    /** Sets the local adapter name used only to mark the controlling source row. */
    fun setLocalSourceName(name: String?) {}

    /** Opens the explicitly selected virtual A3954 demo session. */
    fun openDemo()

    /** Opens the selected real target through the Android RFCOMM connector. */
    fun openReal(target: ModularRfcommTarget, connector: AndroidRfcommConnector)

    fun currentView(): ModularSessionView

    fun subscribe(listener: ModularSessionListener): ModularSessionRegistration

    fun cycleSoundMode(): ModularModeCycle

    fun setSoundMode(setting: ModularSoundModeSetting): ModularWriteResult

    fun applyQuickPreset(preset: ModularQuickPreset): ModularWriteResult

    fun applyStoredQuickPreset(
        sessionToken: ULong,
        snapshotRevision: ULong,
        store: String,
        model: String,
        name: String,
        presetRevision: ULong,
    ): ModularStoredPresetApply

    fun saveStoredQuickPreset(
        store: String,
        sessionToken: ULong,
        snapshotRevision: ULong,
        name: String,
    ): ModularWriteResult

    fun toggleStoredQuickPresetField(
        store: String,
        sessionToken: ULong,
        snapshotRevision: ULong,
        target: ModularStoredPresetTarget,
        settingId: String,
        isEnabled: Boolean,
    ): ModularWriteResult

    fun deleteStoredQuickPreset(
        store: String,
        sessionToken: ULong,
        snapshotRevision: ULong,
        target: ModularStoredPresetTarget,
    ): ModularWriteResult

    fun setLdac(enabled: Boolean): ModularWriteResult

    fun writeSetting(
        sessionToken: ULong,
        snapshotRevision: ULong,
        settingId: String,
        valueJson: String,
    ): ModularWriteResult

    fun setEqualizerLive(sessionToken: ULong, snapshotRevision: ULong, valueJson: String): ModularLiveEqualizerOutcome

    fun writePeer(
        sessionToken: ULong,
        snapshotRevision: ULong,
        peerId: ULong,
        action: ModularPeerAction,
    ): ModularWriteResult

    fun refreshPeers(sessionToken: ULong, snapshotRevision: ULong): ModularWriteResult

    fun closeSession()

    fun destroy()
}

/** One listener registration of a [ModularSessionBridge]. */
internal interface ModularSessionRegistration {
    fun unsubscribe()

    fun destroy()
}

/** Production bridge over the generated UniFFI session service. */
internal class UniFfiModularSessionBridge(private val service: ModularSessionService) : ModularSessionBridge {
    override fun setLocalSourceName(name: String?) = service.setLocalSourceName(name)

    override fun openDemo() = service.openDemo()

    override fun openReal(target: ModularRfcommTarget, connector: AndroidRfcommConnector) =
        service.openReal(target, connector)

    override fun currentView(): ModularSessionView = service.currentView()

    override fun subscribe(listener: ModularSessionListener): ModularSessionRegistration =
        UniFfiModularSessionRegistration(service.subscribe(listener))

    override fun cycleSoundMode(): ModularModeCycle = service.cycleSoundMode()

    override fun setSoundMode(setting: ModularSoundModeSetting): ModularWriteResult = service.setSoundMode(setting)

    override fun applyQuickPreset(preset: ModularQuickPreset): ModularWriteResult = service.applyQuickPreset(preset)

    override fun applyStoredQuickPreset(
        sessionToken: ULong,
        snapshotRevision: ULong,
        store: String,
        model: String,
        name: String,
        presetRevision: ULong,
    ): ModularStoredPresetApply =
        service.applyStoredQuickPreset(sessionToken, snapshotRevision, store, model, name, presetRevision)

    override fun saveStoredQuickPreset(
        store: String,
        sessionToken: ULong,
        snapshotRevision: ULong,
        name: String,
    ): ModularWriteResult = service.saveStoredQuickPreset(store, sessionToken, snapshotRevision, name)

    override fun toggleStoredQuickPresetField(
        store: String,
        sessionToken: ULong,
        snapshotRevision: ULong,
        target: ModularStoredPresetTarget,
        settingId: String,
        isEnabled: Boolean,
    ): ModularWriteResult =
        service.toggleStoredQuickPresetField(store, sessionToken, snapshotRevision, target, settingId, isEnabled)

    override fun deleteStoredQuickPreset(
        store: String,
        sessionToken: ULong,
        snapshotRevision: ULong,
        target: ModularStoredPresetTarget,
    ): ModularWriteResult = service.deleteStoredQuickPreset(store, sessionToken, snapshotRevision, target)

    override fun setLdac(enabled: Boolean): ModularWriteResult = service.setLdac(enabled)

    override fun writeSetting(
        sessionToken: ULong,
        snapshotRevision: ULong,
        settingId: String,
        valueJson: String,
    ): ModularWriteResult = service.writeSetting(sessionToken, snapshotRevision, settingId, valueJson)

    override fun setEqualizerLive(
        sessionToken: ULong,
        snapshotRevision: ULong,
        valueJson: String,
    ): ModularLiveEqualizerOutcome = service.setEqualizerLive(sessionToken, snapshotRevision, valueJson)

    override fun writePeer(
        sessionToken: ULong,
        snapshotRevision: ULong,
        peerId: ULong,
        action: ModularPeerAction,
    ): ModularWriteResult = service.writePeer(sessionToken, snapshotRevision, peerId, action)

    override fun refreshPeers(sessionToken: ULong, snapshotRevision: ULong): ModularWriteResult =
        service.refreshPeers(sessionToken, snapshotRevision)

    override fun closeSession() = service.closeSession()

    override fun destroy() = service.destroy()
}

private class UniFfiModularSessionRegistration(private val subscription: ModularSessionSubscription) :
    ModularSessionRegistration {
    override fun unsubscribe() = subscription.unsubscribe()

    override fun destroy() = subscription.destroy()
}
