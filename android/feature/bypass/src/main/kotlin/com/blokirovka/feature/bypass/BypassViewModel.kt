package com.blokirovka.feature.bypass

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.blokirovka.core.data.ConfigStore
import com.blokirovka.core.model.AppConfig
import com.blokirovka.core.model.EngineSnapshot
import com.blokirovka.core.model.DpiPresets
import com.blokirovka.core.model.SubState
import com.blokirovka.engine.vpn.TgWsCrypto
import com.blokirovka.engine.vpn.VpnController
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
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

    internal var zapretTab = 0
    internal var tgwsTab = 0

    private var dpiArgsSave: Job? = null
    private var portSave: Job? = null
    private var workerSave: Job? = null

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
        dpiArgsSave?.cancel()
        dpiArgsSave = viewModelScope.launch {
            delay(650)
            val cfg = configStore.current()
            if (args == cfg.dpiCustomArgs) return@launch
            configStore.setDpiCustomArgs(args)
            val preset = snapshot.value.activeDpiPreset ?: cfg.dpiPresetId
            if (cfg.dpiEnabled && preset == DpiPresets.CUSTOM_ID) vpnController.reloadIfRunning()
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

    fun setTgwsPort(value: String) {
        portSave?.cancel()
        val port = value.toIntOrNull()?.takeIf { it in 1024..65535 } ?: return
        portSave = viewModelScope.launch {
            delay(650)
            if (configStore.current().tgwsPort == port) return@launch
            configStore.setTgwsConfig(port = port)
            vpnController.reloadIfRunning()
        }
    }

    fun setTgwsWorker(value: String) {
        workerSave?.cancel()
        val worker = value.trim().lowercase()
        if (!isWorkerInputValid(worker)) return
        workerSave = viewModelScope.launch {
            delay(650)
            if (configStore.current().tgwsWorkerDomain == worker) return@launch
            configStore.setTgwsConfig(workerDomain = worker)
            vpnController.reloadIfRunning()
        }
    }

    fun isWorkerInputValid(value: String): Boolean {
        val domain = value.trim()
        return domain.isEmpty() || (domain.length <= 253 && '.' in domain &&
            domain.split('.').all { label ->
                label.length in 1..63 && label.first().isLetterOrDigit() && label.last().isLetterOrDigit() &&
                    label.all { it.isLetterOrDigit() || it == '-' }
            })
    }

    fun setTgwsVpnFallback(enabled: Boolean) {
        viewModelScope.launch {
            configStore.setTgwsConfig(useVpnFallback = enabled)
            vpnController.reloadIfRunning()
        }
    }

    fun setAutoVpnTelegramOnMobile(enabled: Boolean) {
        viewModelScope.launch {
            configStore.setTgwsConfig(autoVpnTelegramOnMobile = enabled)
            vpnController.reloadIfRunning()
        }
    }

    fun telegramProxyUri(port: Int, secretHex: String): String =
        TgWsCrypto.buildTelegramProxyUri(port, secretHex)
}
