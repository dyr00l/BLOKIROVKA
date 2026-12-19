package com.blokirovka.feature.home

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.blokirovka.core.data.ConfigStore
import com.blokirovka.core.model.AppConfig
import com.blokirovka.core.model.EngineSnapshot
import com.blokirovka.core.model.SubState
import com.blokirovka.engine.vpn.VpnController
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch

class HomeViewModel(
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

    fun toggleVpnCard(
        onNeedVpnPermission: () -> Unit,
        onNoServer: () -> Unit,
    ) {
        val cfg = config.value
        if (cfg.servers.isEmpty()) {
            onNoServer()
            return
        }
        val snap = snapshot.value
        val activeNow = snap.vpnState == SubState.RUNNING || snap.vpnState == SubState.STARTING
        viewModelScope.launch {
            if (!snap.running) configStore.setAutoMode(false)
            if (activeNow) {
                configStore.setVpnEnabled(false)
                val dpiWillRun = cfg.dpiEnabled
                val tgWillRun = cfg.tgwsEnabled
                if (!dpiWillRun && !tgWillRun) {
                    vpnController.stop()
                } else {
                    vpnController.reloadIfRunning()
                }
            } else {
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

    fun toggleDpiCard(onNeedVpnPermission: () -> Unit) {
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

    fun toggleTgwsCard(onNeedVpnPermission: () -> Unit) {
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

    fun toggleAutoPill(onNeedVpnPermission: () -> Unit) {
        val cfg = config.value
        val snap = snapshot.value
        viewModelScope.launch {
            if (snap.running && cfg.autoMode) {
                configStore.setAutoMode(false)
                vpnController.reloadIfRunning()
            } else {
                configStore.setAutoMode(true)
                if (snap.running) {
                    vpnController.reloadIfRunning()
                } else {
                    if (cfg.servers.isNotEmpty()) configStore.setVpnEnabled(true)
                    configStore.setDpiEnabled(true)
                    configStore.setTgwsEnabled(true)
                    onNeedVpnPermission()
                }
            }
        }
    }

    fun repair() {
        vpnController.repair()
    }
}
