package com.blokirovka.core.data

import com.blokirovka.core.model.DefaultRules
import com.blokirovka.core.model.AppConfig
import com.blokirovka.core.model.DpiPresets
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class DpiPresetsTest {
    @Test
    fun parsesCustomAndBuiltInArgs() {
        val defaultArgs = DpiPresets.resolveArgs(DpiPresets.DEFAULT_ID, "")
        assertEquals("-d1 -d3+s -s6+s -d9+s -s12+s -d15+s -s20+s -d25+s -s30+s -d35+s -r1+s -S -a1 -As -d1 -d3+s -s6+s -d9+s -s12+s -d15+s -s20+s -d25+s -s30+s -d35+s -S -a1".split(" "), defaultArgs)
        assertTrue(DpiPresets.handlesQuic(defaultArgs))
        assertFalse(DpiPresets.handlesQuic(defaultArgs + "-U"))
        assertFalse(DpiPresets.handlesQuic(listOf("-a0")))
        assertTrue(DpiPresets.handlesQuic(listOf("--udp-fake", "1")))

        val multiFragArgs = DpiPresets.resolveArgs("ru_youtube_multifrag_v2", "")
        assertTrue(multiFragArgs.contains("-d1"))
        assertTrue(multiFragArgs.contains("-d3+s"))
        assertTrue(multiFragArgs.contains("-As"))

        val custom = DpiPresets.resolveArgs(DpiPresets.CUSTOM_ID, "-d1 --tlsrec \"1+s\" -f-1")
        assertEquals(listOf("-d1", "--tlsrec", "1+s", "-f-1"), custom)

        val emptyCustomFallback = DpiPresets.resolveArgs(DpiPresets.CUSTOM_ID, "   ")
        assertEquals(defaultArgs, emptyCustomFallback)
    }

    @Test
    fun staleAutoResultDoesNotReplaceManualSelection() {
        val old = AppConfig(rulesRevision = 3, dpiPresetId = "tlsrec_end_start_d1",
            bestDpiByNetwork = mapOf("wifi" to "tlsrec_end_start_d1"))
        val migrated = old.migrateDpiSelection()
        assertEquals(DpiPresets.DEFAULT_ID, migrated.effectiveDpiPreset("wifi"))
        assertEquals(migrated, migrated.migrateDpiSelection())
        val pinned = old.copy(dpiPresetId = "custom", dpiCustomArgs = "-s1").migrateDpiSelection()
        assertTrue(pinned.dpiPresetPinned)
        assertEquals("custom", pinned.copy(bestDpiByNetwork = old.bestDpiByNetwork).effectiveDpiPreset("wifi"))
        assertEquals("tlsrec_end_start_d1", old.copy(autoMode = false).migrateDpiSelection().dpiPresetId)
    }

    @Test
    fun separatesDpiAndVpnDomainsWithoutOverlap() {
        assertTrue("youtube.com" in DefaultRules.dpiDomains)
        assertTrue("discord.com" in DefaultRules.dpiDomains)
        assertTrue("chatgpt.com" in DefaultRules.splitDomains)
        assertFalse("youtube.com" in DefaultRules.splitDomains)
        assertFalse("discord.com" in DefaultRules.splitDomains)
    }
}
