package com.blokirovka.feature.settings

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.blokirovka.core.data.ConfigStore
import com.blokirovka.core.model.AppConfig
import com.blokirovka.core.model.AppLanguage
import com.blokirovka.core.model.EngineSnapshot
import com.blokirovka.core.model.NavBarStyle
import com.blokirovka.core.model.UiSkin
import com.blokirovka.engine.vpn.VpnController
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch

class SettingsViewModel(
    private val configStore: ConfigStore,
    private val vpnController: VpnController,
) : ViewModel() {
    val config: StateFlow<AppConfig> = configStore.config.stateIn(
        viewModelScope,
        SharingStarted.WhileSubscribed(5_000),
        AppConfig(),
    )

    val snapshot: StateFlow<EngineSnapshot> = vpnController.snapshot

    internal var settingsTab = 0

    fun setLanguage(lang: AppLanguage) {
        viewModelScope.launch {
            configStore.setLanguage(lang)
        }
    }

    fun setHapticsEnabled(enabled: Boolean) {
        viewModelScope.launch { configStore.setHapticsEnabled(enabled) }
    }

    fun setNavBarStyle(style: NavBarStyle) {
        viewModelScope.launch {
            configStore.setNavBarStyle(style)
        }
    }

    fun setUiSkin(skin: UiSkin) {
        viewModelScope.launch {
            configStore.setUiSkin(skin)
        }
    }

    fun setAiSmartDnsEnabled(enabled: Boolean) {
        viewModelScope.launch {
            configStore.setAiSmartDnsEnabled(enabled)
            vpnController.reloadIfRunning()
        }
    }

    fun clearLogs() {
        vpnController.clearLogs()
    }
}
