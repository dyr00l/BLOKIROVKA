package com.blokirovka.core.model

import kotlinx.serialization.Serializable

@Serializable
data class Subscription(
    val id: String,
    val url: String,
    val name: String,
    val enabled: Boolean = true,
    val updatedAtMs: Long = 0L,
    val uploadBytes: Long = 0L,
    val downloadBytes: Long = 0L,
    val totalBytes: Long = 0L,
    val expireSec: Long = 0L,
)
