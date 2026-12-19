package com.blokirovka.core.data

import com.blokirovka.core.model.Protocol
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.nio.charset.StandardCharsets
import java.util.Base64

class SubscriptionParserTest {
    private val json = Json

    @Test
    fun keepsXhttpStreamUpInSubscription() {
        val link = "vless://12345678-1234-1234-1234-123456789abc@192.0.2.1:443?" +
            "type=xhttp&mode=stream-up&security=tls&path=%2Fa%2Fb&host=cdn.test&sni=front.test&fp=edge#Mobile"
        val server = SubscriptionParser.parseSubscription(link).servers.single()
        val stream = json.parseToJsonElement(server.outboundJson).jsonObject.getValue("streamSettings").jsonObject
        val transport = stream.getValue("xhttpSettings").jsonObject
        assertEquals("stream-up", transport.getValue("mode").jsonPrimitive.content)
        assertEquals("/a/b", transport.getValue("path").jsonPrimitive.content)
        assertEquals("front.test", stream.getValue("tlsSettings").jsonObject.getValue("serverName").jsonPrimitive.content)
    }

    @Test
    fun parsesVlessReality() {
        val link =
            "vless://11111111-2222-3333-4444-555555555555@198.51.100.10:443" +
                "?security=reality&encryption=none&pbk=PUBKEY123&fp=chrome&type=tcp&flow=xtls-rprx-vision&sni=example.com&sid=abcd#Helsinki"
        val s = SubscriptionParser.parseLink(link)
        assertEquals(Protocol.VLESS, s.protocol)
        assertEquals("Helsinki", s.name)
        assertEquals(443, s.port)
        val ob = json.parseToJsonElement(s.outboundJson).jsonObject
        assertEquals("vless", ob["type"]?.jsonPrimitive?.content)
        assertEquals("xtls-rprx-vision", ob["flow"]?.jsonPrimitive?.content)
        val tls = ob["tls"]!!.jsonObject
        assertEquals("example.com", tls["server_name"]?.jsonPrimitive?.content)
        assertEquals("PUBKEY123", tls["reality"]!!.jsonObject["public_key"]?.jsonPrimitive?.content)
    }

    @Test
    fun parsesHysteria2AnyTlsAndSsh() {
        val hy2 = SubscriptionParser.parseLink(
            "hy2://secret-pw@hy.example.com:8443,2000-3000?sni=hy.example.com&insecure=1#HY2",
        )
        assertEquals(Protocol.HYSTERIA2, hy2.protocol)
        assertEquals(8443, hy2.port)

        val anytls = SubscriptionParser.parseLink(
            "anytls://mypass@any.example.com:443?sni=cdn.example.com#AnyTLS",
        )
        assertEquals(Protocol.ANYTLS, anytls.protocol)
        val anyOb = json.parseToJsonElement(anytls.outboundJson).jsonObject
        assertEquals("anytls", anyOb["type"]?.jsonPrimitive?.content)

        val ssh = SubscriptionParser.parseLink("ssh://tunnel:sshpass@192.0.2.5#SSH-Node")
        assertEquals(Protocol.SSH, ssh.protocol)
        assertEquals(22, ssh.port)
        val sshOb = json.parseToJsonElement(ssh.outboundJson).jsonObject
        assertEquals("ssh", sshOb["type"]?.jsonPrimitive?.content)
        assertEquals("tunnel", sshOb["user"]?.jsonPrimitive?.content)
    }

    @Test
    fun parsesVmessSsTuicAndBase64Subscription() {
        val vmessJson =
            """{"v":"2","ps":"VM-Node","add":"vm.example.com","port":"443","id":"aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee","net":"ws","tls":"tls","host":"vm.example.com","path":"/ws"}"""
        val vmessB64 = Base64.getEncoder().encodeToString(vmessJson.toByteArray(StandardCharsets.UTF_8))
        val ssCred = Base64.getEncoder().encodeToString("aes-256-gcm:pass123".toByteArray(StandardCharsets.UTF_8))
        val rawSub = listOf(
            "vmess://$vmessB64",
            "ss://$ssCred@ss.example.com:8388#SS-Node",
            "tuic://11111111-2222-3333-4444-555555555555:tuicpass@tuic.example.com:443#TUIC",
        ).joinToString("\n")
        val subB64 = Base64.getEncoder().encodeToString(rawSub.toByteArray(StandardCharsets.UTF_8))
        val out = SubscriptionParser.parseSubscription(subB64, "sub1")
        assertEquals(3, out.servers.size)
        assertEquals(0, out.rejected)
        assertEquals("VM-Node", out.servers[0].name)
        assertEquals(Protocol.SHADOWSOCKS, out.servers[1].protocol)
        assertEquals(Protocol.TUIC, out.servers[2].protocol)
        assertTrue(out.servers.all { it.subscriptionId == "sub1" })
    }

    @Test
    fun parsesVlessWithUnencodedFragmentEmojiRawTransportAndEmbeddedText() {
        val messy = "vless://11111111-2222-3333-4444-555555555555@198.51.100.10:443" +
            "?type=raw&security=reality&pbk=PUBKEY&fp=chrome&sni=example.com#🇫🇮 [FI] Finland | 100% Fast"
        val parsed = SubscriptionParser.parseLink(messy)
        assertEquals(Protocol.VLESS, parsed.protocol)
        assertTrue(parsed.name.contains("Finland"))
        val ob = json.parseToJsonElement(parsed.outboundJson).jsonObject
        assertFalse(ob.containsKey("transport"))

        val telegramMsg = "Вот ключ:\nvless://11111111-2222-3333-4444-555555555555@example.com:443?security=tls#Test Node"
        val (_, batchOutcome) = SubscriptionParser.parseBatch(telegramMsg)
        assertEquals(1, batchOutcome.servers.size)
        assertEquals("Test Node", batchOutcome.servers.first().name)

        val singleB64 = Base64.getEncoder().encodeToString(
            "vless://11111111-2222-3333-4444-555555555555@example.com:443?security=tls#B64Node"
                .toByteArray(StandardCharsets.UTF_8),
        )
        val (_, b64Outcome) = SubscriptionParser.parseBatch(singleB64)
        assertEquals(1, b64Outcome.servers.size)
        assertEquals("B64Node", b64Outcome.servers.first().name)
    }

    @Test
    fun parsesXVmessBareSubUrlAndDeepLinks() {
        val vmessJson =
            """{"v":"2","ps":"X-VM","add":"xvm.example.com","port":"443","id":"11111111-2222-3333-4444-555555555555","net":"tcp","tls":"tls"}"""
        val vmessB64 = Base64.getEncoder().encodeToString(vmessJson.toByteArray(StandardCharsets.UTF_8))
        val xvm = SubscriptionParser.parseLink("x-vmess://$vmessB64")
        assertEquals(Protocol.VMESS, xvm.protocol)
        assertEquals("X-VM", xvm.name)

        val (urls, _) = SubscriptionParser.parseBatch("shop.shukahan.site/sub")
        assertEquals(listOf("https://shop.shukahan.site/sub"), urls)

        val (deepUrls, _) = SubscriptionParser.parseBatch("happ://add/https://shop.shukahan.site/sub")
        assertEquals(listOf("https://shop.shukahan.site/sub"), deepUrls)
    }

    @Test
    fun omitsUtlsOnQuicAndNormalizesVisionUdp443Flow() {
        val hy2 = SubscriptionParser.parseLink(
            "hy2://secret-pw@hy.example.com:8443?sni=hy.example.com&fp=chrome#HY2NoUtls",
        )
        val hy2Tls = json.parseToJsonElement(hy2.outboundJson).jsonObject["tls"]!!.jsonObject
        assertFalse(hy2Tls.containsKey("utls"))

        val tuic = SubscriptionParser.parseLink(
            "tuic://11111111-2222-3333-4444-555555555555:tuicpass@tuic.example.com:443?sni=tuic.example.com&fp=chrome#TuicNoUtls",
        )
        val tuicTls = json.parseToJsonElement(tuic.outboundJson).jsonObject["tls"]!!.jsonObject
        assertFalse(tuicTls.containsKey("utls"))

        val vless = SubscriptionParser.parseLink(
            "vless://11111111-2222-3333-4444-555555555555@198.51.100.10:443" +
                "?security=reality&pbk=PUBKEY123&fp=chrome&flow=xtls-rprx-vision-udp443&sni=example.com#VisionUdp443",
        )
        val vlessOb = json.parseToJsonElement(vless.outboundJson).jsonObject
        assertEquals("xtls-rprx-vision", vlessOb["flow"]?.jsonPrimitive?.content)
    }

    @Test
    fun decodesPlainBase64ProfileTitleAndFiltersInfoBannerNodes() {
        assertEquals("Shukahan VPN", SubscriptionParser.decodeB64Plain("U2h1a2FoYW4gVlBO"))

        val raw = listOf(
            "vless://00000000-0000-0000-0000-000000000000@127.0.0.1:443?security=none#Приложение скоро перестанет работать",
            "vless://11111111-2222-3333-4444-555555555555@real.example.com:443?security=tls#RealNode",
            "hy2://pw@hy.example.com:8443?sni=hy.example.com#RealHY2",
        ).joinToString("\n")
        val sub = SubscriptionParser.parseSubscription(raw, "sub_filter")
        assertEquals(2, sub.servers.size)
        assertEquals(listOf("RealNode", "RealHY2"), sub.servers.map { it.name })
    }

    @Test
    fun parsesSingBoxHysteria2ServerPortsAndJsonArraySubscription() {
        val singBoxJson = """
            {
              "outbounds": [
                {
                  "type": "hysteria2",
                  "tag": "🇺🇸 США",
                  "server": "198.51.100.20",
                  "server_ports": ["20000:30000"],
                  "password": "hy2-secret",
                  "tls": { "enabled": true, "server_name": "us.example.com" }
                }
              ]
            }
        """.trimIndent()
        val sbOutcome = SubscriptionParser.parseSubscription(singBoxJson, "sub_sb")
        assertEquals(1, sbOutcome.servers.size)
        assertEquals(Protocol.HYSTERIA2, sbOutcome.servers[0].protocol)
        assertEquals("🇺🇸 США", sbOutcome.servers[0].name)
        assertEquals(20000, sbOutcome.servers[0].port)

        val xrayArray = """
            [
              {
                "remarks": "🇫🇮 Хельсинки 🔥",
                "outbounds": [
                  {
                    "protocol": "hysteria2",
                    "settings": {
                      "servers": [{ "address": "198.51.100.30", "port": 8443 }]
                    },
                    "streamSettings": {
                      "security": "tls",
                      "tlsSettings": { "serverName": "fi.example.com", "allowInsecure": true },
                      "hy2Settings": { "password": "fi-hy2-pass" }
                    }
                  }
                ]
              },
              {
                "remarks": "🇷🇺 Россия",
                "outbounds": [
                  {
                    "protocol": "vless",
                    "settings": {
                      "vnext": [{
                        "address": "198.51.100.40",
                        "port": 443,
                        "users": [{ "id": "11111111-2222-3333-4444-555555555555", "flow": "xtls-rprx-vision-udp443" }]
                      }]
                    },
                    "streamSettings": {
                      "network": "tcp",
                      "security": "reality",
                      "realitySettings": { "serverName": "ya.ru", "publicKey": "PUB123", "shortId": "ab", "fingerprint": "chrome" }
                    }
                  }
                ]
              }
            ]
        """.trimIndent()
        val arrOutcome = SubscriptionParser.parseSubscription(xrayArray, "sub_arr")
        assertEquals(2, arrOutcome.servers.size)
        assertEquals(Protocol.HYSTERIA2, arrOutcome.servers[0].protocol)
        assertEquals("🇫🇮 Хельсинки 🔥", arrOutcome.servers[0].name)
        assertEquals(8443, arrOutcome.servers[0].port)
        assertEquals(Protocol.VLESS, arrOutcome.servers[1].protocol)
        val vlessOb = json.parseToJsonElement(arrOutcome.servers[1].outboundJson).jsonObject
        assertEquals("xtls-rprx-vision", vlessOb["flow"]?.jsonPrimitive?.content)
        assertEquals("PUB123", vlessOb["tls"]!!.jsonObject["reality"]!!.jsonObject["public_key"]?.jsonPrimitive?.content)

        val xrayHysteria = """
            [
              {
                "remarks": "🇺🇸 США HY2",
                "outbounds": [
                  {
                    "protocol": "hysteria",
                    "settings": {
                      "version": 2,
                      "servers": [{ "address": "198.51.100.50" }]
                    },
                    "streamSettings": {
                      "network": "hysteria",
                      "security": "tls",
                      "tlsSettings": { "serverName": "us-hy2.example.com" },
                      "hysteriaSettings": {
                        "version": 2,
                        "auth": "hy2-auth-secret",
                        "udphop": { "port": "20000-30000", "interval": 30 }
                      }
                    }
                  }
                ]
              }
            ]
        """.trimIndent()
        val hyOutcome = SubscriptionParser.parseSubscription(xrayHysteria, "sub_hy")
        assertEquals(1, hyOutcome.servers.size)
        assertEquals(Protocol.HYSTERIA2, hyOutcome.servers[0].protocol)
        assertEquals("🇺🇸 США HY2", hyOutcome.servers[0].name)
        assertEquals(20000, hyOutcome.servers[0].port)
        val hyOb = json.parseToJsonElement(hyOutcome.servers[0].outboundJson).jsonObject
        assertEquals("hysteria2", hyOb["type"]?.jsonPrimitive?.content)
        assertEquals("hy2-auth-secret", hyOb["password"]?.jsonPrimitive?.content)
        assertFalse(hyOb.containsKey("server_port"))
        assertEquals("20000:30000", hyOb["server_ports"]?.toString()?.let { Json.parseToJsonElement(it) }?.let { (it as kotlinx.serialization.json.JsonArray)[0].jsonPrimitive.content })
    }

    @Test
    fun `parses Xray finalmask salamander obfs for hysteria2`() {
        val raw = """
            [
              {
                "remarks": "HY2 Finalmask",
                "outbounds": [
                  {
                    "tag": "proxy",
                    "protocol": "hysteria",
                    "settings": {
                      "version": 2,
                      "servers": [{ "address": "hy2mask.example.com", "port": 443 }]
                    },
                    "streamSettings": {
                      "network": "hysteria",
                      "hysteriaSettings": {
                        "version": 2,
                        "auth": "mask-auth"
                      },
                      "finalmask": {
                        "udp": [
                          {
                            "type": "salamander",
                            "settings": {
                              "password": "salamander-secret-pw"
                            }
                          }
                        ]
                      }
                    }
                  }
                ]
              }
            ]
        """.trimIndent()
        val outcome = SubscriptionParser.parseSubscription(raw, "sub_mask")
        assertEquals(1, outcome.servers.size)
        val ob = json.parseToJsonElement(outcome.servers[0].outboundJson).jsonObject
        assertEquals("hysteria2", ob["type"]?.jsonPrimitive?.content)
        assertEquals("mask-auth", ob["password"]?.jsonPrimitive?.content)
        val obfs = ob["obfs"]?.jsonObject
        assertTrue(obfs != null)
        assertEquals("salamander", obfs!!["type"]?.jsonPrimitive?.content)
        assertEquals("salamander-secret-pw", obfs["password"]?.jsonPrimitive?.content)
    }

    @Test
    fun `sets insecure and h3 alpn for Xray hysteria2 with pinned cert and non-h3 alpn`() {
        val raw = """
            [
              {
                "remarks": "HY2 Pinned Cert",
                "outbounds": [
                  {
                    "tag": "proxy",
                    "protocol": "hysteria",
                    "settings": {
                      "version": 2,
                      "servers": [{ "address": "198.51.100.77", "port": 443 }]
                    },
                    "streamSettings": {
                      "network": "hysteria",
                      "security": "tls",
                      "tlsSettings": {
                        "serverName": "198.51.100.77",
                        "pinnedPeerCertSha256": "deadbeef",
                        "alpn": ["http/1.1"]
                      },
                      "hysteriaSettings": {
                        "version": 2,
                        "auth": "pinned-auth"
                      }
                    }
                  }
                ]
              }
            ]
        """.trimIndent()
        val outcome = SubscriptionParser.parseSubscription(raw, "sub_pin")
        assertEquals(1, outcome.servers.size)
        val ob = json.parseToJsonElement(outcome.servers[0].outboundJson).jsonObject
        val tls = ob["tls"]?.jsonObject
        assertTrue(tls != null)
        assertEquals("true", tls!!["insecure"]?.jsonPrimitive?.content)
        val alpn = tls["alpn"] as? kotlinx.serialization.json.JsonArray
        assertEquals(1, alpn?.size)
        assertEquals("h3", alpn!![0].jsonPrimitive.content)
    }
}
