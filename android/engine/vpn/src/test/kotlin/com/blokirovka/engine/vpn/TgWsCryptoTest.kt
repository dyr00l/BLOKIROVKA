package com.blokirovka.engine.vpn

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.security.MessageDigest
import java.security.SecureRandom

class TgWsCryptoTest {
    @Test
    fun acceptInitAndRelayInitRoundTrip() {
        val secretHex = TgWsCrypto.generateSecretHex()
        assertEquals(32, secretHex.length)
        val secretBytes = TgWsCrypto.hexToBytes(secretHex)

        // Строим клиентский 64-байтный init как это делает Telegram клиент
        val init = ByteArray(64).also { SecureRandom().nextBytes(it) }
        val material = init.copyOfRange(8, 56)

        val mdEnc = MessageDigest.getInstance("SHA-256")
        mdEnc.update(material, 0, 32)
        mdEnc.update(secretBytes, 0, 16)
        val clientEnc = TgWsCrypto.aesCtr(mdEnc.digest(), material.copyOfRange(32, 48))

        val mdDec = MessageDigest.getInstance("SHA-256")
        val rev = material.reversedArray()
        mdDec.update(rev, 0, 32)
        mdDec.update(secretBytes, 0, 16)
        val clientDec = TgWsCrypto.aesCtr(mdDec.digest(), rev.copyOfRange(32, 48))

        val plainTail = byteArrayOf(
            MtProtocol.PADDED.tagByte,
            MtProtocol.PADDED.tagByte,
            MtProtocol.PADDED.tagByte,
            MtProtocol.PADDED.tagByte,
            // DC = -2 (media DC 2) -> little-endian short 0xFFFE
            0xFE.toByte(),
            0xFF.toByte(),
            0x00,
            0x00,
        )
        System.arraycopy(plainTail, 0, init, 56, 8)
        val encrypted = clientEnc.update(init)!!
        System.arraycopy(encrypted, 56, init, 56, 8)

        val accepted = TgWsCrypto.acceptInit(init, secretBytes)
        assertEquals(2, accepted.dc)
        assertTrue(accepted.media)
        assertFalse(accepted.test)
        assertEquals(MtProtocol.PADDED, accepted.protocol)

        // Проверка двунаправленного шифрования: клиент -> сервер (accepted.decrypt) и сервер -> клиент (clientDec)
        val sampleFromClient = "MTProto ping payload 123".toByteArray()
        val wireFromClient = clientEnc.update(sampleFromClient)!!
        val decryptedAtProxy = accepted.decrypt.update(wireFromClient)!!
        assertArrayEquals(sampleFromClient, decryptedAtProxy)

        val sampleFromServer = "MTProto pong payload 456".toByteArray()
        val wireToClient = accepted.encrypt.update(sampleFromServer)!!
        val decryptedAtClient = clientDec.update(wireToClient)!!
        assertArrayEquals(sampleFromServer, decryptedAtClient)

        // Проверка генерации relayInit и URL tg://proxy
        val relay = TgWsCrypto.relayInit(accepted.protocol, accepted.dc, accepted.media)
        assertEquals(64, relay.bytes.size)
        val uri = TgWsCrypto.buildTelegramProxyUri(10801, secretHex)
        assertEquals("tg://proxy?server=127.0.0.1&port=10801&secret=dd$secretHex", uri)
    }

    @Test
    fun decodesCloudflareDomainsLikeRustCore() {
        assertEquals("pclead.co.uk", TgWsRouting.decodeDomain("virkgj.com"))
        assertEquals("offshor.co.uk", TgWsRouting.decodeDomain("vmmzovy.com"))
        assertTrue(TgWsRouting.decodedCfDomains.size == 20)

        TgWsRouting.clearRouteCache()
        assertFalse(TgWsRouting.preferPlainWs)
        TgWsRouting.preferCfRoute(2, "lovetrue.co.uk", tls = false)
        assertTrue(TgWsRouting.preferPlainWs)
        val cached = TgWsRouting.preferredRoute(2)
        assertEquals(TgRouteKind.CF_WS, cached?.kind)
        assertEquals("lovetrue.co.uk", cached?.hostOrIp)

        assertEquals("149.154.167.220", TgWsRouting.frontingIpForDc(2))
        assertEquals("149.154.175.50", TgWsRouting.frontingIpForDc(1))
        TgWsRouting.preferRoute(4, TgRouteChoice(TgRouteKind.FRONTING, "149.154.167.220", "sprinthost.ru"))
        assertEquals(TgRouteKind.FRONTING, TgWsRouting.preferredRoute(4)?.kind)
        TgWsRouting.clearRouteCache()
        assertEquals(null, TgWsRouting.preferredRoute(2))
    }

    @Test
    fun splitsAbridgedAndPaddedMtProtoPackets() {
        val abridgedSplitter = MtProtoSplitter(MtProtocol.ABRIDGED)
        // Пакет 1: header=0x01 (4 байта), payload="abcd"
        // Пакет 2: header=0x02 (8 байт), payload="12345678"
        val plainAbridged = byteArrayOf(
            0x01, 'a'.code.toByte(), 'b'.code.toByte(), 'c'.code.toByte(), 'd'.code.toByte(),
            0x02, '1'.code.toByte(), '2'.code.toByte(), '3'.code.toByte(), '4'.code.toByte(),
            '5'.code.toByte(), '6'.code.toByte(), '7'.code.toByte(), '8'.code.toByte(),
        )
        val encAbridged = ByteArray(plainAbridged.size) { (plainAbridged[it].toInt() xor 0x5A).toByte() }
        val parts = abridgedSplitter.push(encAbridged, plainAbridged)
        assertEquals(2, parts.size)
        assertEquals(5, parts[0].size)
        assertEquals(9, parts[1].size)

        val paddedSplitter = MtProtoSplitter(MtProtocol.PADDED)
        // Little-endian length = 6 -> [6, 0, 0, 0] + 6 байт данных
        val plainPadded = byteArrayOf(0x06, 0x00, 0x00, 0x00, 10, 20, 30, 40, 50, 60)
        val encPadded = plainPadded.copyOf()
        val paddedParts = paddedSplitter.push(encPadded, plainPadded)
        assertEquals(1, paddedParts.size)
        assertEquals(10, paddedParts[0].size)
    }
}
