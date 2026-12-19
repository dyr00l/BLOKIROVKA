package com.blokirovka.feature.bypass

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.blokirovka.core.data.ConfigStore
import com.blokirovka.core.model.AppConfig
import com.blokirovka.core.model.EngineSnapshot
import com.blokirovka.core.model.SubState
import com.blokirovka.engine.vpn.TgWsCrypto
import com.blokirovka.engine.vpn.VpnController
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch

class BypassViewModel(
    private val configStore: ConfigStore,
    private val vpnController: VpnController,
) : ViewModel() {
    val config: StateFlow<AppConfig> = configStore.config.stateIn(
        viewModelScope,
        SharingStarted.WhileSubscribed(5_000),
        AppConfig(),
    )

    val snapshot: StateFlow<EngineSnapshot> = vpnController.snapshot

    init {
        viewModelScope.launch {
            configStore.ensureTgwsSecret()
        }
    }

    fun toggleDpi(onNeedVpnPermission: () -> Unit) {
        val cfg = config.value
        val snap = snapshot.value
        val activeNow = snap.dpiState == SubState.RUNNING || snap.dpiState == SubState.STARTING
        viewModelScope.launch {
            if (!snap.running) configStore.setAutoMode(false)
            if (activeNow) {
                configStore.setDpiEnabled(false)
                val vpnWillRun = cfg.vpnEnabled && cfg.servers.isNotEmpty()
                if (!vpnWillRun && !cfg.tgwsEnabled) {
                    vpnController.stop()
                } else {
                    vpnController.reloadIfRunning()
                }
            } else {
                if (!snap.running) {
                    configStore.setVpnEnabled(false)
                    configStore.setTgwsEnabled(false)
                }
                configStore.setDpiEnabled(true)
                if (snap.running) {
                    vpnController.reloadIfRunning()
                } else {
                    onNeedVpnPermission()
                }
            }
        }
    }

    fun toggleTgws(onNeedVpnPermission: () -> Unit) {
        val cfg = config.value
        val snap = snapshot.value
        val activeNow = snap.tgwsState == SubState.RUNNING || snap.tgwsState == SubState.STARTING
        viewModelScope.launch {
            if (!snap.running) configStore.setAutoMode(false)
            if (activeNow) {
                configStore.setTgwsEnabled(false)
                val vpnWillRun = cfg.vpnEnabled && cfg.servers.isNotEmpty()
                if (!vpnWillRun && !cfg.dpiEnabled) {
                    vpnController.stop()
                } else {
                    vpnController.reloadIfRunning()
                }
            } else {
                if (!snap.running) {
                    configStore.setVpnEnabled(false)
                    configStore.setDpiEnabled(false)
                }
                configStore.setTgwsEnabled(true)
                if (snap.running) {
                    vpnController.reloadIfRunning()
                } else {
                    onNeedVpnPermission()
                }
            }
        }
    }

    fun setDpiEnabled(enabled: Boolean) {
        viewModelScope.launch {
            configStore.setDpiEnabled(enabled)
            vpnController.reloadIfRunning()
        }
    }

    fun selectDpiPreset(presetId: String) {
        viewModelScope.launch {
            configStore.setDpiPreset(presetId)
            vpnController.reloadIfRunning()
        }
    }

    fun setDpiCustomArgs(args: String) {
        viewModelScope.launch {
            configStore.setDpiCustomArgs(args)
            vpnController.reloadIfRunning()
        }
    }

    fun addDpiDomain(domain: String) {
        viewModelScope.launch {
            domain.split(',', ';', ' ').forEach { part ->
                val clean = part.trim()
                if (clean.isNotEmpty()) configStore.addDpiDomain(clean)
            }
            vpnController.reloadIfRunning()
        }
    }

    fun removeDpiDomain(domain: String) {
        viewModelScope.launch {
            configStore.removeDpiDomain(domain)
            vpnController.reloadIfRunning()
        }
    }

    fun resetDpiDomains() {
        viewModelScope.launch {
            configStore.resetDpiDomains()
            vpnController.reloadIfRunning()
        }
    }

    fun clearBestDpiByNetwork() {
        viewModelScope.launch {
            configStore.clearBestDpiByNetwork()
        }
    }

    fun probeDpi() {
        vpnController.probeDpi()
    }

    fun setTgwsEnabled(enabled: Boolean) {
        viewModelScope.launch {
            configStore.setTgwsEnabled(enabled)
            vpnController.reloadIfRunning()
        }
    }

    fun setTgwsPreset(presetId: String) {
        viewModelScope.launch {
            configStore.setTgwsPreset(presetId)
        }
    }

    fun saveTgwsSettings(portText: String, workerDomain: String, useVpnFallback: Boolean) {
        val port = portText.trim().toIntOrNull()?.coerceIn(1024, 65535) ?: 10801
        viewModelScope.launch {
            configStore.setTgwsConfig(
                port = port,
                workerDomain = workerDomain.trim(),
                useVpnFallback = useVpnFallback,
            )
            vpnController.reloadIfRunning()
        }
    }

    fun setAutoVpnTelegramOnMobile(enabled: Boolean) {
        viewModelScope.launch {
            configStore.setTgwsConfig(autoVpnTelegramOnMobile = enabled)
            vpnController.reloadIfRunning()
        }
    }

    fun regenerateTgwsSecret() {
        viewModelScope.launch {
            configStore.regenerateTgwsSecret()
            vpnController.reloadIfRunning()
        }
    }

    fun telegramProxyUri(port: Int, secretHex: String): String =
        TgWsCrypto.buildTelegramProxyUri(port, secretHex)
}
