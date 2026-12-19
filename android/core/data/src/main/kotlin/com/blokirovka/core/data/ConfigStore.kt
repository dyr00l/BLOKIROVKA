package com.blokirovka.core.data

import android.content.Context
import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.preferencesDataStore
import com.blokirovka.core.model.AppConfig
import com.blokirovka.core.model.AppLanguage
import com.blokirovka.core.model.DefaultRules
import com.blokirovka.core.model.NavBarStyle
import com.blokirovka.core.model.ServerEntry
import com.blokirovka.core.model.Subscription
import com.blokirovka.core.model.UiSkin
import com.blokirovka.core.model.VpnMode
import java.security.SecureRandom
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json

private val Context.dataStore: DataStore<Preferences> by preferencesDataStore(name = "blokirovka_cfg")

/**
 * Хранилище конфигурации приложения поверх DataStore Preferences.
 */
class ConfigStore(private val context: Context) {
    private val json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
    }
    private val keyConfig = stringPreferencesKey("app_config_json")

    val config: Flow<AppConfig> = context.dataStore.data.map { prefs ->
        val rawCfg = prefs[keyConfig]?.let { raw ->
            runCatching { json.decodeFromString<AppConfig>(raw) }.getOrNull()
        } ?: AppConfig()
        rawCfg.copy(
            subscriptions = rawCfg.subscriptions.distinctBy { it.id },
            servers = rawCfg.servers.distinctBy { it.id },
        )
    }

    suspend fun current(): AppConfig = config.first()

    suspend fun update(transform: (AppConfig) -> AppConfig) {
        context.dataStore.edit { prefs ->
            val prev = prefs[keyConfig]?.let { raw ->
                runCatching { json.decodeFromString<AppConfig>(raw) }.getOrNull()
            } ?: AppConfig()
            val next = transform(prev)
            prefs[keyConfig] = json.encodeToString(next)
        }
    }

    suspend fun setAutoMode(enabled: Boolean) = update { it.copy(autoMode = enabled) }

    suspend fun setVpnMode(mode: VpnMode) = update { it.copy(vpnMode = mode) }

    suspend fun setLanguage(language: AppLanguage) = update { it.copy(language = language) }

    suspend fun setHapticsEnabled(enabled: Boolean) = update { it.copy(hapticsEnabled = enabled) }

    suspend fun setNavBarStyle(style: NavBarStyle) = update { it.copy(navBarStyle = style) }

    suspend fun setUiSkin(skin: UiSkin) = update { it.copy(uiSkin = skin) }

    suspend fun selectServer(serverId: String?) = update { it.copy(selectedServerId = serverId) }

    suspend fun addServers(newServers: List<ServerEntry>) = update { cfg ->
        val existingIds = cfg.servers.mapTo(HashSet()) { it.id }
        val merged = (cfg.servers + newServers.filter { it.id !in existingIds }).distinctBy { it.id }
        val selected = when {
            cfg.automaticServer && cfg.selectedServerId != null -> cfg.selectedServerId
            cfg.selectedServerId != null && merged.any { it.id == cfg.selectedServerId } -> cfg.selectedServerId
            merged.isNotEmpty() -> AppConfig.AUTO_SERVER_ID
            else -> null
        }
        cfg.copy(servers = merged, selectedServerId = selected)
    }

    suspend fun replaceSubscription(sub: Subscription, subServers: List<ServerEntry>) = update { cfg ->
        val first = cfg.servers.indexOfFirst { it.subscriptionId == sub.id }
        val otherServers = cfg.servers.filterNot { it.subscriptionId == sub.id }
        val insertAt = if (first < 0) otherServers.size else first
        val mergedServers = (otherServers.take(insertAt) + subServers + otherServers.drop(insertAt)).distinctBy { it.id }
        val subscriptions = if (cfg.subscriptions.any { it.id == sub.id }) {
            cfg.subscriptions.map { if (it.id == sub.id) sub else it }
        } else cfg.subscriptions + sub
        val selected = when {
            cfg.automaticServer && mergedServers.isNotEmpty() -> cfg.selectedServerId ?: AppConfig.AUTO_SERVER_ID
            cfg.selectedServerId != null && mergedServers.any { it.id == cfg.selectedServerId } -> cfg.selectedServerId
            mergedServers.isNotEmpty() -> AppConfig.AUTO_SERVER_ID
            else -> null
        }
        cfg.copy(
            subscriptions = subscriptions,
            servers = mergedServers,
            selectedServerId = selected,
        )
    }

    suspend fun removeServer(serverId: String) = update { cfg ->
        val remaining = cfg.servers.filterNot { it.id == serverId }
        val selected = when {
            remaining.isEmpty() -> null
            cfg.automaticServer && cfg.selectedServerId != null -> cfg.selectedServerId
            cfg.selectedServerId == serverId -> AppConfig.AUTO_SERVER_ID
            else -> cfg.selectedServerId
        }
        cfg.copy(servers = remaining, selectedServerId = selected)
    }

    suspend fun removeSubscription(subId: String) = update { cfg ->
        val remainingSubs = cfg.subscriptions.filterNot { it.id == subId }
        val remainingServers = cfg.servers.filterNot { it.subscriptionId == subId }
        val selected = when {
            remainingServers.isEmpty() -> null
            cfg.automaticServer && cfg.selectedServerId != null -> cfg.selectedServerId
            remainingServers.any { it.id == cfg.selectedServerId } -> cfg.selectedServerId
            else -> AppConfig.AUTO_SERVER_ID
        }
        cfg.copy(subscriptions = remainingSubs, servers = remainingServers, selectedServerId = selected)
    }

    suspend fun toggleExcludedPackage(pkg: String) = update { cfg ->
        val next = if (pkg in cfg.excludedPackages) {
            cfg.excludedPackages - pkg
        } else {
            cfg.excludedPackages + pkg
        }
        cfg.copy(excludedPackages = next)
    }

    suspend fun addSplitDomain(domain: String) = update { cfg ->
        val clean = domain.trim().lowercase().trimStart('.')
        if (clean.isEmpty() || clean in cfg.splitDomains) cfg else cfg.copy(splitDomains = cfg.splitDomains + clean)
    }

    suspend fun removeSplitDomain(domain: String) = update { cfg ->
        cfg.copy(splitDomains = cfg.splitDomains - domain)
    }

    suspend fun setVpnEnabled(enabled: Boolean) = update { it.copy(vpnEnabled = enabled) }

    suspend fun setDpiEnabled(enabled: Boolean) = update { it.copy(dpiEnabled = enabled) }

    suspend fun setAiSmartDnsEnabled(enabled: Boolean) = update { it.copy(aiSmartDnsEnabled = enabled) }

    suspend fun setDpiPreset(presetId: String) = update {
        it.copy(dpiPresetId = presetId, dpiPresetPinned = true)
    }

    suspend fun setDpiCustomArgs(args: String) = update { it.copy(dpiCustomArgs = args) }

    suspend fun addDpiDomain(domain: String) = update { cfg ->
        val clean = domain.trim().lowercase().trimStart('.')
        if (clean.isEmpty() || clean in cfg.dpiDomains) cfg else cfg.copy(dpiDomains = cfg.dpiDomains + clean)
    }

    suspend fun removeDpiDomain(domain: String) = update { cfg ->
        cfg.copy(dpiDomains = cfg.dpiDomains - domain)
    }

    suspend fun setBestDpiForNetwork(networkKey: String, presetId: String) = update { cfg ->
        val next = cfg.bestDpiByNetwork.toMutableMap().apply { put(networkKey, presetId) }
        cfg.copy(bestDpiByNetwork = next, dpiPresetId = presetId, dpiPresetPinned = false)
    }

    suspend fun clearBestDpiByNetwork() = update { it.copy(bestDpiByNetwork = emptyMap()) }

    suspend fun resetDpiDomains() = update { it.copy(dpiDomains = DefaultRules.dpiDomains) }

    suspend fun setTgwsEnabled(enabled: Boolean) = update { it.copy(tgwsEnabled = enabled) }

    suspend fun setTgwsPreset(preset: String) = update { it.copy(tgwsPreset = preset) }

    suspend fun setTgwsConfig(
        port: Int? = null,
        secretHex: String? = null,
        workerDomain: String? = null,
        useVpnFallback: Boolean? = null,
        autoVpnTelegramOnMobile: Boolean? = null,
    ) = update { cfg ->
        cfg.copy(
            tgwsPort = port?.coerceIn(1024, 65535) ?: cfg.tgwsPort,
            tgwsSecret = secretHex?.trim()?.lowercase() ?: cfg.tgwsSecret,
            tgwsWorkerDomain = workerDomain?.trim()?.lowercase() ?: cfg.tgwsWorkerDomain,
            tgwsUseVpnFallback = useVpnFallback ?: cfg.tgwsUseVpnFallback,
            autoVpnTelegramOnMobile = autoVpnTelegramOnMobile ?: cfg.autoVpnTelegramOnMobile,
        )
    }

    suspend fun ensureTgwsSecret(): String {
        var result = ""
        update { cfg ->
            val current = cfg.tgwsSecret.trim().lowercase()
            if (current.length == 32 && current.all { it in '0'..'9' || it in 'a'..'f' }) {
                result = current
                cfg
            } else {
                val generated = generateHexSecret()
                result = generated
                cfg.copy(tgwsSecret = generated)
            }
        }
        return result
    }

    suspend fun regenerateTgwsSecret(): String {
        val generated = generateHexSecret()
        update { it.copy(tgwsSecret = generated) }
        return generated
    }

    suspend fun updateServerPings(pings: Map<String, Int?>) = update { cfg ->
        val updated = cfg.servers.map { srv ->
            if (pings.containsKey(srv.id)) srv.copy(pingMs = pings[srv.id]) else srv
        }
        cfg.copy(servers = updated)
    }

    suspend fun applyRecommendedExclusions(installedPackages: Set<String>) = update { cfg ->
        val toAdd = DefaultRules.recommendedDirectPackages.filter { it in installedPackages }
        val merged = (cfg.excludedPackages + toAdd).distinct()
        cfg.copy(excludedPackages = merged)
    }

    /** Дополняет уже сохранённые конфиги актуальными доменами (TikTok, chess.com, SoundCloud и их CDN). */
    suspend fun ensureDefaultRulesRevision() = update { cfg ->
        if (cfg.rulesRevision >= 3) {
            cfg.migrateDpiSelection()
        } else {
            val extraSplit = listOf(
                "chess.com",
                "chesscomfiles.com",
                "soundcloud.com",
                "sndcdn.com",
                "tiktok.com",
                "tiktokv.com",
                "tiktokcdn.com",
                "tiktokcdn-eu.com",
                "tiktokcdn-us.com",
                "tiktokcdn-in.com",
                "byteoversea.com",
                "ibytedtos.com",
                "ibyteimg.com",
                "muscdn.com",
                "musical.ly",
                "ttwstatic.com",
                "sgsnssdk.com",
                "snssdk.com",
                "bytegecko.com",
            )
            cfg.copy(
                splitDomains = (cfg.splitDomains + extraSplit).distinct(),
                dpiDomains = cfg.dpiDomains.filterNot { it.equals("soundcloud.com", ignoreCase = true) },
            ).migrateDpiSelection()
        }
    }

    private fun generateHexSecret(): String {
        val bytes = ByteArray(16)
        SecureRandom().nextBytes(bytes)
        return bytes.joinToString("") { "%02x".format(it) }
    }
}
