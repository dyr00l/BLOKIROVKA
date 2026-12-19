package com.blokirovka.core.data

import android.os.Build
import com.blokirovka.core.model.ServerEntry
import com.blokirovka.core.model.Subscription
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.net.HttpURLConnection
import java.net.URL

data class FetchedSubscription(
    val subscription: Subscription,
    val servers: List<ServerEntry>,
    val rejected: Int,
)

/**
 * Загрузчик HTTPS/HTTP-подписок с поддержкой заголовков популярного ПО (v2rayNG / Happ / Hiddify)
 * и межпротокольных редиректов.
 */
class SubscriptionFetcher {
    private val userAgents = listOf(
        "Happ/2.5.0",
        "v2rayTun/4.0.0",
        "sing-box/1.12.0",
        "HiddifyNext/2.0.5",
        "v2rayNG/1.9.10",
    )

    suspend fun fetch(url: String, existingId: String? = null): FetchedSubscription =
        withContext(Dispatchers.IO) {
            val normalizedUrl = normalizeSubscriptionUrl(url)
            val subId = existingId ?: SubscriptionParser.shaShort(normalizedUrl)

            var lastError: Throwable? = null
            val mergedServers = mutableListOf<ServerEntry>()
            val seenEndpoints = HashSet<String>()
            var totalRejected = 0
            var bestTitle: String? = null
            var bestUserInfo: String? = null

            for ((index, ua) in userAgents.withIndex()) {
                try {
                    val result = fetchOnce(normalizedUrl, subId, ua)
                    val trimmed = result.body.trimStart()
                    if (trimmed.startsWith("<")) {
                        lastError = IllegalStateException("Подписка вернула HTML вместо списка серверов")
                        continue
                    }
                    val outcome = SubscriptionParser.parseSubscription(result.body, subId)
                    if (outcome.servers.isEmpty()) {
                        lastError = IllegalStateException(
                            outcome.firstError ?: "В подписке не найдено ни одного поддерживаемого сервера",
                        )
                        continue
                    }
                    if (bestTitle == null && !result.title.isNullOrBlank()) {
                        bestTitle = result.title
                    }
                    if (bestUserInfo == null && !result.userInfoHeader.isNullOrBlank()) {
                        bestUserInfo = result.userInfoHeader
                    }
                    for (srv in outcome.servers) {
                        val endpointKey = "${srv.protocol}|${srv.host.lowercase()}|${srv.port}"
                        if (seenEndpoints.add(endpointKey)) {
                            mergedServers += srv
                        }
                    }
                    totalRejected += outcome.rejected
                    // Проверяем минимум первые 3 UA (Happ + v2rayTun + sing-box), чтобы собрать VLESS и HY2 узлы.
                    if (index >= 2 && mergedServers.size >= 30) {
                        break
                    }
                } catch (t: Throwable) {
                    lastError = t
                }
            }

            if (mergedServers.isEmpty()) {
                throw (lastError ?: IllegalStateException("Не удалось загрузить подписку"))
            }
            val info = SubscriptionParser.parseUserInfo(bestUserInfo)
            val title = bestTitle ?: runCatching { URL(normalizedUrl).host }.getOrDefault("Подписка")
            val sub = Subscription(
                id = subId,
                url = normalizedUrl,
                name = title,
                enabled = true,
                updatedAtMs = System.currentTimeMillis(),
                uploadBytes = info.uploadBytes,
                downloadBytes = info.downloadBytes,
                totalBytes = info.totalBytes,
                expireSec = info.expireSec,
            )
            FetchedSubscription(sub, mergedServers, totalRejected)
        }

    private data class HttpFetchResult(
        val body: String,
        val userInfoHeader: String?,
        val title: String?,
    )

    private fun fetchOnce(initialUrl: String, subId: String, userAgent: String): HttpFetchResult {
        var currentUrl = initialUrl
        var redirects = 0
        while (true) {
            val conn = (URL(currentUrl).openConnection() as HttpURLConnection).apply {
                connectTimeout = 15_000
                readTimeout = 15_000
                instanceFollowRedirects = false
                setRequestProperty("User-Agent", userAgent)
                setRequestProperty("Accept", "*/*")
                setRequestProperty("x-hwid", subId)
                setRequestProperty("x-device-os", "Android")
                setRequestProperty("x-ver-os", Build.VERSION.RELEASE ?: "15")
                setRequestProperty("x-device-model", Build.MODEL ?: "Android")
            }
            try {
                val code = conn.responseCode
                if (code in listOf(301, 302, 303, 307, 308)) {
                    val location = conn.getHeaderField("Location")?.trim()
                    if (!location.isNullOrEmpty() && redirects < 5) {
                        currentUrl = URL(URL(currentUrl), location).toString()
                        redirects++
                        continue
                    }
                }
                if (code !in 200..299) {
                    throw IllegalStateException("HTTP $code при загрузке подписки")
                }
                val body = conn.inputStream.bufferedReader().use { it.readText() }
                val userInfo = conn.getHeaderField("Subscription-Userinfo")
                val profileTitle = conn.getHeaderField("Profile-Title")
                    ?.let { raw ->
                        if (raw.startsWith("base64:", ignoreCase = true)) {
                            SubscriptionParser.decodeB64Plain(raw.substring(7)) ?: raw
                        } else {
                            SubscriptionParser.percentDecode(raw)
                        }
                    }
                    ?.takeIf { it.isNotBlank() }
                val disp = conn.getHeaderField("Content-Disposition").orEmpty()
                val fileTitle = Regex("filename\\*?=(?:UTF-8''|\"?)([^\";]+)", RegexOption.IGNORE_CASE)
                    .find(disp)
                    ?.groupValues
                    ?.getOrNull(1)
                    ?.let(SubscriptionParser::percentDecode)
                    ?.takeIf { it.isNotBlank() }
                return HttpFetchResult(
                    body = body,
                    userInfoHeader = userInfo,
                    title = profileTitle ?: fileTitle,
                )
            } finally {
                conn.disconnect()
            }
        }
    }

    private fun normalizeSubscriptionUrl(raw: String): String {
        val clean = SubscriptionParser.unwrapLink(raw.trim())
        return if (clean.startsWith("http://", ignoreCase = true) || clean.startsWith("https://", ignoreCase = true)) {
            clean
        } else {
            "https://$clean"
        }
    }
}
