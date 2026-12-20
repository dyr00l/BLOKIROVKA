package com.blokirovka.engine.vpn

import com.blokirovka.core.model.AppConfig
import com.blokirovka.core.model.Protocol
import com.blokirovka.core.model.ServerEntry
import com.blokirovka.core.model.VpnMode
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SingBoxConfigBuilderTest {
    private val json = Json

    private fun sampleServer(): ServerEntry = ServerEntry(
        id = "srv1",
        name = "TestNode",
        protocol = Protocol.VLESS,
        host = "203.0.113.10",
        port = 443,
        outboundJson = """{"type":"vless","tag":"proxy","server":"203.0.113.10","server_port":443,"uuid":"11111111-2222-3333-4444-555555555555"}""",
    )

    @Test
    fun buildsSplitConfigWithoutDeprecatedSingBox14Fields() {
        val raw = SingBoxConfigBuilder.build(
            cfg = AppConfig(vpnMode = VpnMode.SPLIT),
            server = sampleServer(),
            socksPort = 10808,
            dpiPort = null,
            systemDnsIp = "10.0.2.3",
        )
        assertFalse(raw.contains("independent_cache"))
        assertFalse(raw.contains("\"type\": \"dns\""))

        val root = json.parseToJsonElement(raw).jsonObject
        val dnsServers = root["dns"]!!.jsonObject["servers"]!!.jsonArray
        val localDns = dnsServers.first { it.jsonObject["tag"]?.jsonPrimitive?.content == "local" }.jsonObject
        assertEquals("udp", localDns["type"]?.jsonPrimitive?.content)
        assertEquals("10.0.2.3", localDns["server"]?.jsonPrimitive?.content)

        val route = root["route"]!!.jsonObject
        assertEquals("direct", route["final"]?.jsonPrimitive?.content)
        assertEquals("local", route["default_domain_resolver"]?.jsonPrimitive?.content)
        assertFalse(route["auto_detect_interface"]?.jsonPrimitive?.content.toBoolean())
        val inbounds = root["inbounds"]!!.jsonArray
        assertEquals(10808, inbounds[0].jsonObject["listen_port"]?.jsonPrimitive?.content?.toInt())
        val rules = route["rules"]!!.jsonArray
        assertTrue(rules.any { it.jsonObject["action"]?.jsonPrimitive?.content == "sniff" })
        assertTrue(rules.any { it.jsonObject["action"]?.jsonPrimitive?.content == "hijack-dns" })
        assertTrue(rules.any {
            val o = it.jsonObject
            o["port"]?.jsonPrimitive?.content?.toInt() == 853 &&
                o["action"]?.jsonPrimitive?.content == "reject"
        })
    }

    @Test
    fun buildsCombinedVpnAndByeDpiConfig() {
        val raw = SingBoxConfigBuilder.build(
            cfg = AppConfig(vpnMode = VpnMode.SPLIT, vpnEnabled = true, dpiEnabled = true),
            server = sampleServer(),
            socksPort = 10808,
            dpiPort = 10880,
            systemDnsIp = "77.88.8.8",
        )
        val root = json.parseToJsonElement(raw).jsonObject
        val outbounds = root["outbounds"]!!.jsonArray
        assertTrue(outbounds.any {
            val o = it.jsonObject
            o["tag"]?.jsonPrimitive?.content == "byedpi" &&
                o["server_port"]?.jsonPrimitive?.content?.toInt() == 10880 &&
                o["domain_resolver"]?.jsonPrimitive?.content == "local"
        })
        assertTrue(outbounds.any { it.jsonObject["tag"]?.jsonPrimitive?.content == "proxy" })

        val dnsServers = root["dns"]!!.jsonObject["servers"]!!.jsonArray
        assertFalse(dnsServers.any { it.jsonObject["tag"]?.jsonPrimitive?.content == "doh" })
        val remoteDns = dnsServers.firstOrNull { it.jsonObject["tag"]?.jsonPrimitive?.content == "remote" }?.jsonObject
        assertEquals("tcp", remoteDns?.get("type")?.jsonPrimitive?.content)
        assertEquals(53, remoteDns?.get("server_port")?.jsonPrimitive?.content?.toInt())
        assertFalse(raw.contains("https://"))

        val rules = root["route"]!!.jsonObject["rules"]!!.jsonArray
        assertTrue(rules.any {
            val o = it.jsonObject
            o["network"]?.jsonPrimitive?.content == "udp" &&
                o["port"]?.jsonPrimitive?.content?.toInt() == 443 &&
                o["outbound"]?.jsonPrimitive?.content == "byedpi" &&
                o["domain_suffix"]!!.jsonArray.any { d -> d.jsonPrimitive.content == "googlevideo.com" }
        })
        assertFalse(rules.any {
            it.jsonObject["action"]?.jsonPrimitive?.content == "resolve"
        })
        assertTrue(rules.any {
            val o = it.jsonObject
            o["network"]?.jsonPrimitive?.content == "tcp" &&
                o["outbound"]?.jsonPrimitive?.content == "byedpi"
        })
        assertTrue(rules.any {
            val o = it.jsonObject
            o["network"]?.jsonPrimitive?.content == "tcp" &&
                o["outbound"]?.jsonPrimitive?.content == "byedpi" &&
                o["port"]?.jsonArray?.map { p -> p.jsonPrimitive.content.toInt() } == listOf(80, 443)
        })
        assertTrue(rules.any { it.jsonObject["outbound"]?.jsonPrimitive?.content == "proxy" })
    }

    @Test
    fun splitAutoTriesDirectTlsBeforeVpn() {
        val cfg = AppConfig(splitDomains = listOf("example.org", "youtube.com"))
        val raw = SingBoxConfigBuilder.build(
            cfg = cfg, server = sampleServer(), socksPort = 10810, dpiPort = 10881,
            fallbackPort = 10882, reservePort = 10883, directFirstPort = 10884,
        )
        val root = json.parseToJsonElement(raw).jsonObject
        val rules = root["route"]!!.jsonObject["rules"]!!.jsonArray.map { it.jsonObject }
        val direct = rules.single { it["outbound"]?.jsonPrimitive?.content == "direct-first" }
        assertEquals("tls", direct["protocol"]?.jsonPrimitive?.content)
        assertEquals("443", direct["port"]?.jsonPrimitive?.content)
        assertEquals(listOf("example.org"), direct["domain_suffix"]!!.jsonArray.map { it.jsonPrimitive.content })
        val proxy = rules.last { it["outbound"]?.jsonPrimitive?.content == "proxy" }
        assertTrue(rules.indexOf(direct) < rules.indexOf(proxy))
    }

    @Test
    fun autoRoutesRegionalAiThroughVpnBeforeDirectTlsAndByeDpi() {
        val cfg = AppConfig(
            splitDomains = listOf("chatgpt.com", "example.org"),
            dpiDomains = listOf("googleapis.com", "youtube.com"),
            directDomains = listOf("grok.com"),
        )
        fun build(config: AppConfig) = json.parseToJsonElement(SingBoxConfigBuilder.build(
            cfg = config, server = sampleServer(), socksPort = 10810, dpiPort = 10881,
            fallbackPort = 10882, reservePort = 10883, directFirstPort = 10884,
        )).jsonObject
        fun domains(rule: kotlinx.serialization.json.JsonObject) =
            rule["domain_suffix"]?.jsonArray?.map { it.jsonPrimitive.content }.orEmpty()
        val root = build(cfg)
        val route = root["route"]!!.jsonObject["rules"]!!.jsonArray.map { it.jsonObject }
        val regional = route.first { "gemini.google.com" in domains(it) }
        assertEquals("proxy", regional["outbound"]?.jsonPrimitive?.content)
        assertTrue(listOf("chatgpt.com", "generativelanguage.googleapis.com", "assistant-s3-pa.googleapis.com",
            "webchannel-alkalimakersuite-pa.clients6.google.com", "x.ai",
            "robinfrontend-pa.googleapis.com", "assistantfrontend-pa.googleapis.com",
            "speechs3proto2-pa.googleapis.com", "scone-pa.googleapis.com")
            .all { it in domains(regional) })
        assertFalse("grok.com" in domains(regional))
        val directFirst = route.single { it["outbound"]?.jsonPrimitive?.content == "direct-first" }
        assertEquals(listOf("example.org"), domains(directFirst))
        assertTrue(route.indexOf(regional) < route.indexOf(directFirst))
        val dns = root["dns"]!!.jsonObject["rules"]!!.jsonArray.map { it.jsonObject }
        val apiDns = dns.first { "generativelanguage.googleapis.com" in domains(it) || "googleapis.com" in domains(it) }
        assertEquals("remote", apiDns["server"]?.jsonPrimitive?.content)
        val robinDns = dns.first { "robinfrontend-pa.googleapis.com" in domains(it) }
        assertEquals("remote", robinDns["server"]?.jsonPrimitive?.content)
        val dpiDns = dns.firstOrNull { "googleapis.com" in domains(it) }
        if (dpiDns != null) {
            assertTrue(dns.indexOf(robinDns) < dns.indexOf(dpiDns))
        }
        assertFalse(build(cfg.copy(vpnEnabled = false)).toString().contains("gemini.google.com"))
        assertFalse(build(cfg.copy(autoMode = false)).toString().contains("gemini.google.com"))
    }

    @Test
    fun wifiAudioFallbackRoutesOnlySoundCloudAndRespectsVpnSwitch() {
        fun build(enabled: Boolean) = json.parseToJsonElement(SingBoxConfigBuilder.build(
            cfg = AppConfig(vpnEnabled = enabled), server = sampleServer(), socksPort = 10810,
            dpiPort = 10881, fallbackPort = 10882, reservePort = 10883, wifiAudioServer = sampleServer(),
        )).jsonObject
        val root = build(true)
        val rules = root.getValue("route").jsonObject.getValue("rules").jsonArray.map { it.jsonObject }
        val audio = rules.first { "inbound" !in it && "sndcdn.com" in it.toString() }
        assertEquals("wifi-audio", audio.getValue("outbound").jsonPrimitive.content)
        assertFalse("youtube.com" in audio.toString())
        assertTrue("wifi-audio-dns" in root.getValue("dns").toString())
        assertFalse("wifi-audio" in build(false).toString())
    }

    @Test
    fun autoPrefersDpiForSoundCloudAudioCdn() {
        val cfg = AppConfig(splitDomains = listOf("soundcloud.com", "sndcdn.com", "soundcloud.cloud"))
        val root = json.parseToJsonElement(SingBoxConfigBuilder.build(
            cfg = cfg, server = sampleServer(), socksPort = 10810, dpiPort = 10881,
            fallbackPort = 10882, reservePort = 10883, directFirstPort = 10884,
        )).jsonObject
        val rules = root["route"]!!.jsonObject["rules"]!!.jsonArray.map { it.jsonObject }
        fun hasAudioCdn(rule: kotlinx.serialization.json.JsonObject) =
            rule["domain_suffix"]?.jsonArray?.any { it.jsonPrimitive.content == "sndcdn.com" } == true
        val routes = rules.filter { hasAudioCdn(it) && "inbound" !in it }
        assertEquals("dpi-first", routes.first()["outbound"]?.jsonPrimitive?.content)
        assertFalse(routes.any { it["outbound"]?.jsonPrimitive?.content in listOf("direct-first", "proxy") })
        assertTrue(rules.any { it["outbound"]?.jsonPrimitive?.content == "proxy" && it["inbound"]?.jsonPrimitive?.content == "reserve-in" })
    }

    @Test
    fun fallbackCoversUnlistedTlsOnlyInSplitAutoWithVpn() {
        val cfg = AppConfig(splitDomains = listOf("www.youtube.com", "gateway.discord.gg", "example.org"))
        fun build(config: AppConfig) = json.parseToJsonElement(SingBoxConfigBuilder.build(
            cfg = config, server = sampleServer(), socksPort = 10810, dpiPort = 10881,
            fallbackPort = 10882, reservePort = 10883,
        )).jsonObject
        val root = build(cfg)
        val rules = root["route"]!!.jsonObject["rules"]!!.jsonArray.map { it.jsonObject }
        val viaDpi = rules.single { it["outbound"]?.jsonPrimitive?.content == "dpi-first" && "domain_suffix" !in it }
        assertEquals("tls", viaDpi["protocol"]?.jsonPrimitive?.content)
        assertEquals("443", viaDpi["port"]?.jsonPrimitive?.content)
        val reserve = rules.first { it["inbound"]?.jsonPrimitive?.content == "reserve-in" && "outbound" in it }
        assertEquals("proxy", reserve["outbound"]?.jsonPrimitive?.content)
        assertEquals("tls", reserve["protocol"]?.jsonPrimitive?.content)
        assertFalse("domain_suffix" in reserve)
        assertTrue(rules.takeWhile { it != reserve }.any {
            it["inbound"]?.jsonPrimitive?.content == "reserve-in" &&
                it["ip_is_private"]?.jsonPrimitive?.content == "true" &&
                it["action"]?.jsonPrimitive?.content == "reject"
        })
        assertTrue(rules.indexOf(reserve) < rules.indexOf(viaDpi))
        val split = rules.single { rule ->
            rule["outbound"]?.jsonPrimitive?.content == "proxy" && "inbound" !in rule &&
                rule["domain_suffix"]?.jsonArray?.any { it.jsonPrimitive.content == "example.org" } == true
        }
        assertEquals(listOf("example.org"), split["domain_suffix"]!!.jsonArray.map { it.jsonPrimitive.content })
        for (manual in listOf(cfg.copy(autoMode = false), cfg.copy(vpnEnabled = false))) {
            val raw = build(manual).toString()
            assertFalse(raw.contains("reserve-in"))
            assertTrue(raw.contains("dpi-first"))
        }
    }

    @Test
    fun tcpOnlyPresetRejectsQuicForListedDomainsOnly() {
        val raw = SingBoxConfigBuilder.build(AppConfig(dpiPresetId = "tlsrec_end_start_s1"), null, 10810, 10881)
        val rules = json.parseToJsonElement(raw).jsonObject["route"]!!.jsonObject["rules"]!!.jsonArray
        val quic = rules.single { it.jsonObject["network"]?.jsonPrimitive?.content == "udp" }.jsonObject
        assertEquals("reject", quic["action"]?.jsonPrimitive?.content)
        assertTrue("domain_suffix" in quic)
    }

    @Test
    fun buildsDpiOnlyConfigWithoutVpnServer() {
        val raw = SingBoxConfigBuilder.build(
            cfg = AppConfig(vpnMode = VpnMode.SPLIT, vpnEnabled = false, dpiEnabled = true),
            server = null,
            socksPort = 10810,
            dpiPort = 10881,
        )
        val root = json.parseToJsonElement(raw).jsonObject
        val outbounds = root["outbounds"]!!.jsonArray
        assertFalse(outbounds.any { it.jsonObject["tag"]?.jsonPrimitive?.content == "proxy" })
        assertTrue(outbounds.any { it.jsonObject["tag"]?.jsonPrimitive?.content == "byedpi" })
        assertEquals("direct", root["route"]!!.jsonObject["final"]?.jsonPrimitive?.content)
        assertEquals("local", root["dns"]!!.jsonObject["final"]?.jsonPrimitive?.content)
    }

    @Test
    fun buildsFullTunnelConfigWithDirectAndByeDpiBypass() {
        val raw = SingBoxConfigBuilder.build(
            cfg = AppConfig(vpnMode = VpnMode.FULL, vpnEnabled = true, dpiEnabled = true),
            server = sampleServer(),
            socksPort = 10809,
            dpiPort = 10882,
        )
        val root = json.parseToJsonElement(raw).jsonObject
        val route = root["route"]!!.jsonObject
        assertEquals("proxy", route["final"]?.jsonPrimitive?.content)
        assertTrue(route["rules"]!!.jsonArray.any { it.jsonObject["outbound"]?.jsonPrimitive?.content == "byedpi" })
        val dns = root["dns"]!!.jsonObject
        assertEquals("remote", dns["final"]?.jsonPrimitive?.content)
    }

    @Test
    fun routesTelegramViaVpnOnMobileEvenWhenMainVpnOff() {
        val raw = SingBoxConfigBuilder.build(
            cfg = AppConfig(vpnMode = VpnMode.SPLIT, vpnEnabled = false, dpiEnabled = false),
            server = sampleServer(),
            socksPort = 10811,
            dpiPort = null,
            routeTelegramViaVpn = true,
            forceEnableProxy = true,
        )
        val root = json.parseToJsonElement(raw).jsonObject
        val outbounds = root["outbounds"]!!.jsonArray
        assertTrue(outbounds.any { it.jsonObject["tag"]?.jsonPrimitive?.content == "proxy" })

        val route = root["route"]!!.jsonObject
        assertEquals("direct", route["final"]?.jsonPrimitive?.content)
        val rules = route["rules"]!!.jsonArray
        val proxyRules = rules.filter { it.jsonObject["outbound"]?.jsonPrimitive?.content == "proxy" }
        assertTrue(proxyRules.any { it.jsonObject.containsKey("ip_cidr") })
        assertTrue(proxyRules.any {
            it.jsonObject["domain_suffix"]?.jsonArray?.any { d -> d.jsonPrimitive.content == "telegram.org" } == true
        })
        assertFalse(proxyRules.any {
            it.jsonObject["domain_suffix"]?.jsonArray?.any { d -> d.jsonPrimitive.content == "chatgpt.com" } == true
        })
    }

    @Test
    fun aiSmartDnsInjectsHostsAndDirectRoutesBeforeByeDpiAndVpn() {
        val proxyIp = "109.120.187.249"
        val cfg = AppConfig(
            vpnMode = VpnMode.SPLIT,
            vpnEnabled = true,
            dpiEnabled = true,
            aiSmartDnsEnabled = true,
            directDomains = listOf("grok.com"),
        )
        val raw = SingBoxConfigBuilder.build(
            cfg = cfg,
            server = sampleServer(),
            socksPort = 10812,
            dpiPort = 10885,
            fallbackPort = 10886,
            reservePort = 10887,
            directFirstPort = 10888,
            aiSmartDnsIp = proxyIp,
        )
        val root = json.parseToJsonElement(raw).jsonObject

        // 1. Проверяем DNS-сервер type=hosts с predefined для gemini.google.com и robinfrontend-pa.googleapis.com
        val dns = root["dns"]!!.jsonObject
        val dnsServers = dns["servers"]!!.jsonArray.map { it.jsonObject }
        val aiHostsServer = dnsServers.single { it["tag"]?.jsonPrimitive?.content == "ai-hosts" }
        assertEquals("hosts", aiHostsServer["type"]?.jsonPrimitive?.content)
        val predefined = aiHostsServer["predefined"]!!.jsonObject
        assertEquals(listOf(proxyIp), predefined["gemini.google.com"]!!.jsonArray.map { it.jsonPrimitive.content })
        assertEquals(
            listOf(proxyIp),
            predefined["robinfrontend-pa.googleapis.com"]!!.jsonArray.map { it.jsonPrimitive.content },
        )
        assertFalse(predefined.containsKey("grok.com"))

        // 2. DNS-правило ai-hosts должно идти раньше regionalAiDomains (remote) и dpiDomains (local)
        val dnsRules = dns["rules"]!!.jsonArray.map { it.jsonObject }
        val aiDnsRuleIdx = dnsRules.indexOfFirst { it["server"]?.jsonPrimitive?.content == "ai-hosts" }
        val remoteDnsRuleIdx = dnsRules.indexOfFirst { it["server"]?.jsonPrimitive?.content == "remote" }
        val dpiDnsRuleIdx = dnsRules.indexOfFirst {
            it["domain_suffix"]?.jsonArray?.any { d -> d.jsonPrimitive.content == "googleapis.com" } == true
        }
        assertTrue(aiDnsRuleIdx >= 0)
        assertTrue(remoteDnsRuleIdx > aiDnsRuleIdx)
        assertTrue(dpiDnsRuleIdx > aiDnsRuleIdx)

        // 3. Маршрутизация: UDP 443 reject, domain -> direct, ip_cidr /32 -> direct до proxy/dpi-first/byedpi
        val routeRules = root["route"]!!.jsonObject["rules"]!!.jsonArray.map { it.jsonObject }
        val quicRejectIdx = routeRules.indexOfFirst {
            it["network"]?.jsonPrimitive?.content == "udp" &&
                it["port"]?.jsonPrimitive?.content?.toInt() == 443 &&
                it["action"]?.jsonPrimitive?.content == "reject" &&
                it["domain"]?.jsonArray?.any { d -> d.jsonPrimitive.content == "gemini.google.com" } == true
        }
        val aiDirectIdx = routeRules.indexOfFirst {
            it["outbound"]?.jsonPrimitive?.content == "direct" &&
                it["domain"]?.jsonArray?.any { d -> d.jsonPrimitive.content == "robinfrontend-pa.googleapis.com" } == true
        }
        val proxyIpDirectIdx = routeRules.indexOfFirst {
            it["outbound"]?.jsonPrimitive?.content == "direct" &&
                it["ip_cidr"]?.jsonArray?.any { c -> c.jsonPrimitive.content == "$proxyIp/32" } == true
        }
        val proxyIdx = routeRules.indexOfFirst { it["outbound"]?.jsonPrimitive?.content == "proxy" && "inbound" !in it }
        val dpiFirstIdx = routeRules.indexOfFirst { it["outbound"]?.jsonPrimitive?.content == "dpi-first" }
        val byedpiIdx = routeRules.indexOfFirst { it["outbound"]?.jsonPrimitive?.content == "byedpi" }

        assertTrue(quicRejectIdx >= 0)
        assertTrue(aiDirectIdx > quicRejectIdx)
        assertTrue(proxyIpDirectIdx > aiDirectIdx)
        assertTrue(aiDirectIdx < proxyIdx)
        assertTrue(aiDirectIdx < dpiFirstIdx)
        assertTrue(aiDirectIdx < byedpiIdx)

        // 4. При отключённом флаге, режиме FULL или aiSmartDnsIp == null секция ai-hosts отсутствует
        val disabled = SingBoxConfigBuilder.build(cfg.copy(aiSmartDnsEnabled = false), sampleServer(), 10812, 10885, aiSmartDnsIp = proxyIp)
        val full = SingBoxConfigBuilder.build(cfg.copy(vpnMode = VpnMode.FULL), sampleServer(), 10812, 10885, aiSmartDnsIp = proxyIp)
        val noIp = SingBoxConfigBuilder.build(cfg, sampleServer(), 10812, 10885, aiSmartDnsIp = null)
        assertFalse(disabled.contains("ai-hosts"))
        assertFalse(full.contains("ai-hosts"))
        assertFalse(noIp.contains("ai-hosts"))
    }
}
