package com.blokirovka.engine.vpn

import java.io.Closeable
import java.io.DataInputStream
import java.io.IOException
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

/**
 * Локальный SOCKS5 для TLS в режиме Авто. Пробуем именно адрес, выбранный клиентом.
 * Повторить можно только первый ClientHello, пока сервер ещё ничего не ответил.
 * Ключи, сертификаты и проверка имени остаются у клиента. HTTP-запросы не повторяем.
 */
internal class DpiFallback(
    private val dpiPort: Int?,
    private val reservePort: Int?,
) : Closeable {
    private val listener = ServerSocket(0, 64, InetAddress.getByName("127.0.0.1"))
    val port: Int get() = listener.localPort
    private val sockets = ConcurrentHashMap.newKeySet<Socket>()
    private val io = Dispatchers.IO.limitedParallelism(160)
    private var acceptJob: Job? = null
    private val preferredReserve = ConcurrentHashMap<String, Long>()
    val viaPrimary = AtomicInteger()
    val viaVpn = AtomicInteger()

    fun start(scope: CoroutineScope) {
        acceptJob = scope.launch(io) {
            while (isActive) {
                val client = try { listener.accept() } catch (_: IOException) { break }
                if (listener.isClosed || sockets.size >= 64) {
                    client.close()
                    continue
                }
                sockets.add(client)
                launch {
                    try {
                        client.use { handle(it) }
                    } catch (_: IOException) {
                        // Клиент мог закрыть соединение во время выбора транспорта.
                    } catch (_: IllegalStateException) {
                        // Отказ локального SOCKS5.
                    } finally {
                        sockets.remove(client)
                    }
                }
            }
        }
    }

    private suspend fun handle(client: Socket) {
        client.tcpNoDelay = true
        client.soTimeout = 5_000
        val input = DataInputStream(client.getInputStream())
        val output = client.getOutputStream()
        if (input.readUnsignedByte() != 5) return
        val methods = ByteArray(input.readUnsignedByte()).also { input.readFully(it) }
        if (0.toByte() !in methods) return
        output.write(byteArrayOf(5, 0))
        if (input.readUnsignedByte() != 5 || input.readUnsignedByte() != 1 || input.readUnsignedByte() != 0) return
        val destination = readDestination(input) ?: return
        if (input.readUnsignedShort() != 443) return
        // sing-box может передать имя вместо IP, например после DNS или sniff.
        // Сохраняем адрес для обычного TUN и проверяем адрес при запросе по имени.
        val ip = destination.address ?: InetAddress.getAllByName(destination.host).firstOrNull {
            it.address.size == 4 && isPublicDestination(it)
        } ?: return
        if (!isPublicDestination(ip)) return
        output.write(byteArrayOf(5, 0, 0, 1, 0, 0, 0, 0, 0, 0))
        val hello = readHello(input) ?: return
        val target = ip.hostAddress ?: return
        val now = System.nanoTime()
        val preferred = preferredReserve[target]
        val tryReserveFirst = reservePort != null && preferred != null && now - preferred < RESERVE_PREFERENCE_NANOS
        if (preferred != null && !tryReserveFirst) preferredReserve.remove(target, preferred)

        val earlyReserve = reservePort?.takeIf { tryReserveFirst }?.let { connect(target, it, hello, 1800) }
        val primary = if (earlyReserve == null) {
            connect(target, dpiPort, hello, if (reservePort == null) 6000 else 1800)
        } else null
        val lateReserve = if (primary == null && !tryReserveFirst) {
            reservePort?.let { connect(target, it, hello, 6500) }
        } else null
        val route = earlyReserve ?: primary ?: lateReserve ?: return
        if (lateReserve != null && preferredReserve.size < 256) {
            preferredReserve[target] = System.nanoTime()
        } else if (primary != null && preferred != null) {
            preferredReserve.remove(target, preferred)
        }
        val (remote, first) = route
        sockets.add(remote)
        try {
            remote.use {
                if (listener.isClosed) return
                if (primary == null) viaVpn.incrementAndGet() else viaPrimary.incrementAndGet()
                client.soTimeout = 0
                remote.soTimeout = 0
                output.write(first)
                coroutineScope {
                    launch {
                        try {
                            input.copyTo(remote.getOutputStream(), 16_384)
                        } catch (_: IOException) {
                            remote.close()
                        } finally {
                            runCatching { remote.shutdownOutput() }
                        }
                    }
                    try {
                        remote.getInputStream().copyTo(output, 32_768)
                    } finally {
                        client.close()
                    }
                }
            }
        } finally {
            sockets.remove(remote)
        }
    }

    private fun connect(target: String, port: Int?, hello: ByteArray, timeout: Int): Pair<Socket, Int>? {
        val socket = try {
            if (port != null) TgWsProxyServer.connectViaSocks5("127.0.0.1", port, target, 443, timeout)
            else {
                val direct = Socket()
                try {
                    direct.connect(InetSocketAddress(target, 443), timeout)
                    direct.soTimeout = timeout
                    direct
                } catch (error: IOException) {
                    direct.close()
                    throw error
                }
            }
        } catch (_: IOException) {
            return null
        } catch (_: IllegalStateException) {
            return null
        }
        try {
            socket.getOutputStream().write(hello)
            val first = socket.getInputStream().read()
            // Первая запись ответа на ClientHello должна быть рукопожатием TLS.
            // Alert и посторонний ответ не передаём клиенту, пока доступен резерв.
            if (first == 22) return socket to first
        } catch (_: IOException) {
            // Сброс или тайм-аут до первого ответа.
        }
        socket.close()
        return null
    }

    override fun close() {
        listener.close()
        acceptJob?.cancel()
        sockets.forEach { runCatching { it.close() } }
    }

    companion object {
        private val RESERVE_PREFERENCE_NANOS = TimeUnit.SECONDS.toNanos(45)
        internal data class Destination(val address: InetAddress? = null, val host: String? = null)

        internal fun readDestination(input: DataInputStream): Destination? =
            when (input.readUnsignedByte()) {
                1 -> Destination(address = InetAddress.getByAddress(ByteArray(4).also { input.readFully(it) }))
                4 -> Destination(address = InetAddress.getByAddress(ByteArray(16).also { input.readFully(it) }))
                3 -> {
                    val host = ByteArray(input.readUnsignedByte()).also { input.readFully(it) }
                        .toString(Charsets.US_ASCII)
                    if (host.isNotEmpty() && host.all { it in 'a'..'z' || it in 'A'..'Z' ||
                            it in '0'..'9' || it == '-' || it == '.' }) Destination(host = host)
                    else null
                }
                else -> null
            }

        private fun isPublicDestination(ip: InetAddress): Boolean =
            !ip.isSiteLocalAddress && !ip.isLoopbackAddress && !ip.isLinkLocalAddress &&
                !ip.isAnyLocalAddress && !ip.isMulticastAddress

        internal fun readHello(input: DataInputStream): ByteArray? {
            val header = ByteArray(5).also { input.readFully(it) }
            if (header[0].toInt() != 22 || header[1].toInt() != 3) return null
            val length = (header[3].toInt() and 255) * 256 + (header[4].toInt() and 255)
            if (length !in 4..16384) return null
            val record = header.copyOf(length + 5)
            input.readFully(record, 5, length)
            if (record[5].toInt() != 1) return null
            return record
        }
    }
}
