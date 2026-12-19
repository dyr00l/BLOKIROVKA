package com.blokirovka.core.model

import kotlinx.serialization.Serializable

/**
 * Стратегия обхода DPI для ByeDPI (ciadpi).
 */
@Serializable
data class DpiPreset(
    val id: String,
    val nameRu: String,
    val nameEn: String,
    val args: String,
    val descriptionRu: String,
    val descriptionEn: String,
)

object DpiPresets {
    const val DEFAULT_ID = "ru_youtube_multifrag_v2"
    const val AUTO_SPLIT_TLS_ID = "tlsrec_sni_end_s1"
    const val CUSTOM_ID = "custom"

    val all: List<DpiPreset> = listOf(
        DpiPreset(
            id = "tlsrec_end_start_s1",
            nameRu = "Split 1 + SNI+5 + TLS конца SNI",
            nameEn = "Split 1 + SNI+5 + End-SNI TLS",
            args = "-s1 -s5+s -r-8+se",
            descriptionRu = "Последовательное дробление доменов youtubei и google без перекрытия смещений",
            descriptionEn = "Sequential TCP splitting across youtubei and google domains without offset overlap",
        ),
        DpiPreset(
            id = DEFAULT_ID,
            nameRu = "YouTube + Discord RU (Мультифрагментация)",
            nameEn = "YouTube + Discord RU (Multi-Frag)",
            args = "-d1 -d3+s -s6+s -d9+s -s12+s -d15+s -s20+s -d25+s -s30+s -d35+s -r1+s -S -a1 -As -d1 -d3+s -s6+s -d9+s -s12+s -d15+s -s20+s -d25+s -s30+s -d35+s -S -a1",
            descriptionRu = "Двухэтапная мультифрагментация для YouTube, Discord и мобильных операторов RU",
            descriptionEn = "Dual-stage TCP/TLS multi-fragmentation tuned for YouTube and Discord in RU",
        ),
        DpiPreset(
            id = "byebye_s1_o1_ar",
            nameRu = "Универсальный RU (Split + OOB + Auto)",
            nameEn = "Universal RU (Split + OOB + Auto)",
            args = "-s1 -o1 -a1 -Ar -o1 -At -f-1 -r1+s -a1 -As",
            descriptionRu = "Проверенная RU-цепочка ByeDPI: Split 1 + OOB 1 + автопереключение при редиректе/сбросе",
            descriptionEn = "Proven RU ByeDPI chain: Split 1 + OOB 1 + auto fallback on redirect/timeout/SSL error",
        ),
        DpiPreset(
            id = "byebye_q1_y_ar",
            nameRu = "Агрессивный RU (DisOOB + DropSACK + Auto)",
            nameEn = "Aggressive RU (DisOOB + DropSACK + Auto)",
            args = "-s1 -q1 -Y -a1 -Ar -s5 -o1+s -a1 -At -f-1 -r1+s -As",
            descriptionRu = "Усиленная цепочка ByeDPI для жёсткого ТСПУ: DisOOB, DropSACK и автофолбэк",
            descriptionEn = "Heavy RU ByeDPI chain for strict TSPU: DisOOB, DropSACK, and multi-stage auto fallback",
        ),
        DpiPreset(
            id = "combo_yt_dc_ru",
            nameRu = "Чистый Split RU (YouTube видео + Discord)",
            nameEn = "Pure Split RU (YouTube Video + Discord)",
            args = "-H \":googlevideo.com\" -s1 -r-8+se -A none -s1 -s5+s -r-8+se",
            descriptionRu = "Чистый TCP+TLS разрез без TTL-фейков: отдельно для googlevideo (видео) и YouTube/Discord",
            descriptionEn = "Pure TCP+TLS split without TTL fakes: tuned for googlevideo (video) and YouTube/Discord",
        ),
        DpiPreset(
            id = "oob_s1_sni_end",
            nameRu = "Split 1 + OOB + TLS конца SNI",
            nameEn = "Split 1 + OOB + End-SNI TLS",
            args = "-s1 -o1 -r-8+se",
            descriptionRu = "Ранний Split 1 + внеполосный байт OOB + разрез TLS у конца SNI",
            descriptionEn = "Early Split 1 + out-of-band OOB byte + end-of-SNI TLS split",
        ),
        DpiPreset(
            id = "fake_sni_d1",
            nameRu = "Fake TTL 3 + Disorder 1 + TLS конца SNI",
            nameEn = "Fake TTL 3 + Disorder 1 + End-SNI TLS",
            args = "-f-1 -t3 -d1 -r-8+se",
            descriptionRu = "Фейковый пакет с TTL=3 + TCP Disorder и разрез конца SNI (безопасно для локальных GGC)",
            descriptionEn = "Fake packet with TTL=3 + TCP Disorder and end-of-SNI TLS split (safe for local GGC nodes)",
        ),
        DpiPreset(
            id = "tlsrec_sni_end_d1",
            nameRu = "TLS конца SNI + Disorder 1",
            nameEn = "End-SNI TLS + Disorder 1",
            args = "-r-8+se -d1",
            descriptionRu = "Режет TLS за 8 байт до конца SNI (внутри googlevideo.com и youtube.com) с Disorder",
            descriptionEn = "Splits TLS 8 bytes before SNI end (breaks googlevideo.com & youtube.com matching) with TCP disorder",
        ),
        DpiPreset(
            id = AUTO_SPLIT_TLS_ID,
            nameRu = "TLS конца SNI + Split 1",
            nameEn = "End-SNI TLS + Split 1",
            args = "-r-8+se -s1",
            descriptionRu = "Разрез TLS за 8 байт до конца SNI + ранний TCP Split после 1-го байта",
            descriptionEn = "TLS split 8 bytes before SNI end plus early TCP split after byte 1",
        ),
        DpiPreset(
            id = "tlsrec_end_start_d1",
            nameRu = "Двойной разрез SNI (Конец + Начало) + Disorder",
            nameEn = "Dual SNI Split (End + Start) + Disorder",
            args = "-r-8+se -d1 -s5+s",
            descriptionRu = "Двойное дробление длинных доменов googlevideo и www.youtube + Disorder",
            descriptionEn = "Dual splitting across long googlevideo and www.youtube hostnames with Disorder",
        ),
        DpiPreset(
            id = "oob_sni_end",
            nameRu = "OOB + TLS конца SNI",
            nameEn = "OOB + End-SNI TLS",
            args = "-o1 -r-8+se",
            descriptionRu = "Внеполосный байт + разрез TLS у конца SNI для видео и браузеров",
            descriptionEn = "Out-of-band byte + TLS split near end of SNI",
        ),
        DpiPreset(
            id = "tlsrec_5s_d1",
            nameRu = "TLS SNI+5 + Disorder 1",
            nameEn = "TLS SNI+5 + Disorder 1",
            args = "-r5+s -d1",
            descriptionRu = "Сдвинутый разрез TLS +5 от SNI с Disorder — стабилен для YouTube и Discord",
            descriptionEn = "Shifted +5 byte SNI TLS split with TCP disorder for YouTube & Discord",
        ),
        DpiPreset(
            id = "tlsrec_5s_s1",
            nameRu = "TLS SNI+5 + Split 1",
            nameEn = "TLS SNI+5 + Split 1",
            args = "-r5+s -s1",
            descriptionRu = "Сдвинутый разрез TLS +5 от SNI с TCP Split без смены порядка",
            descriptionEn = "Shifted +5 byte SNI TLS split with TCP split",
        ),
        DpiPreset(
            id = "tlsrec_sni_mid_d1",
            nameRu = "TLS середины SNI + Disorder 1",
            nameEn = "Mid-SNI TLS + Disorder 1",
            args = "-r0+sm -d1",
            descriptionRu = "Разрез TLS по середине SNI с Disorder — запасной вариант для мобильных сетей",
            descriptionEn = "Mid-SNI TLS record split with TCP disorder fallback",
        ),
        DpiPreset(
            id = "fake_ttl6_se",
            nameRu = "Fake TTL 6 + TLS конца SNI",
            nameEn = "Fake TTL 6 + End-SNI TLS",
            args = "-f-1 -t6 -r-8+se -d1",
            descriptionRu = "Фейковый пакет с низким TTL=6 + разрез у конца SNI для жёсткого ТСПУ",
            descriptionEn = "Low-TTL=6 fake packet + end-of-SNI TLS split for strict DPI",
        ),
        DpiPreset(
            id = CUSTOM_ID,
            nameRu = "Свои аргументы",
            nameEn = "Custom args",
            args = "",
            descriptionRu = "Ручная командная строка ByeDPI (ciadpi)",
            descriptionEn = "Manual ByeDPI (ciadpi) command line flags",
        ),
    )

    /** Встроенные стратегии, участвующие в автоподборе. */
    val selectableForAutoProbe: List<DpiPreset> = all.filter { it.id != CUSTOM_ID }.sortedBy { it.id != DEFAULT_ID }

    fun find(id: String): DpiPreset =
        all.firstOrNull { it.id == id } ?: all.first { it.id == DEFAULT_ID }

    fun resolveArgs(presetId: String, customArgs: String): List<String> {
        val raw = if (presetId == CUSTOM_ID) {
            customArgs.trim().ifEmpty { find(DEFAULT_ID).args }
        } else {
            find(presetId).args
        }
        return parseArgs(raw)
    }

    fun handlesQuic(args: List<String>): Boolean = args.none { it == "-U" || it == "--no-udp" } &&
        args.withIndex().any { (i, arg) ->
            val count = when {
                arg == "-a" || arg == "--udp-fake" -> args.getOrNull(i + 1)
                arg.startsWith("-a") -> arg.drop(2)
                arg.startsWith("--udp-fake=") -> arg.substringAfter('=')
                else -> null
            }
            (count?.toIntOrNull() ?: 0) > 0
        }

    fun parseArgs(raw: String): List<String> {
        val result = ArrayList<String>()
        val current = StringBuilder()
        var quote: Char? = null
        var i = 0
        while (i < raw.length) {
            val ch = raw[i]
            if (quote != null) {
                if (ch == quote) {
                    quote = null
                } else {
                    current.append(ch)
                }
            } else {
                when {
                    ch == '"' || ch == '\'' -> quote = ch
                    ch.isWhitespace() -> {
                        if (current.isNotEmpty()) {
                            result.add(current.toString())
                            current.setLength(0)
                        }
                    }
                    else -> current.append(ch)
                }
            }
            i++
        }
        if (current.isNotEmpty()) {
            result.add(current.toString())
        }
        return result
    }
}
