package com.blokirovka.core.model

import kotlinx.serialization.Serializable

/**
 * Поддерживаемые протоколы исходящих подключений sing-box.
 */
@Serializable
enum class Protocol(val scheme: String, val badge: String) {
    VLESS("vless", "VLESS"),
    VMESS("vmess", "VMESS"),
    TROJAN("trojan", "TROJAN"),
    SHADOWSOCKS("ss", "SS"),
    HYSTERIA("hysteria", "HY1"),
    HYSTERIA2("hysteria2", "HY2"),
    TUIC("tuic", "TUIC"),
    ANYTLS("anytls", "ANYTLS"),
    SSH("ssh", "SSH"),
    WIREGUARD("wg", "WG"),
    SOCKS("socks", "SOCKS"),
    HTTP("http", "HTTP"),
}
