package com.blokirovka.core.model

import kotlinx.serialization.Serializable

@Serializable
enum class AppLanguage {
    SYSTEM,
    RU,
    EN,
}

@Serializable
enum class VpnMode {
    /** Точечная маршрутизация: только выбранные домены идут через VPN. */
    SPLIT,
    /** Весь трафик через VPN, кроме прямых RU-сервисов и исключённых приложений. */
    FULL,
}

@Serializable
enum class NavBarStyle {
    /** Плавающая панель в стиле Google Photos Floating Toolbar. */
    FLOATING,
    /** Обычная нижняя панель Android. */
    STANDARD,
}

@Serializable
enum class UiSkin {
    /** Автоматическое определение по прошивке (ColorOS / Pixel / HyperOS / ПК). */
    AUTO,
    /** ColorOS / OnePlus (плавная физика, крупные скругления). */
    COLOR_OS,
    /** Pixel / Material You Expressive. */
    PIXEL,
    /** Xiaomi HyperOS. */
    HYPER_OS,
    /** Классический стиль BLOKIROVKA (как на ПК). */
    BLOKIROVKA,
}

@Serializable
data class AppConfig(
    val language: AppLanguage = AppLanguage.SYSTEM,
    val navBarStyle: NavBarStyle = NavBarStyle.FLOATING,
    val uiSkin: UiSkin = UiSkin.AUTO,
    val autoMode: Boolean = true,
    val vpnMode: VpnMode = VpnMode.SPLIT,
    val vpnEnabled: Boolean = true,
    val selectedServerId: String? = null,
    val splitDomains: List<String> = DefaultRules.splitDomains,
    val directDomains: List<String> = DefaultRules.directDomains,
    val excludedPackages: List<String> = emptyList(),
    val servers: List<ServerEntry> = emptyList(),
    val subscriptions: List<Subscription> = emptyList(),
    val dpiEnabled: Boolean = true,
    val dpiPresetId: String = DpiPresets.DEFAULT_ID,
    val dpiPresetPinned: Boolean = false,
    val dpiCustomArgs: String = "",
    val dpiDomains: List<String> = DefaultRules.dpiDomains,
    val bestDpiByNetwork: Map<String, String> = emptyMap(),
    val tgwsEnabled: Boolean = true,
    val tgwsPreset: String = "optimal",
    val tgwsPort: Int = 10801,
    val tgwsSecret: String = "",
    val tgwsWorkerDomain: String = "",
    val tgwsUseVpnFallback: Boolean = true,
    val autoVpnTelegramOnMobile: Boolean = true,
    val aiSmartDnsEnabled: Boolean = true,
    val hapticsEnabled: Boolean = true,
    val rulesRevision: Int = CURRENT_RULES_REVISION,
) {
    val automaticServer: Boolean
        get() = selectedServerId.isNullOrBlank() || selectedServerId == AUTO_SERVER_ID || selectedServerId == WHITELIST_SERVER_ID

    fun autoCandidates(mode: String? = selectedServerId): List<ServerEntry> =
        if (mode == WHITELIST_SERVER_ID) servers.filter { it.isWhitelist }
        else servers.sortedBy { it.isWhitelist }

    fun resolveServer(mode: String? = selectedServerId): ServerEntry? {
        servers.firstOrNull { it.id == mode }?.let { return it }
        val candidates = autoCandidates(mode)
        return candidates.filter { (it.pingMs ?: 0) > 0 }
            .minWithOrNull(compareBy<ServerEntry> { it.isWhitelist }.thenBy { it.pingMs })
            ?: candidates.firstOrNull()
    }

    fun effectiveDpiPreset(network: String): String =
        if (autoMode && !dpiPresetPinned) bestDpiByNetwork[network] ?: dpiPresetId else dpiPresetId

    /** Старый подбор мог запомнить профиль по одной успешной пробе из пяти. */
    fun migrateDpiSelection(): AppConfig {
        if (rulesRevision >= 4) return this
        val manual = !autoMode || dpiPresetId == DpiPresets.CUSTOM_ID ||
            (dpiPresetId !in bestDpiByNetwork.values && dpiPresetId != "tlsrec_end_start_s1")
        return copy(
            dpiPresetId = if (manual) dpiPresetId else DpiPresets.DEFAULT_ID,
            dpiPresetPinned = manual,
            bestDpiByNetwork = emptyMap(),
            rulesRevision = 4,
        )
    }

    companion object {
        /** Специальный ID для автоматического выбора сервера с минимальным пингом. */
        const val WHITELIST_SERVER_ID = "__auto_whitelist__"
        const val AUTO_SERVER_ID: String = "__auto__"
        const val CURRENT_RULES_REVISION: Int = 4
    }
}
