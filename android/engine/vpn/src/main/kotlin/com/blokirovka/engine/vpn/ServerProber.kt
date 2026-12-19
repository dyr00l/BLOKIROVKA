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

    suspend fun probeServerRealTraffic(
        nativeLibDir: File,
        cacheDir: File,
        server: ServerEntry,
        onLog: ((String) -> Unit)? = null,
        mobile: Boolean = false,
        telegramDc: Int = 2,
    ): Int? = withContext(Dispatchers.IO) {
        val bin = File(nativeLibDir, "libsingbox.so")
        if (!bin.exists()) return@withContext null

        val port = ServerSocket(0).use { it.localPort }
        val tmpCfgFile = File(cacheDir, "probe_${server.id.take(8)}_$port.json")
        val tmpLogFile = File(cacheDir, "probe_${server.id.take(8)}_$port.log")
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
            tmpCfgFile.writeText(
                SingBoxConfigBuilder.build(
                    cfg = probeCfg,
                    server = server,
                    socksPort = port,
                    dpiPort = null,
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
            if (mobile) {
                if (!probeTelegram(port, telegramDc)) return@withContext null
                val youtube = runHttpProbe("https://www.youtube.com/generate_204", 204)
                    ?: return@withContext null
                val discord = runHttpProbe("https://discord.com/api/v10/gateway", 200)
                    ?: return@withContext null
                val telegram = runHttpProbe("https://web.telegram.org/", 200)
                    ?: return@withContext null
                return@withContext (youtube + discord + telegram) / 3
            }
            val firstMs = runHttpProbe("https://www.google.com/generate_204") ?: return@withContext null
            val secondMs = runHttpProbe("https://cp.cloudflare.com/generate_204") ?: return@withContext null
            ((firstMs + secondMs) / 2).coerceAtLeast(1)
        } catch (t: Throwable) {
            if (t is kotlinx.coroutines.CancellationException) throw t
            onLog?.invoke("[Проба ${server.protocol.badge} ${server.name}] ${logTailOr(t.message ?: t.javaClass.simpleName)}")
            null
        } finally {
            runCatching { proc?.destroyForcibly() }
            runCatching { tmpCfgFile.delete() }
            runCatching { tmpLogFile.delete() }
        }
    }

    suspend fun firstWorkingMobileServer(
        nativeLibDir: File,
        cacheDir: File,
        candidates: List<ServerEntry>,
        telegramDc: Int,
        onWinner: suspend (ServerEntry) -> Unit,
    ) = coroutineScope {
        val queue = Channel<ServerEntry>(Channel.UNLIMITED)
        candidates.forEach { queue.trySend(it) }
        queue.close()
        val results = Channel<ServerEntry?>(Channel.UNLIMITED)
        val workers = List(minOf(4, candidates.size)) {
            launch {
                for (server in queue) {
                    if (probeServerRealTraffic(nativeLibDir, cacheDir, server, mobile = true, telegramDc = telegramDc) != null) {
                        results.send(server)
                        break
                    }
                }
                results.trySend(null)
            }
        }
        try {
            var finished = 0
            while (finished < workers.size) {
                val winner = results.receive()
                if (winner == null) finished++ else {
                    onWinner(winner)
                    return@coroutineScope
                }
            }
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
                        val realMs = probeServerRealTraffic(nativeLibDir, cacheDir, srv, onLog)
                        srv to realMs
                    }
                }
            }.awaitAll()
        }
        var bestForeignId: String? = null
        var bestForeignMs = Int.MAX_VALUE
        var bestDomesticId: String? = null
        var bestDomesticMs = Int.MAX_VALUE
        for ((srv, realMs) in probeResults) {
            if (realMs != null) {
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
                    val scoredMs = if (isUdpQuic) realMs + 250 else realMs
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
