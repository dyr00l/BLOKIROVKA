package com.blokirovka.engine.vpn

import android.annotation.SuppressLint
import android.net.Network
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import java.io.ByteArrayOutputStream
import java.io.DataInputStream
import java.io.EOFException
import java.io.InputStream
import java.net.Inet4Address
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket
import java.security.SecureRandom
import java.security.cert.X509Certificate
import java.util.Base64
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLong
import javax.net.ssl.SNIHostName
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLParameters
import javax.net.ssl.SSLSocket
import javax.net.ssl.SSLSocketFactory
import javax.net.ssl.X509TrustManager

/**
 * Встроенный локальный MTProto-прокси для Telegram (порт TgWsProxy на Kotlin/Android).
 * Каскад с привязкой сокетов к активной Network (Wi-Fi / LTE):
 * Worker -> запомненный маршрут DC -> гонка (Domain Fronting + CF wss:443 + CF ws:80) ->
 * запасные CF-домены / SNI -> прямой WSS Telegram -> прямой DC IP (или через SOCKS5 sing-box).
 */
class TgWsProxyServer(
    private val scope: CoroutineScope,
    private val onLog: (String) -> Unit,
) {
    private val rng = SecureRandom()
    private val clients = java.util.concurrent.ConcurrentHashMap.newKeySet<Socket>()
    private val activeConns = AtomicInteger(0)
    private val totalConns = AtomicLong(0L)
    private val lastSecretMismatchLogMs = AtomicLong(0L)

    @Volatile
    internal var lastProductionDc: Int = 2
        private set

    @Volatile
    private var serverSocket: ServerSocket? = null
    private var acceptJob: Job? = null

    @Volatile
    var port: Int = 0
        private set

    val isRunning: Boolean
        get() = serverSocket?.let { !it.isClosed } == true && acceptJob?.isActive == true

    fun stats(): Pair<Int, Long> = activeConns.get() to totalConns.get()

    fun start(
        listenPort: Int,
        secretHex: String,
        workerDomain: String = "",
        useVpnFallback: Boolean = true,
        upstreamSocksPortProvider: () -> Int = { 0 },
        preferVpnFirstProvider: () -> Boolean = { false },
        networkProvider: () -> Network? = { null },
    ) {
        stop()
        val secretBytes = TgWsCrypto.hexToBytes(secretHex)
        val server = ServerSocket(listenPort, 64, InetAddress.getByName("127.0.0.1"))
        serverSocket = server
        port = server.localPort

        acceptJob = scope.launch(Dispatchers.IO) {
            onLog("TgWsProxy запущен на 127.0.0.1:$port")
            while (isActive && !server.isClosed) {
                val client = try {
                    server.accept()
                } catch (_: Throwable) {
                    break
                }
                clients.add(client)
                totalConns.incrementAndGet()
                activeConns.incrementAndGet()
                launch(Dispatchers.IO) {
                    try {
                        handleClient(
                            client = client,
                            secret = secretBytes,
                            workerDomain = workerDomain.trim().lowercase(),
                            useVpnFallback = useVpnFallback,
                            upstreamSocksPort = upstreamSocksPortProvider(),
                            preferVpnFirst = preferVpnFirstProvider(),
                            networkProvider = networkProvider,
                        )
                    } catch (ce: CancellationException) {
                        throw ce
                    } catch (t: Throwable) {
                        if (!isBenignSocketClose(t)) {
                            val msg = t.message ?: t.javaClass.simpleName
                            if ("Неверный секрет" in msg) {
                                val now = System.currentTimeMillis()
                                val prev = lastSecretMismatchLogMs.get()
                                if (now - prev >= 30_000L && lastSecretMismatchLogMs.compareAndSet(prev, now)) {
                                    onLog("[TgWs] Неверный секрет MTProto — откройте вкладку «Обход» и нажмите «Открыть в Telegram»")
                                }
                            } else {
                                onLog("[TgWs] ошибка соединения: $msg")
                            }
                        }
                    } finally {
                        clients.remove(client)
                        activeConns.decrementAndGet()
                        runCatching { client.close() }
                    }
                }
            }
        }
    }

    fun reconnectClients() {
        clients.forEach { runCatching { it.close() } }
    }

    fun stop() {
        acceptJob?.cancel()
        acceptJob = null
        runCatching { serverSocket?.close() }
        serverSocket = null
        reconnectClients()
        port = 0
    }

    private fun isBenignSocketClose(t: Throwable): Boolean {
        if (t is EOFException) return true
        val msg = t.message?.lowercase().orEmpty()
        return "socket closed" in msg ||
            "broken pipe" in msg ||
            "connection reset" in msg ||
            "software caused connection abort" in msg ||
            "standalonecoroutine was cancelled" in msg
    }

    private suspend fun handleClient(
        client: Socket,
        secret: ByteArray,
        workerDomain: String,
        useVpnFallback: Boolean,
        upstreamSocksPort: Int,
        preferVpnFirst: Boolean,
        networkProvider: () -> Network?,
    ) {
        client.tcpNoDelay = true
        client.soTimeout = 60_000
        val cin = DataInputStream(client.getInputStream())
        val cout = client.getOutputStream()

        val init64 = ByteArray(64)
        cin.readFully(init64)
        val clientInit = TgWsCrypto.acceptInit(init64, secret)
        val relay = TgWsCrypto.relayInit(clientInit.protocol, clientInit.dc, clientInit.media)

        val dcIp = dcIp(clientInit.dc, clientInit.test)
        if (!clientInit.test && !clientInit.media && dcIp != null) lastProductionDc = clientInit.dc
        val started = System.currentTimeMillis()
        val (upstream, routeLabel) = connectUpstream(
            dc = clientInit.dc,
            media = clientInit.media,
            test = clientInit.test,
            dcIp = dcIp,
            workerDomain = workerDomain,
            useVpnFallback = useVpnFallback,
            upstreamSocksPort = upstreamSocksPort,
            preferVpnFirst = preferVpnFirst,
            network = networkProvider(),
        )
        val elapsedMs = (System.currentTimeMillis() - started).coerceAtLeast(1)
        onLog("[TgWs] DC${clientInit.dc}${if (clientInit.media) " media" else ""} -> $routeLabel ($elapsedMs мс)")

        val useSplitter = upstream is WebSocketUpstream
        val splitter = if (useSplitter) MtProtoSplitter(clientInit.protocol) else null

        upstream.use { remote ->
            remote.sendFrame(relay.bytes)
            coroutineScope {
                val upJob = launch(Dispatchers.IO) {
                    val buf = ByteArray(16 * 1024)
                    while (isActive) {
                        val n = cin.read(buf)
                        if (n <= 0) break
                        val chunk = buf.copyOf(n)
                        val plain = clientInit.decrypt.update(chunk) ?: continue
                        val out = relay.encrypt.update(plain) ?: continue
                        if (splitter != null) {
                            val packets = runCatching { splitter.push(out, plain) }.getOrElse {
                                splitter.flushRemaining()?.let { rem -> remote.sendFrame(rem) }
                                listOf(out)
                            }
                            for (pkt in packets) {
                                if (pkt.isNotEmpty()) remote.sendFrame(pkt)
                            }
                        } else {
                            remote.sendFrame(out)
                        }
                    }
                    splitter?.flushRemaining()?.let { rem ->
                        runCatching { remote.sendFrame(rem) }
                    }
                    remote.closeWrite()
                }
                val downJob = launch(Dispatchers.IO) {
                    while (isActive) {
                        val chunk = remote.readChunk() ?: break
                        val plain = relay.decrypt.update(chunk) ?: continue
                        val out = clientInit.encrypt.update(plain) ?: continue
                        cout.write(out)
                        cout.flush()
                    }
                    // После EOF от сервера освобождаем и ожидающее чтение клиента.
                    client.close()
                }
                upJob.join()
                downJob.join()
            }
        }
    }

    private suspend fun connectUpstream(
        dc: Int,
        media: Boolean,
        test: Boolean,
        dcIp: String?,
        workerDomain: String,
        useVpnFallback: Boolean,
        upstreamSocksPort: Int,
        preferVpnFirst: Boolean,
        network: Network?,
    ): Pair<UpstreamTransport, String> {
        val errors = ArrayList<String>()

        // Для медиа с разрешённым резервом пробуем VPN перед WebSocket:
        // успешный WebSocket Upgrade сам по себе не подтверждает передачу файлов.
        val vpnFirst = preferVpnFirst || (media && useVpnFallback)
        if (vpnFirst && upstreamSocksPort > 0 && dcIp != null) {
            val vpnRes = runCatching {
                val tcp = connectViaSocks5("127.0.0.1", upstreamSocksPort, dcIp, 443, timeoutMs = 4_000)
                tcp.soTimeout = 60_000
                TcpUpstream(tcp) to "vpn-tcp://$dcIp:443"
            }
            vpnRes.getOrNull()?.let { return it }
            vpnRes.exceptionOrNull()?.let { errors.add("vpn $dcIp: ${it.message}") }
        }

        // 1. Пользовательский Cloudflare Worker
        if (workerDomain.isNotEmpty() && dcIp != null) {
            val res = runCatching {
                openWebSocket(workerDomain, "/apiws?dst=$dcIp:443", tls = true, network = network)
            }
            res.getOrNull()?.let { return it to "worker://$workerDomain" }
            res.exceptionOrNull()?.let { errors.add("worker: ${it.message}") }
        }

        val normDc = if (dc == 203) 2 else dc
        val wsHostPrimary = if (media) "kws$normDc-1.web.telegram.org" else "kws$normDc.web.telegram.org"
        val frontIp = if (!test) TgWsRouting.frontingIpForDc(normDc) else null

        if (!test) {
            // 2a. Мгновенный повтор кэшированного маршрута для этого DC
            val pref = TgWsRouting.preferredRoute(normDc)
            if (pref != null) {
                val quick = when (pref.kind) {
                    TgRouteKind.FRONTING -> runCatching {
                        val sni = pref.sni.ifEmpty { TgWsRouting.frontingSnis.first() }
                        openFrontingWebSocket(pref.hostOrIp, wsHostPrimary, sni, network = network) to
                            "fronting://$sni@${pref.hostOrIp}"
                    }
                    TgRouteKind.CF_WSS -> {
                        val h = "kws$normDc.${pref.hostOrIp}"
                        runCatching { openWebSocket(h, "/apiws", tls = true, network = network) to "wss://$h" }
                    }
                    TgRouteKind.CF_WS -> {
                        val h = "kws$normDc.${pref.hostOrIp}"
                        runCatching { openWebSocket(h, "/apiws", tls = false, network = network) to "ws://$h" }
                    }
                }
                quick.getOrNull()?.let { return it }
                quick.exceptionOrNull()?.let { errors.add("cached: ${it.message}") }
            }

            // 2b. Параллельная гонка 3 маршрутов: Domain Fronting (LTE-спаситель) + CF wss:// + CF ws://
            val cfBases = TgWsRouting.orderedCfBases(normDc, limit = 6)
            val firstBase = cfBases.firstOrNull()
            val raced = raceMobileAndWifi(
                normDc = normDc,
                frontIp = frontIp,
                wsHost = wsHostPrimary,
                cfBase = firstBase,
                network = network,
            )
            if (raced != null) {
                return raced
            }

            // 2c. Запасной SNI для Domain Fronting
            if (frontIp != null) {
                for (sni in TgWsRouting.frontingSnis.drop(1)) {
                    val res = runCatching {
                        openFrontingWebSocket(frontIp, wsHostPrimary, sni, network = network)
                    }
                    res.getOrNull()?.let { ws ->
                        TgWsRouting.preferRoute(normDc, TgRouteChoice(TgRouteKind.FRONTING, frontIp, sni))
                        return ws to "fronting://$sni@$frontIp"
                    }
                    res.exceptionOrNull()?.let { errors.add("fronting($sni): ${it.message}") }
                }
            }

            // 2d. Остальные домены CF-пула
            for (base in cfBases.drop(1)) {
                val host = "kws$normDc.$base"
                val tryWsFirst = TgWsRouting.preferPlainWs
                val first = runCatching { openWebSocket(host, "/apiws", tls = !tryWsFirst, network = network) }
                first.getOrNull()?.let { ws ->
                    TgWsRouting.preferCfRoute(normDc, base, tls = !tryWsFirst)
                    return ws to "${if (!tryWsFirst) "wss" else "ws"}://$host"
                }
                val second = runCatching { openWebSocket(host, "/apiws", tls = tryWsFirst, network = network) }
                second.getOrNull()?.let { ws ->
                    TgWsRouting.preferCfRoute(normDc, base, tls = tryWsFirst)
                    return ws to "${if (tryWsFirst) "wss" else "ws"}://$host"
                }
                first.exceptionOrNull()?.let { errors.add("$host: ${it.message}") }
            }
        }

        // 3. Прямой WSS Telegram
        if (!test) {
            val directHosts = buildList {
                if (media) add("kws$normDc-1.web.telegram.org")
                add("kws$normDc.web.telegram.org")
            }
            for (host in directHosts) {
                val wss = runCatching { openWebSocket(host, "/apiws", tls = true, network = network) }
                wss.getOrNull()?.let { return it to "direct-wss://$host" }
                wss.exceptionOrNull()?.let { errors.add("direct $host: ${it.message}") }
            }
        }

        // 4. TCP-фолбэк на DC IP (через VPN SOCKS5 при наличии или напрямую)
        if (dcIp != null) {
            val tcpRes = runCatching {
                val tcp = if (useVpnFallback && upstreamSocksPort > 0) {
                    connectViaSocks5("127.0.0.1", upstreamSocksPort, dcIp, 443, timeoutMs = 3_500)
                } else {
                    connectTcpPreferIpv4(dcIp, 443, timeoutMs = 2_500, network = network)
                }
                tcp.soTimeout = 60_000
                val label = if (useVpnFallback && upstreamSocksPort > 0) "vpn-tcp://$dcIp:443" else "tcp://$dcIp:443"
                TcpUpstream(tcp) to label
            }
            tcpRes.getOrNull()?.let { return it }
            tcpRes.exceptionOrNull()?.let { errors.add("tcp $dcIp: ${it.message}") }
        }

        val reason = errors.take(3).joinToString("; ")
        throw IllegalStateException("Нет маршрута до Telegram DC$dc ($reason)")
    }

    /**
     * Одновременная гонка 3 независимых маршрутов: Domain Fronting (443) + CF wss:// (443) + CF ws:// (80).
     */
    private suspend fun raceMobileAndWifi(
        normDc: Int,
        frontIp: String?,
        wsHost: String,
        cfBase: String?,
        network: Network?,
    ): Pair<UpstreamTransport, String>? {
        val cfHost = cfBase?.let { "kws$normDc.$it" }
        val totalBranches = (if (frontIp != null) 1 else 0) + (if (cfHost != null) 2 else 0)
        if (totalBranches == 0) return null

        return withTimeoutOrNull(2_600) {
            coroutineScope {
                val winner = CompletableDeferred<Pair<WebSocketUpstream, Pair<TgRouteChoice, String>>>()
                val doneCount = AtomicInteger(0)
                val jobs = ArrayList<Job>(3)

                fun finishBranch(ws: WebSocketUpstream?, choice: TgRouteChoice, label: String) {
                    if (ws != null) {
                        if (!winner.complete(ws to (choice to label))) {
                            ws.close()
                        }
                    } else if (doneCount.incrementAndGet() >= totalBranches && !winner.isCompleted) {
                        winner.cancel()
                    }
                }

                if (frontIp != null) {
                    val sni = TgWsRouting.frontingSnis.first()
                    jobs += launch(Dispatchers.IO) {
                        val ws = runCatching {
                            openFrontingWebSocket(frontIp, wsHost, sni, network = network)
                        }.getOrNull()
                        finishBranch(
                            ws,
                            TgRouteChoice(TgRouteKind.FRONTING, frontIp, sni),
                            "fronting://$sni@$frontIp",
                        )
                    }
                }

                if (cfHost != null && cfBase != null) {
                    jobs += launch(Dispatchers.IO) {
                        val ws = runCatching {
                            openWebSocket(cfHost, "/apiws", tls = true, network = network)
                        }.getOrNull()
                        finishBranch(
                            ws,
                            TgRouteChoice(TgRouteKind.CF_WSS, cfBase),
                            "wss://$cfHost",
                        )
                    }

                    jobs += launch(Dispatchers.IO) {
                        if (!TgWsRouting.preferPlainWs) delay(200)
                        if (winner.isCompleted) {
                            finishBranch(null, TgRouteChoice(TgRouteKind.CF_WS, cfBase), "")
                            return@launch
                        }
                        val ws = runCatching {
                            openWebSocket(cfHost, "/apiws", tls = false, network = network)
                        }.getOrNull()
                        finishBranch(
                            ws,
                            TgRouteChoice(TgRouteKind.CF_WS, cfBase),
                            "ws://$cfHost",
                        )
                    }
                }

                try {
                    val (ws, meta) = winner.await()
                    val (choice, label) = meta
                    TgWsRouting.preferRoute(normDc, choice)
                    ws to label
                } catch (_: Throwable) {
                    null
                } finally {
                    jobs.forEach { it.cancel() }
                }
            }
        }
    }

    private fun openFrontingWebSocket(
        dcIp: String,
        wsHost: String,
        sni: String,
        path: String = "/apiws",
        network: Network? = null,
    ): WebSocketUpstream {
        val tcp = connectTcpPreferIpv4(dcIp, 443, timeoutMs = 1_800, network = network)
        tcp.soTimeout = 2_200

        // При Domain Fronting TLS SNI = sprinthost.ru/max.ru, а сертификат отдаёт Telegram (*.web.telegram.org),
        // аналогично danger_accept_invalid_hostnames(true) в vendor/tg-ws-proxy-plus/src/network.rs.
        val ssl = (frontingSslFactory.createSocket(tcp, sni, 443, true) as SSLSocket).apply {
            sslParameters = SSLParameters().apply {
                serverNames = listOf(SNIHostName(sni))
            }
            startHandshake()
        }
        return completeWebSocketUpgrade(ssl, wsHost, path, port = 443)
    }

    private fun openWebSocket(
        host: String,
        path: String,
        tls: Boolean,
        network: Network? = null,
    ): WebSocketUpstream {
        val port = if (tls) 443 else 80
        val tcp = connectTcpPreferIpv4(host, port, timeoutMs = 1_800, network = network)
        tcp.soTimeout = 2_200

        val socket: Socket = if (tls) {
            val sslFactory = SSLSocketFactory.getDefault() as SSLSocketFactory
            (sslFactory.createSocket(tcp, host, port, true) as SSLSocket).apply {
                sslParameters = SSLParameters().apply {
                    serverNames = listOf(SNIHostName(host))
                }
                startHandshake()
            }
        } else {
            tcp
        }
        return completeWebSocketUpgrade(socket, host, path, port)
    }

    private fun completeWebSocketUpgrade(
        socket: Socket,
        hostHeader: String,
        path: String,
        port: Int,
    ): WebSocketUpstream {
        val keyBytes = ByteArray(16).also { rng.nextBytes(it) }
        val wsKey = Base64.getEncoder().encodeToString(keyBytes)
        val req = buildString {
            append("GET ").append(path).append(" HTTP/1.1\r\n")
            append("Host: ").append(hostHeader).append("\r\n")
            append("Upgrade: websocket\r\n")
            append("Connection: Upgrade\r\n")
            append("Sec-WebSocket-Key: ").append(wsKey).append("\r\n")
            append("Sec-WebSocket-Version: 13\r\n")
            if (!path.startsWith("/apiws?dst=")) {
                append("Sec-WebSocket-Protocol: binary\r\n")
            }
            append("\r\n")
        }
        val out = socket.getOutputStream()
        out.write(req.toByteArray(Charsets.US_ASCII))
        out.flush()

        val headerText = readHttpHeaders(socket.getInputStream())
        val statusLine = headerText.lineSequence().firstOrNull().orEmpty()
        if (!statusLine.contains("101")) {
            runCatching { socket.close() }
            throw IllegalStateException("WS $hostHeader$path ($port): $statusLine")
        }
        socket.soTimeout = 60_000
        return WebSocketUpstream(socket, rng)
    }

    private fun readHttpHeaders(input: InputStream): String {
        val baos = ByteArrayOutputStream(512)
        var prev1 = 0
        var prev2 = 0
        var prev3 = 0
        while (baos.size() < 8192) {
            val b = input.read()
            if (b < 0) throw EOFException("Неожиданный конец ответа WebSocket")
            baos.write(b)
            if (prev3 == '\r'.code && prev2 == '\n'.code && prev1 == '\r'.code && b == '\n'.code) {
                return baos.toString(Charsets.ISO_8859_1.name())
            }
            prev3 = prev2
            prev2 = prev1
            prev1 = b
        }
        throw IllegalStateException("Слишком длинный заголовок HTTP ответа WebSocket")
    }

    private interface UpstreamTransport : AutoCloseable {
        fun sendFrame(data: ByteArray)
        fun readChunk(): ByteArray?
        fun closeWrite()
    }

    private class TcpUpstream(private val socket: Socket) : UpstreamTransport {
        private val input = socket.getInputStream()
        private val output = socket.getOutputStream()
        private val buf = ByteArray(16 * 1024)

        override fun sendFrame(data: ByteArray) {
            synchronized(output) {
                output.write(data)
                output.flush()
            }
        }

        override fun readChunk(): ByteArray? {
            val n = input.read(buf)
            return if (n <= 0) null else buf.copyOf(n)
        }

        override fun closeWrite() {
            runCatching { socket.shutdownOutput() }
        }

        override fun close() {
            runCatching { socket.close() }
        }
    }

    private class WebSocketUpstream(
        private val socket: Socket,
        private val rng: SecureRandom,
    ) : UpstreamTransport {
        private val input = DataInputStream(socket.getInputStream())
        private val output = socket.getOutputStream()
        private val writeLock = Any()

        override fun sendFrame(data: ByteArray) {
            writeWsFrame(0x02, data)
        }

        private fun writeWsFrame(opcode: Int, payload: ByteArray) {
            val len = payload.size
            val mask = ByteArray(4).also { rng.nextBytes(it) }
            val header = ByteArrayOutputStream(14)
            header.write(0x80 or (opcode and 0x0F))
            when {
                len <= 125 -> header.write(0x80 or len)
                len <= 65_535 -> {
                    header.write(0x80 or 126)
                    header.write((len ushr 8) and 0xFF)
                    header.write(len and 0xFF)
                }
                else -> {
                    header.write(0x80 or 127)
                    val l = len.toLong()
                    for (shift in 56 downTo 0 step 8) {
                        header.write(((l ushr shift) and 0xFF).toInt())
                    }
                }
            }
            header.write(mask)
            val masked = ByteArray(len) { i ->
                (payload[i].toInt() xor mask[i and 3].toInt()).toByte()
            }
            synchronized(writeLock) {
                output.write(header.toByteArray())
                output.write(masked)
                output.flush()
            }
        }

        override fun readChunk(): ByteArray? {
            while (true) {
                val b0: Int
                val b1: Int
                try {
                    b0 = input.readUnsignedByte()
                    b1 = input.readUnsignedByte()
                } catch (_: EOFException) {
                    return null
                }
                val opcode = b0 and 0x0F
                val masked = (b1 and 0x80) != 0
                var len = (b1 and 0x7F).toLong()
                if (len == 126L) {
                    len = input.readUnsignedShort().toLong()
                } else if (len == 127L) {
                    len = input.readLong()
                }
                if (len < 0 || len > 16L * 1024L * 1024L) return null

                val mask = if (masked) ByteArray(4).also { input.readFully(it) } else null
                val payload = ByteArray(len.toInt())
                input.readFully(payload)
                if (mask != null) {
                    for (i in payload.indices) {
                        payload[i] = (payload[i].toInt() xor mask[i and 3].toInt()).toByte()
                    }
                }

                when (opcode) {
                    0x00, 0x01, 0x02 -> if (payload.isNotEmpty()) return payload
                    0x08 -> return null
                    0x09 -> runCatching { writeWsFrame(0x0A, payload) }
                    0x0A -> Unit
                    else -> Unit
                }
            }
        }

        override fun closeWrite() {
            runCatching { writeWsFrame(0x08, ByteArray(0)) }
        }

        override fun close() {
            runCatching { socket.close() }
        }
    }

    companion object {
        private val frontingSslFactory: SSLSocketFactory by lazy { buildFrontingSslFactory() }

        @SuppressLint("CustomX509TrustManager", "TrustAllX509TrustManager")
        private fun buildFrontingSslFactory(): SSLSocketFactory {
            val trustAll = arrayOf<X509TrustManager>(
                object : X509TrustManager {
                    override fun checkClientTrusted(chain: Array<out X509Certificate>?, authType: String?) = Unit
                    override fun checkServerTrusted(chain: Array<out X509Certificate>?, authType: String?) = Unit
                    override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()
                },
            )
            return SSLContext.getInstance("TLS").apply {
                init(null, trustAll, SecureRandom())
            }.socketFactory
        }

        fun dcIp(dc: Int, test: Boolean): String? = when {
            test && dc == 1 -> "149.154.175.10"
            test && dc == 2 -> "149.154.167.40"
            test && dc == 3 -> "149.154.175.117"
            !test && dc == 1 -> "149.154.175.50"
            !test && dc == 2 -> "149.154.167.51"
            !test && dc == 3 -> "149.154.175.100"
            !test && dc == 4 -> "149.154.167.91"
            !test && dc == 5 -> "149.154.171.5"
            !test && dc == 203 -> "91.105.192.100"
            else -> null
        }

        fun connectTcpPreferIpv4(
            host: String,
            port: Int,
            timeoutMs: Int,
            network: Network? = null,
        ): Socket {
            val all = network?.let { runCatching { it.getAllByName(host) }.getOrNull() }
                ?: InetAddress.getAllByName(host)
            val ordered = all.sortedBy { if (it is Inet4Address) 0 else 1 }.take(4)
            var lastErr: Throwable? = null
            for (addr in ordered) {
                val sock = Socket()
                try {
                    sock.tcpNoDelay = true
                    network?.let { runCatching { it.bindSocket(sock) } }
                    sock.connect(InetSocketAddress(addr, port), timeoutMs)
                    return sock
                } catch (t: Throwable) {
                    runCatching { sock.close() }
                    lastErr = t
                }
            }
            throw (lastErr ?: IllegalStateException("Не удалось подключиться к $host:$port"))
        }

        fun connectViaSocks5(
            proxyHost: String,
            proxyPort: Int,
            targetHost: String,
            targetPort: Int,
            timeoutMs: Int = 3_000,
        ): Socket {
            val socket = Socket()
            try {
                return openSocksTunnel(socket, proxyHost, proxyPort, targetHost, targetPort, timeoutMs)
            } catch (error: Throwable) {
                runCatching { socket.close() }
                throw error
            }
        }

        private fun openSocksTunnel(
            socket: Socket,
            proxyHost: String,
            proxyPort: Int,
            targetHost: String,
            targetPort: Int,
            timeoutMs: Int,
        ): Socket {
            socket.tcpNoDelay = true
            socket.connect(InetSocketAddress(proxyHost, proxyPort), timeoutMs)
            socket.soTimeout = timeoutMs

            val input = DataInputStream(socket.getInputStream())
            val output = socket.getOutputStream()

            output.write(byteArrayOf(0x05, 0x01, 0x00))
            output.flush()
            val greet = ByteArray(2)
            input.readFully(greet)
            if (greet[0] != 0x05.toByte() || greet[1] != 0x00.toByte()) {
                socket.close()
                throw IllegalStateException("SOCKS5 отказ авторизации")
            }

            val ipv4 = if (targetHost.all { ch -> ch.isDigit() || ch == '.' }) {
                runCatching { InetAddress.getByName(targetHost) }.getOrNull()
            } else {
                null
            }
            val hostBytes = targetHost.toByteArray(Charsets.UTF_8)
            val req = ByteArrayOutputStream(16 + hostBytes.size)
            req.write(0x05)
            req.write(0x01)
            req.write(0x00)
            if (ipv4 != null && ipv4.address.size == 4) {
                req.write(0x01)
                req.write(ipv4.address)
            } else {
                req.write(0x03)
                req.write(hostBytes.size)
                req.write(hostBytes)
            }
            req.write((targetPort ushr 8) and 0xFF)
            req.write(targetPort and 0xFF)
            output.write(req.toByteArray())
            output.flush()

            val rep = ByteArray(4)
            input.readFully(rep)
            if (rep[1] != 0x00.toByte()) {
                socket.close()
                throw IllegalStateException("SOCKS5 ошибка подключения: code=${rep[1].toInt() and 0xFF}")
            }
            when (rep[3].toInt() and 0xFF) {
                0x01 -> input.readFully(ByteArray(4 + 2))
                0x03 -> {
                    val l = input.readUnsignedByte()
                    input.readFully(ByteArray(l + 2))
                }
                0x04 -> input.readFully(ByteArray(16 + 2))
            }
            return socket
        }
    }
}
