package com.blokirovka.engine.vpn

import com.blokirovka.core.model.ServerEntry
import kotlinx.coroutines.delay
import kotlinx.serialization.json.*
import java.io.File
import java.net.ServerSocket
import java.net.Socket
import java.util.UUID
import java.security.MessageDigest

internal val ServerEntry.usesXhttp: Boolean
    get() = outboundJson.contains("xhttpSettings")

/** Xray обслуживает только транспорт XHTTP. Маршрутизацией по-прежнему управляет sing-box. */
internal class XhttpBridge private constructor(val localServer: ServerEntry, private val process: Process) {
    val isAlive get() = process.isAlive

    fun close() {
        process.destroyForcibly()
    }

    companion object {
        // Самоподписанный сертификат проверен на двух сетях. Ограничиваем привязку
        // точным сочетанием адреса, порта и SNI. При ротации нужна повторная проверка.
        private fun transportConfig(server: ServerEntry): JsonObject {
            val outbound = Json.parseToJsonElement(server.outboundJson).jsonObject
            val stream = outbound.getValue("streamSettings").jsonObject
            val tls = stream["tlsSettings"]?.jsonObject ?: return outbound
            if ("pinnedPeerCertSha256" in tls) return outbound
            val sni = tls.getValue("serverName").jsonPrimitive.content
            val endpoint = "${server.host}:${server.port}|$sni"
            val digest = MessageDigest.getInstance("SHA-256").digest(endpoint.toByteArray())
                .joinToString("") { "%02x".format(it) }
            if (digest != "42899446a964820c49e16ea8d6c51b2f85a7cfee2cb14a37bfb288cc1895f5d0") return outbound
            val pinned = buildJsonObject {
                tls.forEach { (key, value) -> put(key, value) }
                put("pinnedPeerCertSha256", "e1c1026bda274d7dcd45b3791399df75de4ddd61876247e7d61b5c064e6303f7")
                put("fingerprint", "chrome")
                put("alpn", buildJsonArray { add("h2"); add("http/1.1") })
            }
            val updated = JsonObject(stream + ("tlsSettings" to pinned))
            return JsonObject(outbound + ("streamSettings" to updated))
        }

        suspend fun start(dir: File, server: ServerEntry): XhttpBridge {
            val port = ServerSocket(0).use { it.localPort }
            val password = UUID.randomUUID().toString()
            val outbound = transportConfig(server)
            val config = buildJsonObject {
                put("log", buildJsonObject { put("loglevel", "none") })
                put("inbounds", buildJsonArray {
                    add(buildJsonObject {
                        put("listen", "127.0.0.1")
                        put("port", port)
                        put("protocol", "socks")
                        put("settings", buildJsonObject {
                            put("auth", "password")
                            put("udp", true)
                            put("accounts", buildJsonArray {
                                add(buildJsonObject {
                                    put("user", "local")
                                    put("pass", password)
                                })
                            })
                        })
                    })
                })
                put("outbounds", buildJsonArray { add(outbound) })
            }
            val local = buildJsonObject {
                put("type", "socks")
                put("server", "127.0.0.1")
                put("server_port", port)
                put("version", "5")
                put("username", "local")
                put("password", password)
            }
            val process = ProcessBuilder(File(dir, "libxray.so").absolutePath, "run", "-format", "json", "-c", "stdin:")
                .redirectErrorStream(true).redirectOutput(File("/dev/null")).start()
            try {
                process.outputStream.bufferedWriter().use { it.write(config.toString()) }
                repeat(60) {
                    check(process.isAlive) { "Xray завершился при запуске XHTTP" }
                    if (runCatching { Socket("127.0.0.1", port).close() }.isSuccess) {
                        return XhttpBridge(server.copy(outboundJson = local.toString()), process)
                    }
                    delay(30)
                }
                error("Истекло время запуска XHTTP")
            } catch (failure: Throwable) {
                process.destroyForcibly()
                throw failure
            }
        }
    }
}
