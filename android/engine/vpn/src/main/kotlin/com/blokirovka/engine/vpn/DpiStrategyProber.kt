package com.blokirovka.engine.vpn

import android.net.Network
import com.blokirovka.core.model.DpiPresets
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.ByteArrayOutputStream
import java.io.File
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.Inet4Address
import java.net.InetAddress
import java.net.ServerSocket
import javax.net.ssl.SNIHostName
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import javax.net.ssl.SSLSocket
import javax.net.ssl.SSLSocketFactory

data class DpiProbeSummary(
    val bestPresetId: String?,
    val resultsMsByPreset: Map<String, Int>,
)

/**
 * Автоподбор рабочей стратегии ByeDPI (ciadpi) для текущей Wi-Fi или мобильной сети.
 * Статический бинарник libciadpi.so не имеет /etc/resolv.conf на Android, поэтому
 * домен резолвится в IPv4 на уровне JVM (с UDP DNS фолбэком 77.88.8.8) до вызова SOCKS5 CONNECT.
 */
object DpiStrategyProber {
    private val probeTargets = listOf(
        "www.youtube.com" to 443,
        "redirector.googlevideo.com" to 443,
        "youtubei.googleapis.com" to 443,
        "i.ytimg.com" to 443,
        "discord.com" to 443,
        "gateway.discord.gg" to 443,
    )

    suspend fun probeAll(
        nativeLibDir: File,
        workDir: File,
        networkProvider: () -> Network? = { null },
        onProgress: (String) -> Unit,
        onLog: (String) -> Unit,
    ): DpiProbeSummary = withContext(Dispatchers.IO) {
        val network = networkProvider()
        val resolvedIps = HashMap<String, String>()
        for ((host, _) in probeTargets) {
            val ip = resolveIpv4ForProbe(host, network)
            if (ip != null) {
                resolvedIps[host] = ip
            } else {
                onLog("[DPI-подбор] Не удалось разрезолвить $host")
            }
        }
        if (resolvedIps.size != probeTargets.size) {
            onLog("[DPI-подбор] DNS не разрешил все цели, оставляю текущую стратегию")
            return@withContext DpiProbeSummary(null, emptyMap())
        }

        val presets = DpiPresets.selectableForAutoProbe
        val resultsMs = LinkedHashMap<String, Int>()
        var bestId: String? = null


        for ((index, preset) in presets.withIndex()) {
            onProgress("Проверка стратегии ${index + 1}/${presets.size}: ${preset.nameRu}")
            val port = ServerSocket(0).use { it.localPort }
            val runner = ByeDpiRunner(nativeLibDir, workDir, scope = this) {}
            try {
                runner.start(port, DpiPresets.parseArgs(preset.args))
                if (!runner.waitReady(timeoutMs = 1_400)) {
                    onLog("[DPI-подбор] ${preset.nameRu}: не запустился")
                    continue
                }

                val checks = probeTargets.map { (host, targetPort) ->
                    async {
                        host to probeHttpsViaSocks5(port, resolvedIps.getValue(host), host, targetPort, 3_500)
                    }
                }.awaitAll()
                val missed = checks.filter { it.second == null }.map { it.first }
                if (missed.isNotEmpty()) {
                    onLog("[DPI-подбор] ${preset.nameRu}: не прошли ${missed.joinToString()}")
                    continue
                }
                val avg = checks.mapNotNull { it.second }.average().toInt().coerceAtLeast(1)
                resultsMs[preset.id] = avg
                onLog("[DPI-подбор] ${preset.nameRu}: все цели доступны, ~$avg мс")
                bestId = preset.id
                break
            } finally {
                runner.stop()
            }
        }

        DpiProbeSummary(
            bestPresetId = bestId,
            resultsMsByPreset = resultsMs,
        )
    }

    private fun resolveIpv4ForProbe(host: String, network: Network?): String? {
        val netIp = network?.let { net ->
            runCatching {
                net.getAllByName(host)
                    .filterIsInstance<Inet4Address>()
                    .firstOrNull { !it.isLoopbackAddress && !it.isAnyLocalAddress }
                    ?.hostAddress
            }.getOrNull()
        }
        if (!netIp.isNullOrBlank()) return netIp

        val sys = runCatching {
            InetAddress.getAllByName(host)
                .filterIsInstance<Inet4Address>()
                .firstOrNull { !it.isLoopbackAddress && !it.isAnyLocalAddress }
                ?.hostAddress
        }.getOrNull()
        if (!sys.isNullOrBlank()) return sys

        // Фолбэк через Яндекс DNS по UDP 53 (не блокируется операторами в РФ в отличие от 1.1.1.1:443).
        return queryUdpDnsA(host, "77.88.8.8", network)
    }

    private fun queryUdpDnsA(host: String, dnsIp: String, network: Network?): String? = runCatching {
        val out = ByteArrayOutputStream(64)
        out.write(0x12)
        out.write(0x34)
        out.write(0x01)
        out.write(0x00)
        out.write(0x00)
        out.write(0x01)
        out.write(0x00)
        out.write(0x00)
        out.write(0x00)
        out.write(0x00)
        out.write(0x00)
        out.write(0x00)
        for (label in host.split('.')) {
            val bytes = label.toByteArray(Charsets.US_ASCII)
            out.write(bytes.size)
            out.write(bytes)
        }
        out.write(0x00)
        out.write(0x00)
        out.write(0x01) // QTYPE = A
        out.write(0x00)
        out.write(0x01) // QCLASS = IN

        val reqBytes = out.toByteArray()
        DatagramSocket().use { sock ->
            sock.soTimeout = 2_000
            network?.let { runCatching { it.bindSocket(sock) } }
            val serverAddr = InetAddress.getByName(dnsIp)
            sock.send(DatagramPacket(reqBytes, reqBytes.size, serverAddr, 53))
            val respBuf = ByteArray(512)
            val respPkt = DatagramPacket(respBuf, respBuf.size)
            sock.receive(respPkt)
            parseFirstARecord(respBuf, respPkt.length)
        }
    }.getOrNull()

    private fun parseFirstARecord(buf: ByteArray, len: Int): String? {
        if (len < 12) return null
        val qdCount = ((buf[4].toInt() and 0xFF) shl 8) or (buf[5].toInt() and 0xFF)
        val anCount = ((buf[6].toInt() and 0xFF) shl 8) or (buf[7].toInt() and 0xFF)
        if (anCount <= 0) return null

        var pos = 12
        repeat(qdCount) {
            pos = skipDnsName(buf, pos, len)
            if (pos < 0 || pos + 4 > len) return null
            pos += 4
        }
        repeat(anCount) {
            pos = skipDnsName(buf, pos, len)
            if (pos < 0 || pos + 10 > len) return null
            val type = ((buf[pos].toInt() and 0xFF) shl 8) or (buf[pos + 1].toInt() and 0xFF)
            val rdLen = ((buf[pos + 8].toInt() and 0xFF) shl 8) or (buf[pos + 9].toInt() and 0xFF)
            pos += 10
            if (pos + rdLen > len) return null
            if (type == 1 && rdLen == 4) {
                return "${buf[pos].toInt() and 0xFF}.${buf[pos + 1].toInt() and 0xFF}.${buf[pos + 2].toInt() and 0xFF}.${buf[pos + 3].toInt() and 0xFF}"
            }
            pos += rdLen
        }
        return null
    }

    private fun skipDnsName(buf: ByteArray, start: Int, len: Int): Int {
        var pos = start
        while (pos < len) {
            val l = buf[pos].toInt() and 0xFF
            if (l == 0) return pos + 1
            if ((l and 0xC0) == 0xC0) return if (pos + 2 <= len) pos + 2 else -1
            pos += 1 + l
        }
        return -1
    }

    internal fun probeHttpsViaSocks5(
        socksPort: Int,
        targetIp: String,
        host: String,
        port: Int,
        timeoutMs: Int,
    ): Int? = runCatching {
        val t0 = System.currentTimeMillis()
        TgWsProxyServer.connectViaSocks5("127.0.0.1", socksPort, targetIp, port, timeoutMs).use { raw ->
            val factory = SSLSocketFactory.getDefault() as SSLSocketFactory
            val ssl = factory.createSocket(raw, host, port, true) as SSLSocket
            ssl.soTimeout = timeoutMs
            ssl.sslParameters = ssl.sslParameters.apply {
                endpointIdentificationAlgorithm = "HTTPS"
                serverNames = listOf(SNIHostName(host))
            }
            ssl.startHandshake()
            val req = when (host) {
                "gateway.discord.gg" -> {
                    val nonce = ByteArray(16).also { java.security.SecureRandom().nextBytes(it) }
                    val key = java.util.Base64.getEncoder().encodeToString(nonce)
                    "GET /?v=10&encoding=json HTTP/1.1\r\nHost: $host\r\nConnection: Upgrade\r\n" +
                        "Upgrade: websocket\r\nSec-WebSocket-Key: $key\r\nSec-WebSocket-Version: 13\r\n\r\n"
                }
                "discord.com" -> "GET /api/v10/gateway HTTP/1.1\r\nHost: $host\r\nConnection: close\r\n\r\n"
                else -> "GET /generate_204 HTTP/1.1\r\nHost: $host\r\nConnection: close\r\n\r\n"
            }
            ssl.outputStream.write(req.toByteArray(Charsets.US_ASCII))
            ssl.outputStream.flush()
            val status = ssl.inputStream.bufferedReader().readLine().orEmpty()
            ssl.close()
            if (acceptStatus(host, status)) {
                (System.currentTimeMillis() - t0).toInt().coerceAtLeast(1)
            } else {
                null
            }
        }
    }.getOrNull()

    internal fun acceptStatus(host: String, status: String): Boolean {
        val expected = when (host) {
            "gateway.discord.gg" -> 101
            "discord.com" -> 200
            else -> 204
        }
        return status.startsWith("HTTP/") && status.split(' ').getOrNull(1)?.toIntOrNull() == expected
    }
}
