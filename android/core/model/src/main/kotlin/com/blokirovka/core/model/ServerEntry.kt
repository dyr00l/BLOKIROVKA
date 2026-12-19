package com.blokirovka.core.model

import kotlinx.serialization.Serializable

@Serializable
data class ServerEntry(
    val id: String,
    val name: String,
    val protocol: Protocol,
    val host: String,
    val port: Int,
    val rawLink: String = "",
    /** Готовый JSON-объект outbound с тегом "proxy" для sing-box. */
    val outboundJson: String,
    val subscriptionId: String? = null,
    val pingMs: Int? = null,
)

private val whitelistNames = listOf(
    "белые списки", "белый список", "whitelist", "white list", "white-list",
    "рф", "россия", "russia", "москва", "moscow", "spb", "санкт-петербург", "🇷🇺",
)

val ServerEntry.isWhitelist: Boolean
    get() = whitelistNames.any { name.contains(it, ignoreCase = true) }
