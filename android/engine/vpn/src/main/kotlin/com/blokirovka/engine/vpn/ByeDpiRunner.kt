package com.blokirovka.engine.vpn

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import java.io.File
import java.net.InetSocketAddress
import java.net.Socket

/**
 * Обёртка запуска нативного бинарника ByeDPI (libciadpi.so) на локальном SOCKS5-порту.
 */
class ByeDpiRunner(
    private val nativeLibDir: File,
    private val workDir: File,
    private val scope: CoroutineScope,
    private val onLog: (String) -> Unit,
) {
    @Volatile
    private var process: Process? = null
    private var readerJob: Job? = null

    @Volatile
    var port: Int = 0
        private set

    val isAlive: Boolean
        get() = process?.isAlive == true

    fun start(listenPort: Int, args: List<String>) {
        stop()
        val bin = File(nativeLibDir, "libciadpi.so")
        if (!bin.exists()) {
            throw IllegalStateException("Не найден бинарник ${bin.absolutePath}")
        }

        val cmd = ArrayList<String>(args.size + 11).apply {
            add(bin.absolutePath)
            add("--ip")
            add("127.0.0.1")
            add("--port")
            add(listenPort.toString())
            if ("-I" !in args && "--conn-ip" !in args) {
                add("-I")
                add("0.0.0.0")
            }
            if ("-c" !in args && "--max-conn" !in args) {
                add("-c")
                add("1024")
            }
            addAll(args)
        }

        val proc = ProcessBuilder(cmd)
            .directory(workDir)
            .redirectErrorStream(true)
            .start()
        process = proc
        port = listenPort

        readerJob = scope.launch(Dispatchers.IO) {
            runCatching {
                proc.inputStream.bufferedReader().useLines { lines ->
                    lines.forEach { line ->
                        val trimmed = line.trim()
                        if (trimmed.isNotEmpty() && isActive) {
                            onLog("[ByeDPI] $trimmed")
                        }
                    }
                }
            }
        }
    }

    suspend fun waitReady(timeoutMs: Long = 1_800): Boolean {
        val targetPort = port
        if (targetPort <= 0) return false
        val deadline = System.currentTimeMillis() + timeoutMs
        while (System.currentTimeMillis() < deadline) {
            if (process?.isAlive == false) return false
            val reachable = runCatching {
                Socket().use { sock ->
                    sock.connect(InetSocketAddress("127.0.0.1", targetPort), 180)
                    true
                }
            }.getOrDefault(false)
            if (reachable) return true
            delay(80)
        }
        return false
    }

    fun stop() {
        readerJob?.cancel()
        readerJob = null
        runCatching { process?.destroyForcibly() }
        process = null
        port = 0
    }
}
