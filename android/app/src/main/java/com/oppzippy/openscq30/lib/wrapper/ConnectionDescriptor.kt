package com.oppzippy.openscq30.lib.wrapper

import kotlinx.serialization.Serializable

@Serializable
data class ConnectionDescriptor(val name: String, val macAddress: String)
