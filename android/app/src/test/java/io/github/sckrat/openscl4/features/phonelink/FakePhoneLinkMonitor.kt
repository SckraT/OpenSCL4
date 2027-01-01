package io.github.sckrat.openscl4.features.phonelink

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

/** A controllable in-memory [PhoneLinkMonitor] for JVM tests. */
internal class FakePhoneLinkMonitor(initial: PhoneLinkSignals = PhoneLinkSignals()) : PhoneLinkMonitor {
    val signals = MutableStateFlow(initial)
    override val snapshot: StateFlow<PhoneLinkSignals> = signals
    var startCount = 0
        private set
    var stopCount = 0
        private set

    override fun start() {
        startCount += 1
    }

    override fun stop() {
        stopCount += 1
    }

    override fun refresh() = Unit
}
