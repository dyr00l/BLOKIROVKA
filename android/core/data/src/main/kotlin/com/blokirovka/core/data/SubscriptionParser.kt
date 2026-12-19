package com.blokirovka.core.data

import com.blokirovka.core.model.Protocol
import com.blokirovka.core.model.ServerEntry
import com.blokirovka.core.model.Subscription
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import java.net.URLDecoder
import java.nio.charset.StandardCharsets
import java.security.MessageDigest
import java.util.Base64

data class ParseOutcome(
    val servers: List<ServerEntry>,
    val rejected: Int,
    val firstError: String? = null,
)

data class UserInfo(
    val uploadBytes: Long = 0L,
    val downloadBytes: Long = 0L,
    val totalBytes: Long = 0L,
    val expireSec: Long = 0L,
)

/**
 * Парсер share-ссылок и подписок (порт логики desktop-версии на Kotlin).
 */
object SubscriptionParser {
    private val json = Json { ignoreUnknownKeys = true }

    fun parseSubscription(body: String, subscriptionId: String? = null): ParseOutcome {
        val text = body.trim().let { raw ->
            if (!raw.contains("://") && !raw.contains("[Interface]") && !raw.startsWith("{")) {
                decodeB64(raw) ?: raw
            } else {
                raw
            }
        }
        val trimmedText = text.trimStart()
        if (trimmedText.startsWith("{")) {
            parseSingBoxJsonSubscription(text, subscriptionId)?.let { return it }
        }
        if (trimmedText.startsWith("[")) {
            parseJsonArraySubscription(text, subscriptionId)?.let { return it }
        }
        val servers = mutableListOf<ServerEntry>()
        var rejected = 0
        var firstError: String? = null
        for (rawLine in text.lineSequence()) {
            val line = rawLine.trim()
            if (line.isEmpty() || line.startsWith("#") || line.startsWith("//")) continue
            val res = runCatching { parseLink(line, subscriptionId) }
            val parsed = res.getOrNull()
            if (parsed != null) {
                if (!isInfoBannerServer(parsed.host, parsed.name, line)) {
                    servers += parsed
                }
            } else {
                rejected++
                if (firstError == null) {
                    firstError = res.exceptionOrNull()?.message
                }
            }
        }
        return ParseOutcome(servers = servers, rejected = rejected, firstError = firstError)
    }

    private val singBoxSupportedTypes = mapOf(
        "vless" to Protocol.VLESS,
        "vmess" to Protocol.VMESS,
        "trojan" to Protocol.TROJAN,
        "shadowsocks" to Protocol.SHADOWSOCKS,
        "hysteria" to Protocol.HYSTERIA,
        "hysteria2" to Protocol.HYSTERIA2,
        "tuic" to Protocol.TUIC,
        "anytls" to Protocol.ANYTLS,
        "ssh" to Protocol.SSH,
        "socks" to Protocol.SOCKS,
        "http" to Protocol.HTTP,
    )

    private fun extractFirstPortFromServerPorts(ob: JsonObject): Int {
        val rawElem = ob["server_ports"] ?: return 0
        val firstStr = when (rawElem) {
            is JsonPrimitive -> rawElem.content
            is kotlinx.serialization.json.JsonArray ->
                rawElem.firstOrNull()?.let { runCatching { it.jsonPrimitive.content }.getOrNull() }.orEmpty()
            else -> ""
        }
        return firstStr.trim().takeWhile { it.isDigit() }.toIntOrNull() ?: 0
    }

    private fun extractSingBoxOutbound(
        ob: JsonObject,
        overrideName: String?,
        subscriptionId: String?,
    ): ServerEntry? {
        val type = ob["type"]?.jsonPrimitive?.content?.lowercase() ?: return null
        val proto = singBoxSupportedTypes[type] ?: return null
        val host = ob["server"]?.jsonPrimitive?.content?.trim().orEmpty()
        val rawPort = ob["server_port"]?.jsonPrimitive?.intOrNull ?: 0
        val port = if (rawPort > 0) rawPort else extractFirstPortFromServerPorts(ob)
        val name = overrideName?.takeIf { it.isNotBlank() }
            ?: ob["tag"]?.jsonPrimitive?.content?.trim().orEmpty().ifEmpty { "${proto.badge} $host:$port" }
        if (host.isEmpty() || port <= 0) return null
        val cleanedMap = if (ob.containsKey("server_ports")) {
            ob - "server_port"
        } else {
            ob
        }
        val outboundWithProxyTag = JsonObject(cleanedMap + ("tag" to JsonPrimitive("proxy")))
        if (isInfoBannerServer(host, name, outboundWithProxyTag.toString())) return null
        return makeEntry(name, proto, host, port, "", outboundWithProxyTag, subscriptionId)
    }

    private fun parseSingBoxJsonSubscription(body: String, subscriptionId: String?): ParseOutcome? {
        val root = runCatching { json.parseToJsonElement(body).jsonObject }.getOrNull() ?: return null
        val outbounds = runCatching { root["outbounds"]?.jsonArray }.getOrNull() ?: return null
        val servers = mutableListOf<ServerEntry>()
        for (elem in outbounds) {
            val ob = runCatching { elem.jsonObject }.getOrNull() ?: continue
            extractSingBoxOutbound(ob, overrideName = null, subscriptionId = subscriptionId)?.let { servers += it }
        }
        return ParseOutcome(servers = servers, rejected = 0, firstError = null)
    }

    private fun parseJsonArraySubscription(body: String, subscriptionId: String?): ParseOutcome? {
        val arr = runCatching { json.parseToJsonElement(body).jsonArray }.getOrNull() ?: return null
        val servers = mutableListOf<ServerEntry>()
        var rejected = 0
        var firstError: String? = null
        for (item in arr) {
            val profile = runCatching { item.jsonObject }.getOrNull() ?: continue
            val remarks = runCatching { profile["remarks"]?.jsonPrimitive?.content?.trim() }.getOrNull()
            val outbounds = runCatching { profile["outbounds"]?.jsonArray }.getOrNull() ?: continue
            var foundInProfile = false
            for (elem in outbounds) {
                val ob = runCatching { elem.jsonObject }.getOrNull() ?: continue
                if (ob.containsKey("type")) {
                    val entry = extractSingBoxOutbound(ob, remarks, subscriptionId)
                    if (entry != null) {
                        servers += entry
                        foundInProfile = true
                        break
                    }
                } else if (ob.containsKey("protocol")) {
                    val protoName = ob["protocol"]?.jsonPrimitive?.content?.lowercase().orEmpty()
                    if (protoName !in setOf("vless", "vmess", "trojan", "shadowsocks", "hysteria", "hysteria2", "hy2")) {
                        continue
                    }
                    val res = runCatching { convertXrayOutboundToServer(ob, remarks, subscriptionId) }
                    val entry = res.getOrNull()
                    if (entry != null) {
                        servers += entry
                        foundInProfile = true
                        break
                    } else if (res.isFailure) {
                        rejected++
                        if (firstError == null) firstError = res.exceptionOrNull()?.message
                    }
                }
            }
            if (!foundInProfile && remarks != null && outbounds.isEmpty()) {
                rejected++
            }
        }
        return ParseOutcome(servers = servers, rejected = rejected, firstError = firstError)
    }

    private fun buildStreamTlsAndTransport(
        stream: JsonObject?,
        host: String,
        allowUtls: Boolean,
        extraPasswordOut: MutableMap<String, String>? = null,
    ): Pair<JsonObject?, JsonObject?> {
        if (stream == null) return null to null
        val security = runCatching { stream["security"]?.jsonPrimitive?.content?.lowercase() }.getOrNull().orEmpty()
        val tlsObj = runCatching { stream["tlsSettings"]?.jsonObject }.getOrNull()
        val realityObj = runCatching { stream["realitySettings"]?.jsonObject }.getOrNull()
        val tlsBlock = when (security) {
            "tls", "reality" -> {
                val src = if (security == "reality") realityObj ?: tlsObj else tlsObj ?: realityObj
                buildJsonObject {
                    put("enabled", JsonPrimitive(true))
                    val sni = src?.str("serverName") ?: host
                    put("server_name", JsonPrimitive(sni))
                    fun isTruthy(key: String): Boolean =
                        runCatching { src?.get(key)?.jsonPrimitive?.content }
                            .getOrNull()
                            ?.let { it == "1" || it.equals("true", ignoreCase = true) } == true
                    val insecure = isTruthy("allowInsecure") ||
                        isTruthy("insecure") ||
                        isTruthy("skip-cert-verify") ||
                        src?.str("pinnedPeerCertSha256") != null ||
                        src?.str("pinnedPeerCertificateChainSha256") != null ||
                        src?.str("verifyPeerCertByName") != null ||
                        src?.get("verifyPeerCertInNames") != null
                    if (insecure) put("insecure", JsonPrimitive(true))
                    runCatching { src?.get("alpn")?.jsonArray }?.getOrNull()?.let { alpnArr ->
                        val items = alpnArr.mapNotNull { runCatching { it.jsonPrimitive.content.trim() }.getOrNull() }
                            .filter { it.isNotEmpty() }
                        if (items.isNotEmpty()) {
                            put("alpn", buildJsonArray { items.forEach { add(JsonPrimitive(it)) } })
                        }
                    }
                    if (allowUtls || security == "reality") {
                        val fp = src?.str("fingerprint") ?: "chrome"
                        put("utls", buildJsonObject {
                            put("enabled", JsonPrimitive(true))
                            put("fingerprint", JsonPrimitive(fp))
                        })
                    }
                    if (security == "reality") {
                        realityObj?.str("publicKey")?.let { pbk ->
                            put("reality", buildJsonObject {
                                put("enabled", JsonPrimitive(true))
                                put("public_key", JsonPrimitive(pbk))
                                put("short_id", JsonPrimitive(realityObj.str("shortId").orEmpty()))
                            })
                        }
                    }
                }
            }
            else -> null
        }

        val network = stream.str("network")?.lowercase() ?: "tcp"
        val transportBlock = when (network) {
            "ws" -> {
                val ws = runCatching { stream["wsSettings"]?.jsonObject }.getOrNull()
                buildJsonObject {
                    put("type", JsonPrimitive("ws"))
                    put("path", JsonPrimitive(ws?.str("path") ?: "/"))
                    val h = ws?.str("host") ?: runCatching { ws?.get("headers")?.jsonObject?.str("Host") }.getOrNull()
                    if (!h.isNullOrEmpty()) {
                        put("headers", buildJsonObject { put("Host", JsonPrimitive(h)) })
                    }
                }
            }
            "httpupgrade" -> {
                val hu = runCatching { stream["httpUpgradeSettings"]?.jsonObject ?: stream["httpupgradeSettings"]?.jsonObject }.getOrNull()
                buildJsonObject {
                    put("type", JsonPrimitive("httpupgrade"))
                    put("path", JsonPrimitive(hu?.str("path") ?: "/"))
                    hu?.str("host")?.let { h ->
                        put("headers", buildJsonObject { put("Host", JsonPrimitive(h)) })
                    }
                }
            }
            "grpc" -> {
                val grpc = runCatching { stream["grpcSettings"]?.jsonObject }.getOrNull()
                buildJsonObject {
                    put("type", JsonPrimitive("grpc"))
                    put("service_name", JsonPrimitive(grpc?.str("serviceName").orEmpty()))
                }
            }
            else -> null
        }

        if (extraPasswordOut != null) {
            val hy2 = runCatching { stream["hysteriaSettings"]?.jsonObject ?: stream["hy2Settings"]?.jsonObject }.getOrNull()
            (hy2?.str("auth") ?: hy2?.str("password"))?.let { extraPasswordOut["password"] = it }
            runCatching { hy2?.get("obfs")?.jsonObject }?.getOrNull()?.let { obfsObj ->
                obfsObj.str("type")?.let { extraPasswordOut["obfsType"] = it }
                obfsObj.str("password")?.let { extraPasswordOut["obfsPassword"] = it }
            }
            val udpHopPort = runCatching { hy2?.get("udphop")?.jsonObject?.str("port") }.getOrNull()
                ?: hy2?.str("udphop")
            if (!udpHopPort.isNullOrEmpty()) {
                extraPasswordOut["udphop"] = udpHopPort
            }
            val hyInsecure = listOf("insecure", "allowInsecure").any { key ->
                runCatching { hy2?.get(key)?.jsonPrimitive?.content }
                    .getOrNull()
                    ?.let { it == "1" || it.equals("true", ignoreCase = true) } == true
            }
            if (hyInsecure) {
                extraPasswordOut["insecure"] = "true"
            }
            if (extraPasswordOut["obfsPassword"].isNullOrEmpty()) {
                val udpMasks = runCatching { stream["finalmask"]?.jsonObject?.get("udp")?.jsonArray }.getOrNull()
                val salamanderMask = udpMasks
                    ?.mapNotNull { runCatching { it.jsonObject }.getOrNull() }
                    ?.firstOrNull { it.str("type")?.equals("salamander", ignoreCase = true) == true }
                val pw = runCatching { salamanderMask?.get("settings")?.jsonObject?.str("password") }.getOrNull()
                    ?: salamanderMask?.str("password")
                if (!pw.isNullOrEmpty()) {
                    extraPasswordOut["obfsType"] = "salamander"
                    extraPasswordOut["obfsPassword"] = pw
                }
            }
        }
        return tlsBlock to transportBlock
    }

    private fun JsonObject.str(key: String): String? =
        runCatching { this[key]?.jsonPrimitive?.content?.trim() }.getOrNull()?.takeIf { it.isNotEmpty() }

    private fun JsonObject.intVal(key: String): Int? =
        runCatching { this[key]?.jsonPrimitive?.intOrNull ?: this[key]?.jsonPrimitive?.content?.toIntOrNull() }.getOrNull()

    private fun convertXrayOutboundToServer(
        ob: JsonObject,
        remarks: String?,
        subscriptionId: String?,
    ): ServerEntry? {
        val protoRaw = ob.str("protocol")?.lowercase() ?: return null
        val settings = runCatching { ob["settings"]?.jsonObject }.getOrNull() ?: return null
        val stream = runCatching { ob["streamSettings"]?.jsonObject }.getOrNull()
        val network = stream?.str("network")?.lowercase().orEmpty()
        if (network == "xhttp" || network == "splithttp") {
            throw IllegalArgumentException("XHTTP пока не поддерживается sing-box")
        }

        return when (protoRaw) {
            "vless" -> {
                val vnext = runCatching { settings["vnext"]?.jsonArray?.firstOrNull()?.jsonObject }.getOrNull() ?: return null
                val host = vnext.str("address") ?: return null
                val port = vnext.intVal("port") ?: 443
                val userObj = runCatching { vnext["users"]?.jsonArray?.firstOrNull()?.jsonObject }.getOrNull() ?: return null
                val uuid = userObj.str("id") ?: return null
                val rawFlow = userObj.str("flow")
                val flow = when {
                    rawFlow == null -> null
                    rawFlow.startsWith("xtls-rprx-vision", ignoreCase = true) -> "xtls-rprx-vision"
                    else -> rawFlow
                }
                val (tls, transport) = buildStreamTlsAndTransport(stream, host, allowUtls = true)
                val outJson = buildJsonObject {
                    put("type", JsonPrimitive("vless"))
                    put("tag", JsonPrimitive("proxy"))
                    put("server", JsonPrimitive(host))
                    put("server_port", JsonPrimitive(port))
                    put("uuid", JsonPrimitive(uuid))
                    if (flow != null) put("flow", JsonPrimitive(flow))
                    if (tls != null) put("tls", tls)
                    if (transport != null) put("transport", transport)
                }
                val name = remarks ?: ob.str("tag") ?: "VLESS $host:$port"
                if (isInfoBannerServer(host, name, outJson.toString())) null
                else makeEntry(name, Protocol.VLESS, host, port, "", outJson, subscriptionId)
            }
            "hysteria", "hysteria2", "hy2" -> {
                val srv = runCatching { settings["servers"]?.jsonArray?.firstOrNull()?.jsonObject }.getOrNull() ?: settings
                val host = srv.str("address") ?: srv.str("server") ?: return null
                val extra = mutableMapOf<String, String>()
                val (rawTls, _) = buildStreamTlsAndTransport(stream, host, allowUtls = false, extraPasswordOut = extra)
                val udphopRange = extra["udphop"]?.replace("-", ":")?.trim()?.takeIf { it.isNotEmpty() }
                val directPort = srv.intVal("port") ?: srv.intVal("server_port") ?: 0
                val port = if (directPort > 0) {
                    directPort
                } else {
                    udphopRange?.takeWhile { it.isDigit() }?.toIntOrNull() ?: 443
                }
                val pw = srv.str("password") ?: srv.str("auth") ?: extra["password"] ?: return null
                val hyObfs = runCatching { srv["obfs"]?.jsonObject }.getOrNull()
                val obfsType = hyObfs?.str("type") ?: extra["obfsType"]
                val obfsPw = hyObfs?.str("password") ?: extra["obfsPassword"]
                val baseTls = rawTls ?: buildJsonObject {
                    put("enabled", JsonPrimitive(true))
                    put("server_name", JsonPrimitive(host))
                }
                val alpnHasH3 = runCatching {
                    baseTls["alpn"]?.jsonArray?.any { it.jsonPrimitive.content == "h3" } == true
                }.getOrDefault(false)
                val sni = baseTls.str("server_name") ?: host
                val sniIsIp = sni.isNotEmpty() && sni.all { it.isDigit() || it == '.' || it == ':' }
                val finalTls = JsonObject(
                    baseTls.toMutableMap().apply {
                        if (!alpnHasH3) {
                            put("alpn", buildJsonArray { add(JsonPrimitive("h3")) })
                        }
                        if (extra["insecure"] == "true" || sniIsIp) {
                            put("insecure", JsonPrimitive(true))
                        }
                    },
                )
                val outJson = buildJsonObject {
                    put("type", JsonPrimitive("hysteria2"))
                    put("tag", JsonPrimitive("proxy"))
                    put("server", JsonPrimitive(host))
                    if (udphopRange != null) {
                        put("server_ports", buildJsonArray { add(JsonPrimitive(udphopRange)) })
                    } else {
                        put("server_port", JsonPrimitive(port))
                    }
                    put("password", JsonPrimitive(pw))
                    put("tls", finalTls)
                    if (!obfsType.isNullOrEmpty() && obfsType != "none" && !obfsPw.isNullOrEmpty()) {
                        put("obfs", buildJsonObject {
                            put("type", JsonPrimitive("salamander"))
                            put("password", JsonPrimitive(obfsPw))
                        })
                    }
                }
                val name = remarks ?: ob.str("tag") ?: "HY2 $host:$port"
                if (isInfoBannerServer(host, name, outJson.toString())) null
                else makeEntry(name, Protocol.HYSTERIA2, host, port, "", outJson, subscriptionId)
            }
            "trojan" -> {
                val srv = runCatching { settings["servers"]?.jsonArray?.firstOrNull()?.jsonObject }.getOrNull() ?: return null
                val host = srv.str("address") ?: return null
                val port = srv.intVal("port") ?: 443
                val pw = srv.str("password") ?: return null
                val (tls, transport) = buildStreamTlsAndTransport(stream, host, allowUtls = true)
                val outJson = buildJsonObject {
                    put("type", JsonPrimitive("trojan"))
                    put("tag", JsonPrimitive("proxy"))
                    put("server", JsonPrimitive(host))
                    put("server_port", JsonPrimitive(port))
                    put("password", JsonPrimitive(pw))
                    put("tls", tls ?: buildJsonObject {
                        put("enabled", JsonPrimitive(true))
                        put("server_name", JsonPrimitive(host))
                    })
                    if (transport != null) put("transport", transport)
                }
                val name = remarks ?: ob.str("tag") ?: "TROJAN $host:$port"
                if (isInfoBannerServer(host, name, outJson.toString())) null
                else makeEntry(name, Protocol.TROJAN, host, port, "", outJson, subscriptionId)
            }
            "shadowsocks" -> {
                val srv = runCatching { settings["servers"]?.jsonArray?.firstOrNull()?.jsonObject }.getOrNull() ?: return null
                val host = srv.str("address") ?: return null
                val port = srv.intVal("port") ?: return null
                val method = srv.str("method") ?: return null
                val pw = srv.str("password") ?: return null
                val outJson = buildJsonObject {
                    put("type", JsonPrimitive("shadowsocks"))
                    put("tag", JsonPrimitive("proxy"))
                    put("server", JsonPrimitive(host))
                    put("server_port", JsonPrimitive(port))
                    put("method", JsonPrimitive(method))
                    put("password", JsonPrimitive(pw))
                }
                val name = remarks ?: ob.str("tag") ?: "SS $host:$port"
                if (isInfoBannerServer(host, name, outJson.toString())) null
                else makeEntry(name, Protocol.SHADOWSOCKS, host, port, "", outJson, subscriptionId)
            }
            "vmess" -> {
                val vnext = runCatching { settings["vnext"]?.jsonArray?.firstOrNull()?.jsonObject }.getOrNull() ?: return null
                val host = vnext.str("address") ?: return null
                val port = vnext.intVal("port") ?: 443
                val userObj = runCatching { vnext["users"]?.jsonArray?.firstOrNull()?.jsonObject }.getOrNull() ?: return null
                val uuid = userObj.str("id") ?: return null
                val sec = userObj.str("security") ?: "auto"
                val alterId = userObj.intVal("alterId") ?: 0
                val (tls, transport) = buildStreamTlsAndTransport(stream, host, allowUtls = true)
                val outJson = buildJsonObject {
                    put("type", JsonPrimitive("vmess"))
                    put("tag", JsonPrimitive("proxy"))
                    put("server", JsonPrimitive(host))
                    put("server_port", JsonPrimitive(port))
                    put("uuid", JsonPrimitive(uuid))
                    put("security", JsonPrimitive(sec))
                    put("alter_id", JsonPrimitive(alterId))
                    if (tls != null) put("tls", tls)
                    if (transport != null) put("transport", transport)
                }
                val name = remarks ?: ob.str("tag") ?: "VMESS $host:$port"
                if (isInfoBannerServer(host, name, outJson.toString())) null
                else makeEntry(name, Protocol.VMESS, host, port, "", outJson, subscriptionId)
            }
            else -> null
        }
    }

    private fun isInfoBannerServer(host: String, name: String, rawLink: String): Boolean {
        val h = host.trim().lowercase().trim('[', ']')
        if (h == "127.0.0.1" || h.startsWith("127.") || h == "0.0.0.0" || h == "localhost" ||
            h == "::1" || h == "example.com" || h == "example.org"
        ) {
            return true
        }
        if (rawLink.contains("00000000-0000-0000-0000-000000000000")) {
            return true
        }
        val n = name.trim().lowercase()
        val bannerMarkers = listOf(
            "скоро перестанет работать",
            "обновите приложение",
            "update app",
            "подписка истекла",
            "осталось дней",
            "осталось трафика",
            "remaining traffic",
            "traffic:",
            "expire:",
        )
        return bannerMarkers.any { it in n }
    }

    private val shareLinkRegex = Regex(
        """(?i)\b(?:vless|vmess|x-vmess|trojan|ss|hysteria2?|hy2|tuic|anytls|ssh|wg|wireguard|socks5?)://[^\s]+""",
    )

    private val bareSubUrlRegex = Regex(
        """^(?:[a-z0-9-]+\.)+[a-z]{2,}(?::\d+)?/[^\s]*$""",
        RegexOption.IGNORE_CASE,
    )

    private val deepLinkPrefixes = listOf(
        "happ://add/",
        "v2raytun://import/",
        "hiddify://import/",
        "v2box://import/",
        "streisand://import/",
        "sub://",
    )

    fun unwrapLink(raw: String): String {
        var s = raw.trim()
        for (prefix in deepLinkPrefixes) {
            if (s.startsWith(prefix, ignoreCase = true)) {
                val tail = s.substring(prefix.length).trim()
                if (prefix.equals("sub://", ignoreCase = true) && !tail.contains("://")) {
                    decodeB64(tail)?.let { return it.trim() }
                }
                val decoded = percentDecode(tail)
                s = if (decoded.contains("://")) decoded else tail
                break
            }
        }
        return s
    }

    fun parseBatch(rawInput: String): Pair<List<String>, ParseOutcome> {
        val unwrappedInput = unwrapLink(rawInput)
        val text = unwrappedInput.trim().let { raw ->
            if (!raw.contains("://") && !raw.contains("[Interface]") && !bareSubUrlRegex.matches(raw)) {
                decodeB64(raw) ?: raw
            } else {
                raw
            }
        }
        val urls = mutableListOf<String>()
        val servers = mutableListOf<ServerEntry>()
        var rejected = 0
        var firstError: String? = null
        for (rawLine in text.lineSequence()) {
            val line = unwrapLink(rawLine.trim())
            if (line.isEmpty() || line.startsWith("#")) continue
            if (line.startsWith("http://", ignoreCase = true) || line.startsWith("https://", ignoreCase = true)) {
                val parsed = runCatching { parseLink(line) }.getOrNull()
                if (parsed != null && line.contains("@")) {
                    servers += parsed
                } else {
                    urls += line
                }
            } else if (bareSubUrlRegex.matches(line)) {
                urls += "https://$line"
            } else if (shareSchemes.any { line.startsWith("$it://", ignoreCase = true) }) {
                val res = runCatching { parseLink(line) }
                val parsed = res.getOrNull()
                if (parsed != null) {
                    servers += parsed
                } else {
                    rejected++
                    if (firstError == null) firstError = res.exceptionOrNull()?.message
                }
            } else {
                val httpMatches = Regex("""https?://[^\s]+""", RegexOption.IGNORE_CASE).findAll(line).map { it.value }.toList()
                val matches = shareLinkRegex.findAll(line).map { it.value }.toList()
                if (httpMatches.isNotEmpty() || matches.isNotEmpty()) {
                    urls += httpMatches
                    for (m in matches) {
                        val res = runCatching { parseLink(m) }
                        val parsed = res.getOrNull()
                        if (parsed != null) {
                            servers += parsed
                        } else {
                            rejected++
                            if (firstError == null) firstError = res.exceptionOrNull()?.message
                        }
                    }
                } else {
                    val res = runCatching { parseLink(line) }
                    val parsed = res.getOrNull()
                    if (parsed != null) {
                        servers += parsed
                    } else {
                        rejected++
                        if (firstError == null) firstError = res.exceptionOrNull()?.message
                    }
                }
            }
        }
        return urls to ParseOutcome(servers = servers, rejected = rejected, firstError = firstError)
    }

    private val shareSchemes = listOf(
        "vless", "vmess", "x-vmess", "trojan", "ss", "hysteria2", "hysteria", "hy2",
        "tuic", "anytls", "ssh", "wg", "wireguard", "socks5", "socks",
    )

    fun parseUserInfo(header: String?): UserInfo {
        if (header.isNullOrBlank()) return UserInfo()
        var upload = 0L
        var download = 0L
        var total = 0L
        var expire = 0L
        for (part in header.split(';')) {
            val eq = part.indexOf('=')
            if (eq <= 0) continue
            val key = part.substring(0, eq).trim().lowercase()
            val value = part.substring(eq + 1).trim().toLongOrNull() ?: continue
            when (key) {
                "upload" -> upload = value
                "download" -> download = value
                "total" -> total = value
                "expire" -> expire = value
            }
        }
        return UserInfo(upload, download, total, expire)
    }

    private data class ShareUriParts(
        val scheme: String,
        val rawUserInfo: String?,
        val host: String,
        val port: Int,
        val rawQuery: String?,
        val rawFragment: String?,
    )

    private fun parseShareUri(rawLink: String): ShareUriParts {
        val sep = rawLink.indexOf("://")
        require(sep > 0) { "Неверный формат ссылки (ожидался scheme://)" }
        val scheme = rawLink.substring(0, sep).trim().lowercase()

        var rest = rawLink.substring(sep + 3)
        val hashIdx = rest.indexOf('#')
        val rawFragment = if (hashIdx >= 0) {
            val f = rest.substring(hashIdx + 1)
            rest = rest.substring(0, hashIdx)
            f
        } else {
            null
        }

        val qIdx = rest.indexOf('?')
        val rawQuery = if (qIdx >= 0) {
            val q = rest.substring(qIdx + 1)
            rest = rest.substring(0, qIdx)
            q
        } else {
            null
        }

        val slashIdx = rest.indexOf('/')
        val authority = (if (slashIdx >= 0) rest.substring(0, slashIdx) else rest).trim()

        val atIdx = authority.lastIndexOf('@')
        val rawUserInfo = if (atIdx >= 0) authority.substring(0, atIdx) else null
        val hostPortRaw = (if (atIdx >= 0) authority.substring(atIdx + 1) else authority).trim()
        require(hostPortRaw.isNotEmpty()) { "Нет хоста в ссылке" }

        val (host, parsedPort) = if (hostPortRaw.startsWith('[')) {
            val close = hostPortRaw.indexOf(']')
            require(close > 1) { "Неверный IPv6-адрес в ссылке" }
            val h = hostPortRaw.substring(1, close)
            val tail = hostPortRaw.substring(close + 1)
            val p = if (tail.startsWith(':')) {
                tail.substring(1).takeWhile { it.isDigit() }.toIntOrNull() ?: 0
            } else {
                0
            }
            h to p
        } else {
            val colon = hostPortRaw.lastIndexOf(':')
            if (colon > 0 && hostPortRaw.indexOf(':') == colon) {
                val h = hostPortRaw.substring(0, colon).trim()
                val p = hostPortRaw.substring(colon + 1).takeWhile { it.isDigit() }.toIntOrNull() ?: 0
                h to p
            } else {
                hostPortRaw.trim('[', ']') to 0
            }
        }
        require(host.isNotEmpty()) { "Нет хоста в ссылке" }

        val port = if (parsedPort > 0) {
            parsedPort
        } else {
            when (scheme) {
                "vless", "trojan", "hysteria", "hysteria2", "hy2", "tuic", "anytls", "https" -> 443
                "http" -> 8080
                "socks", "socks5" -> 1080
                "wg", "wireguard" -> 51820
                "ssh" -> 22
                else -> 0
            }
        }
        require(port > 0) { "Нет порта в ссылке" }

        return ShareUriParts(
            scheme = scheme,
            rawUserInfo = rawUserInfo,
            host = host,
            port = port,
            rawQuery = rawQuery,
            rawFragment = rawFragment,
        )
    }

    fun parseLink(raw: String, subscriptionId: String? = null): ServerEntry {
        val link = unwrapLink(raw.trim())
        require(link.isNotEmpty()) { "Пустая ссылка" }

        if (link.startsWith("vmess://", ignoreCase = true)) {
            return parseVmess(link.substring(8), link, subscriptionId)
        }
        if (link.startsWith("x-vmess://", ignoreCase = true)) {
            return parseVmess(link.substring(10), link, subscriptionId)
        }
        if (link.startsWith("ss://", ignoreCase = true)) {
            return parseSs(link.substring(5), link, subscriptionId)
        }

        val normalized = sanitizePortHoppingUrl(link)
        val uri = parseShareUri(normalized)
        val scheme = uri.scheme
        val host = uri.host
        val port = uri.port

        val frag = uri.rawFragment?.let(::percentDecode)?.trim()?.takeIf { it.isNotEmpty() }
        val name = frag ?: "${scheme.uppercase()} $host:$port"
        val query = parseQuery(uri.rawQuery)
        val (user, pass) = splitUserInfo(uri.rawUserInfo)

        return when (scheme) {
            "vless" -> parseVless(user, host, port, name, query, link, subscriptionId)
            "trojan" -> parseTrojan(user, host, port, name, query, link, subscriptionId)
            "hysteria" -> parseHysteria(user, host, port, name, query, link, subscriptionId)
            "hysteria2", "hy2" -> parseHysteria2(user, pass, host, port, name, query, link, subscriptionId)
            "tuic" -> parseTuic(user, pass.orEmpty(), host, port, name, query, link, subscriptionId)
            "anytls" -> parseAnyTls(user, host, port, name, query, link, subscriptionId)
            "ssh" -> parseSsh(user, pass, host, port, name, link, subscriptionId)
            "wg", "wireguard" -> parseWireguard(user, host, port, name, query, link, subscriptionId)
            "socks", "socks5" -> parseSocks(user, pass, host, port, name, link, subscriptionId)
            "http", "https" -> parseHttp(scheme, user, pass, host, port, name, link, subscriptionId)
            else -> throw IllegalArgumentException("Протокол $scheme пока не поддерживается")
        }
    }

    private fun parseVless(
        uuid: String,
        host: String,
        port: Int,
        name: String,
        q: Map<String, String>,
        rawLink: String,
        subId: String?,
    ): ServerEntry {
        require(uuid.isNotEmpty()) { "vless: отсутствует UUID" }
        if (q["type"] in setOf("xhttp", "splithttp")) {
            val stream = buildJsonObject {
                put("network", JsonPrimitive("xhttp"))
                val security = q["security"] ?: "none"
                require(security == "tls" || security == "none") { "Неизвестный режим защиты XHTTP" }
                put("security", JsonPrimitive(security))
                if (security == "tls") put("tlsSettings", buildJsonObject {
                    put("serverName", JsonPrimitive(q["sni"] ?: q["host"] ?: host))
                    put("fingerprint", JsonPrimitive(q["fp"] ?: "chrome"))
                    (q["pcs"] ?: q["pinnedPeerCertSha256"])?.let { put("pinnedPeerCertSha256", JsonPrimitive(it)) }
                    q["alpn"]?.let { values ->
                        put("alpn", buildJsonArray { values.split(',').forEach { add(JsonPrimitive(it.trim())) } })
                    }
                })
                put("xhttpSettings", buildJsonObject {
                    put("path", JsonPrimitive(q["path"] ?: "/"))
                    put("host", JsonPrimitive(q["host"].orEmpty()))
                    put("mode", JsonPrimitive(q["mode"] ?: "auto"))
                })
            }
            val outbound = buildJsonObject {
                put("protocol", JsonPrimitive("vless"))
                put("settings", buildJsonObject {
                    put("address", JsonPrimitive(host))
                    put("port", JsonPrimitive(port))
                    put("id", JsonPrimitive(uuid))
                    put("encryption", JsonPrimitive(q["encryption"] ?: "none"))
                })
                put("streamSettings", stream)
            }
            return makeEntry(name, Protocol.VLESS, host, port, rawLink, outbound, subId)
        }
        val security = q["security"] ?: "none"
        val rawFlow = q["flow"]?.takeIf { it.isNotEmpty() }
        val flow = when {
            rawFlow == null -> null
            rawFlow.startsWith("xtls-rprx-vision", ignoreCase = true) -> "xtls-rprx-vision"
            else -> rawFlow
        }
        val ob = buildJsonObject {
            put("type", JsonPrimitive("vless"))
            put("tag", JsonPrimitive("proxy"))
            put("server", JsonPrimitive(host))
            put("server_port", JsonPrimitive(port))
            put("uuid", JsonPrimitive(uuid))
            if (flow != null) put("flow", JsonPrimitive(flow))
            if (security == "tls" || security == "reality" || security == "xtls") {
                put("tls", tlsBlock(q, host, security == "reality"))
            }
            transportBlock(q)?.let { put("transport", it) }
        }
        return makeEntry(name, Protocol.VLESS, host, port, rawLink, ob, subId)
    }

    private fun parseVmess(
        body: String,
        rawLink: String,
        subId: String?,
    ): ServerEntry {
        val decoded = decodeB64(body.trim()) ?: throw IllegalArgumentException("vmess: неверный base64")
        val obj = json.parseToJsonElement(decoded).jsonObject
        fun str(k: String): String? =
            obj[k]?.jsonPrimitive?.content?.takeIf { it.isNotEmpty() }

        val host = str("add") ?: throw IllegalArgumentException("vmess: нет add")
        val port = str("port")?.toIntOrNull() ?: throw IllegalArgumentException("vmess: неверный порт")
        val uuid = str("id") ?: throw IllegalArgumentException("vmess: нет id")
        val name = str("ps") ?: "VMESS $host:$port"
        val net = str("net") ?: "tcp"
        val tls = str("tls").orEmpty()
        val aid = str("aid")?.toIntOrNull() ?: 0
        val scy = str("scy") ?: "auto"

        val ob = buildJsonObject {
            put("type", JsonPrimitive("vmess"))
            put("tag", JsonPrimitive("proxy"))
            put("server", JsonPrimitive(host))
            put("server_port", JsonPrimitive(port))
            put("uuid", JsonPrimitive(uuid))
            put("security", JsonPrimitive(scy))
            put("alter_id", JsonPrimitive(aid))
            if (tls == "tls" || tls == "reality") {
                put("tls", buildJsonObject {
                    put("enabled", JsonPrimitive(true))
                    (str("sni") ?: str("host"))?.let { put("server_name", JsonPrimitive(it)) }
                    str("fp")?.let { fp ->
                        put("utls", buildJsonObject {
                            put("enabled", JsonPrimitive(true))
                            put("fingerprint", JsonPrimitive(fp))
                        })
                    }
                })
            }
            when (net) {
                "ws" -> put("transport", buildJsonObject {
                    put("type", JsonPrimitive("ws"))
                    put("path", JsonPrimitive(str("path") ?: "/"))
                    str("host")?.let { h ->
                        put("headers", buildJsonObject { put("Host", JsonPrimitive(h)) })
                    }
                })
                "grpc" -> put("transport", buildJsonObject {
                    put("type", JsonPrimitive("grpc"))
                    put("service_name", JsonPrimitive(str("path").orEmpty()))
                })
            }
        }
        return makeEntry(name, Protocol.VMESS, host, port, rawLink, ob, subId)
    }

    private fun parseTrojan(
        password: String,
        host: String,
        port: Int,
        name: String,
        q: Map<String, String>,
        rawLink: String,
        subId: String?,
    ): ServerEntry {
        require(password.isNotEmpty()) { "trojan: нет пароля" }
        val ob = buildJsonObject {
            put("type", JsonPrimitive("trojan"))
            put("tag", JsonPrimitive("proxy"))
            put("server", JsonPrimitive(host))
            put("server_port", JsonPrimitive(port))
            put("password", JsonPrimitive(password))
            put("tls", tlsBlock(q, host, reality = false))
            transportBlock(q)?.let { put("transport", it) }
        }
        return makeEntry(name, Protocol.TROJAN, host, port, rawLink, ob, subId)
    }

    private fun parseSs(
        body: String,
        rawLink: String,
        subId: String?,
    ): ServerEntry {
        val hashIdx = body.indexOf('#')
        val main = if (hashIdx >= 0) body.substring(0, hashIdx) else body
        val frag = if (hashIdx >= 0) percentDecode(body.substring(hashIdx + 1)).takeIf { it.isNotEmpty() } else null

        val atIdx = main.lastIndexOf('@')
        val (method, password, host, port) = if (atIdx >= 0) {
            val credRaw = main.substring(0, atIdx)
            val hpRaw = main.substring(atIdx + 1).substringBefore('?').substringBefore('/')
            val creds = decodeB64(credRaw) ?: percentDecode(credRaw)
            val colon = creds.indexOf(':')
            require(colon > 0) { "ss: ожидался method:password" }
            val (h, p) = splitHostPort(hpRaw)
            listOf(creds.substring(0, colon), creds.substring(colon + 1), h, p.toString())
        } else {
            val decoded = decodeB64(main) ?: throw IllegalArgumentException("ss: неверный base64")
            val rAt = decoded.lastIndexOf('@')
            require(rAt > 0) { "ss: неверный формат" }
            val creds = decoded.substring(0, rAt)
            val colon = creds.indexOf(':')
            require(colon > 0) { "ss: ожидался method:password" }
            val (h, p) = splitHostPort(decoded.substring(rAt + 1))
            listOf(creds.substring(0, colon), creds.substring(colon + 1), h, p.toString())
        }
        val pInt = port.toInt()
        val ob = buildJsonObject {
            put("type", JsonPrimitive("shadowsocks"))
            put("tag", JsonPrimitive("proxy"))
            put("server", JsonPrimitive(host))
            put("server_port", JsonPrimitive(pInt))
            put("method", JsonPrimitive(method))
            put("password", JsonPrimitive(password))
        }
        return makeEntry(frag ?: "SS $host:$pInt", Protocol.SHADOWSOCKS, host, pInt, rawLink, ob, subId)
    }

    private fun parseHysteria(
        user: String,
        host: String,
        port: Int,
        name: String,
        q: Map<String, String>,
        rawLink: String,
        subId: String?,
    ): ServerEntry {
        val up = parseMbps(q["upmbps"] ?: q["up_mbps"] ?: q["up"], 100)
        val down = parseMbps(q["downmbps"] ?: q["down_mbps"] ?: q["down"], 100)
        val auth = (q["auth"] ?: q["auth_str"])?.takeIf { it.isNotEmpty() } ?: user
        val obfs = (q["obfsParam"] ?: q["obfs_param"])?.takeIf { it.isNotEmpty() }
        val baseTls = tlsBlock(q, host, reality = false, allowUtls = false)
        val tls = if (baseTls.containsKey("alpn")) {
            baseTls
        } else {
            JsonObject(baseTls + ("alpn" to buildJsonArray { add(JsonPrimitive("h3")) }))
        }
        val ob = buildJsonObject {
            put("type", JsonPrimitive("hysteria"))
            put("tag", JsonPrimitive("proxy"))
            put("server", JsonPrimitive(host))
            put("server_port", JsonPrimitive(port))
            put("up_mbps", JsonPrimitive(up))
            put("down_mbps", JsonPrimitive(down))
            if (auth.isNotEmpty()) put("auth_str", JsonPrimitive(auth))
            if (obfs != null) put("obfs", JsonPrimitive(obfs))
            put("tls", tls)
        }
        return makeEntry(name, Protocol.HYSTERIA, host, port, rawLink, ob, subId)
    }

    private fun parseHysteria2(
        user: String,
        pass: String?,
        host: String,
        port: Int,
        name: String,
        q: Map<String, String>,
        rawLink: String,
        subId: String?,
    ): ServerEntry {
        val userPass = if (pass != null) "$user:$pass" else user
        val password = userPass.ifEmpty { q["auth"] ?: q["password"].orEmpty() }
        require(password.isNotEmpty()) { "hysteria2: нет пароля" }
        val ob = buildJsonObject {
            put("type", JsonPrimitive("hysteria2"))
            put("tag", JsonPrimitive("proxy"))
            put("server", JsonPrimitive(host))
            put("server_port", JsonPrimitive(port))
            put("password", JsonPrimitive(password))
            put("tls", tlsBlock(q, host, reality = false, allowUtls = false))
            val obfs = q["obfs"]
            val obfsPw = q["obfs-password"]
            if (obfs != null && obfs != "none" && !obfsPw.isNullOrEmpty()) {
                put("obfs", buildJsonObject {
                    put("type", JsonPrimitive("salamander"))
                    put("password", JsonPrimitive(obfsPw))
                })
            }
        }
        return makeEntry(name, Protocol.HYSTERIA2, host, port, rawLink, ob, subId)
    }

    private fun parseTuic(
        uuid: String,
        password: String,
        host: String,
        port: Int,
        name: String,
        q: Map<String, String>,
        rawLink: String,
        subId: String?,
    ): ServerEntry {
        require(uuid.isNotEmpty() && password.isNotEmpty()) { "tuic: нужны uuid и пароль" }
        val ob = buildJsonObject {
            put("type", JsonPrimitive("tuic"))
            put("tag", JsonPrimitive("proxy"))
            put("server", JsonPrimitive(host))
            put("server_port", JsonPrimitive(port))
            put("uuid", JsonPrimitive(uuid))
            put("password", JsonPrimitive(password))
            put("tls", tlsBlock(q, host, reality = false, allowUtls = false))
            put("congestion_control", JsonPrimitive(q["congestion_control"] ?: "bbr"))
        }
        return makeEntry(name, Protocol.TUIC, host, port, rawLink, ob, subId)
    }

    private fun parseAnyTls(
        password: String,
        host: String,
        port: Int,
        name: String,
        q: Map<String, String>,
        rawLink: String,
        subId: String?,
    ): ServerEntry {
        require(password.isNotEmpty()) { "anytls: отсутствует пароль" }
        val ob = buildJsonObject {
            put("type", JsonPrimitive("anytls"))
            put("tag", JsonPrimitive("proxy"))
            put("server", JsonPrimitive(host))
            put("server_port", JsonPrimitive(port))
            put("password", JsonPrimitive(password))
            put("tls", tlsBlock(q, host, reality = false))
        }
        return makeEntry(name, Protocol.ANYTLS, host, port, rawLink, ob, subId)
    }

    private fun parseSsh(
        user: String,
        password: String?,
        host: String,
        port: Int,
        name: String,
        rawLink: String,
        subId: String?,
    ): ServerEntry {
        require(user.isNotEmpty()) { "ssh: отсутствует имя пользователя" }
        val ob = buildJsonObject {
            put("type", JsonPrimitive("ssh"))
            put("tag", JsonPrimitive("proxy"))
            put("server", JsonPrimitive(host))
            put("server_port", JsonPrimitive(port))
            put("user", JsonPrimitive(user))
            if (!password.isNullOrEmpty()) put("password", JsonPrimitive(password))
        }
        return makeEntry(name, Protocol.SSH, host, port, rawLink, ob, subId)
    }

    private fun parseWireguard(
        privKeyArg: String,
        host: String,
        port: Int,
        name: String,
        q: Map<String, String>,
        rawLink: String,
        subId: String?,
    ): ServerEntry {
        val privateKey = privKeyArg.ifEmpty { q["private_key"] ?: q["privkey"].orEmpty() }
        val publicKey = q["public_key"] ?: q["pubkey"] ?: q["pk"].orEmpty()
        require(privateKey.isNotEmpty() && publicKey.isNotEmpty()) {
            "WireGuard: нужен PrivateKey и PublicKey"
        }
        val addrs = (q["address"] ?: q["addr"])
            ?.split(',')?.map { it.trim() }?.filter { it.isNotEmpty() }
            ?.takeIf { it.isNotEmpty() } ?: listOf("10.0.0.2/32")
        val allowed = (q["allowed"] ?: q["allowed_ips"])
            ?.split(',')?.map { it.trim() }?.filter { it.isNotEmpty() }
            ?.takeIf { it.isNotEmpty() } ?: listOf("0.0.0.0/0")
        val psk = (q["psk"] ?: q["preshared_key"])?.takeIf { it.isNotEmpty() }
        val mtu = q["mtu"]?.toIntOrNull()
        val ob = buildJsonObject {
            put("type", JsonPrimitive("wireguard"))
            put("tag", JsonPrimitive("proxy"))
            put("address", buildJsonArray { addrs.forEach { add(JsonPrimitive(it)) } })
            put("private_key", JsonPrimitive(privateKey))
            if (mtu != null && mtu > 0) put("mtu", JsonPrimitive(mtu))
            put("peers", buildJsonArray {
                add(buildJsonObject {
                    put("address", JsonPrimitive(host))
                    put("port", JsonPrimitive(port))
                    put("public_key", JsonPrimitive(publicKey))
                    put("allowed_ips", buildJsonArray { allowed.forEach { add(JsonPrimitive(it)) } })
                    if (psk != null) put("pre_shared_key", JsonPrimitive(psk))
                })
            })
        }
        return makeEntry(name, Protocol.WIREGUARD, host, port, rawLink, ob, subId)
    }

    private fun parseSocks(
        user: String,
        pass: String?,
        host: String,
        port: Int,
        name: String,
        rawLink: String,
        subId: String?,
    ): ServerEntry {
        val ob = buildJsonObject {
            put("type", JsonPrimitive("socks"))
            put("tag", JsonPrimitive("proxy"))
            put("server", JsonPrimitive(host))
            put("server_port", JsonPrimitive(port))
            if (user.isNotEmpty()) put("username", JsonPrimitive(user))
            if (!pass.isNullOrEmpty()) put("password", JsonPrimitive(pass))
        }
        return makeEntry(name, Protocol.SOCKS, host, port, rawLink, ob, subId)
    }

    private fun parseHttp(
        scheme: String,
        user: String,
        pass: String?,
        host: String,
        port: Int,
        name: String,
        rawLink: String,
        subId: String?,
    ): ServerEntry {
        val ob = buildJsonObject {
            put("type", JsonPrimitive("http"))
            put("tag", JsonPrimitive("proxy"))
            put("server", JsonPrimitive(host))
            put("server_port", JsonPrimitive(port))
            if (user.isNotEmpty()) put("username", JsonPrimitive(user))
            if (!pass.isNullOrEmpty()) put("password", JsonPrimitive(pass))
            if (scheme == "https") {
                put("tls", buildJsonObject {
                    put("enabled", JsonPrimitive(true))
                    put("server_name", JsonPrimitive(host))
                })
            }
        }
        return makeEntry(name, Protocol.HTTP, host, port, rawLink, ob, subId)
    }

    private fun tlsBlock(
        q: Map<String, String>,
        host: String,
        reality: Boolean,
        allowUtls: Boolean = true,
    ): JsonObject {
        return buildJsonObject {
            put("enabled", JsonPrimitive(true))
            val sni = q["sni"] ?: q["peer"] ?: q["host"] ?: host
            put("server_name", JsonPrimitive(sni))
            val insecure = (q["allowInsecure"] ?: q["insecure"])?.let {
                it == "1" || it.equals("true", ignoreCase = true)
            } ?: false
            if (insecure) put("insecure", JsonPrimitive(true))
            q["alpn"]?.split(',')?.map { it.trim() }?.filter { it.isNotEmpty() }?.takeIf { it.isNotEmpty() }?.let { alpn ->
                put("alpn", buildJsonArray { alpn.forEach { add(JsonPrimitive(it)) } })
            }
            if (allowUtls || reality) {
                val fp = q["fp"]?.takeIf { it.isNotEmpty() } ?: "chrome"
                put("utls", buildJsonObject {
                    put("enabled", JsonPrimitive(true))
                    put("fingerprint", JsonPrimitive(fp))
                })
            }
            if (reality) {
                q["pbk"]?.takeIf { it.isNotEmpty() }?.let { pbk ->
                    put("reality", buildJsonObject {
                        put("enabled", JsonPrimitive(true))
                        put("public_key", JsonPrimitive(pbk))
                        put("short_id", JsonPrimitive(q["sid"].orEmpty()))
                    })
                }
            }
        }
    }

    private fun transportBlock(q: Map<String, String>): JsonObject? {
        return when ((q["type"] ?: "tcp").lowercase()) {
            "raw", "tcp" -> null
            "ws", "httpupgrade" -> buildJsonObject {
                put("type", JsonPrimitive(q["type"]!!.lowercase()))
                put("path", JsonPrimitive(q["path"] ?: "/"))
                q["host"]?.takeIf { it.isNotEmpty() }?.let { h ->
                    put("headers", buildJsonObject { put("Host", JsonPrimitive(h)) })
                }
            }
            "grpc" -> buildJsonObject {
                put("type", JsonPrimitive("grpc"))
                put("service_name", JsonPrimitive(q["serviceName"].orEmpty()))
            }
            "http" -> buildJsonObject {
                put("type", JsonPrimitive("http"))
                put("host", buildJsonArray { add(JsonPrimitive(q["host"].orEmpty())) })
                put("path", JsonPrimitive(q["path"] ?: "/"))
            }
            else -> null
        }
    }

    private fun makeEntry(
        name: String,
        protocol: Protocol,
        host: String,
        port: Int,
        rawLink: String,
        outbound: JsonObject,
        subId: String?,
    ): ServerEntry {
        val id = shaShort("$protocol|$host|$port|$outbound")
        return ServerEntry(
            id = id,
            name = name,
            protocol = protocol,
            host = host,
            port = port,
            rawLink = rawLink,
            outboundJson = outbound.toString(),
            subscriptionId = subId,
        )
    }

    private fun sanitizePortHoppingUrl(link: String): String {
        val sep = link.indexOf("://")
        if (sep <= 0) return link
        val scheme = link.substring(0, sep).lowercase()
        if (scheme != "hysteria" && scheme != "hysteria2" && scheme != "hy2") return link
        val rest = link.substring(sep + 3)
        val tailIdx = rest.indexOfFirst { it == '?' || it == '/' || it == '#' }.let { if (it < 0) rest.length else it }
        val authHost = rest.substring(0, tailIdx)
        val tail = rest.substring(tailIdx)
        val at = authHost.lastIndexOf('@')
        val userInfo = if (at >= 0) authHost.substring(0, at) else null
        val hostPort = if (at >= 0) authHost.substring(at + 1) else authHost
        val colon = hostPort.lastIndexOf(':')
        val cleanHostPort = if (colon > 0) {
            val h = hostPort.substring(0, colon)
            val pRaw = hostPort.substring(colon + 1)
            if (h.contains(']') || !h.contains(':')) {
                val pDigits = pRaw.takeWhile { it.isDigit() }
                if (pDigits.isNotEmpty()) "$h:$pDigits" else hostPort
            } else {
                hostPort
            }
        } else {
            hostPort
        }
        return if (userInfo != null) "$scheme://$userInfo@$cleanHostPort$tail" else "$scheme://$cleanHostPort$tail"
    }

    private fun parseQuery(rawQuery: String?): Map<String, String> {
        if (rawQuery.isNullOrEmpty()) return emptyMap()
        val out = LinkedHashMap<String, String>()
        for (pair in rawQuery.split('&')) {
            if (pair.isEmpty()) continue
            val eq = pair.indexOf('=')
            if (eq >= 0) {
                out[percentDecode(pair.substring(0, eq))] = percentDecode(pair.substring(eq + 1))
            } else {
                out[percentDecode(pair)] = ""
            }
        }
        return out
    }

    private fun splitUserInfo(rawUserInfo: String?): Pair<String, String?> {
        if (rawUserInfo.isNullOrEmpty()) return "" to null
        val colon = rawUserInfo.indexOf(':')
        return if (colon >= 0) {
            percentDecode(rawUserInfo.substring(0, colon)) to percentDecode(rawUserInfo.substring(colon + 1))
        } else {
            percentDecode(rawUserInfo) to null
        }
    }

    private fun splitHostPort(raw: String): Pair<String, Int> {
        val s = raw.trimEnd('/')
        if (s.startsWith('[')) {
            val end = s.indexOf(']')
            require(end > 0) { "Неверный IPv6" }
            val host = s.substring(1, end)
            val tail = s.substring(end + 1)
            require(tail.startsWith(':')) { "Нет порта" }
            return host to tail.substring(1).toInt()
        }
        val colon = s.lastIndexOf(':')
        require(colon > 0) { "Нет порта" }
        return s.substring(0, colon) to s.substring(colon + 1).toInt()
    }

    private fun parseMbps(raw: String?, default: Long): Long {
        if (raw.isNullOrEmpty()) return default
        val digits = raw.takeWhile { it.isDigit() }.toLongOrNull() ?: return default
        return if (digits > 0) digits else default
    }

    fun percentDecode(s: String): String =
        runCatching { URLDecoder.decode(s.replace("+", "%2B"), StandardCharsets.UTF_8) }
            .getOrDefault(s)

    fun decodeB64Plain(raw: String): String? {
        val cleaned = raw.filterNot { it.isWhitespace() }
        if (cleaned.isEmpty()) return null
        val decoders = listOf(
            Base64.getDecoder(),
            Base64.getUrlDecoder(),
        )
        for (dec in decoders) {
            val padded = cleaned.padEnd((cleaned.length + 3) / 4 * 4, '=')
            val text = runCatching { String(dec.decode(padded), StandardCharsets.UTF_8) }.getOrNull()
            if (!text.isNullOrBlank()) {
                return text.trim()
            }
        }
        return null
    }

    fun decodeB64(raw: String): String? {
        val cleaned = raw.filterNot { it.isWhitespace() }
        val decoders = listOf(
            Base64.getDecoder(),
            Base64.getUrlDecoder(),
        )
        for (dec in decoders) {
            val padded = cleaned.padEnd((cleaned.length + 3) / 4 * 4, '=')
            val text = runCatching { String(dec.decode(padded), StandardCharsets.UTF_8) }.getOrNull()
            val trimmed = text?.trimStart()
            if (text != null && (text.contains("://") || text.contains(':') || trimmed?.startsWith('{') == true || trimmed?.startsWith('[') == true)) {
                return text
            }
        }
        return null
    }

    fun shaShort(input: String): String {
        val digest = MessageDigest.getInstance("SHA-256").digest(input.toByteArray(StandardCharsets.UTF_8))
        return digest.take(8).joinToString("") { "%02x".format(it) }
    }
}
