package com.blokirovka.engine.vpn

import com.blokirovka.core.model.AppConfig
import com.blokirovka.core.model.DefaultRules
import com.blokirovka.core.model.DpiPresets
import com.blokirovka.core.model.ServerEntry
import com.blokirovka.core.model.VpnMode
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/**
 * Генератор JSON-конфига для sing-box 1.14+ (Android :vpn процесс).
 */
object SingBoxConfigBuilder {
    private val json = Json { prettyPrint = true }
    private val mediaDomains = listOf(
        "youtube.com", "youtube-nocookie.com", "youtu.be", "yt.be", "googlevideo.com",
        "youtubei.googleapis.com", "youtube.googleapis.com", "ytimg.com", "ggpht.com",
        "android.googleapis.com", "android.apis.google.com",
        "discord.com", "discordapp.com", "discordapp.net", "discord.gg", "discord.media",
        "discordcdn.com", "discord.co", "discord.app", "dis.gd", "chess.com", "chesscomfiles.com",
    )

    fun build(
        cfg: AppConfig,
        server: ServerEntry?,
        socksPort: Int,
        dpiPort: Int? = null,
        systemDnsIp: String = "77.88.8.8",
        logPath: String? = null,
        routeTelegramViaVpn: Boolean = false,
        forceEnableProxy: Boolean = false,
        dpiPresetId: String = cfg.dpiPresetId,
        fallbackPort: Int? = null,
        reservePort: Int? = null,
        directFirstPort: Int? = null,
        mobileVpnServices: Set<String> = emptySet(),
        aiSmartDnsIp: String? = null,
        wifiAudioServer: ServerEntry? = null,
        serviceServers: Map<ServiceRoute, ServerEntry> = emptyMap(),
    ): String {
        val useProxyOutbound = (cfg.vpnEnabled || forceEnableProxy) && server != null
        val outboundObj = if (useProxyOutbound && server != null) {
            runCatching {
                val parsed = json.parseToJsonElement(server.outboundJson).jsonObject
                JsonObject(parsed + ("tag" to JsonPrimitive("proxy")))
            }.getOrNull()
        } else {
            null
        }
        val hasProxy = outboundObj != null
        val hasDpi = dpiPort != null && dpiPort > 0
        val handleQuic = hasDpi && DpiPresets.handlesQuic(DpiPresets.resolveArgs(dpiPresetId, cfg.dpiCustomArgs))
        val isWgEndpoint = outboundObj?.get("type")?.jsonPrimitive?.content == "wireguard"
        val fullVpnActive = hasProxy && cfg.vpnEnabled && cfg.vpnMode == VpnMode.FULL
        val splitVpnActive = hasProxy && cfg.vpnEnabled && cfg.vpnMode == VpnMode.SPLIT

        val splitDomains = cleanDomains(cfg.splitDomains)
        // В раздельном «Авто» шахматные сайты сначала идут через Zapret.
        val chessDomains = listOf("chess.com", "chesscomfiles.com")
        val automaticDpiDomains = if (hasDpi && cfg.autoMode && cfg.vpnMode == VpnMode.SPLIT) {
            chessDomains.filter { it in splitDomains } + DefaultRules.soundCloudDomains
        } else emptyList()
        val dpiDomains = cleanDomains(cfg.dpiDomains + automaticDpiDomains)
        val directDomains = cleanDomains(cfg.directDomains)
        fun matches(domain: String, suffix: String) = domain == suffix || domain.endsWith(".$suffix")
        val smartDnsIp = aiSmartDnsIp?.trim()?.takeIf { it.isNotEmpty() }
        val useAiSmartDns = cfg.aiSmartDnsEnabled && smartDnsIp != null && !fullVpnActive
        val aiSmartDnsHosts = if (useAiSmartDns) {
            cleanDomains(DefaultRules.aiSmartDnsHosts)
                .filterNot { host -> directDomains.any { matches(host, it) } }
        } else emptyList()
        val regionalAiDomains = if (splitVpnActive && cfg.autoMode) {
            (DefaultRules.regionalAiDomains + DefaultRules.geminiAndroidDomains)
                .filterNot { domain -> directDomains.any { matches(domain, it) } }
        } else emptyList()
        val wifiAudio = wifiAudioServer?.takeIf { splitVpnActive && cfg.autoMode }
        val wifiDomains = if (wifiAudio == null) emptyList() else DefaultRules.soundCloudDomains.filter { domain ->
            directDomains.none { matches(domain, it) }
        }
        val serviceDomains = if (splitVpnActive && cfg.autoMode) serviceServers.mapValues { (service, _) ->
            val domains = if (service == ServiceRoute.TELEGRAM) DefaultRules.telegramDomains else service.domains
            domains.filter { domain -> directDomains.none { matches(domain, it) } }
        }.filterValues { it.isNotEmpty() } else emptyMap()
        val mobileVpnDomains = if (splitVpnActive && cfg.autoMode) (mediaDomains + DefaultRules.soundCloudDomains).filter { domain ->
            directDomains.none { matches(domain, it) } && (
                ("YouTube" in mobileVpnServices && domain in mediaDomains.takeWhile { it != "discord.com" }) ||
                ("Discord" in mobileVpnServices && (domain.startsWith("discord") || domain == "dis.gd")) ||
                ("SoundCloud" in mobileVpnServices && domain in DefaultRules.soundCloudDomains)
            )
        } else emptyList()
        val reserveEnabled = hasProxy && cfg.autoMode && cfg.vpnEnabled && reservePort != null
        val protectedDomains = (mediaDomains + DefaultRules.soundCloudDomains).filter { host ->
            (dpiDomains.any { matches(host, it) } ||
                (host == "android.apis.google.com" && "googleapis.com" in dpiDomains)) &&
                directDomains.none { matches(host, it) }
        }
        val adaptiveDomains = if (hasDpi && fallbackPort != null) protectedDomains else emptyList()
        val telegramDomains = cleanDomains(DefaultRules.telegramDomains)
        val vpnEffectiveDomains = if (hasDpi) {
            splitDomains.filterNot { host -> dpiDomains.any { matches(host, it) } }
        } else {
            (splitDomains + dpiDomains).distinct()
        }

        val directFirstDomains = if (reserveEnabled && splitVpnActive && directFirstPort != null) {
            vpnEffectiveDomains.filterNot { domain ->
                dpiDomains.any { matches(domain, it) } || regionalAiDomains.any { matches(domain, it) }
            }
        } else emptyList()
        val generalTlsFallback = reserveEnabled && hasDpi && fallbackPort != null && !fullVpnActive
        val reserveDomains = if (reserveEnabled) (adaptiveDomains + directFirstDomains).distinct() else emptyList()
        val hasReserveInbound = generalTlsFallback || reserveDomains.isNotEmpty()

        val root = buildJsonObject {
            put("log", buildJsonObject {
                put("level", JsonPrimitive("warn"))
                put("timestamp", JsonPrimitive(true))
                if (logPath != null) put("output", JsonPrimitive(logPath))
            })

            put("inbounds", buildJsonArray {
                add(buildJsonObject {
                    put("type", JsonPrimitive("mixed"))
                    put("tag", JsonPrimitive("in-mixed"))
                    put("listen", JsonPrimitive("127.0.0.1"))
                    put("listen_port", JsonPrimitive(socksPort))
                })
                if (hasReserveInbound) add(buildJsonObject {
                    put("type", JsonPrimitive("socks"))
                    put("tag", JsonPrimitive("reserve-in"))
                    put("listen", JsonPrimitive("127.0.0.1"))
                    put("listen_port", JsonPrimitive(reservePort!!))
                })
            })

            if (isWgEndpoint) {
                put("endpoints", buildJsonArray { add(outboundObj) })
            }

            put("outbounds", buildJsonArray {
                serviceDomains.keys.forEach { service ->
                    val outbound = json.parseToJsonElement(serviceServers.getValue(service).outboundJson).jsonObject
                    add(JsonObject(outbound + ("tag" to JsonPrimitive("service-${service.name.lowercase()}"))))
                }
                if (wifiAudio != null && wifiDomains.isNotEmpty()) {
                    val audio = json.parseToJsonElement(wifiAudio.outboundJson).jsonObject
                    add(JsonObject(audio + ("tag" to JsonPrimitive("wifi-audio"))))
                }
                if (generalTlsFallback || adaptiveDomains.isNotEmpty()) add(buildJsonObject {
                    put("type", JsonPrimitive("socks"))
                    put("tag", JsonPrimitive("dpi-first"))
                    put("server", JsonPrimitive("127.0.0.1"))
                    put("server_port", JsonPrimitive(fallbackPort!!))
                    put("version", JsonPrimitive("5"))
                })
                if (directFirstDomains.isNotEmpty()) add(buildJsonObject {
                    put("type", JsonPrimitive("socks"))
                    put("tag", JsonPrimitive("direct-first"))
                    put("server", JsonPrimitive("127.0.0.1"))
                    put("server_port", JsonPrimitive(directFirstPort!!))
                    put("version", JsonPrimitive("5"))
                })
                if (!isWgEndpoint && outboundObj != null) {
                    add(outboundObj)
                }
                if (hasDpi) {
                    add(buildJsonObject {
                        put("type", JsonPrimitive("socks"))
                        put("tag", JsonPrimitive("byedpi"))
                        put("server", JsonPrimitive("127.0.0.1"))
                        put("server_port", JsonPrimitive(dpiPort))
                        put("version", JsonPrimitive("5"))
                        put("domain_resolver", JsonPrimitive("local"))
                    })
                }
                add(buildJsonObject {
                    put("type", JsonPrimitive("direct"))
                    put("tag", JsonPrimitive("direct"))
                })
            })

            put("dns", buildJsonObject {
                put("servers", buildJsonArray {
                    add(buildJsonObject {
                        // На нерутированном Android type=local читает /etc/resolv.conf и падает с [::1]:53 refused,
                        // поэтому используем реальный IPv4 DNS провайдера / Wi-Fi сети по UDP.
                        // Не используем прямой DoH 1.1.1.1:443 — многие операторы РФ блокируют TCP 1.1.1.1:443.
                        put("type", JsonPrimitive("udp"))
                        put("tag", JsonPrimitive("local"))
                        put("server", JsonPrimitive(systemDnsIp))
                        put("server_port", JsonPrimitive(53))
                    })
                    if (hasProxy) {
                        add(buildJsonObject {
                            put("type", JsonPrimitive("tcp"))
                            put("tag", JsonPrimitive("remote"))
                            put("server", JsonPrimitive("8.8.8.8"))
                            put("server_port", JsonPrimitive(53))
                            put("detour", JsonPrimitive("proxy"))
                        })
                    }
                    serviceDomains.keys.forEach { service ->
                        val tag = "service-${service.name.lowercase()}"
                        add(buildJsonObject {
                            put("type", JsonPrimitive("tcp"))
                            put("tag", JsonPrimitive("$tag-dns"))
                            put("server", JsonPrimitive("8.8.8.8"))
                            put("server_port", JsonPrimitive(53))
                            put("detour", JsonPrimitive(tag))
                        })
                    }
                    if (wifiDomains.isNotEmpty()) add(buildJsonObject {
                        put("type", JsonPrimitive("tcp"))
                        put("tag", JsonPrimitive("wifi-audio-dns"))
                        put("server", JsonPrimitive("8.8.8.8"))
                        put("server_port", JsonPrimitive(53))
                        put("detour", JsonPrimitive("wifi-audio"))
                    })
                    if (aiSmartDnsHosts.isNotEmpty() && smartDnsIp != null) {
                        // Эмуляция /system/etc/hosts без root для AI-сервисов через рабочий SNI-прокси.
                        add(buildJsonObject {
                            put("type", JsonPrimitive("hosts"))
                            put("tag", JsonPrimitive("ai-hosts"))
                            put("predefined", buildJsonObject {
                                aiSmartDnsHosts.forEach { host ->
                                    put(host, buildJsonArray { add(JsonPrimitive(smartDnsIp)) })
                                }
                            })
                        })
                    }
                })
                put("rules", buildJsonArray {
                    if ((hasProxy || hasDpi) && directDomains.isNotEmpty()) {
                        add(buildJsonObject {
                            put("domain_suffix", buildJsonArray {
                                directDomains.forEach { add(JsonPrimitive(it)) }
                            })
                            put("server", JsonPrimitive("local"))
                        })
                    }
                    if (aiSmartDnsHosts.isNotEmpty()) {
                        add(buildJsonObject {
                            put("domain", buildJsonArray { aiSmartDnsHosts.forEach { add(JsonPrimitive(it)) } })
                            put("server", JsonPrimitive("ai-hosts"))
                        })
                    }
                    serviceDomains.forEach { (service, domains) ->
                        add(buildJsonObject {
                            put("domain_suffix", buildJsonArray { domains.forEach { add(JsonPrimitive(it)) } })
                            put("server", JsonPrimitive("service-${service.name.lowercase()}-dns"))
                        })
                    }
                    if (wifiDomains.isNotEmpty()) add(buildJsonObject {
                        put("domain_suffix", buildJsonArray { wifiDomains.forEach { add(JsonPrimitive(it)) } })
                        put("server", JsonPrimitive("wifi-audio-dns"))
                    })
                    if (mobileVpnDomains.isNotEmpty()) add(buildJsonObject {
                        put("domain_suffix", buildJsonArray { mobileVpnDomains.forEach { add(JsonPrimitive(it)) } })
                        put("server", JsonPrimitive("remote"))
                    })
                    if (regionalAiDomains.isNotEmpty()) add(buildJsonObject {
                        put("domain_suffix", buildJsonArray { regionalAiDomains.forEach { add(JsonPrimitive(it)) } })
                        put("server", JsonPrimitive("remote"))
                    })
                    if (hasProxy && routeTelegramViaVpn && telegramDomains.isNotEmpty()) {
                        add(buildJsonObject {
                            put("domain_suffix", buildJsonArray {
                                telegramDomains.forEach { add(JsonPrimitive(it)) }
                            })
                            put("server", JsonPrimitive("remote"))
                        })
                    }
                    if (hasDpi && dpiDomains.isNotEmpty()) {
                        // DPI-домены резолвим через локальный DNS провайдера (даже при активном VPN),
                        // чтобы ByeDPI открывал ближайшие GGC-узлы вместо зарубежных IP из DNS-кэша VPN.
                        add(buildJsonObject {
                            put("domain_suffix", buildJsonArray {
                                dpiDomains.forEach { add(JsonPrimitive(it)) }
                            })
                            put("server", JsonPrimitive("local"))
                        })
                    }
                    if (splitVpnActive && vpnEffectiveDomains.isNotEmpty()) {
                        add(buildJsonObject {
                            put("domain_suffix", buildJsonArray {
                                vpnEffectiveDomains.forEach { add(JsonPrimitive(it)) }
                            })
                            put("server", JsonPrimitive("remote"))
                        })
                    }
                })
                put(
                    "final",
                    JsonPrimitive(if (fullVpnActive) "remote" else "local"),
                )
                put("strategy", JsonPrimitive("ipv4_only"))
            })

            put("route", buildJsonObject {
                // На Android SELinux запрещает NETLINK_ROUTE для обычных приложений.
                put("auto_detect_interface", JsonPrimitive(false))
                put("default_domain_resolver", JsonPrimitive("local"))
                put("rules", buildJsonArray {
                    if (hasReserveInbound) {
                        // Резервный вход не должен попасть обратно в цепочку ByeDPI.
                        add(buildJsonObject {
                            put("inbound", JsonPrimitive("reserve-in"))
                            put("ip_is_private", JsonPrimitive(true))
                            put("action", JsonPrimitive("reject"))
                        })
                        add(buildJsonObject {
                            put("inbound", JsonPrimitive("reserve-in"))
                            put("action", JsonPrimitive("sniff"))
                        })
                        add(buildJsonObject {
                            put("inbound", JsonPrimitive("reserve-in"))
                            put("network", JsonPrimitive("tcp"))
                            put("port", JsonPrimitive(443))
                            put("protocol", JsonPrimitive("tls"))
                            if (!generalTlsFallback) {
                                put("domain_suffix", buildJsonArray { reserveDomains.forEach { add(JsonPrimitive(it)) } })
                            }
                            // Этот узел уже прошёл проверку загрузки аудио в текущей Wi-Fi сети.
                            val reserveOutbound = if (wifiDomains.isNotEmpty()) "wifi-audio" else "proxy"
                            put("outbound", JsonPrimitive(reserveOutbound))
                        })
                        add(buildJsonObject {
                            put("inbound", JsonPrimitive("reserve-in"))
                            put("action", JsonPrimitive("reject"))
                        })
                    }
                    add(buildJsonObject {
                        put("port", JsonPrimitive(53))
                        put("action", JsonPrimitive("sniff"))
                    })
                    add(buildJsonObject {
                        put("protocol", JsonPrimitive("dns"))
                        put("action", JsonPrimitive("hijack-dns"))
                    })
                    // Мгновенно отклоняем DoT (port 853), чтобы Android сразу переходил на port 53 без 5с таймаута.
                    add(buildJsonObject {
                        put("port", JsonPrimitive(853))
                        put("action", JsonPrimitive("reject"))
                    })
                    add(buildJsonObject {
                        put("ip_is_private", JsonPrimitive(true))
                        put("outbound", JsonPrimitive("direct"))
                    })
                    add(buildJsonObject { put("action", JsonPrimitive("sniff")) })

                    if ((hasProxy || hasDpi) && directDomains.isNotEmpty()) {
                        add(buildJsonObject {
                            put("domain_suffix", buildJsonArray {
                                directDomains.forEach { add(JsonPrimitive(it)) }
                            })
                            put("outbound", JsonPrimitive("direct"))
                        })
                    }
                    if (aiSmartDnsHosts.isNotEmpty() && smartDnsIp != null) {
                        // SNI-прокси работают только по TCP 443 и требуют нетронутый ClientHello:
                        // отклоняем QUIC и пускаем AI-домены и IP прокси напрямую мимо ByeDPI и VPN.
                        add(buildJsonObject {
                            put("network", JsonPrimitive("udp"))
                            put("port", JsonPrimitive(443))
                            put("domain", buildJsonArray { aiSmartDnsHosts.forEach { add(JsonPrimitive(it)) } })
                            put("action", JsonPrimitive("reject"))
                        })
                        add(buildJsonObject {
                            put("domain", buildJsonArray { aiSmartDnsHosts.forEach { add(JsonPrimitive(it)) } })
                            put("outbound", JsonPrimitive("direct"))
                        })
                        add(buildJsonObject {
                            put("ip_cidr", buildJsonArray { add(JsonPrimitive("$smartDnsIp/32")) })
                            put("outbound", JsonPrimitive("direct"))
                        })
                    }
                    // Клиент Instagram переходит на TCP, если медиатранспорт QUIC недоступен.
                    if (splitVpnActive && cfg.autoMode) add(buildJsonObject {
                        put("network", JsonPrimitive("udp"))
                        put("port", JsonPrimitive(443))
                        put("domain_suffix", buildJsonArray {
                            ServiceRoute.INSTAGRAM.domains.forEach { add(JsonPrimitive(it)) }
                        })
                        put("action", JsonPrimitive("reject"))
                    })
                    serviceDomains.forEach { (service, domains) ->
                        val tag = "service-${service.name.lowercase()}"
                        if (service == ServiceRoute.TELEGRAM) add(buildJsonObject {
                            put("ip_cidr", buildJsonArray { DefaultRules.telegramIpCidrs.forEach { add(JsonPrimitive(it)) } })
                            put("outbound", JsonPrimitive(tag))
                        })
                        add(buildJsonObject {
                            put("domain_suffix", buildJsonArray { domains.forEach { add(JsonPrimitive(it)) } })
                            put("outbound", JsonPrimitive(tag))
                        })
                    }
                    if (hasProxy && routeTelegramViaVpn) {
                        add(buildJsonObject {
                            put("ip_cidr", buildJsonArray {
                                DefaultRules.telegramIpCidrs.forEach { add(JsonPrimitive(it)) }
                            })
                            put("outbound", JsonPrimitive("proxy"))
                        })
                        if (telegramDomains.isNotEmpty()) {
                            add(buildJsonObject {
                                put("domain_suffix", buildJsonArray {
                                    telegramDomains.forEach { add(JsonPrimitive(it)) }
                                })
                                put("outbound", JsonPrimitive("proxy"))
                            })
                        }
                    }
                    if (wifiDomains.isNotEmpty()) add(buildJsonObject {
                        put("domain_suffix", buildJsonArray { wifiDomains.forEach { add(JsonPrimitive(it)) } })
                        put("outbound", JsonPrimitive("wifi-audio"))
                    })
                    if (mobileVpnDomains.isNotEmpty()) add(buildJsonObject {
                        put("domain_suffix", buildJsonArray { mobileVpnDomains.forEach { add(JsonPrimitive(it)) } })
                        put("outbound", JsonPrimitive("proxy"))
                    })
                    // Доступный TLS не означает доступный сервис. В Auto эти
                    // домены сразу идут через VPN, до маршрутов direct-first и ByeDPI.
                    if (regionalAiDomains.isNotEmpty()) add(buildJsonObject {
                        put("domain_suffix", buildJsonArray { regionalAiDomains.forEach { add(JsonPrimitive(it)) } })
                        put("outbound", JsonPrimitive("proxy"))
                    })
                    if (adaptiveDomains.isNotEmpty()) {
                        add(buildJsonObject {
                            put("network", JsonPrimitive("tcp"))
                            put("port", JsonPrimitive(443))
                            put("protocol", JsonPrimitive("tls"))
                            put("domain_suffix", buildJsonArray { adaptiveDomains.forEach { add(JsonPrimitive(it)) } })
                            put("outbound", JsonPrimitive("dpi-first"))
                        })
                    }
                    if (directFirstDomains.isNotEmpty()) {
                        add(buildJsonObject {
                            put("network", JsonPrimitive("tcp"))
                            put("port", JsonPrimitive(443))
                            put("protocol", JsonPrimitive("tls"))
                            put("domain_suffix", buildJsonArray { directFirstDomains.forEach { add(JsonPrimitive(it)) } })
                            put("outbound", JsonPrimitive("direct-first"))
                        })
                    }
                    if (splitVpnActive && vpnEffectiveDomains.isNotEmpty()) {
                        add(buildJsonObject {
                            put("domain_suffix", buildJsonArray {
                                vpnEffectiveDomains.forEach { add(JsonPrimitive(it)) }
                            })
                            put("outbound", JsonPrimitive("proxy"))
                        })
                    }
                    if (generalTlsFallback) add(buildJsonObject {
                        put("network", JsonPrimitive("tcp"))
                        put("port", JsonPrimitive(443))
                        put("protocol", JsonPrimitive("tls"))
                        put("outbound", JsonPrimitive("dpi-first"))
                    })
                    if (hasDpi) {
                        // Профилям с -a нужен UDP. Для остальных оставляем переход на TCP.
                        if (dpiDomains.isNotEmpty()) {
                            add(buildJsonObject {
                                put("network", JsonPrimitive("udp"))
                                put("port", JsonPrimitive(443))
                                put("domain_suffix", buildJsonArray {
                                    dpiDomains.forEach { add(JsonPrimitive(it)) }
                                })
                                if (handleQuic) put("outbound", JsonPrimitive("byedpi"))
                                else put("action", JsonPrimitive("reject"))
                            })
                            // hev-socks5-tunnel уже передаёт IPv4-адрес, выбранный Happy Eyeballs приложения;
                            // не используем action: resolve, чтобы не перезаписывать рабочий IP на первый адрес из DNS-кэша.
                            // Ограничиваем только TCP, чтобы голосовой UDP-трафик Discord не шёл в SOCKS5.
                            add(buildJsonObject {
                                put("network", JsonPrimitive("tcp"))
                                put("domain_suffix", buildJsonArray {
                                    dpiDomains.forEach { add(JsonPrimitive(it)) }
                                })
                                put("outbound", JsonPrimitive("byedpi"))
                            })
                        }
                        if (!fullVpnActive) {
                            // Весь остальной не-RU/не-VPN TCP 80/443 трафик (вкл. прямые IP Google CDN 142.251.*/172.217.*)
                            // пускаем через ByeDPI без перезаписи IP назначения.
                            add(buildJsonObject {
                                put("network", JsonPrimitive("tcp"))
                                put("port", buildJsonArray {
                                    add(JsonPrimitive(80))
                                    add(JsonPrimitive(443))
                                })
                                put("outbound", JsonPrimitive("byedpi"))
                            })
                        }
                    }
                })
                put(
                    "final",
                    JsonPrimitive(if (fullVpnActive) "proxy" else "direct"),
                )
            })
        }

        return json.encodeToString(JsonObject.serializer(), root)
    }

    private fun cleanDomains(list: List<String>): List<String> =
        list.map { it.trim().lowercase().trimStart('.') }
            .filter { it.isNotEmpty() }
            .distinct()
}
