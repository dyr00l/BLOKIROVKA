package com.blokirovka.engine.vpn

import com.blokirovka.core.model.AppConfig
import com.blokirovka.core.model.ServerEntry
import com.blokirovka.core.model.VpnMode
import com.blokirovka.core.model.isWhitelist
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext
import java.io.File
import java.net.HttpURLConnection
import java.net.InetSocketAddress
import java.net.Proxy
import java.net.ServerSocket
import java.net.Socket
import java.net.URL

data class ServerProbeSummary(
    val bestServerId: String?,
    val pingsById: Map<String, Int?>,
)

/**
 * Автоподбор лучшего VPN-сервера: массовый TCP-пинг + проверка реального трафика
 * (TLS/HTTP 204) для топ-3 кандидатов через временный инстанс libsingbox.so.
 */
object ServerProber {
    internal data class MobileReachability(val soundCloud: Boolean, val telegram: Boolean) {
        val complete: Boolean get() = soundCloud && telegram
    }

    private data class MobileProbe(val server: ServerEntry, val reachability: MobileReachability)

    internal fun probeTelegram(port: Int, dc: Int = 2): Boolean = runCatching {
        val host = requireNotNull(TgWsProxyServer.dcIp(dc, test = false))
        val nonce = ByteArray(16).also { java.security.SecureRandom().nextBytes(it) }
        TgWsProxyServer.connectViaSocks5("127.0.0.1", port, host, 443, 1_600).use { socket ->
            // Неавторизованный MTProto req_pq_multi. Проверяем ответ с нашим nonce.
            val request = java.nio.ByteBuffer.allocate(42).order(java.nio.ByteOrder.LITTLE_ENDIAN)
            request.put(0xef.toByte()).put(10).putLong(0)
            val now = System.currentTimeMillis()
            val messageId = ((now / 1000) shl 32) + ((now % 1000) * (1L shl 32) / 1000)
            request.putLong(messageId and -4L)
            request.putInt(20).putInt(0xbe7e8ef1.toInt()).put(nonce)
            socket.getOutputStream().write(request.array())
            val input = java.io.DataInputStream(socket.getInputStream())
            val words = input.readUnsignedByte()
            val length = if (words == 127) input.readUnsignedByte() or
                (input.readUnsignedByte() shl 8) or (input.readUnsignedByte() shl 16) else words
            if (length !in 10..1024) return@use false
            val response = ByteArray(length * 4).also { input.readFully(it) }
            val header = java.nio.ByteBuffer.wrap(response).order(java.nio.ByteOrder.LITTLE_ENDIAN)
            header.long == 0L && header.getInt(20) == 0x05162463 &&
                response.copyOfRange(24, 40).contentEquals(nonce)
        }
    }.getOrDefault(false)

    suspend fun probeAllTcp(
        servers: List<ServerEntry>,
        onProgress: (String) -> Unit,
    ): Map<String, Int?> = coroutineScope {
        val gate = Semaphore(5)
        val total = servers.size
        var done = 0
        val lock = Any()
        servers.map { srv ->
            async(Dispatchers.IO) {
                gate.withPermit {
                    val rtt = tcpPing(srv.host, srv.port, timeoutMs = 2_500)
                    val cur = synchronized(lock) { ++done; done }
                    onProgress("Проверка $cur/$total")
                    srv.id to rtt
                }
            }
        }.awaitAll().toMap()
    }

    private data class RealTrafficProbeResult(
        val rttMs: Int,
        val googleGeoRu: Boolean,
        val mobileReachability: MobileReachability? = null,
    )

    private fun probeGoogleGeoIsRu(proxy: Proxy): Boolean = runCatching {
        val conn = (URL("https://www.youtube.com/").openConnection(proxy) as HttpURLConnection).apply {
            connectTimeout = 4_000
            readTimeout = 4_000
            instanceFollowRedirects = true
            setRequestProperty("Accept-Encoding", "gzip")
            setRequestProperty("User-Agent", "Mozilla/5.0")
            setRequestProperty("Connection", "close")
        }
        try {
            val raw = conn.inputStream
            val stream = if (conn.contentEncoding.equals("gzip", ignoreCase = true)) {
                java.util.zip.GZIPInputStream(raw)
            } else {
                raw
            }
            val buf = ByteArray(8192)
            val out = java.io.ByteArrayOutputStream(65_536)
            stream.use { input ->
                var total = 0
                while (total < 131_072) {
                    val read = input.read(buf, 0, minOf(buf.size, 131_072 - total))
                    if (read <= 0) break
                    out.write(buf, 0, read)
                    total += read
                    val partial = out.toString(Charsets.UTF_8.name())
                    if ("\"GL\":\"RU\"" in partial || "\"INNERTUBE_CONTEXT_GL\":\"RU\"" in partial) {
                        return@runCatching true
                    }
                    if ("\"INNERTUBE_CONTEXT_GL\":\"" in partial) {
                        return@runCatching false
                    }
                }
            }
            val text = out.toString(Charsets.UTF_8.name())
            "\"GL\":\"RU\"" in text || "\"INNERTUBE_CONTEXT_GL\":\"RU\"" in text
        } finally {
            conn.disconnect()
        }
    }.getOrDefault(false)

    suspend fun probeServerRealTraffic(
        nativeLibDir: File,
        cacheDir: File,
        server: ServerEntry,
        onLog: ((String) -> Unit)? = null,
        mobile: Boolean = false,
        telegramDc: Int? = null,
        systemDnsIp: String = "77.88.8.8",
    ): Int? = probeServerRealTrafficDetailed(
        nativeLibDir = nativeLibDir,
        cacheDir = cacheDir,
        server = server,
        onLog = onLog,
        mobile = mobile,
        telegramDc = telegramDc,
        systemDnsIp = systemDnsIp,
    )?.rttMs

    internal suspend fun checkService(port: Int, service: ServiceRoute, telegramDc: Int): Boolean = coroutineScope {
        if (service == ServiceRoute.TELEGRAM) return@coroutineScope withContext(Dispatchers.IO) {
            probeTelegram(port, telegramDc)
        }
        val proxy = Proxy(Proxy.Type.HTTP, InetSocketAddress("127.0.0.1", port))
        service.probes.map { target ->
            async(Dispatchers.IO) {
                runCatching {
                    val connection = URL(target).openConnection(proxy) as HttpURLConnection
                    try {
                        connection.connectTimeout = 2400
                        connection.readTimeout = 2400
                        connection.instanceFollowRedirects = false
                        val status = connection.responseCode
                        if (service == ServiceRoute.APPLE_MUSIC ||
                            target.contains("community.com") || target.contains("store.steampowered") ||
                            target.contains("open.spotify")) {
                            status in 200..399 && connection.inputStream.use { it.read() >= 0 }
                        } else status in 200..499 && status != 451
                    } finally {
                        connection.disconnect()
                    }
                }.getOrDefault(false)
            }
        }.awaitAll().all { it }
    }

    internal suspend fun findServiceServer(
        nativeLibDir: File, cacheDir: File, candidates: List<ServerEntry>, service: ServiceRoute,
        telegramDc: Int, systemDnsIp: String,
    ): ServerEntry? = coroutineScope {
        // Приоритет подтверждённого ранее профиля сохраняется внутри каждой группы.
        for (group in candidates.chunked(3)) {
            val matches = group.map { server ->
                async {
                    server.takeIf {
                        probeServerRealTrafficDetailed(nativeLibDir, cacheDir, server, systemDnsIp = systemDnsIp,
                            serviceCheck = { port -> checkService(port, service, telegramDc) }) != null
                    }
                }
            }.awaitAll()
            matches.firstOrNull { it != null }?.let { return@coroutineScope it }
        }
        null
    }

    private suspend fun probeServerRealTrafficDetailed(
        nativeLibDir: File,
        cacheDir: File,
        server: ServerEntry,
        onLog: ((String) -> Unit)? = null,
        mobile: Boolean = false,
        telegramDc: Int? = null,
        systemDnsIp: String = "77.88.8.8",
        serviceCheck: (suspend (Int) -> Boolean)? = null,
    ): RealTrafficProbeResult? = withContext(Dispatchers.IO) {
        val bin = File(nativeLibDir, "libsingbox.so")
        if (!bin.exists()) return@withContext null

        val port = ServerSocket(0).use { it.localPort }
        val tmpCfgFile = File(cacheDir, "probe_${server.id.take(8)}_$port.json")
        val tmpLogFile = File(cacheDir, "probe_${server.id.take(8)}_$port.log")
        var bridge: XhttpBridge? = null
        var proc: Process? = null
        fun logTailOr(fallback: String): String {
            val raw = runCatching {
                tmpLogFile.takeIf { it.exists() }?.readLines()
                    ?.map { it.trim() }
                    ?.lastOrNull { it.isNotEmpty() && ("ERROR" in it || "FATAL" in it) }
            }.getOrNull()
            val cleaned = raw?.let { s ->
                val outIdx = s.indexOf("outbound/")
                if (outIdx >= 0) {
                    s.substring(outIdx)
                } else {
                    val errIdx = s.indexOf("ERROR ")
                    if (errIdx >= 0) s.substring(errIdx + 6) else s
                }
            }
            return (cleaned?.takeIf { it.isNotEmpty() } ?: fallback).take(300)
        }
        try {
            val probeCfg = AppConfig(
                vpnMode = VpnMode.FULL,
                vpnEnabled = true,
                dpiEnabled = false,
                directDomains = emptyList(),
                splitDomains = emptyList(),
                dpiDomains = emptyList(),
            )
            if (server.usesXhttp) bridge = XhttpBridge.start(nativeLibDir, server)
            tmpCfgFile.writeText(
                SingBoxConfigBuilder.build(
                    cfg = probeCfg,
                    server = bridge?.localServer ?: server,
                    socksPort = port,
                    dpiPort = null,
                    systemDnsIp = systemDnsIp,
                    logPath = tmpLogFile.absolutePath,
                ),
            )
            proc = ProcessBuilder(bin.absolutePath, "run", "-c", tmpCfgFile.absolutePath)
                .directory(cacheDir)
                .redirectErrorStream(true)
                .start()

            val deadline = System.currentTimeMillis() + 1_500
            var ready = false
            while (System.currentTimeMillis() < deadline && proc.isAlive) {
                val ok = runCatching {
                    Socket().use { s ->
                        s.connect(InetSocketAddress("127.0.0.1", port), 150)
                        true
                    }
                }.getOrDefault(false)
                if (ok) {
                    ready = true
                    break
                }
                delay(70)
            }
            if (!ready) {
                val stdTail = runCatching {
                    proc.inputStream.takeIf { it.available() > 0 }?.bufferedReader()?.readText()?.trim()
                }.getOrNull()?.takeIf { it.isNotEmpty() }
                onLog?.invoke("[Проба ${server.protocol.badge} ${server.name}] ${logTailOr(stdTail ?: "sing-box не стартовал")}")
                return@withContext null
            }

            val proxy = Proxy(Proxy.Type.HTTP, InetSocketAddress("127.0.0.1", port))
            fun runHttpProbe(url: String, expectedStatus: Int? = null): Int? {
                val startedAt = System.currentTimeMillis()
                val conn = (URL(url).openConnection(proxy) as HttpURLConnection).apply {
                    connectTimeout = if (mobile) 2_500 else 5_000
                    readTimeout = if (mobile) 2_500 else 5_000
                    instanceFollowRedirects = false
                    setRequestProperty("Connection", "close")
                }
                val code = try { conn.responseCode } finally { conn.disconnect() }
                return if (expectedStatus?.let { code == it } ?: (code in 200..399)) {
                    (System.currentTimeMillis() - startedAt).toInt().coerceAtLeast(1)
                } else {
                    onLog?.invoke("[Проба ${server.protocol.badge} ${server.name}] HTTP $code: ${logTailOr("неожиданный ответ")}")
                    null
                }
            }
            if (serviceCheck != null) {
                return@withContext if (serviceCheck(port)) RealTrafficProbeResult(1, false) else null
            }
            if (mobile) {
                val started = android.os.SystemClock.elapsedRealtime()
                val reachability = probeMobile(port, telegramDc)
                return@withContext RealTrafficProbeResult(
                    rttMs = (android.os.SystemClock.elapsedRealtime() - started).toInt().coerceAtLeast(1),
                    googleGeoRu = false,
                    mobileReachability = reachability,
                )
            }
            val firstMs = runHttpProbe("https://www.google.com/generate_204") ?: return@withContext null
            val secondMs = runHttpProbe("https://cp.cloudflare.com/generate_204") ?: return@withContext null
            val googleGeoRu = if (!server.isWhitelist) probeGoogleGeoIsRu(proxy) else false
            if (googleGeoRu) {
                onLog?.invoke("[Проба ${server.protocol.badge} ${server.name}] Google определяет IP как RU (Gemini может не работать)")
            }
            RealTrafficProbeResult(
                rttMs = ((firstMs + secondMs) / 2).coerceAtLeast(1),
                googleGeoRu = googleGeoRu,
            )
        } catch (t: Throwable) {
            if (t is kotlinx.coroutines.CancellationException) throw t
            onLog?.invoke("[Проба ${server.protocol.badge} ${server.name}] ${logTailOr(t.message ?: t.javaClass.simpleName)}")
            null
        } finally {
            bridge?.close()
            runCatching { proc?.destroyForcibly() }
            runCatching { tmpCfgFile.delete() }
            runCatching { tmpLogFile.delete() }
        }
    }

    // Рукопожатие и первые несколько КБ страницы могут пройти до зависания потока.
    internal suspend fun checkSoundCloudPage(proxy: Proxy): Boolean = withContext(Dispatchers.IO) {
        runCatching {
            val connection = URL("https://soundcloud.com/").openConnection(proxy) as HttpURLConnection
            try {
                connection.connectTimeout = 3000
                connection.readTimeout = 3000
                connection.instanceFollowRedirects = false
                connection.setRequestProperty("User-Agent", "Mozilla/5.0")
                connection.setRequestProperty("Accept-Encoding", "identity")
                connection.setRequestProperty("Connection", "close")
                if (connection.responseCode != 200) return@runCatching false
                connection.inputStream.use { input ->
                    val buffer = ByteArray(4096)
                    var total = 0
                    while (total < 16384) {
                        val count = input.read(buffer)
                        if (count < 0) return@use total > 0 && total == connection.contentLength
                        total += count
                    }
                    true
                }
            } finally {
                connection.disconnect()
            }
        }.getOrDefault(false)
    }

    internal suspend fun probeSoundCloud(proxy: Proxy): Boolean = coroutineScope {
        val api = async(Dispatchers.IO) { checkHost(proxy, "api-v2.soundcloud.com", 401) }
        val playback = async(Dispatchers.IO) { checkHost(proxy, "playback.media-streaming.soundcloud.cloud", 403) }
        val media = async(Dispatchers.IO) { checkHost(proxy, "cf-hls-media.sndcdn.com", 403) }
        api.await() && (playback.await() || media.await())
    }

    private fun checkHost(proxy: Proxy, host: String, expected: Int): Boolean = runCatching {
        val connection = URL("https://$host/").openConnection(proxy) as HttpURLConnection
        try {
            connection.connectTimeout = 3_000
            connection.readTimeout = 3_000
            connection.instanceFollowRedirects = false
            connection.setRequestProperty("Connection", "close")
            val code = connection.responseCode
            code in 200..299 || code == expected || code == 404
        } finally {
            connection.disconnect()
        }
    }.getOrDefault(false)

    internal suspend fun probeMobile(port: Int, telegramDc: Int?): MobileReachability = coroutineScope {
        val proxy = Proxy(Proxy.Type.HTTP, InetSocketAddress("127.0.0.1", port))
        val soundCloud = async(Dispatchers.IO) { probeSoundCloud(proxy) }
        val telegram = async(Dispatchers.IO) { telegramDc == null || probeTelegram(port, telegramDc) }
        MobileReachability(soundCloud.await(), telegram.await())
    }

    internal suspend fun pickMobileServer(
        nativeLibDir: File,
        cacheDir: File,
        candidates: List<ServerEntry>,
        telegramDc: Int?,
        systemDnsIp: String,
        current: MobileReachability,
        allowEqual: Boolean,
        onSummary: (String) -> Unit,
    ): ServerEntry? = coroutineScope {
        val queue = Channel<ServerEntry>(Channel.UNLIMITED)
        candidates.forEach { queue.trySend(it) }
        queue.close()
        val results = Channel<MobileProbe?>(Channel.UNLIMITED)
        val workers = List(minOf(4, candidates.size)) {
            launch {
                for (server in queue) {
                    val reachability = probeServerRealTrafficDetailed(nativeLibDir, cacheDir, server,
                        mobile = true, telegramDc = telegramDc, systemDnsIp = systemDnsIp)?.mobileReachability
                        ?: MobileReachability(soundCloud = false, telegram = false)
                    results.send(MobileProbe(server, reachability))
                }
                results.send(null)
            }
        }
        try {
            var pending = workers.size
            var soundCloudCount = 0
            var telegramCount = 0
            var partial: ServerEntry? = null
            while (pending > 0) {
                val result = results.receive()
                if (result == null) {
                    pending--
                    continue
                }
                val status = result.reachability
                // При полном отказе сразу возвращаем доступ к музыке. Если Telegram
                // уже работал, требуем от кандидата сохранить его доступность.
                if (status.complete || (status.soundCloud && !current.soundCloud && !current.telegram)) {
                    return@coroutineScope result.server
                }
                if (status.soundCloud) soundCloudCount++
                if (status.telegram) telegramCount++
                val preservesCurrent = (!current.soundCloud || status.soundCloud) &&
                    (!current.telegram || status.telegram)
                val hasWorkingService = status.soundCloud || (telegramDc != null && status.telegram)
                if (preservesCurrent && hasWorkingService && (status != current || allowEqual) &&
                    (partial == null || status.soundCloud)) {
                    partial = result.server
                }
            }
            onSummary("SoundCloud ответил на $soundCloudCount из ${candidates.size} узлов" +
                if (telegramDc == null) "" else ", Telegram — на $telegramCount")
            partial
        } finally {
            workers.forEach { it.cancel() }
        }
    }

    suspend fun pickBestServer(
        nativeLibDir: File,
        cacheDir: File,
        cfg: AppConfig,
        onProgress: (String) -> Unit,
        onLog: ((String) -> Unit)? = null,
    ): ServerProbeSummary {
        val servers = cfg.autoCandidates()
        if (servers.isEmpty()) return ServerProbeSummary(null, emptyMap())

        val pings = probeAllTcp(servers, onProgress).toMutableMap()
        val foreignCandidates = servers
            .filter { !it.isWhitelist }
            .sortedBy { pings[it.id] ?: Int.MAX_VALUE }
        val domesticFallback = servers
            .filter { it.isWhitelist }
            .sortedBy { pings[it.id] ?: Int.MAX_VALUE }
            .take(if (cfg.selectedServerId == AppConfig.WHITELIST_SERVER_ID) 8 else 1)
        val topCandidates = (foreignCandidates + domesticFallback)
            .map { it to (pings[it.id] ?: Int.MAX_VALUE) }

        val testedIds = topCandidates.mapTo(HashSet()) { it.first.id }
        val total = topCandidates.size
        val startedCount = java.util.concurrent.atomic.AtomicInteger(0)
        val semaphore = Semaphore(3)
        val probeResults = coroutineScope {
            topCandidates.map { pair ->
                async(Dispatchers.IO) {
                    semaphore.withPermit {
                        val srv = pair.first
                        val idx = startedCount.incrementAndGet()
                        onProgress("Проверка $idx/$total: ${srv.name}")
                        val probeResult = probeServerRealTrafficDetailed(nativeLibDir, cacheDir, srv, onLog)
                        srv to probeResult
                    }
                }
            }.awaitAll()
        }
        var bestForeignId: String? = null
        var bestForeignMs = Int.MAX_VALUE
        var bestDomesticId: String? = null
        var bestDomesticMs = Int.MAX_VALUE
        for ((srv, probeResult) in probeResults) {
            if (probeResult != null) {
                val realMs = probeResult.rttMs
                pings[srv.id] = realMs
                if (srv.isWhitelist) {
                    if (realMs < bestDomesticMs) {
                        bestDomesticMs = realMs
                        bestDomesticId = srv.id
                    }
                } else {
                    val isUdpQuic = srv.protocol in setOf(
                        com.blokirovka.core.model.Protocol.HYSTERIA2,
                        com.blokirovka.core.model.Protocol.HYSTERIA,
                        com.blokirovka.core.model.Protocol.TUIC,
                    )
                    val scoredMs = realMs +
                        (if (isUdpQuic) 250 else 0) +
                        (if (probeResult.googleGeoRu) 5_000 else 0)
                    if (scoredMs < bestForeignMs) {
                        bestForeignMs = scoredMs
                        bestForeignId = srv.id
                    }
                }
            } else {
                // Сбрасываем TCP-пинг для узла, не прошедшего реальный трафик,
                // чтобы «Автовыбор» не подключался к нерабочему серверу.
                pings[srv.id] = null
            }
        }
        val bestRealId = bestForeignId ?: bestDomesticId
        if (bestRealId != null) {
            for (id in pings.keys.toList()) {
                if (id !in testedIds) pings[id] = null
            }
        }
        return ServerProbeSummary(
            bestServerId = bestRealId,
            pingsById = pings,
        )
    }

    private fun tcpPing(host: String, port: Int, timeoutMs: Int): Int? {
        if (host.isBlank() || port <= 0) return null
        return runCatching {
            val t0 = System.currentTimeMillis()
            Socket().use { s ->
                s.connect(InetSocketAddress(host, port), timeoutMs)
            }
            (System.currentTimeMillis() - t0).toInt().coerceAtLeast(1)
        }.getOrNull()
    }
}
