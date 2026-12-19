package com.blokirovka.engine.vpn

import java.io.DataInputStream
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Test

class DpiFallbackTest {
    private val hello = byteArrayOf(22, 3, 1, 0, 6, 1, 0, 0, 2, 3, 3)

    @Test
    fun readsSocksDomainDestination() {
        val host = "api-v2.soundcloud.com"
        val request = byteArrayOf(3, host.length.toByte()) + host.toByteArray(Charsets.US_ASCII)
        assertEquals(host, DpiFallback.readDestination(DataInputStream(request.inputStream()))?.host)
    }

    @Test
    fun noRetryForApplicationData() {
        val data = hello.copyOf().also { it[0] = 23 }
        assertNull(DpiFallback.readHello(DataInputStream(data.inputStream())))
        assertFalse(DpiStrategyProber.acceptStatus("discord.com", "HTTP/1.1 403 Forbidden"))
        assertFalse(DpiStrategyProber.acceptStatus("gateway.discord.gg", "HTTP/1.1 200 OK"))
        assertTrue(DpiStrategyProber.acceptStatus("gateway.discord.gg", "HTTP/1.1 101 Switching Protocols"))
        assertTrue(DpiStrategyProber.acceptStatus("youtubei.googleapis.com", "HTTP/1.1 204 No Content"))
    }

    @Test
    fun prefersWorkingDpi() = exercise(false)

    @Test
    fun retriesOnlyHelloAfterEof() = exercise(true)

    private fun exercise(fail: Boolean) = runBlocking {
        fun listen() = ServerSocket(0, 4, InetAddress.getByName("127.0.0.1")).apply { soTimeout = 4000 }
        val primary = listen()
        val backup = listen()
        val relay = DpiFallback(primary.localPort, backup.localPort)
        fun serve(server: ServerSocket, drop: Boolean) = async(Dispatchers.IO) {
            server.accept().use { peer ->
                peer.soTimeout = 3000
                val input = DataInputStream(peer.getInputStream())
                val output = peer.getOutputStream()
                input.readFully(ByteArray(3))
                output.write(byteArrayOf(5, 0))
                input.readFully(ByteArray(10))
                output.write(byteArrayOf(5, 0, 0, 1, 0, 0, 0, 0, 0, 0))
                assertArrayEquals(hello, ByteArray(hello.size).also { input.readFully(it) })
                if (!drop) {
                    output.write(22)
                    assertEquals(42, input.read())
                    output.write(43)
                }
            }
        }
        try {
            relay.start(this)
            val first = serve(primary, fail)
            val second = if (fail) serve(backup, false) else null
            TgWsProxyServer.connectViaSocks5("127.0.0.1", relay.port, "192.0.2.1", 443).use { client ->
                client.getOutputStream().write(hello, 0, 4)
                client.getOutputStream().write(hello, 4, hello.size - 4)
                assertEquals(22, client.getInputStream().read())
                client.getOutputStream().write(42)
                assertEquals(43, client.getInputStream().read())
            }
            first.await()
            second?.await()
            assertEquals(if (fail) 1 else 0, relay.viaVpn.get())
            assertEquals(if (fail) 0 else 1, relay.viaPrimary.get())
        } finally {
            relay.close()
            primary.close()
            backup.close()
        }
    }
}
