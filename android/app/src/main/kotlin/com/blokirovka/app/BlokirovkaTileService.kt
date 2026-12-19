package com.blokirovka.app

import android.app.PendingIntent
import android.content.Intent
import android.graphics.drawable.Icon
import android.net.VpnService
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import com.blokirovka.core.data.ConfigStore
import com.blokirovka.engine.vpn.VpnController
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch
import org.koin.core.component.KoinComponent
import org.koin.core.component.inject

/**
 * Плитка быстрых настроек в верхней шторке Android: включает/выключает режим Авто BLOKIROVKA.
 */
class BlokirovkaTileService : TileService(), KoinComponent {
    private val vpnController: VpnController by inject()
    private val configStore: ConfigStore by inject()
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var listenJob: Job? = null

    override fun onStartListening() {
        super.onStartListening()
        refreshTile()
        listenJob?.cancel()
        listenJob = scope.launch {
            vpnController.snapshot.collectLatest {
                refreshTile()
            }
        }
    }

    override fun onStopListening() {
        listenJob?.cancel()
        listenJob = null
        super.onStopListening()
    }

    override fun onDestroy() {
        scope.cancel()
        super.onDestroy()
    }

    @Suppress("DEPRECATION")
    override fun onClick() {
        super.onClick()
        val running = vpnController.snapshot.value.running
        if (running) {
            vpnController.stop()
            refreshTile()
            return
        }

        scope.launch(Dispatchers.IO) {
            val cfg = configStore.current()
            configStore.setAutoMode(true)
            val hasVpn = cfg.vpnEnabled && cfg.servers.isNotEmpty()
            if (!hasVpn && !cfg.dpiEnabled && !cfg.tgwsEnabled) {
                configStore.setDpiEnabled(true)
                configStore.setTgwsEnabled(true)
            }
            val prepare = VpnService.prepare(this@BlokirovkaTileService)
            if (prepare == null) {
                vpnController.start()
            } else {
                val launch = Intent(this@BlokirovkaTileService, MainActivity::class.java).apply {
                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
                    putExtra(MainActivity.EXTRA_START_AUTO, true)
                }
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                    val pi = PendingIntent.getActivity(
                        this@BlokirovkaTileService,
                        101,
                        launch,
                        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                    )
                    startActivityAndCollapse(pi)
                } else {
                    startActivityAndCollapse(launch)
                }
            }
            refreshTile()
        }
    }

    private fun refreshTile() {
        val tile = qsTile ?: return
        val snap = vpnController.snapshot.value
        tile.label = "BLOKIROVKA"
        tile.icon = Icon.createWithResource(
            this,
            if (snap.running) R.drawable.ic_blokirovka_tile else R.drawable.ic_blokirovka_tile_locked,
        )
        tile.state = if (snap.running) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            tile.subtitle = when {
                snap.running && snap.auto -> "Авто · Активно"
                snap.running -> "Активно"
                else -> "Авто"
            }
        }
        tile.updateTile()
    }
}
