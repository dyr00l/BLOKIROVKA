package com.blokirovka.app

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.VpnService
import android.widget.RemoteViews
import com.blokirovka.core.data.ConfigStore
import com.blokirovka.engine.vpn.VpnController
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import org.koin.core.component.KoinComponent
import org.koin.core.component.inject

/**
 * Виджет рабочего стола «BLOKIROVKA · Авто» в тёмном стиле ПК-версии.
 */
class BlokirovkaAutoWidgetProvider : AppWidgetProvider(), KoinComponent {
    private val vpnController: VpnController by inject()
    private val configStore: ConfigStore by inject()

    override fun onUpdate(
        context: Context,
        appWidgetManager: AppWidgetManager,
        appWidgetIds: IntArray,
    ) {
        val snap = vpnController.snapshot.value
        for (id in appWidgetIds) {
            updateWidget(context, appWidgetManager, id, snap.running, snap.auto)
        }
    }

    override fun onReceive(context: Context, intent: Intent) {
        super.onReceive(context, intent)
        if (intent.action == ACTION_TOGGLE_AUTO) {
            val pendingResult = goAsync()
            CoroutineScope(SupervisorJob() + Dispatchers.IO).launch {
                try {
                    val running = vpnController.snapshot.value.running
                    if (running) {
                        vpnController.stop()
                    } else {
                        val cfg = configStore.current()
                        configStore.setAutoMode(true)
                        val hasVpn = cfg.vpnEnabled && cfg.servers.isNotEmpty()
                        if (!hasVpn && !cfg.dpiEnabled && !cfg.tgwsEnabled) {
                            configStore.setDpiEnabled(true)
                            configStore.setTgwsEnabled(true)
                        }
                        if (VpnService.prepare(context) == null) {
                            vpnController.start()
                        } else {
                            val launch = Intent(context, MainActivity::class.java).apply {
                                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
                                putExtra(MainActivity.EXTRA_START_AUTO, true)
                            }
                            context.startActivity(launch)
                        }
                    }
                    val snap = vpnController.snapshot.value
                    refreshAll(context, snap.running, snap.auto)
                } finally {
                    pendingResult.finish()
                }
            }
        }
    }

    companion object {
        const val ACTION_TOGGLE_AUTO = "com.blokirovka.action.WIDGET_TOGGLE_AUTO"

        fun refreshAll(context: Context, running: Boolean, auto: Boolean) {
            val manager = AppWidgetManager.getInstance(context) ?: return
            val ids = manager.getAppWidgetIds(ComponentName(context, BlokirovkaAutoWidgetProvider::class.java))
            for (id in ids) {
                updateWidget(context, manager, id, running, auto)
            }
        }

        private fun updateWidget(
            context: Context,
            manager: AppWidgetManager,
            appWidgetId: Int,
            running: Boolean,
            auto: Boolean,
        ) {
            val views = RemoteViews(context.packageName, R.layout.widget_blokirovka_auto)
            val statusText = when {
                running && auto -> "Авто · Активно"
                running -> "Работает вручную"
                else -> "Нажмите для Авто"
            }
            views.setTextViewText(R.id.widget_title, "BLOKIROVKA")
            views.setTextViewText(R.id.widget_subtitle, statusText)
            views.setImageViewResource(
                R.id.widget_icon,
                if (running) R.drawable.ic_blokirovka_tile else R.drawable.ic_blokirovka_tile_locked,
            )
            views.setInt(
                R.id.widget_icon,
                "setColorFilter",
                if (running) 0xFF74D696.toInt() else 0xFF8C93A2.toInt(),
            )
            views.setImageViewResource(
                R.id.widget_dot,
                if (running) R.drawable.bg_widget_dot_on else R.drawable.bg_widget_dot_off,
            )

            val toggleIntent = Intent(context, BlokirovkaAutoWidgetProvider::class.java).apply {
                action = ACTION_TOGGLE_AUTO
            }
            val pending = PendingIntent.getBroadcast(
                context,
                appWidgetId,
                toggleIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
            views.setOnClickPendingIntent(R.id.widget_root, pending)
            manager.updateAppWidget(appWidgetId, views)
        }
    }
}
