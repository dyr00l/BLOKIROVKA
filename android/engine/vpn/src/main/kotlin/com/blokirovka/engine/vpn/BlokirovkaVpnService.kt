package com.blokirovka.engine.vpn

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.net.VpnService
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.Message
import android.os.Messenger
import android.os.ParcelFileDescriptor
import androidx.core.app.NotificationCompat
import com.blokirovka.core.data.ConfigStore
import com.blokirovka.core.model.AppConfig
import com.blokirovka.core.model.ServerEntry
import com.blokirovka.core.model.isWhitelist
import com.blokirovka.core.model.DpiPresets
import com.blokirovka.core.model.EngineSnapshot
import com.blokirovka.core.model.SubState
import com.blokirovka.core.model.VpnMode
import hev.htproxy.TProxyService
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import java.io.File
import java.net.Inet4Address
import java.net.ServerSocket
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CopyOnWriteArraySet

/**
 * Единый фоновый сервис BLOKIROVKA в процессе `:vpn`.
 * Оркестрирует TUN (VpnService + hev-socks5-tunnel) -> sing-box,
 * локальный ByeDPI (libciadpi.so) и встроенный MTProto-прокси TgWsProxy.
 */
class BlokirovkaVpnService : VpnService() {
    companion object {
        const val ACTION_START = "com.blokirovka.action.START"
        const val ACTION_STOP = "com.blokirovka.action.STOP"
        const val ACTION_RELOAD = "com.blokirovka.action.RELOAD"
        const val ACTION_REPAIR = "com.blokirovka.action.REPAIR"
        const val ACTION_PROBE_SERVERS = "com.blokirovka.action.PROBE_SERVERS"
        const val ACTION_PROBE_DPI = "com.blokirovka.action.PROBE_DPI"

        const val MSG_SUBSCRIBE = 1
        const val MSG_UNSUBSCRIBE = 2
        const val MSG_START = 3
        const val MSG_STOP = 4
        const val MSG_RELOAD = 5
        const val MSG_REPAIR = 6
        const val MSG_PROBE_SERVERS = 7
        const val MSG_PROBE_DPI = 8
        const val MSG_CLEAR_LOGS = 9
        const val MSG_SNAPSHOT = 100
        const val KEY_SNAPSHOT_JSON = "snapshot_json"

        private const val CHANNEL_ID = "blokirovka_vpn_channel"
        private const val NOTIF_ID = 401
        private const val MAX_LOGS = 100
    }

    private val json = Json { ignoreUnknownKeys = true; encodeDefaults = true }
    private val serviceScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val engineMutex = Mutex()
    private val repairMutex = Mutex()
    private val subscribers = CopyOnWriteArraySet<Messenger>()
    private val logLines = ArrayDeque<String>(MAX_LOGS)

    private lateinit var configStore: ConfigStore
    private var tunFd: ParcelFileDescriptor? = null
    private var xhttpBridge: XhttpBridge? = null
    private var singBoxProcess: Process? = null
    private var lastSingBoxConfigFile: File? = null
    private var byeDpiRunner: ByeDpiRunner? = null
    private var dpiFallback: DpiFallback? = null
    private var directFallback: DpiFallback? = null
    private var appliedConfig: AppConfig? = null
    private var activeTelegramRoute = false
    @Volatile private var activeVpnUpstream = false
    private var tgWsServer: TgWsProxyServer? = null
    private var statsJob: Job? = null
    private var healthJob: Job? = null
    private var wifiAudioRoute: Pair<Network, String>? = null
    private var wifiAudioBridge: XhttpBridge? = null
    private var serviceNetwork: Network? = null
    private var serviceRoutes: Map<ServiceRoute, String> = emptyMap()
    private var serviceProbeNetwork: Network? = null
    private val serviceFailures = mutableMapOf<ServiceRoute, Int>()
    private val serviceBridges = mutableMapOf<String, XhttpBridge>()
    @Volatile private var wifiTelegramVpnFirst = false
    @Volatile private var mobileVpnServices: Set<String> = emptySet()
    @Volatile private var mobileServerId: String? = null
    @Volatile private var lastWorkingMobileId: String? = null
    private var mobileSelectionJob: Job? = null
    private var lastPartialSearchMs = -90_000L
    private var lastMobileSelection: Pair<Network, Long>? = null
    private var tunShape: Triple<Boolean, Boolean, List<String>>? = null
    private var probeJob: Job? = null
    private var networkDebounceJob: Job? = null
    private var networkCallback: ConnectivityManager.NetworkCallback? = null
    private val availableNetworks = ConcurrentHashMap<Network, NetworkCapabilities>()

    @Volatile
    private var isForegroundActive: Boolean = false

    @Volatile
    private var activeMobileTgVpn: Boolean = false

    @Volatile
    private var lastPrimaryNetwork: Network? = null

    @Volatile
    private var engineStartedAtMs: Long = 0L

    @Volatile
    private var currentNetworkKey: String = "wifi"

    @Volatile
    private var engineNetwork: Pair<Network?, String>? = null

    @Volatile
    private var activeSingBoxPort: Int = 0

    @Volatile
    private var activeDpiPresetId: String? = null

    @Volatile
    private var activeSystemDnsIp: String = "77.88.8.8"

    @Volatile
    private var cachedSmartDns: Triple<Network?, Long, SmartDnsRoute?>? = null

    @Volatile
    private var activeSmartDns: SmartDnsRoute? = null

    @Volatile
    private var snapshot = EngineSnapshot()

    private val incomingHandler = object : Handler(Looper.getMainLooper()) {
        override fun handleMessage(msg: Message) {
            when (msg.what) {
                MSG_SUBSCRIBE -> msg.replyTo?.let {
                    subscribers.add(it)
                    sendSnapshotTo(it)
                }
                MSG_UNSUBSCRIBE -> msg.replyTo?.let { subscribers.remove(it) }
                MSG_START -> serviceScope.launch { startEngine() }
                MSG_STOP -> serviceScope.launch { stopEngine() }
                MSG_RELOAD -> serviceScope.launch { reloadEngine() }
                MSG_REPAIR -> serviceScope.launch { repairEngine() }
                MSG_PROBE_SERVERS -> launchServerProbe()
                MSG_PROBE_DPI -> launchDpiProbe()
                MSG_CLEAR_LOGS -> clearLogs()
                else -> super.handleMessage(msg)
            }
        }
    }

    private val messenger = Messenger(incomingHandler)

    override fun onCreate() {
        super.onCreate()
        configStore = ConfigStore(applicationContext)
        ensureNotificationChannel()
        detectInitialNetwork()
        val crashFile = File(filesDir, "last_crash.txt")
        if (crashFile.exists()) {
            runCatching {
                val trace = crashFile.readText().trim().lineSequence().take(6).joinToString(" | ")
                if (trace.isNotEmpty()) appendLog("Последний сбой: $trace")
            }
            runCatching { crashFile.delete() }
        }
    }

    override fun onBind(intent: Intent?): IBinder? =
        if (intent?.action == SERVICE_INTERFACE) super.onBind(intent) else messenger.binder

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val action = intent?.action
        if (action == ACTION_START || action == ACTION_REPAIR || action == null) {
            runCatching { promoteToForeground("Запуск BLOKIROVKA...") }
        }
        when (action) {
            ACTION_STOP -> serviceScope.launch { stopEngine() }
            ACTION_RELOAD -> serviceScope.launch { reloadEngine() }
            ACTION_REPAIR -> serviceScope.launch { repairEngine() }
            ACTION_PROBE_SERVERS -> launchServerProbe()
            ACTION_PROBE_DPI -> launchDpiProbe()
            ACTION_START, null -> serviceScope.launch { startEngine() }
        }
        return START_STICKY
    }

    override fun onRevoke() {
        serviceScope.launch { stopEngine() }
        super.onRevoke()
    }

    override fun onTaskRemoved(rootIntent: Intent?) {
        // Не останавливаем активный VPN/обход при смахивании приложения из списка недавних.
        if (!snapshot.running) {
            super.onTaskRemoved(rootIntent)
        }
    }

    override fun onDestroy() {
        probeJob?.cancel()
        runCatching { stopEngineSyncLocked(removeNotification = true) }
        serviceScope.cancel()
        super.onDestroy()
    }

    private suspend fun reloadEngine() = engineMutex.withLock { reloadEngineLocked() }

    private suspend fun reloadEngineLocked() {
        if (snapshot.running) {
            val cfg = configStore.current()
            if (appliedConfig != null && appliedConfig?.selectedServerId != cfg.selectedServerId) {
                mobileServerId = null
                lastMobileSelection = null
                lastWorkingMobileId = null
            }
            if (reloadVpnRoute(cfg)) return
            TgWsRouting.clearRouteCache()
            promoteToForeground("Переподключение BLOKIROVKA...")
            val previous = appliedConfig
            val keepDpi = cfg.dpiEnabled && byeDpiRunner?.isAlive == true &&
                cfg.effectiveDpiPreset(currentNetworkKey) == activeDpiPresetId &&
                previous?.dpiCustomArgs == cfg.dpiCustomArgs
            val keepTg = previous != null && cfg.tgwsEnabled && tgWsServer != null &&
                previous.tgwsPort == cfg.tgwsPort && previous.tgwsSecret == cfg.tgwsSecret &&
                previous.tgwsWorkerDomain == cfg.tgwsWorkerDomain &&
                previous.tgwsUseVpnFallback == cfg.tgwsUseVpnFallback
            val keepVpn = previous != null && previous.vpnEnabled && cfg.vpnEnabled &&
                snapshot.vpnState == SubState.RUNNING && previous.vpnMode == cfg.vpnMode &&
                previous.resolveServer()?.let { it.id to it.outboundJson } ==
                    cfg.resolveServer()?.let { it.id to it.outboundJson }
            val nextShape = desiredTunShape(cfg)
            val keepTun = tunFd != null && nextShape != null && nextShape == tunShape
            stopEngineSyncLocked(removeNotification = false, keepDpi = keepDpi, keepTg = keepTg,
                keepVpn = keepVpn, keepTun = keepTun)
            startEngineLocked(reconfiguring = true, keepVpn = keepVpn)
        }
    }

    /**
     * Меняем маршрут VPN на том же порту. TUN, ByeDPI и сервер Telegram остаются запущены.
     * При смене сети или топологии нужен полный перезапуск.
     */
    private suspend fun reloadVpnRoute(cfg: AppConfig): Boolean {
        if (serviceRoutes.isNotEmpty() || wifiAudioRoute != null || mobileVpnServices.isNotEmpty() || xhttpBridge != null || cfg.resolveServer()?.usesXhttp == true) return false
        val old = appliedConfig ?: return false
        val previous = singBoxProcess ?: return false
        val file = lastSingBoxConfigFile ?: return false
        val dpiPort = byeDpiRunner?.port ?: return false
        val preset = activeDpiPresetId ?: return false
        if (cfg == old || tunFd == null || desiredTunShape(cfg) != tunShape ||
            !previous.isAlive || activeSystemDnsIp != resolveSystemDnsIpv4() ||
            preset != cfg.effectiveDpiPreset(currentNetworkKey)) return false
        if (cfg.copy(vpnEnabled = old.vpnEnabled, vpnMode = old.vpnMode, selectedServerId = old.selectedServerId,
                autoMode = old.autoMode, servers = old.servers, splitDomains = old.splitDomains) != old) return false

        val selected = cfg.resolveServer()
        val usesSmartDns = cfg.aiSmartDnsEnabled &&
            !(cfg.vpnEnabled && selected != null && cfg.vpnMode == VpnMode.FULL)
        val usedSmartDns = old.aiSmartDnsEnabled &&
            !(old.vpnEnabled && old.resolveServer() != null && old.vpnMode == VpnMode.FULL)
        // Режим SmartDNS меняется вместе с конфигурацией и индикатором.
        if (usesSmartDns != usedSmartDns) return false
        val mobile = currentNetworkKey == "mobile"
        val mobileTelegram = usesMobileTelegramVpn(cfg, selected != null)
        val server = selected.takeIf { cfg.vpnEnabled || mobileTelegram }
        val telegramRoute = mobileTelegram || usesTelegramVpnFallback(cfg, server != null)
        if (cfg.tgwsEnabled && mobileTelegram != activeMobileTgVpn) return false
        val reserve = if (server != null && cfg.autoMode && cfg.vpnEnabled) findFreeLocalPort() else null
        val relay = DpiFallback(dpiPort, reserve)
        val directRelay = reserve?.let { DpiFallback(null, it) }
        val original = file.readText()
        val bin = File(applicationInfo.nativeLibraryDir, "libsingbox.so")
        val log = File(filesDir, "sing-box.log")
        fun launchRouter() = ProcessBuilder(bin.absolutePath, "run", "-c", file.absolutePath)
            .directory(filesDir).redirectErrorStream(true).start()

        val next = SingBoxConfigBuilder.build(cfg, server, activeSingBoxPort, dpiPort,
            activeSystemDnsIp, log.absolutePath, routeTelegramViaVpn = telegramRoute,
            forceEnableProxy = mobileTelegram, dpiPresetId = preset,
            fallbackPort = relay.port, reservePort = reserve, directFirstPort = directRelay?.port,
            aiSmartDnsIp = activeSmartDns?.proxyIp.takeIf { usesSmartDns })
        val previousVpnState = snapshot.vpnState
        if (server != null && cfg.vpnEnabled && previousVpnState == SubState.OFF) {
            updateSnapshot { it.copy(vpnState = SubState.STARTING) }
        }
        singBoxProcess = null
        var replacement: Process? = null
        try {
            previous.destroyForcibly()
            check(previous.waitFor(2, java.util.concurrent.TimeUnit.SECONDS))
            file.writeText(next)
            relay.start(serviceScope)
            directRelay?.start(serviceScope)
            replacement = launchRouter()
            delay(250)
            check(replacement.isAlive)
            singBoxProcess = replacement
            dpiFallback?.close()
            dpiFallback = relay
            directFallback?.close()
            directFallback = directRelay
            activeVpnUpstream = server != null
            activeMobileTgVpn = mobileTelegram
            activeTelegramRoute = telegramRoute
            appliedConfig = cfg
            updateSnapshot {
                it.copy(auto = cfg.autoMode, vpnState = if (cfg.vpnEnabled && server != null) SubState.RUNNING else SubState.OFF,
                    activeServerName = server?.name.takeIf { cfg.vpnEnabled }, errorMessage = null)
            }
            val modules = buildList {
                if (server != null && cfg.vpnEnabled) add("VPN") else if (mobileTelegram) add("Telegram → VPN")
                add("ByeDPI")
                if (tgWsServer != null) add("TgWsProxy")
            }
            promoteToForeground("Активно: ${modules.joinToString(" + ")}")
            appendLog("Маршрут VPN обновлён, ByeDPI и TgWsProxy продолжают работу")
        } catch (error: Exception) {
            replacement?.destroyForcibly()
            relay.close()
            directRelay?.close()
            file.writeText(original)
            singBoxProcess = if (previous.isAlive) previous else launchRouter()
            updateSnapshot { it.copy(vpnState = previousVpnState, errorMessage = "Не удалось обновить маршрут VPN") }
            appendLog("Не удалось обновить маршрут VPN, восстановлен прежний маршрут")
            if (error is kotlinx.coroutines.CancellationException) throw error
        }
        return true
    }

    // Первое включение Zapret отключает IPv6. Пока VPN активен, последующие
    // переключения Zapret сохраняют семейство адресов уже созданного интерфейса.
    private fun desiredTunShape(cfg: AppConfig): Triple<Boolean, Boolean, List<String>>? {
        val server = cfg.resolveServer()
        val upstream = server != null && cfg.vpnEnabled
        if (!upstream && !cfg.dpiEnabled && !cfg.aiSmartDnsEnabled) return null
        return Triple(cfg.dpiEnabled || tunShape?.first == true,
            cfg.tgwsEnabled && !usesMobileTelegramVpn(cfg, server != null) &&
                !usesTelegramVpnFallback(cfg, server != null), cfg.excludedPackages)
    }

    private suspend fun resolveSmartDns(cfg: AppConfig, needVpn: Boolean): SmartDnsRoute? {
        if (!cfg.aiSmartDnsEnabled || (needVpn && cfg.vpnMode == VpnMode.FULL)) return null
        val network = lastPrimaryNetwork ?: findPrimaryNonVpnNetwork()
        val now = android.os.SystemClock.elapsedRealtime()
        val cached = cachedSmartDns
        if (cached != null && cached.first == network) {
            val lifetime = if (cached.third == null) 15_000L else 10 * 60_000L
            if (now - cached.second < lifetime) return cached.third
        }
        val route = SmartDnsProber.probeBest(network, ::appendLog)
        cachedSmartDns = Triple(network, android.os.SystemClock.elapsedRealtime(), route)
        return route
    }

    private fun usesMobileTelegramVpn(cfg: AppConfig, hasServer: Boolean): Boolean =
        currentNetworkKey == "mobile" && cfg.autoMode && cfg.vpnEnabled &&
            cfg.tgwsEnabled && cfg.autoVpnTelegramOnMobile && hasServer

    private fun usesTelegramVpnFallback(cfg: AppConfig, hasServer: Boolean): Boolean =
        cfg.vpnEnabled && cfg.tgwsEnabled && cfg.tgwsUseVpnFallback && hasServer

    private fun diagnoseLocalRoute(): String? {
        val network = lastPrimaryNetwork ?: findPrimaryNonVpnNetwork()
            ?: return "Нет подключения к Wi-Fi или мобильной сети"
        val answers = listOf("www.youtube.com", "discord.com").count { domain ->
            runCatching { network.getAllByName(domain).isNotEmpty() }.getOrDefault(false)
        }
        return if (answers == 0) "DNS сети не разрешает имена YouTube и Discord" else null
    }

    private suspend fun repairEngine() {
        val cfg = configStore.current()
        val mobileNetwork = lastPrimaryNetwork
        if (snapshot.running && currentNetworkKey == "mobile" && mobileNetwork != null &&
            cfg.autoMode && cfg.vpnEnabled && cfg.autoCandidates().size > 1
        ) {
            selectMobileServer(mobileNetwork, tryAnother = true)
            return
        }
        if (!repairMutex.tryLock()) return
        try {
            cachedSmartDns = null
            engineMutex.withLock {
                updateSnapshot { it.copy(repairing = true, repairResult = null, repairFailed = false,
                    probeStatus = "Проверяю YouTube и Discord…") }
                val cfg = configStore.current()
                val localProblem = diagnoseLocalRoute()
                var unavailable = if (localProblem == null) checkMediaRoutes() else emptyList()
                if (unavailable.isNotEmpty() && (cfg.vpnEnabled || cfg.dpiEnabled)) {
                    updateSnapshot { it.copy(probeStatus = "Восстанавливаю соединение…") }
                    val active = cfg.resolveServer()
                    var serverReplaced = false
                    if (cfg.vpnEnabled && active != null && cfg.servers.size > 1 &&
                        ServerProber.probeServerRealTraffic(File(applicationInfo.nativeLibraryDir), cacheDir, active) == null) {
                        val summary = ServerProber.pickBestServer(File(applicationInfo.nativeLibraryDir), cacheDir, cfg,
                            onProgress = { status -> updateSnapshot { it.copy(probeStatus = status) } }, onLog = ::appendLog)
                        configStore.updateServerPings(summary.pingsById)
                        if (!cfg.automaticServer && summary.bestServerId != null) {
                            configStore.selectServer(summary.bestServerId)
                        }
                        serverReplaced = configStore.current().resolveServer()?.id != active.id &&
                            summary.bestServerId != null
                    }
                    when {
                        !snapshot.running -> startEngineLocked()
                        serverReplaced || singBoxProcess?.isAlive == false ||
                            (cfg.dpiEnabled && byeDpiRunner?.isAlive != true) -> reloadEngineLocked()
                        else -> appendLog("Локальные модули работают, повторяю проверку доступности")
                    }
                    updateSnapshot { it.copy(probeStatus = "Повторно проверяю YouTube и Discord…") }
                    unavailable = checkMediaRoutes()
                }
                val result = localProblem ?: if (unavailable.isEmpty()) "YouTube и Discord доступны"
                    else "Не ответили: ${unavailable.joinToString()}"
                appendLog(result)
                updateSnapshot { it.copy(repairResult = result, repairFailed = localProblem != null || unavailable.isNotEmpty(),
                    healthWarning = if (localProblem == null && unavailable.isEmpty()) null else it.healthWarning,
                    lastCheckedAtMs = System.currentTimeMillis()) }
                if (!snapshot.running) {
                    stopForeground(STOP_FOREGROUND_REMOVE)
                    isForegroundActive = false
                    stopSelf()
                } else promoteToForeground(result)
            }
        } catch (error: Exception) {
            if (error is kotlinx.coroutines.CancellationException) throw error
            updateSnapshot { it.copy(repairResult = "Не удалось проверить соединение", repairFailed = true) }
        } finally {
            updateSnapshot { it.copy(repairing = false, probeStatus = null) }
            repairMutex.unlock()
        }
    }

    private suspend fun checkWifiAudio() {
        val cfg = appliedConfig ?: return
        if (currentNetworkKey != "wifi" || !snapshot.running || !cfg.autoMode || !cfg.vpnEnabled ||
            cfg.vpnMode != VpnMode.SPLIT || !cfg.dpiEnabled || activeSingBoxPort == 0) return
        val network = lastPrimaryNetwork ?: findPrimaryNonVpnNetwork() ?: return
        val port = activeSingBoxPort
        val proxy = java.net.Proxy(java.net.Proxy.Type.HTTP, java.net.InetSocketAddress("127.0.0.1", port))
        if (ServerProber.probeSoundCloud(proxy) &&
            (wifiAudioRoute != null || ServerProber.checkSoundCloudPage(proxy))) return
        val previous = wifiAudioRoute?.takeIf { it.first == network }?.second
        val candidates = cfg.autoCandidates().filter { it.id != previous && it.protocol.scheme != "wireguard" }
            .sortedWith(compareByDescending<ServerEntry> { it.id == lastWorkingMobileId }
                .thenByDescending { it.usesXhttp }.thenByDescending { it.id == cfg.resolveServer()?.id })
        suspend fun findAudioServer(servers: List<ServerEntry>): ServerEntry? {
            if (servers.isEmpty()) return null
            return ServerProber.pickMobileServer(
                File(applicationInfo.nativeLibraryDir), cacheDir, servers, null, resolveSystemDnsIpv4(network),
                ServerProber.MobileReachability(false, true), allowEqual = false, onSummary = ::appendLog,
            )
        }
        // Быстрый ответ API другого узла не означает, что он отдаёт аудио.
        val preferred = candidates.firstOrNull { it.id == lastWorkingMobileId }
            ?: candidates.firstOrNull { it.usesXhttp }
        val winner = findAudioServer(listOfNotNull(preferred))
            ?: findAudioServer(candidates.filterNot { it.id == preferred?.id }) ?: return
        serviceScope.launch {
            engineMutex.withLock {
                if (network != lastPrimaryNetwork || port != activeSingBoxPort || !snapshot.running ||
                    currentNetworkKey != "wifi" || cfg != appliedConfig || cfg != configStore.current()) return@withLock
                wifiAudioRoute = network to winner.id
                appendLog("Wi-Fi: SoundCloud зависает, перевожу его на проверенный узел ${winner.name}")
                reloadEngineLocked()
            }
        }
    }

    private suspend fun checkServiceRoutes() {
        val cfg = appliedConfig ?: return
        val network = lastPrimaryNetwork ?: findPrimaryNonVpnNetwork() ?: return
        val port = activeSingBoxPort
        if (!snapshot.running || !cfg.autoMode || !cfg.vpnEnabled || cfg.vpnMode != VpnMode.SPLIT || port == 0) return
        if (currentNetworkKey !in setOf("wifi", "mobile")) return
        val wifi = currentNetworkKey == "wifi"
        val dc = tgWsServer?.lastProductionDc ?: 2
        val telegram = wifi && cfg.tgwsEnabled && cfg.tgwsUseVpnFallback
        val services = ServiceRoute.entries.filter { it != ServiceRoute.TELEGRAM || telegram }
        val checks = kotlinx.coroutines.coroutineScope {
            services.map { service ->
                async { service to ServerProber.checkService(port, service, dc) }
            }.awaitAll().toMap()
        }
        val active = cfg.servers.firstOrNull { it.id == mobileServerId } ?: cfg.resolveServer()
        val candidates = cfg.autoCandidates().filter { it.protocol.scheme != "wireguard" }
            .sortedWith(compareByDescending<ServerEntry> { it.id == lastWorkingMobileId }
                .thenByDescending { it.usesXhttp }.thenByDescending { it.id == active?.id })
        if (serviceProbeNetwork != network) {
            serviceProbeNetwork = network
            serviceFailures.clear()
        }
        val found = linkedMapOf<ServiceRoute, String>()
        for ((service, ok) in checks) {
            if (network != lastPrimaryNetwork || port != activeSingBoxPort) return
            val previous = serviceRoutes[service]
            // На Wi-Fi прямой маршрут Spotify мог обрываться после начала трека.
            val needsMediaRoute = previous == null &&
                (service == ServiceRoute.INSTAGRAM || (wifi && service == ServiceRoute.SPOTIFY))
            if (ok && !needsMediaRoute) {
                serviceFailures.remove(service)
                continue
            }
            val failures = (serviceFailures[service] ?: 0) + 1
            serviceFailures[service] = failures
            if (previous != null && failures < 2) continue
            val winner = ServerProber.findServiceServer(File(applicationInfo.nativeLibraryDir), cacheDir,
                candidates.filter { it.id != previous }, service, dc, resolveSystemDnsIpv4(network))
            if (winner != null) found[service] = winner.id
        }
        serviceScope.launch {
            engineMutex.withLock {
                if (network != lastPrimaryNetwork || port != activeSingBoxPort || !snapshot.running ||
                    cfg != appliedConfig || cfg != configStore.current()) return@withLock
                val preferVpn = telegram && (checks[ServiceRoute.TELEGRAM] == true ||
                    ServiceRoute.TELEGRAM in found || (wifiTelegramVpnFirst && (serviceFailures[ServiceRoute.TELEGRAM] ?: 0) < 2))
                val routeChanged = wifiTelegramVpnFirst != preferVpn
                wifiTelegramVpnFirst = preferVpn
                if (found.isNotEmpty()) {
                    serviceNetwork = network
                    serviceRoutes = serviceRoutes + found
                    found.keys.forEach { serviceFailures.remove(it) }
                    appendLog("Авто: проверенные VPN-маршруты для ${found.keys.joinToString { it.name }}")
                    reloadEngineLocked()
                }
                if (routeChanged) tgWsServer?.reconnectClients()
            }
        }
    }

    private fun startHealthMonitor() {
        healthJob?.cancel()
        healthJob = serviceScope.launch {
            launch {
                delay(750)
                while (isActive) {
                    checkServiceRoutes()
                    delay(30_000)
                }
            }
            if (wifiAudioRoute == null) checkWifiAudio()
            var previousFailures = emptySet<String>()
            var checkedNetwork: Network? = null
            var checkedPort = 0
            var lastReport: List<String> = emptyList()
            while (isActive) {
                delay(if (currentNetworkKey == "mobile") 6_000 else 45_000)
                if (!snapshot.running || !snapshot.auto || snapshot.repairing || activeSingBoxPort == 0 ||
                    lastPrimaryNetwork == null) continue
                val port = activeSingBoxPort
                val network = lastPrimaryNetwork
                if (currentNetworkKey == "mobile" && network != null) selectMobileServer(network)
                if (currentNetworkKey == "wifi") checkWifiAudio()
                val unavailable = checkMediaRoutes()
                if (!snapshot.running || snapshot.repairing || port != activeSingBoxPort || network != lastPrimaryNetwork) continue
                if (checkedNetwork != network || checkedPort != port) {
                    previousFailures = emptySet()
                    checkedNetwork = network
                    checkedPort = port
                }
                val confirmed = previousFailures.intersect(unavailable.toSet())
                previousFailures = unavailable.toSet()
                val failed = confirmed - mobileVpnServices
                if (failed.isNotEmpty() && currentNetworkKey == "mobile" && appliedConfig?.vpnEnabled == true) {
                    serviceScope.launch {
                        engineMutex.withLock {
                            val cfg = configStore.current()
                            if (network != lastPrimaryNetwork || port != activeSingBoxPort || currentNetworkKey != "mobile" ||
                                !snapshot.running || !cfg.autoMode || !cfg.vpnEnabled || cfg.resolveServer() == null ||
                                mobileVpnServices.containsAll(failed)) return@withLock
                            mobileVpnServices += failed
                            appendLog("Мобильная сеть: перевожу ${failed.joinToString()} на VPN после двух отказов")
                            reloadEngineLocked()
                        }
                    }
                }
                if (unavailable.isEmpty()) {
                    if (lastReport.isNotEmpty()) appendLog("Доступ восстановлен: ${lastReport.joinToString()}")
                    lastReport = emptyList()
                    updateSnapshot { it.copy(lastCheckedAtMs = System.currentTimeMillis(), healthWarning = null) }
                } else if (confirmed.isNotEmpty() && confirmed.toList() != lastReport) {
                    lastReport = confirmed.toList()
                    val warning = "Не ответили: ${confirmed.joinToString()}"
                    appendLog(warning)
                    updateSnapshot { it.copy(healthWarning = warning) }
                }
            }
        }
    }

    private fun selectMobileServer(network: Network, tryAnother: Boolean = false) {
        if (mobileSelectionJob?.isActive == true) {
            if (tryAnother) appendLog("Мобильная сеть: подбор VPN-узла уже идёт")
            return
        }
        val now = android.os.SystemClock.elapsedRealtime()
        if (!tryAnother && lastMobileSelection?.let { it.first == network && now - it.second < 15_000L } == true) return
        mobileSelectionJob = serviceScope.launch {
            val cfg = configStore.current()
            if (!cfg.autoMode || !cfg.vpnEnabled || network != (lastPrimaryNetwork ?: findPrimaryNonVpnNetwork())) return@launch
            lastMobileSelection = network to now
            val current = cfg.servers.firstOrNull { it.id == mobileServerId } ?: cfg.resolveServer()
            val port = activeSingBoxPort
            val telegramDc = (tgWsServer?.lastProductionDc ?: 2).takeIf { activeTelegramRoute }
            val candidates = cfg.autoCandidates().filter { it.id != current?.id }
                .sortedWith(compareByDescending<ServerEntry> { it.id == lastWorkingMobileId }
                    .thenByDescending { it.isWhitelist }.thenBy { it.pingMs ?: Int.MAX_VALUE })
            if (candidates.isEmpty()) return@launch
            val currentReachability = if (port > 0 && activeVpnUpstream) {
                val first = ServerProber.probeMobile(port, telegramDc)
                if (first.complete && !tryAnother) return@launch
                if (first.complete || tryAnother) first else {
                    val retry = ServerProber.probeMobile(port, telegramDc)
                    ServerProber.MobileReachability(first.soundCloud || retry.soundCloud, first.telegram || retry.telegram)
                }
            } else ServerProber.MobileReachability(soundCloud = false, telegram = telegramDc == null)
            if (currentReachability.complete && !tryAnother) return@launch
            if (currentReachability.soundCloud && current?.id == lastWorkingMobileId && !tryAnother) {
                // Не запускаем массовую проверку каждые 15 секунд при сбое одного DC.
                if (now - lastPartialSearchMs < 90_000L) return@launch
                lastPartialSearchMs = now
            }
            if (network != lastPrimaryNetwork) return@launch
            appendLog("Мобильная сеть: проверяю другие VPN-узлы (${candidates.size})")
            val winner = ServerProber.pickMobileServer(
                File(applicationInfo.nativeLibraryDir), cacheDir, candidates, telegramDc, resolveSystemDnsIpv4(network),
                currentReachability, allowEqual = tryAnother, onSummary = ::appendLog,
            )
            engineMutex.withLock {
                if (currentNetworkKey != "mobile" || network != lastPrimaryNetwork || !snapshot.running) return@withLock
                val latest = configStore.current()
                if (!latest.autoMode || !latest.vpnEnabled || latest.selectedServerId != cfg.selectedServerId) return@withLock
                if (winner == null) {
                    appendLog("Мобильная сеть: ни один запасной VPN-узел не прошёл проверку")
                    return@withLock
                }
                if (latest.servers.none { it.id == winner.id && it.outboundJson == winner.outboundJson }) return@withLock
                lastPartialSearchMs = android.os.SystemClock.elapsedRealtime()
                lastWorkingMobileId = winner.id
                mobileServerId = winner.id
                appendLog("Мобильная сеть: проверен рабочий VPN-узел ${winner.name}")
                reloadEngineLocked()
            }
        }
    }

    private suspend fun checkMediaRoutes(): List<String> = kotlinx.coroutines.coroutineScope {
        val audioCheck = async(Dispatchers.IO) { checkSoundCloudAudioRoute() }
        val port = activeSingBoxPort
        val network = lastPrimaryNetwork ?: findPrimaryNonVpnNetwork()
        mapOf("YouTube" to ("https://www.youtube.com/generate_204" to 204),
            "Discord" to ("https://discord.com/api/v10/gateway" to 200)).map { (name, target) ->
            async(Dispatchers.IO) {
                val ok = runCatching {
                    val url = java.net.URI(target.first).toURL()
                    if (port > 0) {
                        val addresses = network?.getAllByName(url.host) ?: java.net.InetAddress.getAllByName(url.host)
                        val ip = addresses.filterIsInstance<Inet4Address>().firstOrNull()?.hostAddress
                        return@runCatching ip != null && DpiStrategyProber.probeHttpsViaSocks5(
                            port, ip, url.host, 443, 5000,
                        ) != null
                    }
                    val connection = url.openConnection(java.net.Proxy.NO_PROXY) as java.net.HttpURLConnection
                    try {
                        connection.connectTimeout = 5000
                        connection.readTimeout = 5000
                        connection.instanceFollowRedirects = false
                        connection.responseCode == target.second
                    } finally {
                        connection.disconnect()
                    }
                }.getOrDefault(false)
                name.takeUnless { ok }
            }
        }.awaitAll().filterNotNull() + listOfNotNull("SoundCloud".takeUnless { audioCheck.await() })
    }

    private suspend fun checkSoundCloudAudioRoute(): Boolean {
        val port = activeSingBoxPort
        if (currentNetworkKey != "mobile" || port <= 0) return true
        val proxy = java.net.Proxy(java.net.Proxy.Type.HTTP, java.net.InetSocketAddress("127.0.0.1", port))
        return ServerProber.probeSoundCloud(proxy)
    }

    private suspend fun startEngine() = engineMutex.withLock {
        startEngineLocked()
    }

    private suspend fun startEngineLocked(reconfiguring: Boolean = false, keepVpn: Boolean = false) {
        if (!reconfiguring && (snapshot.running || snapshot.vpnState == SubState.STARTING ||
                snapshot.dpiState == SubState.STARTING)) {
            return
        }

        val startingNetwork = detectInitialNetwork() to currentNetworkKey
        configStore.ensureDefaultRulesRevision()
        val secret = configStore.ensureTgwsSecret()
        val cfg = configStore.current()
        val isMobile = currentNetworkKey == "mobile"
        if (!isMobile || !cfg.autoMode || !cfg.vpnEnabled) {
            mobileVpnServices = emptySet()
            mobileServerId = null
            if (!cfg.autoMode || !cfg.vpnEnabled) lastWorkingMobileId = null
        } else {
            // Лента и подписанные аудиопотоки могут отказывать, хотя публичная
            // проба CDN отвечает. На мобильной сети ведём весь SoundCloud через VPN.
            mobileVpnServices = mobileVpnServices + "SoundCloud"
            if (mobileServerId == null && lastWorkingMobileId != null) {
                mobileServerId = cfg.autoCandidates().firstOrNull { it.id == lastWorkingMobileId }?.id
            }
        }
        val server = cfg.servers.firstOrNull { it.id == mobileServerId } ?: cfg.resolveServer()
        val needVpn = cfg.vpnEnabled && server != null
        val autoMobileTgVpn = usesMobileTelegramVpn(cfg, server != null)
        val routeTgViaVpn = autoMobileTgVpn || usesTelegramVpnFallback(cfg, needVpn)
        val needDpi = cfg.dpiEnabled
        val needTgws = cfg.tgwsEnabled
        val needAiSmartDns = cfg.aiSmartDnsEnabled && !(needVpn && cfg.vpnMode == VpnMode.FULL)
        val nextTunShape = desiredTunShape(cfg)
        activeMobileTgVpn = autoMobileTgVpn
        activeTelegramRoute = routeTgViaVpn
        activeVpnUpstream = needVpn

        if (!needVpn && !needDpi && !needTgws && !needAiSmartDns) {
            updateSnapshot {
                it.copy(
                    running = false,
                    vpnState = SubState.ERROR,
                    errorMessage = "Добавьте VPN-сервер или включите ByeDPI / TgWsProxy",
                )
            }
            appendLog("Ошибка запуска: не выбран VPN-сервер и выключены модули обхода")
            runCatching { stopForeground(STOP_FOREGROUND_REMOVE) }
            isForegroundActive = false
            stopSelf()
            return
        }

        updateSnapshot {
            it.copy(
                running = reconfiguring && (keepVpn || byeDpiRunner != null || tgWsServer != null),
                auto = cfg.autoMode,
                vpnState = when {
                    keepVpn -> SubState.RUNNING
                    cfg.vpnEnabled && needVpn -> SubState.STARTING
                    else -> SubState.OFF
                },
                dpiState = if (byeDpiRunner != null) SubState.RUNNING else if (needDpi) SubState.STARTING else SubState.OFF,
                tgwsState = if (tgWsServer != null) SubState.RUNNING else if (needTgws) SubState.STARTING else SubState.OFF,
                errorMessage = null,
            )
        }

        try {
            promoteToForeground("Запуск модулей BLOKIROVKA...")

            if (isMobile && cfg.tgwsEnabled && cfg.autoVpnTelegramOnMobile && server == null) {
                appendLog("Мобильная сеть: добавьте VPN-сервер для автоматического переключения Telegram на VPN")
            } else if (autoMobileTgVpn && server != null) {
                appendLog("Мобильная сеть: Telegram автоматически переключён на VPN (${server.name})")
            }

            var dpiPort: Int? = null
            var chosenPresetId: String? = null
            if (needDpi && byeDpiRunner != null) {
                chosenPresetId = activeDpiPresetId
                dpiPort = byeDpiRunner?.port
            } else if (needDpi) {
                chosenPresetId = cfg.effectiveDpiPreset(currentNetworkKey)
                val args = DpiPresets.resolveArgs(chosenPresetId, cfg.dpiCustomArgs)
                val freeDpiPort = findFreeLocalPort()
                val runner = ByeDpiRunner(
                    nativeLibDir = File(applicationInfo.nativeLibraryDir),
                    workDir = filesDir,
                    scope = serviceScope,
                    onLog = ::appendLog,
                )
                appendLog("Запуск ByeDPI (${DpiPresets.find(chosenPresetId).nameRu}) на 127.0.0.1:$freeDpiPort")
                runner.start(freeDpiPort, args)
                if (!runner.waitReady()) {
                    runner.stop()
                    throw IllegalStateException("ByeDPI не запустился на порту $freeDpiPort")
                }
                byeDpiRunner = runner
                dpiPort = freeDpiPort
                activeDpiPresetId = chosenPresetId
            }

            var sbPort = 0
            val sbLogFile = File(filesDir, "sing-box.log").apply { writeText("") }
            if (needAiSmartDns) {
                val privateDnsMode = runCatching {
                    android.provider.Settings.Global.getString(contentResolver, "private_dns_mode")
                }.getOrNull()
                if (privateDnsMode == "hostname") {
                    appendLog("Внимание: в Android включён ручной Частный DNS — отключите его для стабильной работы SmartDNS и Gemini")
                }
            }
            val smartDns = resolveSmartDns(cfg, needVpn)
            activeSmartDns = smartDns
            if (needVpn || needDpi || needAiSmartDns) {
                sbPort = if (tunFd != null) activeSingBoxPort else findFreeLocalPort()
                activeSingBoxPort = sbPort
                val sbConfigFile = File(filesDir, "sing-box.json")
                val hevConfigFile = File(filesDir, "hev-tunnel.yml")

                val systemDnsIp = resolveSystemDnsIpv4()
                activeSystemDnsIp = systemDnsIp
                appendLog("Системный DNS (IPv4): $systemDnsIp")

                val reservePort = if (needVpn && cfg.vpnEnabled && cfg.autoMode) {
                    findFreeLocalPort()
                } else null
                // Целый ClientHello для ByeDPI нужен и в режиме без VPN-сервера.
                if (dpiPort != null) {
                    dpiFallback = DpiFallback(dpiPort, reservePort).also { it.start(serviceScope) }
                }
                directFallback = reservePort?.let { DpiFallback(null, it).also { relay -> relay.start(serviceScope) } }
                if (needVpn && server != null && server.usesXhttp) {
                    xhttpBridge = XhttpBridge.start(File(applicationInfo.nativeLibraryDir), server)
                    appendLog("Подключён транспорт XHTTP")
                }
                val wifiServer = wifiAudioRoute?.takeIf {
                    currentNetworkKey == "wifi" && cfg.autoMode && needVpn && cfg.vpnMode == VpnMode.SPLIT &&
                        it.first == findPrimaryNonVpnNetwork()
                }?.let { route -> cfg.autoCandidates().firstOrNull { it.id == route.second } }
                if (wifiServer == null) wifiAudioRoute = null
                val audioOutbound = when {
                    wifiServer == null -> null
                    wifiServer.id == server?.id -> xhttpBridge?.localServer ?: server
                    wifiServer.usesXhttp -> XhttpBridge.start(File(applicationInfo.nativeLibraryDir), wifiServer)
                        .also { wifiAudioBridge = it }.localServer
                    else -> wifiServer
                }
                val currentNetwork = findPrimaryNonVpnNetwork()
                if (serviceNetwork != currentNetwork || !needVpn || !cfg.autoMode || cfg.vpnMode != VpnMode.SPLIT) {
                    serviceRoutes = emptyMap()
                }
                val serviceOutbounds = serviceRoutes.mapNotNull { (service, id) ->
                    val target = cfg.servers.firstOrNull { it.id == id } ?: return@mapNotNull null
                    val outbound = when {
                        target.id == server?.id -> xhttpBridge?.localServer ?: target
                        target.id == wifiServer?.id && audioOutbound != null -> audioOutbound
                        target.usesXhttp -> serviceBridges.getOrPut(id) {
                            XhttpBridge.start(File(applicationInfo.nativeLibraryDir), target)
                        }.localServer
                        else -> target
                    }
                    service to outbound
                }.toMap()
                sbConfigFile.writeText(
                    SingBoxConfigBuilder.build(
                        cfg = cfg,
                        server = if (needVpn) xhttpBridge?.localServer ?: server else null,
                        socksPort = sbPort,
                        dpiPort = dpiPort,
                        systemDnsIp = systemDnsIp,
                        logPath = sbLogFile.absolutePath,
                        routeTelegramViaVpn = routeTgViaVpn,
                        forceEnableProxy = autoMobileTgVpn,
                        dpiPresetId = chosenPresetId ?: cfg.dpiPresetId,
                        fallbackPort = dpiFallback?.port,
                        reservePort = reservePort,
                        directFirstPort = directFallback?.port,
                        mobileVpnServices = mobileVpnServices,
                        wifiAudioServer = audioOutbound,
                        serviceServers = serviceOutbounds,
                        aiSmartDnsIp = smartDns?.proxyIp,
                    ),
                )
                lastSingBoxConfigFile = sbConfigFile
                hevConfigFile.writeText(HevTunnelConfigBuilder.build(sbPort, mtu = 1500, enableIpv6 = nextTunShape?.first == false))

                val bin = File(applicationInfo.nativeLibraryDir, "libsingbox.so")
                if (!bin.exists()) {
                    throw IllegalStateException("Не найден бинарник ${bin.absolutePath}")
                }

                val desc = buildList {
                    if (needVpn && server != null) add("${server.protocol.badge} ${server.name}")
                    if (needDpi) add("ByeDPI")
                    if (smartDns != null && !needVpn && !needDpi) add("SmartDNS AI")
                }.joinToString(" + ").ifEmpty { "SmartDNS AI" }
                appendLog("Запуск sing-box ($desc) на 127.0.0.1:$sbPort")

                val proc = ProcessBuilder(bin.absolutePath, "run", "-c", sbConfigFile.absolutePath)
                    .directory(filesDir)
                    .redirectErrorStream(true)
                    .start()
                singBoxProcess = proc

                delay(300)
                if (!proc.isAlive) {
                    val fileTail = runCatching { sbLogFile.readText().trim().takeLast(300) }.getOrDefault("")
                    val stdioTail = runCatching {
                        proc.inputStream.bufferedReader().readText().trim().takeLast(300)
                    }.getOrDefault("")
                    val tail = fileTail.ifEmpty { stdioTail }
                    throw IllegalStateException("sing-box завершился с кодом ${proc.exitValue()}: $tail")
                }

                if (tunFd == null) {
                    val shape = requireNotNull(nextTunShape)
                    val tun = establishTun(cfg, ipv4Only = shape.first, excludeTelegramFromTun = shape.second)
                        ?: throw IllegalStateException("Не удалось создать интерфейс VPN")
                    tunFd = tun
                    tunShape = shape
                    val started = TProxyService.TProxyStartService(hevConfigFile.absolutePath, tun.fd)
                    check(started) { "Не запустился hev-socks5-tunnel" }
                }
            } else {
                lastSingBoxConfigFile = null
                activeSingBoxPort = 0
            }

            var tgPort = tgWsServer?.port ?: 0
            if (needTgws && tgWsServer == null) {
                val proxy = TgWsProxyServer(serviceScope, ::appendLog)
                proxy.start(
                    listenPort = cfg.tgwsPort,
                    secretHex = secret,
                    workerDomain = cfg.tgwsWorkerDomain,
                    useVpnFallback = cfg.tgwsUseVpnFallback,
                    upstreamSocksPortProvider = { if (activeVpnUpstream) activeSingBoxPort else 0 },
                    preferVpnFirstProvider = { activeMobileTgVpn || (currentNetworkKey == "wifi" && wifiTelegramVpnFirst && activeTelegramRoute) },
                    networkProvider = { lastPrimaryNetwork ?: findPrimaryNonVpnNetwork() },
                )
                tgWsServer = proxy
                tgPort = proxy.port
            }

            if (snapshot.tgwsState == SubState.STARTING && !needDpi && !needVpn) delay(250)
            engineStartedAtMs = System.currentTimeMillis()
            engineNetwork = startingNetwork
            registerNetworkCallback()
            startStatsAndLogsLoop(sbLogFile)

            val activeModules = buildList {
                if (cfg.vpnEnabled && needVpn) add("VPN") else if (autoMobileTgVpn) add("Telegram->VPN")
                if (needDpi) add("ByeDPI")
                if (needTgws) add("TgWsProxy")
                if (smartDns != null && !(cfg.vpnEnabled && needVpn) && !needDpi) add("SmartDNS AI")
            }.joinToString(" + ").ifEmpty { "SmartDNS AI" }
            promoteToForeground("Активно: $activeModules")

            updateSnapshot {
                it.copy(
                    running = true,
                    auto = cfg.autoMode,
                    vpnState = if (cfg.vpnEnabled && needVpn) SubState.RUNNING else SubState.OFF,
                    activeServerName = if (cfg.vpnEnabled && needVpn) server?.name else null,
                    activePort = sbPort,
                    dpiState = if (needDpi) SubState.RUNNING else SubState.OFF,
                    activeDpiPreset = chosenPresetId,
                    dpiPort = dpiPort ?: 0,
                    tgwsState = if (needTgws) SubState.RUNNING else SubState.OFF,
                    tgwsPort = tgPort,
                    aiSmartDnsName = activeSmartDns?.let { route -> "${route.providerName} (${route.proxyIp})" },
                    networkKind = networkLabel(currentNetworkKey),
                    errorMessage = null,
                    lastCheckedAtMs = System.currentTimeMillis(),
                )
            }
            appliedConfig = cfg
            startHealthMonitor()
            appendLog("BLOKIROVKA активен: $activeModules")
            if (isMobile && cfg.autoMode && needVpn) {
                (lastPrimaryNetwork ?: findPrimaryNonVpnNetwork())?.let { selectMobileServer(it) }
            }
        } catch (t: Throwable) {
            appendLog("Сбой запуска: ${t.message}")
            stopEngineSyncLocked(removeNotification = true)
            updateSnapshot {
                it.copy(
                    running = false,
                    vpnState = if (cfg.vpnEnabled && server != null) SubState.ERROR else SubState.OFF,
                    dpiState = if (cfg.dpiEnabled) SubState.ERROR else SubState.OFF,
                    tgwsState = if (cfg.tgwsEnabled) SubState.ERROR else SubState.OFF,
                    activePort = 0,
                    dpiPort = 0,
                    tgwsPort = 0,
                    errorMessage = t.message ?: "Неизвестная ошибка запуска",
                )
            }
        }
    }

    private fun establishTun(
        cfg: AppConfig,
        ipv4Only: Boolean = false,
        excludeTelegramFromTun: Boolean = false,
    ): ParcelFileDescriptor? {
        val builder = Builder()
            .setSession("BLOKIROVKA")
            .setMtu(1500)
            .addAddress("172.19.0.1", 30)
            .addRoute("0.0.0.0", 0)
            .addDnsServer("172.19.0.2")

        if (!ipv4Only) {
            // При активном VPN перехватываем и IPv6 в TUN; при Zapret-only оставляем IPv4-only,
            // чтобы избежать IPv6 CDN blackhole у IPv4-провайдеров.
            builder.addAddress("fdfe:dcba:9876::1", 126)
            builder.addRoute("::", 0)
        }

        runCatching { builder.addDisallowedApplication(packageName) }
        for (pkg in cfg.excludedPackages) {
            runCatching { builder.addDisallowedApplication(pkg) }
        }
        if (excludeTelegramFromTun) {
            for (tgPkg in com.blokirovka.core.model.DefaultRules.telegramPackages) {
                runCatching { builder.addDisallowedApplication(tgPkg) }
            }
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            builder.setMetered(false)
        }
        return builder.establish()
    }

    private suspend fun stopEngine() = engineMutex.withLock {
        stopEngineSyncLocked(removeNotification = true)
        stopSelf()
    }

    private fun stopEngineSyncLocked(
        removeNotification: Boolean = true,
        keepDpi: Boolean = false,
        keepTg: Boolean = false,
        keepVpn: Boolean = false,
        keepTun: Boolean = false,
    ) {
        statsJob?.cancel()
        statsJob = null
        healthJob?.cancel()
        healthJob = null
        unregisterNetworkCallback()

        if (!keepTg) {
            runCatching { tgWsServer?.stop() }
            tgWsServer = null
        }

        runCatching {
            if (!keepTun && TProxyService.TProxyIsRunning()) {
                TProxyService.TProxyStopService()
            }
        }
        serviceBridges.values.forEach { it.close() }
        serviceBridges.clear()
        if (removeNotification) {
            serviceRoutes = emptyMap()
            serviceNetwork = null
            wifiTelegramVpnFirst = false
        }
        wifiAudioBridge?.close()
        wifiAudioBridge = null
        if (removeNotification) wifiAudioRoute = null
        xhttpBridge?.close()
        xhttpBridge = null
        val previousRouter = singBoxProcess
        singBoxProcess = null
        runCatching {
            previousRouter?.destroyForcibly()
            if (keepTun) previousRouter?.waitFor(1, java.util.concurrent.TimeUnit.SECONDS)
        }
        if (!keepTun) activeSingBoxPort = 0
        lastSingBoxConfigFile = null

        runCatching { dpiFallback?.close() }
        dpiFallback = null
        runCatching { directFallback?.close() }
        directFallback = null
        if (!keepDpi) {
            runCatching { byeDpiRunner?.stop() }
            byeDpiRunner = null
            activeDpiPresetId = null
        }

        if (!keepTun) {
            runCatching { tunFd?.close() }
            tunFd = null
            tunShape = null
            activeSmartDns = null
        }
        activeMobileTgVpn = false
        activeVpnUpstream = false
        appliedConfig = null

        if (removeNotification) {
            stopForeground(STOP_FOREGROUND_REMOVE)
            isForegroundActive = false
        }
        updateSnapshot {
            it.copy(
                running = keepVpn || keepDpi || keepTg,
                vpnState = if (keepVpn) SubState.RUNNING else SubState.OFF,
                dpiState = if (keepDpi) SubState.RUNNING else SubState.OFF,
                tgwsState = if (keepTg) SubState.RUNNING else SubState.OFF,
                activePort = if (keepTun) it.activePort else 0,
                healthWarning = null,
                dpiPort = if (keepDpi) it.dpiPort else 0,
                tgwsPort = if (keepTg) it.tgwsPort else 0,
                aiSmartDnsName = if (keepTun) it.aiSmartDnsName else null,
                tgwsActiveConns = 0,
            )
        }
        appendLog("Движок остановлен")
    }

    private fun launchServerProbe() {
        if (probeJob?.isActive == true) return
        probeJob = serviceScope.launch {
            try {
                val cfg = configStore.current()
                if (cfg.servers.isEmpty()) {
                    appendLog("Нет серверов для автоподбора")
                    return@launch
                }
                appendLog("Старт автоподбора VPN-сервера (${cfg.servers.size} шт.)...")
                updateSnapshot { it.copy(probeStatus = "Подготовка проверки серверов...") }
                val summary = ServerProber.pickBestServer(
                    nativeLibDir = File(applicationInfo.nativeLibraryDir),
                    cacheDir = cacheDir,
                    cfg = cfg,
                    onProgress = { msg -> updateSnapshot { it.copy(probeStatus = msg) } },
                    onLog = ::appendLog,
                )
                configStore.updateServerPings(summary.pingsById)
                val bestId = summary.bestServerId
                if (bestId != null) {
                    val wasSelected = cfg.selectedServerId
                    if (!cfg.automaticServer && configStore.current().selectedServerId == wasSelected) {
                        configStore.selectServer(bestId)
                    }
                    val name = cfg.servers.firstOrNull { it.id == bestId }?.name ?: bestId
                    val rtt = summary.pingsById[bestId]
                    appendLog("Лучший сервер: $name (${rtt ?: "?"} мс)")
                    if (snapshot.running && configStore.current().selectedServerId.let { it == wasSelected || it == bestId }) {
                        reloadEngine()
                    }
                } else {
                    appendLog("Ни один сервер не ответил при проверке")
                }
            } catch (t: Throwable) {
                appendLog("Ошибка подбора серверов: ${t.message}")
            } finally {
                updateSnapshot { it.copy(probeStatus = null, lastCheckedAtMs = System.currentTimeMillis()) }
            }
        }
    }

    private fun launchDpiProbe() {
        if (probeJob?.isActive == true) return
        probeJob = serviceScope.launch {
            try {
                val before = configStore.current()
                val networkKey = currentNetworkKey
                val network = lastPrimaryNetwork ?: findPrimaryNonVpnNetwork()
                appendLog("Старт автоподбора стратегии ByeDPI (${networkLabel(currentNetworkKey)})...")
                updateSnapshot { it.copy(probeStatus = "Проверка стратегий ByeDPI...") }
                val summary = DpiStrategyProber.probeAll(
                    nativeLibDir = File(applicationInfo.nativeLibraryDir),
                    workDir = cacheDir,
                    networkProvider = { network },
                    onProgress = { msg -> updateSnapshot { it.copy(probeStatus = msg) } },
                    onLog = ::appendLog,
                )
                updateSnapshot { it.copy(dpiProbeResults = summary.resultsMsByPreset) }
                val bestId = summary.bestPresetId
                if (bestId != null) {
                    val current = configStore.current()
                    if (networkKey != currentNetworkKey || network != (lastPrimaryNetwork ?: findPrimaryNonVpnNetwork()) ||
                        current.dpiPresetPinned != before.dpiPresetPinned || current.dpiPresetId != before.dpiPresetId ||
                        current.dpiCustomArgs != before.dpiCustomArgs) {
                        appendLog("Сеть или профиль изменились во время подбора, результат не применён")
                        return@launch
                    }
                    configStore.setBestDpiForNetwork(networkKey, bestId)
                    val presetName = DpiPresets.find(bestId).nameRu
                    appendLog("Лучшая DPI-стратегия для ${networkLabel(currentNetworkKey)}: $presetName")
                    if (snapshot.running && current.dpiEnabled && bestId != activeDpiPresetId) {
                        reloadEngine()
                    }
                } else {
                    appendLog("Не удалось найти стратегию DPI с прохождением целей")
                }
            } finally {
                updateSnapshot { it.copy(probeStatus = null, lastCheckedAtMs = System.currentTimeMillis()) }
            }
        }
    }

    private fun startStatsAndLogsLoop(sbLogFile: File) {
        statsJob?.cancel()
        statsJob = serviceScope.launch {
            var lastLogLen = 0L
            var tick = 0
            var lastReserve = 0
            val sbRestartsWindow = ArrayDeque<Long>()
            while (isActive) {
                val stats = runCatching { TProxyService.TProxyGetStats() }.getOrNull()
                val tx = stats?.getOrNull(1) ?: snapshot.txBytes
                val rx = stats?.getOrNull(3) ?: snapshot.rxBytes
                val tgStats = tgWsServer?.stats() ?: (0 to snapshot.tgwsTotalConns)

                if (sbLogFile.exists()) {
                    val fileLen = sbLogFile.length()
                    if (fileLen < lastLogLen) lastLogLen = 0L
                    if (fileLen > lastLogLen) {
                        val text = runCatching { sbLogFile.readText() }.getOrDefault("")
                        val newPart = if (lastLogLen < text.length) text.substring(lastLogLen.toInt()) else ""
                        lastLogLen = text.length.toLong()
                        newPart.lineSequence()
                            .map { it.trim() }
                            .filter { it.isNotEmpty() }
                            .forEach { appendLog(it) }
                    }
                }

                if (xhttpBridge?.isAlive == false || wifiAudioBridge?.isAlive == false || serviceBridges.values.any { !it.isAlive }) {
                    appendLog("Транспорт XHTTP остановился, восстанавливаю соединение")
                    serviceScope.launch { reloadEngine() }
                    return@launch
                }
                if (singBoxProcess != null && singBoxProcess?.isAlive == false) {
                    val now = System.currentTimeMillis()
                    while (sbRestartsWindow.isNotEmpty() && now - sbRestartsWindow.first() > 60_000L) {
                        sbRestartsWindow.removeFirst()
                    }
                    val cfgFile = lastSingBoxConfigFile
                    val bin = File(applicationInfo.nativeLibraryDir, "libsingbox.so")
                    if (sbRestartsWindow.size < 5 && cfgFile != null && cfgFile.exists() && bin.exists()) {
                        sbRestartsWindow.addLast(now)
                        appendLog("Процесс sing-box завершился — перезапуск без разрыва VPN...")
                        runCatching {
                            singBoxProcess = ProcessBuilder(bin.absolutePath, "run", "-c", cfgFile.absolutePath)
                                .directory(filesDir)
                                .redirectErrorStream(true)
                                .start()
                        }
                    } else {
                        appendLog("Процесс sing-box остановился после повторных сбоев")
                        engineMutex.withLock { stopEngineSyncLocked(removeNotification = true) }
                        updateSnapshot {
                            it.copy(
                                running = false,
                                vpnState = SubState.ERROR,
                                errorMessage = "sing-box остановился, нажмите «Починить»",
                            )
                        }
                        break
                    }
                }

                val runner = byeDpiRunner
                if (runner != null && !runner.isAlive && runner.port > 0) {
                    val port = runner.port
                    val presetId = activeDpiPresetId ?: DpiPresets.DEFAULT_ID
                    val custom = runCatching { configStore.current().dpiCustomArgs }.getOrDefault("")
                    appendLog("ByeDPI перезапускается на порту $port...")
                    runCatching { runner.start(port, DpiPresets.resolveArgs(presetId, custom)) }
                }

                val shouldRefreshCheck = (tick % 15 == 0)
                if (shouldRefreshCheck) dpiFallback?.let { routes ->
                    val reserve = routes.viaVpn.get()
                    if (reserve != lastReserve) {
                        appendLog("Авто TLS: через Zapret — ${routes.viaPrimary.get()}, через VPN после отказа Zapret — $reserve")
                        lastReserve = reserve
                    }
                }
                tick += 1
                updateSnapshot {
                    it.copy(
                        txBytes = tx,
                        rxBytes = rx,
                        tgwsActiveConns = tgStats.first,
                        tgwsTotalConns = tgStats.second,
                    )
                }
                delay(1_000)
            }
        }
    }

    @Suppress("DEPRECATION")
    private fun detectInitialNetwork(): Network? {
        val cm = getSystemService(ConnectivityManager::class.java) ?: return null
        val network = findPrimaryNonVpnNetwork()
        val caps = cm.getNetworkCapabilities(network ?: cm.activeNetwork)
        if (caps != null) {
            currentNetworkKey = transportKey(caps)
            updateSnapshot { it.copy(networkKind = networkLabel(currentNetworkKey)) }
        }
        return network
    }

    private fun transportKey(caps: NetworkCapabilities): String = when {
        caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) -> "wifi"
        caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) -> "mobile"
        else -> "other"
    }

    private fun transportPriority(caps: NetworkCapabilities): Int {
        val priority = when {
        caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) -> 3
        caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) -> 2
        caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) -> 1
        else -> 0
        }
        return priority + if (caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED)) 10 else 0
    }

    private fun networkLabel(key: String): String = when (key) {
        "wifi" -> "Wi-Fi"
        "mobile" -> "Мобильная сеть"
        else -> "Сеть"
    }

    private fun registerNetworkCallback() {
        unregisterNetworkCallback()
        val cm = getSystemService(ConnectivityManager::class.java) ?: return
        val req = NetworkRequest.Builder()
            .addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
            .addCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)
            .build()
        cm.allNetworks.forEach { network ->
            cm.getNetworkCapabilities(network)?.let { availableNetworks[network] = it }
        }
        val cb = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) {
                val caps = cm.getNetworkCapabilities(network) ?: return
                availableNetworks[network] = caps
                recomputePrimaryNetwork(cm)
            }

            override fun onCapabilitiesChanged(network: Network, networkCapabilities: NetworkCapabilities) {
                availableNetworks[network] = networkCapabilities
                recomputePrimaryNetwork(cm)
            }

            override fun onLinkPropertiesChanged(network: Network, linkProperties: android.net.LinkProperties) {
                recomputePrimaryNetwork(cm)
            }

            override fun onLost(network: Network) {
                availableNetworks.remove(network)
                recomputePrimaryNetwork(cm)
            }
        }
        networkCallback = cb
        runCatching { cm.registerNetworkCallback(req, cb) }
        recomputePrimaryNetwork(cm)
    }

    private fun recomputePrimaryNetwork(cm: ConnectivityManager) {
        val primary = availableNetworks.entries
            .filter { (_, caps) ->
                caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) &&
                    caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)
            }
            .maxByOrNull { (_, caps) -> transportPriority(caps) }

        if (primary == null) {
            lastPrimaryNetwork = null
            setUnderlyingNetworks(null)
            return
        }

        val primaryNet = primary.key
        val primaryCaps = primary.value
        if (primaryNet != lastPrimaryNetwork) {
            lastPrimaryNetwork = primaryNet
            setUnderlyingNetworks(arrayOf(primaryNet))
        }

        val newKey = transportKey(primaryCaps)
        if (currentNetworkKey != newKey) {
            currentNetworkKey = newKey
            updateSnapshot { it.copy(networkKind = networkLabel(newKey)) }
        }

        val needsReload = engineNetwork != (primaryNet to newKey) ||
            (singBoxProcess != null && resolveSystemDnsIpv4(primaryNet) != activeSystemDnsIp)
        networkDebounceJob?.cancel()
        if (!needsReload) return
        networkDebounceJob = serviceScope.launch {
            val uptime = System.currentTimeMillis() - engineStartedAtMs
            val waitMs = if (newKey == "mobile") 250L else maxOf(2_000L, 4_200L - uptime)
            delay(waitMs)
            if (!snapshot.running || primaryNet != lastPrimaryNetwork || newKey != currentNetworkKey) return@launch

            val networkChanged = engineNetwork != (primaryNet to newKey)
            val cfg = configStore.current()
            val shouldUseMobileTgVpn = usesMobileTelegramVpn(cfg, cfg.resolveServer() != null)
            val stableDns = resolveSystemDnsIpv4(primaryNet)
            val needDnsReload = singBoxProcess != null && stableDns != activeSystemDnsIp
            if (needDnsReload || networkChanged || shouldUseMobileTgVpn != activeMobileTgVpn) {
                if (networkChanged) {
                    TgWsRouting.clearRouteCache()
                    wifiTelegramVpnFirst = false
                    tgWsServer?.reconnectClients()
                }
                appendLog("Сеть изменилась: ${networkLabel(newKey)} (DNS: $activeSystemDnsIp -> $stableDns), перезапуск движка")
                reloadAfterNetworkChange(primaryNet)
                return@launch
            }

            if (cfg.autoMode && cfg.dpiEnabled && !cfg.dpiPresetPinned) {
                val bestForNet = cfg.effectiveDpiPreset(currentNetworkKey)
                if (bestForNet != activeDpiPresetId) reloadAfterNetworkChange(primaryNet)
            }
        }
    }

    // Пересоздание подписки отменяет только таймер, который запросил работу.
    // Само применение маршрута выполняется отдельной задачей под mutex.
    private fun reloadAfterNetworkChange(network: Network) {
        serviceScope.launch {
            engineMutex.withLock {
                if (network != lastPrimaryNetwork) return@withLock
                if (currentNetworkKey != "mobile") mobileVpnServices = emptySet()
                reloadEngineLocked()
                if (currentNetworkKey == "mobile") selectMobileServer(network)
            }
        }
    }

    private fun unregisterNetworkCallback() {
        networkDebounceJob?.cancel()
        networkDebounceJob = null
        availableNetworks.clear()
        lastPrimaryNetwork = null
        val cb = networkCallback ?: return
        networkCallback = null
        val cm = getSystemService(ConnectivityManager::class.java) ?: return
        runCatching { cm.unregisterNetworkCallback(cb) }
    }

    private fun findFreeLocalPort(): Int =
        ServerSocket(0).use { it.localPort }

    @Suppress("DEPRECATION")
    private fun findPrimaryNonVpnNetwork(): Network? {
        val cm = getSystemService(ConnectivityManager::class.java) ?: return null
        return cm.allNetworks.mapNotNull { net ->
            val caps = cm.getNetworkCapabilities(net) ?: return@mapNotNull null
            if (!caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)) return@mapNotNull null
            if (!caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)) return@mapNotNull null
            net to caps
        }.maxByOrNull { (_, caps) -> transportPriority(caps) }?.first
    }

    @Suppress("DEPRECATION")
    private fun resolveSystemDnsIpv4(preferredNetwork: Network? = null): String {
        val cm = getSystemService(ConnectivityManager::class.java) ?: return "77.88.8.8"

        fun firstIpv4Dns(net: Network): String? {
            val lp = cm.getLinkProperties(net) ?: return null
            return lp.dnsServers
                .filterIsInstance<Inet4Address>()
                .mapNotNull { it.hostAddress }
                .firstOrNull { ip ->
                    ip.isNotBlank() && !ip.startsWith("127.") && !ip.startsWith("172.19.0.") && ip != "0.0.0.0"
                }
        }

        if (preferredNetwork != null) {
            firstIpv4Dns(preferredNetwork)?.let { return it }
        }

        val candidateNets = cm.allNetworks.mapNotNull { net ->
            val caps = cm.getNetworkCapabilities(net) ?: return@mapNotNull null
            if (!caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)) return@mapNotNull null
            if (!caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)) return@mapNotNull null
            net to caps
        }

        val ordered = candidateNets.sortedByDescending { (_, caps) ->
            caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)
        }
        for ((net, _) in ordered) {
            firstIpv4Dns(net)?.let { return it }
        }
        return "77.88.8.8"
    }

    private fun promoteToForeground(statusText: String) {
        val notif = buildNotification(statusText)
        if (isForegroundActive) {
            getSystemService(NotificationManager::class.java)?.notify(NOTIF_ID, notif)
            return
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            startForeground(NOTIF_ID, notif, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE)
        } else {
            startForeground(NOTIF_ID, notif)
        }
        isForegroundActive = true
    }

    private fun ensureNotificationChannel() {
        val nm = getSystemService(NotificationManager::class.java) ?: return
        val channel = NotificationChannel(
            CHANNEL_ID,
            "BLOKIROVKA VPN",
            NotificationManager.IMPORTANCE_LOW,
        ).apply {
            description = "Статус активного движка BLOKIROVKA"
            setShowBadge(false)
        }
        nm.createNotificationChannel(channel)
    }

    private fun buildNotification(text: String): Notification {
        val launchIntent = packageManager.getLaunchIntentForPackage(packageName)
        val openPending = launchIntent?.let {
            PendingIntent.getActivity(
                this,
                1,
                it,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
        }
        val stopPending = PendingIntent.getService(
            this,
            2,
            Intent(this, BlokirovkaVpnService::class.java).setAction(ACTION_STOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.ic_lock_lock)
            .setContentTitle("BLOKIROVKA")
            .setContentText(text)
            .setOngoing(true)
            .setContentIntent(openPending)
            .addAction(0, "Остановить", stopPending)
            .build()
    }

    private fun clearLogs() {
        synchronized(logLines) {
            logLines.clear()
            updateSnapshot { it.copy(logs = emptyList()) }
        }
    }

    private fun appendLog(line: String) {
        synchronized(logLines) {
            if (logLines.size >= MAX_LOGS) logLines.removeFirst()
            logLines.addLast(line)
            val list = logLines.toList()
            updateSnapshot { it.copy(logs = list) }
        }
    }

    private inline fun updateSnapshot(transform: (EngineSnapshot) -> EngineSnapshot) {
        val next = transform(snapshot)
        snapshot = next
        for (sub in subscribers) {
            sendSnapshotTo(sub, next)
        }
    }

    private fun sendSnapshotTo(target: Messenger, snap: EngineSnapshot = snapshot) {
        val payload = json.encodeToString(snap)
        val msg = Message.obtain(null, MSG_SNAPSHOT).apply {
            data = Bundle().apply { putString(KEY_SNAPSHOT_JSON, payload) }
        }
        val ok = runCatching { target.send(msg) }.isSuccess
        if (!ok) subscribers.remove(target)
    }
}
