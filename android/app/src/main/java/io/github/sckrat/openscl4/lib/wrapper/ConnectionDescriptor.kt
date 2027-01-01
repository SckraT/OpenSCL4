package io.github.sckrat.openscl4.lib.wrapper

import kotlinx.serialization.Serializable

@Serializable
data class ConnectionDescriptor(val name: String, val macAddress: String)
