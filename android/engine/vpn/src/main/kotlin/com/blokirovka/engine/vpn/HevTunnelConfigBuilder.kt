package com.blokirovka.engine.vpn

object HevTunnelConfigBuilder {
    fun build(socksPort: Int, mtu: Int = 8500, enableIpv6: Boolean = true): String = buildString {
        appendLine("tunnel:")
        appendLine("  mtu: $mtu")
        appendLine("  ipv4: 172.19.0.1")
        if (enableIpv6) {
            appendLine("  ipv6: 'fdfe:dcba:9876::1'")
        }
        appendLine("socks5:")
        appendLine("  port: $socksPort")
        appendLine("  address: 127.0.0.1")
        appendLine("  udp: udp")
        appendLine("misc:")
        appendLine("  task-stack-size: 81920")
        appendLine("  connect-timeout: 5000")
        appendLine("  read-write-timeout: 60000")
        appendLine("  log-level: warn")
    }
}
