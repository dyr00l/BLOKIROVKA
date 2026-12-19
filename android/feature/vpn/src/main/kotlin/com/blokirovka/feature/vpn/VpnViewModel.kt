package com.blokirovka.feature.vpn

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.blokirovka.core.data.ConfigStore
import com.blokirovka.core.data.InstalledApp
import com.blokirovka.core.data.InstalledAppsRepository
import com.blokirovka.core.data.SubscriptionFetcher
import com.blokirovka.core.data.SubscriptionParser
import com.blokirovka.core.model.AppConfig
import com.blokirovka.core.model.EngineSnapshot
import com.blokirovka.core.model.SubState
import com.blokirovka.core.model.VpnMode
import com.blokirovka.engine.vpn.VpnController
import com.blokirovka.engine.vpn.ServerProber
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch

class VpnViewModel(
    private val configStore: ConfigStore,
    private val fetcher: SubscriptionFetcher,
    private val appsRepo: InstalledAppsRepository,
    private val vpnController: VpnController,
) : ViewModel() {
    val config: StateFlow<AppConfig> = configStore.config.stateIn(
        viewModelScope,
        SharingStarted.WhileSubscribed(5_000),
        AppConfig(),
    )

    val snapshot: StateFlow<EngineSnapshot> = vpnController.snapshot

    internal var connectionTab = 0

    private val _busy = MutableStateFlow(false)
    val busy: StateFlow<Boolean> = _busy.asStateFlow()

    private val _message = MutableStateFlow<String?>(null)
    val message: StateFlow<String?> = _message.asStateFlow()

    private val _apps = MutableStateFlow<List<InstalledApp>>(emptyList())
    val apps: StateFlow<List<InstalledApp>> = _apps.asStateFlow()

    private val _visiblePings = MutableStateFlow<Map<String, Int?>>(emptyMap())
    val visiblePings = _visiblePings.asStateFlow()

    suspend fun refreshVisiblePings() {
        val servers = config.value.servers
        if (servers.isEmpty()) return
        _visiblePings.value = ServerProber.probeAllTcp(servers) {}
    }

    fun clearMessage() {
        _message.value = null
    }

    fun toggleVpn(onNeedVpnPermission: () -> Unit) {
        val cfg = config.value
        val snap = snapshot.value
        val activeNow = snap.vpnState == SubState.RUNNING || snap.vpnState == SubState.STARTING
        viewModelScope.launch {
            if (!snap.running) configStore.setAutoMode(false)
            if (activeNow) {
                configStore.setVpnEnabled(false)
                if (!cfg.dpiEnabled && !cfg.tgwsEnabled) {
                    vpnController.stop()
                } else {
                    vpnController.reloadIfRunning()
                }
            } else {
                if (cfg.servers.isEmpty()) {
                    _message.value = "Добавьте сервер или подписку"
                    return@launch
                }
                if (!snap.running) {
                    configStore.setDpiEnabled(false)
                    configStore.setTgwsEnabled(false)
                }
                configStore.setVpnEnabled(true)
                if (snap.running) {
                    vpnController.reloadIfRunning()
                } else {
                    onNeedVpnPermission()
                }
            }
        }
    }

    fun setVpnMode(mode: VpnMode) {
        viewModelScope.launch {
            configStore.setVpnMode(mode)
            vpnController.reloadIfRunning()
        }
    }

    fun importInput(raw: String) {
        val text = raw.trim()
        if (text.isEmpty()) return
        viewModelScope.launch {
            _busy.value = true
            _message.value = null
            try {
                val (urls, direct) = SubscriptionParser.parseBatch(text)
                var addedCount = direct.servers.size
                if (direct.servers.isNotEmpty()) {
                    configStore.addServers(direct.servers)
                }
                for (url in urls) {
                    val fetched = fetcher.fetch(url)
                    configStore.replaceSubscription(fetched.subscription, fetched.servers)
                    addedCount += fetched.servers.size
                }
                if (addedCount > 0) {
                    if (config.value.autoMode) {
                        configStore.setVpnEnabled(true)
                    }
                    vpnController.reloadIfRunning()
                    _message.value = null
                    if (snapshot.value.running || config.value.servers.any { it.pingMs == null }) {
                        vpnController.probeServers()
                    }
                } else {
                    _message.value = direct.firstError ?: "Не удалось распознать ни одной ссылки или подписки"
                }
            } catch (t: Throwable) {
                _message.value = t.message ?: "Ошибка импорта"
            } finally {
                _busy.value = false
            }
        }
    }

    fun refreshSubscriptions() {
        val subs = config.value.subscriptions
        if (subs.isEmpty()) return
        viewModelScope.launch {
            _busy.value = true
            _message.value = null
            try {
                for (sub in subs) {
                    val fetched = fetcher.fetch(sub.url, sub.id)
                    configStore.replaceSubscription(fetched.subscription, fetched.servers)
                }
                _message.value = null
                vpnController.reloadIfRunning()
                if (snapshot.value.running || config.value.servers.any { it.pingMs == null }) {
                    vpnController.probeServers()
                }
            } catch (t: Throwable) {
                _message.value = t.message ?: "Не удалось обновить подписки"
            } finally {
                _busy.value = false
            }
        }
    }

    fun removeSubscription(subId: String) {
        viewModelScope.launch {
            configStore.removeSubscription(subId)
            vpnController.reloadIfRunning()
        }
    }

    fun selectServer(serverId: String) {
        viewModelScope.launch {
            configStore.selectServer(serverId)
            vpnController.reloadIfRunning()
        }
    }

    fun loadInstalledApps() {
        viewModelScope.launch {
            _apps.value = appsRepo.listApps()
        }
    }

    fun toggleExcludedApp(pkg: String) {
        viewModelScope.launch {
            configStore.toggleExcludedPackage(pkg)
            vpnController.reloadIfRunning()
        }
    }

    fun clearExcludedApps() {
        viewModelScope.launch {
            configStore.update { it.copy(excludedPackages = emptyList()) }
            vpnController.reloadIfRunning()
        }
    }

    fun addSplitDomain(domain: String) {
        viewModelScope.launch {
            domain.split(',', ';', ' ').forEach { part ->
                val clean = part.trim()
                if (clean.isNotEmpty()) configStore.addSplitDomain(clean)
            }
            vpnController.reloadIfRunning()
        }
    }

    fun removeSplitDomain(domain: String) {
        viewModelScope.launch {
            configStore.removeSplitDomain(domain)
            vpnController.reloadIfRunning()
        }
    }

    fun clearSplitDomains() {
        viewModelScope.launch {
            configStore.update { it.copy(splitDomains = emptyList()) }
            vpnController.reloadIfRunning()
        }
    }

    fun probeBestServer() {
        vpnController.probeServers()
    }

    fun applyRecommendedApps() {
        viewModelScope.launch {
            val loaded = appsRepo.listApps()
            _apps.value = loaded
            configStore.applyRecommendedExclusions(loaded.mapTo(HashSet()) { it.packageName })
            vpnController.reloadIfRunning()
        }
    }
}
