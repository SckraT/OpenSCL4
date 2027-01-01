package io.github.sckrat.openscl4.android

/**
 * The only representation of a device address that logs and diagnostics may carry (#138, #261).
 *
 * An address belongs to the connection adapters that select and open the paired device; a log line
 * never identifies a device by it. The formatting matches the shared core's `RedactedMac`.
 */
internal fun redactedMacAddress(@Suppress("UNUSED_PARAMETER") macAddress: String): String = "<redacted-mac>"
