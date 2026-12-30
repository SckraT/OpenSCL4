package com.oppzippy.openscq30.features.modular

import kotlinx.coroutines.flow.MutableStateFlow

/**
 * The coordinator's single writer for session publications and stored-preset marks.
 *
 * Only short publication and attempt transitions share the monitor. The bridge and the phone-link
 * gate run outside it, so a session update may arrive before, during or after a confirmation.
 */
internal class StoredPresetApplications(
    private val service: ModularDeviceService,
    private val state: MutableStateFlow<ModularPilotState>,
) {
    private class Attempt(val id: Long, val record: StoredQuickPresetIdentity, var eligible: Boolean = true)

    private val pending = mutableSetOf<Attempt>()
    private var latest = 0L
    private var markedBy = 0L

    val current: ModularPilotState get() = state.value

    /** A lost Ready retires even an in-flight attempt whose token and last snapshot remain visible. */
    @Synchronized
    fun publish(build: (Long) -> ModularPilotState) {
        val previous = current
        val next = build(previous.sequence + 1)
        val sameConnection = next.readyModel != null && previous.readyModel == next.readyModel &&
            previous.sessionToken == next.sessionToken && previous.view.generation == next.view.generation &&
            previous.targetKey == next.targetKey
        if (!sameConnection) pending.clear()
        state.value = next.copy(lastAppliedPreset = previous.lastAppliedPreset.takeIf { sameConnection })
    }

    /** A slow library read can only invalidate records already in use when it started. */
    @Synchronized
    fun beforeLibraryRead(): Long = latest

    @Synchronized
    fun reconcile(model: String, through: Long, contains: (StoredQuickPresetIdentity) -> Boolean) {
        if (current.readyModel != model) return
        for (attempt in pending) {
            if (attempt.id <= through && !contains(attempt.record)) attempt.eligible = false
        }
        val applied = current.lastAppliedPreset ?: return
        if (markedBy <= through && !contains(applied)) mark(null)
    }

    suspend fun applyStoredQuickPreset(
        library: StoredQuickPresetLibrary,
        target: StoredQuickPresetTarget,
        snapshotRevision: Long,
        isPhoneLinkBlocked: suspend () -> Boolean,
    ): ModularPilotStoredPresetResult? {
        val attempt = synchronized(this) {
            val shown = current
            if (shown.readyModel != target.model || shown.sessionToken == null ||
                shown.sessionToken != target.sessionToken || shown.view.generation != target.generation
            ) {
                return null
            }
            Attempt(++latest, StoredQuickPresetIdentity(target.name, target.revision)).also { pending.add(it) }
        }
        try {
            val result = library.applyStoredQuickPreset(
                service,
                target.model,
                target.name,
                target.revision,
                target.sessionToken,
                snapshotRevision,
            )
            val outcome = result.outcome.unconfirmedOnPhoneLinkBlock(isPhoneLinkBlocked())
            val guarded = if (outcome === result.outcome) {
                result
            } else {
                result.copy(outcome = outcome, presetRevision = 0L)
            }
            return finish(attempt, guarded)
        } finally {
            synchronized(this) { pending.remove(attempt) }
        }
    }

    @Synchronized
    private fun finish(attempt: Attempt, result: ModularPilotStoredPresetResult): ModularPilotStoredPresetResult? {
        if (!pending.remove(attempt)) return null
        val outcome = result.outcome
        if (outcome is ModularPilotWriteOutcome.Applied || outcome is ModularPilotWriteOutcome.AlreadyInState) {
            // Submission order alone cannot order overlapping confirmations. A displaced success or
            // an older attempt still in flight makes even the previous mark unreliable.
            pending.forEach { it.eligible = false }
            val certain = attempt.id == latest && pending.isEmpty() && attempt.eligible &&
                attempt.record.revision == result.presetRevision
            markedBy = attempt.id
            mark(attempt.record.takeIf { certain })
        } else if (outcome is ModularPilotWriteOutcome.Rejected &&
            outcome.reason == ModularPilotRejection.STALE_STORED_PRESET && current.lastAppliedPreset == attempt.record
        ) {
            mark(null)
        }
        return result
    }

    private fun mark(record: StoredQuickPresetIdentity?) {
        val previous = current
        if (record != previous.lastAppliedPreset) {
            state.value = previous.copy(sequence = previous.sequence + 1, lastAppliedPreset = record)
        }
    }

    private val ModularPilotState.readyModel: String?
        get() = (view.connection as? ModularPilotConnection.Ready)?.snapshot?.model
}
