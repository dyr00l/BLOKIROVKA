package com.blokirovka.engine.vpn

import java.security.MessageDigest
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.spec.IvParameterSpec
import javax.crypto.spec.SecretKeySpec
import kotlin.math.abs

enum class MtProtocol(val tagByte: Byte) {
    ABRIDGED(0xef.toByte()),
    INTERMEDIATE(0xee.toByte()),
    PADDED(0xdd.toByte()),
    ;

    fun tag(): ByteArray = byteArrayOf(tagByte, tagByte, tagByte, tagByte)

    companion object {
        fun fromTag(tag: ByteArray): MtProtocol? {
            if (tag.size != 4) return null
            return when {
                tag.all { it == ABRIDGED.tagByte } -> ABRIDGED
                tag.all { it == INTERMEDIATE.tagByte } -> INTERMEDIATE
                tag.all { it == PADDED.tagByte } -> PADDED
                else -> null
            }
        }
    }
}

class ClientInit(
    val dc: Int,
    val media: Boolean,
    val test: Boolean,
    val protocol: MtProtocol,
    val decrypt: Cipher,
    val encrypt: Cipher,
)

class RelayInit(
    val bytes: ByteArray,
    val encrypt: Cipher,
    val decrypt: Cipher,
)

/**
 * Криптография MTProto obfuscated2 (AES-256-CTR) совместимая с tg-ws-proxy-plus.
 */
object TgWsCrypto {
    private val rng = SecureRandom()

    private val forbiddenStarts = listOf(
        byteArrayOf('H'.code.toByte(), 'E'.code.toByte(), 'A'.code.toByte(), 'D'.code.toByte()),
        byteArrayOf('P'.code.toByte(), 'O'.code.toByte(), 'S'.code.toByte(), 'T'.code.toByte()),
        byteArrayOf('G'.code.toByte(), 'E'.code.toByte(), 'T'.code.toByte(), ' '.code.toByte()),
        byteArrayOf('O'.code.toByte(), 'P'.code.toByte(), 'T'.code.toByte(), 'I'.code.toByte()),
        byteArrayOf(0xee.toByte(), 0xee.toByte(), 0xee.toByte(), 0xee.toByte()),
        byteArrayOf(0xdd.toByte(), 0xdd.toByte(), 0xdd.toByte(), 0xdd.toByte()),
        byteArrayOf(0x16, 0x03, 0x01, 0x02),
    )

    fun generateSecretHex(): String {
        val bytes = ByteArray(16)
        rng.nextBytes(bytes)
        return bytesToHex(bytes)
    }

    fun normalizeSecretHex(raw: String): String {
        val clean = raw.trim().lowercase().removePrefix("dd")
        return if (clean.length >= 32 && clean.take(32).all { it in '0'..'9' || it in 'a'..'f' }) {
            clean.take(32)
        } else {
            ""
        }
    }

    fun buildTelegramProxyUri(port: Int, secretHex: String): String {
        val clean = normalizeSecretHex(secretHex).ifEmpty { generateSecretHex() }
        return "tg://proxy?server=127.0.0.1&port=$port&secret=dd$clean"
    }

    fun hexToBytes(hex: String): ByteArray {
        val clean = normalizeSecretHex(hex)
        require(clean.length == 32) { "Ожидался 32-символьный hex-секрет MTProto" }
        return ByteArray(16) { i ->
            clean.substring(i * 2, i * 2 + 2).toInt(16).toByte()
        }
    }

    fun bytesToHex(bytes: ByteArray): String =
        bytes.joinToString("") { "%02x".format(it) }

    fun aesCtr(key32: ByteArray, iv16: ByteArray): Cipher {
        val c = Cipher.getInstance("AES/CTR/NoPadding")
        c.init(Cipher.ENCRYPT_MODE, SecretKeySpec(key32, "AES"), IvParameterSpec(iv16))
        return c
    }

    private fun secretCipher(material48: ByteArray, secret16: ByteArray): Cipher {
        val md = MessageDigest.getInstance("SHA-256")
        md.update(material48, 0, 32)
        md.update(secret16, 0, 16)
        val key = md.digest()
        val iv = material48.copyOfRange(32, 48)
        return aesCtr(key, iv)
    }

    fun acceptInit(init64: ByteArray, secret16: ByteArray, forceTest: Boolean = false): ClientInit {
        require(init64.size == 64) { "Ожидался 64-байтный init-пакет" }
        require(secret16.size == 16) { "Ожидался 16-байтный секрет" }

        val material = init64.copyOfRange(8, 56)
        val decrypt = secretCipher(material, secret16)
        val plain = decrypt.update(init64) ?: ByteArray(64)

        val protoTag = plain.copyOfRange(56, 60)
        val protocol = MtProtocol.fromTag(protoTag)
            ?: throw IllegalArgumentException("Неверный секрет или тег протокола MTProto")

        val rawIndex = ((plain[60].toInt() and 0xFF) or (plain[61].toInt() shl 8)).toShort().toInt()
        var dc = abs(rawIndex)
        val test = forceTest || dc >= 10_000
        if (dc >= 10_000) dc -= 10_000

        require(dc in 1..5 || dc == 203) { "Неподдерживаемый Telegram DC: $dc" }
        require(!test || dc <= 3) { "Неподдерживаемый тестовый Telegram DC: $dc" }

        val encrypt = secretCipher(material.reversedArray(), secret16)
        return ClientInit(
            dc = dc,
            media = rawIndex < 0,
            test = test,
            protocol = protocol,
            decrypt = decrypt,
            encrypt = encrypt,
        )
    }

    fun relayInit(protocol: MtProtocol, dc: Int, media: Boolean): RelayInit {
        val bytes = ByteArray(64)
        while (true) {
            rng.nextBytes(bytes)
            if (bytes[0] == 0xef.toByte()) continue
            if (bytes[4] == 0.toByte() && bytes[5] == 0.toByte() && bytes[6] == 0.toByte() && bytes[7] == 0.toByte()) continue
            val prefix4 = bytes.copyOfRange(0, 4)
            if (forbiddenStarts.any { it.contentEquals(prefix4) }) continue
            break
        }

        val encrypt = aesCtr(bytes.copyOfRange(8, 40), bytes.copyOfRange(40, 56))
        val reverse = bytes.copyOfRange(8, 56).reversedArray()
        val decrypt = aesCtr(reverse.copyOfRange(0, 32), reverse.copyOfRange(32, 48))

        val tag = protocol.tag()
        System.arraycopy(tag, 0, bytes, 56, 4)
        val signedIndex = (if (media) -dc else dc).toShort().toInt()
        bytes[60] = (signedIndex and 0xFF).toByte()
        bytes[61] = ((signedIndex ushr 8) and 0xFF).toByte()

        val encrypted = encrypt.update(bytes) ?: bytes.copyOf()
        System.arraycopy(encrypted, 56, bytes, 56, 8)
        return RelayInit(bytes = bytes, encrypt = encrypt, decrypt = decrypt)
    }
}
