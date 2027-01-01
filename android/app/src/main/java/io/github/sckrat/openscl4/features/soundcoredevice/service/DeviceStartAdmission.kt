package io.github.sckrat.openscl4.features.soundcoredevice.service

internal enum class DeviceStartSource { APP, AUTO_CONNECT, WIDGET }

internal fun admitDeviceStart(
    process: String?,
    source: DeviceStartSource?,
    widgetSequence: Long?,
    currentProcess: String,
    currentSequence: Long,
    disconnected: Boolean,
): Boolean = process == currentProcess && when (source) {
    DeviceStartSource.APP, DeviceStartSource.AUTO_CONNECT -> widgetSequence == null

    DeviceStartSource.WIDGET ->
        disconnected && widgetSequence != null && widgetSequence >= 0L &&
            widgetSequence == currentSequence

    null -> false
}
