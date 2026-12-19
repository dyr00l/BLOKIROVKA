package com.blokirovka.engine.vpn

import android.net.Network
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import java.io.BufferedReader
import java.io.ByteArrayOutputStream
import java.io.InputStreamReader
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.Socket
import java.net.URI
import java.util.Collections
import javax.net.ssl.HttpsURLConnection
import javax.net.ssl.SNIHostName
import javax.net.ssl.SSLSocket
import javax.net.ssl.SSLSocketFactory

data class SmartDnsRoute(
    val providerName: String,
    val proxyIp: String,
    val cleanGemini: Boolean,
    val latencyMs: Int,
)

/**
 * Автоматический подбор рабочего SmartDNS / SNI-прокси для AI-сервисов без root.
 * Эмулирует работу Magisk-модулей подмены /system/etc/hosts (например, Unlock AI / dns.malw.link),
 * но автоматически проверяет живые провайдеры и отсеивает неработающие или «нативные» IP Google.
 */
object SmartDnsProber {
    private const val GEMINI_HOST = "gemini.google.com"
    private const val ROBIN_HOST = "robinfrontend-pa.googleapis.com"
    private const val DNS_TIMEOUT_MS = 2_500
    private const val HTTPS_TIMEOUT_MS = 3_500
    private const val TLS_TIMEOUT_MS = 3_000

    private val nativeGooglePrefixes = listOf(
        "142.250.",
        "142.251.",
        "172.217.",
        "172.253.",
        "216.58.",
        "64.233.",
        "74.125.",
        "209.85.",
    )

    private sealed class Provider(val name: String) {
        class Doh(name: String, val url: String) : Provider(name)
        class Udp(name: String, val servers: List<String>) : Provider(name)
    }

    private val providers: List<Provider> = listOf(
        Provider.Doh("MagicDNS", "https://dns.magicdns.ru/dns-query"),
        Provider.Udp("dns.malw.link", listOf("164.5.224.81", "179.254.166.171")),
        Provider.Udp("Перевал", listOf("153.80.200.170")),
        Provider.Udp("WebShift", listOf("31.31.207.68")),
        Provider.Udp("GeoHide", listOf("193.233.112.88")),
    )

    suspend fun probeBest(
        network: Network?,
        onLog: (String) -> Unit,
    ): SmartDnsRoute? = coroutineScope {
        val candidates = providers.map { provider ->
            async(Dispatchers.IO) {
                probeProvider(provider, network)
            }
        }.awaitAll().filterNotNull()

        val best = candidates.sortedWith(
            compareByDescending<SmartDnsRoute> { it.cleanGemini }
                .thenBy { it.latencyMs },
        ).firstOrNull()

        if (best != null) {
            val suffix = if (best.cleanGemini) "" else ", возможна капча"
            onLog("SmartDNS AI (без root): ${best.providerName} → ${best.proxyIp} (${best.latencyMs} мс$suffix)")
        } else {
            onLog("SmartDNS AI: рабочие SNI-прокси недоступны, используем VPN")
        }
        best
    }

    private fun probeProvider(provider: Provider, network: Network?): SmartDnsRoute? {
        val geminiIps = resolve(provider, GEMINI_HOST, network).filter(::isValidProxyIp)
        if (geminiIps.isEmpty()) return null
        val robinIps = resolve(provider, ROBIN_HOST, network).filter(::isValidProxyIp).toSet()
        // Сначала проверяем IP, которые провайдер подменяет и для web, и для gRPC API Android.
        val orderedIps = (geminiIps.filter { it in robinIps } + geminiIps).distinct()

        for (ip in orderedIps.take(2)) {
            val check = verifyGeminiHttps(ip, network) ?: continue
            if (!verifyTlsSni(ip, ROBIN_HOST, network)) continue
            return SmartDnsRoute(
                providerName = provider.name,
                proxyIp = ip,
                cleanGemini = check.first,
                latencyMs = check.second,
            )
        }
        return null
    }

    private fun resolve(provider: Provider, host: String, network: Network?): List<String> = when (provider) {
        is Provider.Doh -> resolveDoh(provider.url, host, network)
        is Provider.Udp -> {
            for (server in provider.servers) {
                val ips = resolveUdp(server, host, network)
                if (ips.isNotEmpty()) return ips
            }
            emptyList()
        }
    }

    private fun resolveDoh(urlStr: String, host: String, network: Network?): List<String> = runCatching {
        val url = URI(urlStr).toURL()
        val conn = (network?.openConnection(url) ?: url.openConnection()) as HttpsURLConnection
        try {
            conn.connectTimeout = DNS_TIMEOUT_MS
            conn.readTimeout = DNS_TIMEOUT_MS
            conn.requestMethod = "POST"
            conn.doOutput = true
            conn.instanceFollowRedirects = true
            conn.setRequestProperty("Content-Type", "application/dns-message")
            conn.setRequestProperty("Accept", "application/dns-message")
            conn.setRequestProperty("Connection", "close")
            conn.outputStream.use { it.write(buildDnsQuery(host)) }
            if (conn.responseCode != 200) return emptyList()
            val body = conn.inputStream.use { it.readBytes() }
            parseIpv4Answers(body)
        } finally {
            conn.disconnect()
        }
    }.getOrDefault(emptyList())

    private fun resolveUdp(serverIp: String, host: String, network: Network?): List<String> = runCatching {
        DatagramSocket().use { socket ->
            socket.soTimeout = DNS_TIMEOUT_MS
            network?.bindSocket(socket)
            val query = buildDnsQuery(host)
            val addr = InetAddress.getByName(serverIp)
            socket.send(DatagramPacket(query, query.size, addr, 53))
            val buf = ByteArray(1500)
            val resp = DatagramPacket(buf, buf.size)
            socket.receive(resp)
            parseIpv4Answers(buf.copyOf(resp.length))
        }
    }.getOrDefault(emptyList())

    /**
     * Проверяет реальный HTTPS-запрос к Gemini через SNI-прокси.
     * Возвращает Pair(cleanGemini, latencyMs) или null при ошибке/блокировке/5xx.
     */
    private fun verifyGeminiHttps(proxyIp: String, network: Network?): Pair<Boolean, Int>? = withProbeSocket { raw ->
        val startMs = System.currentTimeMillis()
        network?.bindSocket(raw)
        raw.connect(InetSocketAddress(proxyIp, 443), HTTPS_TIMEOUT_MS)
        raw.soTimeout = HTTPS_TIMEOUT_MS
        val sf = SSLSocketFactory.getDefault() as SSLSocketFactory
        (sf.createSocket(raw, GEMINI_HOST, 443, true) as SSLSocket).use { ssl ->
            ssl.soTimeout = HTTPS_TIMEOUT_MS
            val params = ssl.sslParameters
            params.serverNames = Collections.singletonList(SNIHostName(GEMINI_HOST))
            params.endpointIdentificationAlgorithm = "HTTPS"
            ssl.sslParameters = params
            ssl.startHandshake()

            val os = ssl.outputStream
            os.write(
                (
                    "GET / HTTP/1.1\r\n" +
                        "Host: $GEMINI_HOST\r\n" +
                        "User-Agent: Mozilla/5.0\r\n" +
                        "Connection: close\r\n\r\n"
                    ).toByteArray(Charsets.US_ASCII),
            )
            os.flush()

            val reader = BufferedReader(InputStreamReader(ssl.inputStream, Charsets.US_ASCII))
            val statusLine = reader.readLine() ?: return@withProbeSocket null
            val status = statusLine.split(' ').getOrNull(1)?.toIntOrNull() ?: return@withProbeSocket null
            var location = ""
            while (true) {
                val line = reader.readLine() ?: break
                if (line.isEmpty()) break
                if (line.startsWith("location:", ignoreCase = true)) {
                    location = line.substring(9).trim()
                }
            }
            if (status >= 500 || location.contains("unsupported", ignoreCase = true)) {
                return@withProbeSocket null
            }
            val clean = when (status) {
                in 200..299 -> true
                in 300..399 -> !location.contains("/sorry/", ignoreCase = true)
                else -> return@withProbeSocket null
            }
            val latency = (System.currentTimeMillis() - startMs).coerceAtLeast(1L).toInt()
            clean to latency
        }
    }

    private fun verifyTlsSni(proxyIp: String, sniHost: String, network: Network?): Boolean = withProbeSocket { raw ->
        network?.bindSocket(raw)
        raw.connect(InetSocketAddress(proxyIp, 443), TLS_TIMEOUT_MS)
        raw.soTimeout = TLS_TIMEOUT_MS
        val sf = SSLSocketFactory.getDefault() as SSLSocketFactory
        (sf.createSocket(raw, sniHost, 443, true) as SSLSocket).use { ssl ->
            ssl.soTimeout = TLS_TIMEOUT_MS
            val params = ssl.sslParameters
            params.serverNames = Collections.singletonList(SNIHostName(sniHost))
            params.endpointIdentificationAlgorithm = "HTTPS"
            ssl.sslParameters = params
            ssl.startHandshake()
            true
        }
    } ?: false

    private inline fun <T> withProbeSocket(block: (Socket) -> T): T? =
        runCatching { Socket().use(block) }.getOrNull()

    internal fun buildDnsQuery(host: String): ByteArray {
        val out = ByteArrayOutputStream()
        // Заголовок RFC 1035: ID=0x1234, RD=1, QDCOUNT=1
        out.write(byteArrayOf(0x12, 0x34, 0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00))
        val cleanHost = host.trim().lowercase().trimEnd('.')
        for (label in cleanHost.split('.')) {
            if (label.isEmpty()) continue
            val bytes = label.toByteArray(Charsets.US_ASCII)
            out.write(bytes.size)
            out.write(bytes)
        }
        // Конец имени + QTYPE=A (1) + QCLASS=IN (1)
        out.write(byteArrayOf(0x00, 0x00, 0x01, 0x00, 0x01))
        return out.toByteArray()
    }

    internal fun parseIpv4Answers(response: ByteArray): List<String> {
        if (response.size < 12) return emptyList()
        val qdCount = readU16(response, 4)
        val anCount = readU16(response, 6)
        if (anCount <= 0) return emptyList()

        var pos = 12
        repeat(qdCount) {
            pos = skipDnsName(response, pos)
            if (pos < 0 || pos + 4 > response.size) return emptyList()
            pos += 4 // QTYPE + QCLASS
        }

        val ips = mutableListOf<String>()
        repeat(anCount) {
            pos = skipDnsName(response, pos)
            if (pos < 0 || pos + 10 > response.size) return ips
            val type = readU16(response, pos)
            val rdLength = readU16(response, pos + 8)
            pos += 10
            if (pos + rdLength > response.size) return ips
            if (type == 1 && rdLength == 4) {
                val ip = buildString {
                    append(response[pos].toInt() and 0xFF).append('.')
                    append(response[pos + 1].toInt() and 0xFF).append('.')
                    append(response[pos + 2].toInt() and 0xFF).append('.')
                    append(response[pos + 3].toInt() and 0xFF)
                }
                ips.add(ip)
            }
            pos += rdLength
        }
        return ips
    }

    internal fun isNativeGoogleIp(ip: String): Boolean =
        nativeGooglePrefixes.any { ip.startsWith(it) }

    private fun isValidProxyIp(ip: String): Boolean {
        val parts = ip.split('.')
        if (parts.size != 4) return false
        val octets = parts.map { it.toIntOrNull() ?: return false }
        if (octets.any { it !in 0..255 }) return false
        val a = octets[0]
        val b = octets[1]
        if (a == 0 || a == 10 || a == 127 || a >= 224) return false
        if (a == 169 && b == 254) return false
        if (a == 172 && b in 16..31) return false
        if (a == 192 && b == 168) return false
        if (a == 100 && b in 64..127) return false
        return !isNativeGoogleIp(ip)
    }

    private fun readU16(buf: ByteArray, offset: Int): Int =
        ((buf[offset].toInt() and 0xFF) shl 8) or (buf[offset + 1].toInt() and 0xFF)

    private fun skipDnsName(buf: ByteArray, start: Int): Int {
        var pos = start
        var steps = 0
        while (pos < buf.size && steps < 128) {
            val len = buf[pos].toInt() and 0xFF
            if (len == 0) return pos + 1
            if ((len and 0xC0) == 0xC0) {
                return if (pos + 2 <= buf.size) pos + 2 else -1
            }
            pos += len + 1
            steps++
        }
        return -1
    }
}
