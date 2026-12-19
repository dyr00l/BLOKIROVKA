package com.blokirovka.engine.vpn

import java.io.ByteArrayOutputStream
import java.security.SecureRandom
import java.util.concurrent.ConcurrentHashMap

enum class TgRouteKind {
    CF_WSS,
    CF_WS,
    FRONTING,
}

data class TgRouteChoice(
    val kind: TgRouteKind,
    val hostOrIp: String,
    val sni: String = "",
)

/**
 * Домены CF-прокси (порт vendor/tg-ws-proxy-plus/src/routing.rs + assets/cfproxy-domains.txt),
 * Domain Fronting SNI/IP и нарезчик MTProto-пакетов для WebSocket Binary фреймов.
 */
object TgWsRouting {
    private val encodedCfDomains = listOf(
        "virkgj.com",
        "vmmzovy.com",
        "mkuosckvso.com",
        "zaewayzmplad.com",
        "twdmbzcm.com",
        "awzwsldi.com",
        "clngqrflngqin.com",
        "tjacxbqtj.com",
        "bxaxtxmrw.com",
        "dmohrsgmohcrwb.com",
        "vwbmtmoi.com",
        "khgrre.com",
        "ulihssf.com",
        "tmhqsdqmfpmk.com",
        "xwuwoqbm.com",
        "orgcnunpj.com",
        "zhkuldz.com",
        "zypoljnslxa.com",
        "efabnxaowuzs.com",
        "zaftuzsftqdq.com",
    )

    val frontingSnis: List<String> = listOf("sprinthost.ru", "max.ru")

    private val rng = SecureRandom()
    private val preferredRouteByDc = ConcurrentHashMap<Int, TgRouteChoice>()

    @Volatile
    var preferPlainWs: Boolean = false
        private set

    val decodedCfDomains: List<String> by lazy {
        encodedCfDomains.map(::decodeDomain).filter { it.isNotBlank() }
    }

    fun frontingIpForDc(dc: Int): String? = when (dc) {
        1 -> "149.154.175.50"
        2, 4, 203 -> "149.154.167.220"
        3 -> "149.154.175.100"
        5 -> "149.154.171.5"
        else -> null
    }

    fun decodeDomain(domain: String): String {
        val prefix = domain.removeSuffix(".com")
        if (prefix == domain) return domain
        val shift = prefix.count { it in 'a'..'z' || it in 'A'..'Z' } % 26
        val sb = StringBuilder(prefix.length + 6)
        for (ch in prefix) {
            if (ch in 'a'..'z') {
                val c = 'a'.code + ((ch.code - 'a'.code + 26 - shift) % 26)
                sb.append(c.toChar())
            } else {
                sb.append(ch)
            }
        }
        sb.append(".co.uk")
        return sb.toString()
    }

    fun orderedCfBases(dc: Int, limit: Int = 6): List<String> {
        val list = decodedCfDomains.toMutableList()
        if (list.isEmpty()) return emptyList()
        val shift = rng.nextInt(list.size)
        if (shift > 0) {
            val head = list.subList(0, shift).toList()
            val tail = list.subList(shift, list.size).toList()
            list.clear()
            list.addAll(tail)
            list.addAll(head)
        }
        val prefBase = preferredRouteByDc[dc]?.takeIf {
            it.kind == TgRouteKind.CF_WSS || it.kind == TgRouteKind.CF_WS
        }?.hostOrIp
        if (prefBase != null) {
            val idx = list.indexOf(prefBase)
            if (idx > 0) {
                val first = list[0]
                list[0] = prefBase
                list[idx] = first
            }
        }
        return list.take(limit)
    }

    fun preferredRoute(dc: Int): TgRouteChoice? = preferredRouteByDc[dc]

    fun preferRoute(dc: Int, choice: TgRouteChoice) {
        preferredRouteByDc[dc] = choice
        if (choice.kind == TgRouteKind.CF_WS) {
            preferPlainWs = true
        }
    }

    fun preferCfRoute(dc: Int, base: String, tls: Boolean) {
        preferRoute(
            dc,
            TgRouteChoice(
                kind = if (tls) TgRouteKind.CF_WSS else TgRouteKind.CF_WS,
                hostOrIp = base,
            ),
        )
    }

    fun clearRouteCache() {
        preferredRouteByDc.clear()
        preferPlainWs = false
    }
}

/**
 * Точный порт vendor/tg-ws-proxy-plus/src/framing.rs Splitter:
 * собирает зашифрованный поток ровно по границам MTProto-пакетов
 * (по расшифрованному заголовку), чтобы каждый пакет уходил отдельным WS-фреймом.
 */
class MtProtoSplitter(private val protocol: MtProtocol) {
    private val header = ByteArray(4)
    private var headerLen = 0
    private var remaining: Int? = null
    private val encryptedBuf = ByteArrayOutputStream()
    private var disabled = false

    fun push(encrypted: ByteArray, plain: ByteArray): List<ByteArray> {
        require(encrypted.size == plain.size) { "ciphertext/plaintext length mismatch" }
        var offset = 0
        val parts = ArrayList<ByteArray>()

        while (offset < encrypted.size) {
            if (disabled) {
                encryptedBuf.write(encrypted, offset, encrypted.size - offset)
                parts.add(encryptedBuf.toByteArray())
                encryptedBuf.reset()
                offset = encrypted.size
                break
            }

            if (remaining == null) {
                val needed = if (protocol == MtProtocol.ABRIDGED && (headerLen == 0 || (header[0].toInt() and 0x7f) != 0x7f)) {
                    1
                } else {
                    4
                }
                val count = minOf(needed - headerLen, plain.size - offset)
                System.arraycopy(plain, offset, header, headerLen, count)
                encryptedBuf.write(encrypted, offset, count)
                headerLen += count
                offset += count

                val pktLen = packetLength(protocol, header, headerLen) ?: continue
                if (pktLen == 0) {
                    disabled = true
                    continue
                }
                remaining = pktLen
            }

            val rem = remaining ?: 0
            val count = minOf(rem, encrypted.size - offset)
            encryptedBuf.write(encrypted, offset, count)
            offset += count
            remaining = rem - count
            if (count == rem) {
                parts.add(encryptedBuf.toByteArray())
                encryptedBuf.reset()
                headerLen = 0
                remaining = null
            }
        }

        if (disabled && encryptedBuf.size() > 0) {
            parts.add(encryptedBuf.toByteArray())
            encryptedBuf.reset()
        }
        return parts
    }

    fun flushRemaining(): ByteArray? {
        if (encryptedBuf.size() == 0) return null
        val res = encryptedBuf.toByteArray()
        encryptedBuf.reset()
        headerLen = 0
        remaining = null
        return res
    }

    companion object {
        fun packetLength(protocol: MtProtocol, input: ByteArray, len: Int): Int? {
            if (len <= 0) return null
            val pktLen = if (protocol == MtProtocol.ABRIDGED) {
                val words = input[0].toInt() and 0x7f
                if (words == 0x7f) {
                    if (len < 4) return null
                    val w = (input[1].toInt() and 0xFF) or
                        ((input[2].toInt() and 0xFF) shl 8) or
                        ((input[3].toInt() and 0xFF) shl 16)
                    w * 4
                } else {
                    words * 4
                }
            } else {
                if (len < 4) return null
                val raw = (input[0].toInt() and 0xFF) or
                    ((input[1].toInt() and 0xFF) shl 8) or
                    ((input[2].toInt() and 0xFF) shl 16) or
                    ((input[3].toInt() and 0xFF) shl 24)
                raw and 0x7fff_ffff
            }
            if (pktLen > 4 * 1024 * 1024 + 256) {
                throw IllegalStateException("MTProto пакет превышает допустимый размер ($pktLen)")
            }
            return pktLen
        }
    }
}
