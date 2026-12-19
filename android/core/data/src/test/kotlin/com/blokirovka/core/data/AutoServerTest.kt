package com.blokirovka.core.data

import com.blokirovka.core.model.AppConfig
import com.blokirovka.core.model.Protocol
import com.blokirovka.core.model.ServerEntry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class AutoServerTest {
    private fun server(name: String, ping: Int) = ServerEntry(
        id = name, name = name, protocol = Protocol.VLESS, host = "192.0.2.1",
        port = 443, outboundJson = "{}", pingMs = ping,
    )

    @Test
    fun regularAndWhitelistModesUseDifferentCandidates() {
        val local = server("Белые списки", 20)
        val foreign = server("Германия", 130)
        val cfg = AppConfig(servers = listOf(local, foreign), selectedServerId = AppConfig.AUTO_SERVER_ID)
        assertEquals(foreign, cfg.resolveServer())
        assertEquals(local, cfg.resolveServer(AppConfig.WHITELIST_SERVER_ID))
        assertEquals(local, cfg.resolveServer(local.id))
        assertNull(cfg.copy(servers = listOf(foreign)).resolveServer(AppConfig.WHITELIST_SERVER_ID))
    }
}
