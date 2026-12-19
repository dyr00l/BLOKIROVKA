package com.blokirovka.engine.vpn

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.Message
import android.os.Messenger
import androidx.core.content.ContextCompat
import com.blokirovka.core.model.EngineSnapshot
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.serialization.json.Json

/**
 * Клиентский контроллер в UI-процессе для связи с BlokirovkaVpnService (:vpn).
 */
class VpnController(private val context: Context) {
    private val json = Json { ignoreUnknownKeys = true }
    private val _snapshot = MutableStateFlow(EngineSnapshot())
    val snapshot: StateFlow<EngineSnapshot> = _snapshot.asStateFlow()

    private var serviceMessenger: Messenger? = null
    private var bound = false

    private val clientHandler = object : Handler(Looper.getMainLooper()) {
        override fun handleMessage(msg: Message) {
            if (msg.what == BlokirovkaVpnService.MSG_SNAPSHOT) {
                val raw = msg.data.getString(BlokirovkaVpnService.KEY_SNAPSHOT_JSON) ?: return
                runCatching { json.decodeFromString<EngineSnapshot>(raw) }
                    .getOrNull()
                    ?.let { _snapshot.value = it }
            } else {
                super.handleMessage(msg)
            }
        }
    }
    private val clientMessenger = Messenger(clientHandler)

    private val connection = object : ServiceConnection {
        override fun onServiceConnected(name: ComponentName?, service: IBinder?) {
            serviceMessenger = Messenger(service)
            bound = true
            sendIpc(BlokirovkaVpnService.MSG_SUBSCRIBE)
        }

        override fun onServiceDisconnected(name: ComponentName?) {
            serviceMessenger = null
            bound = false
        }
    }

    fun bind() {
        if (bound) return
        val intent = Intent(context, BlokirovkaVpnService::class.java)
        context.bindService(intent, connection, Context.BIND_AUTO_CREATE)
    }

    fun start() {
        val intent = Intent(context, BlokirovkaVpnService::class.java).setAction(BlokirovkaVpnService.ACTION_START)
        ContextCompat.startForegroundService(context, intent)
        bind()
    }

    fun stop() {
        if (!sendIpc(BlokirovkaVpnService.MSG_STOP)) {
            val intent = Intent(context, BlokirovkaVpnService::class.java).setAction(BlokirovkaVpnService.ACTION_STOP)
            context.startService(intent)
        }
    }

    fun reloadIfRunning() {
        if (_snapshot.value.running) {
            sendIpc(BlokirovkaVpnService.MSG_RELOAD)
        }
    }

    fun repair() {
        if (!sendIpc(BlokirovkaVpnService.MSG_REPAIR)) {
            val intent = Intent(context, BlokirovkaVpnService::class.java).setAction(BlokirovkaVpnService.ACTION_REPAIR)
            ContextCompat.startForegroundService(context, intent)
            bind()
        }
    }

    fun probeServers() {
        if (!sendIpc(BlokirovkaVpnService.MSG_PROBE_SERVERS)) {
            val intent = Intent(context, BlokirovkaVpnService::class.java).setAction(BlokirovkaVpnService.ACTION_PROBE_SERVERS)
            context.startService(intent)
            bind()
        }
    }

    fun probeDpi() {
        if (!sendIpc(BlokirovkaVpnService.MSG_PROBE_DPI)) {
            val intent = Intent(context, BlokirovkaVpnService::class.java).setAction(BlokirovkaVpnService.ACTION_PROBE_DPI)
            context.startService(intent)
            bind()
        }
    }

    fun clearLogs() {
        sendIpc(BlokirovkaVpnService.MSG_CLEAR_LOGS)
    }

    private fun sendIpc(what: Int): Boolean {
        val m = serviceMessenger ?: return false
        val msg = Message.obtain(null, what).apply { replyTo = clientMessenger }
        return runCatching { m.send(msg); true }.getOrDefault(false)
    }
}
