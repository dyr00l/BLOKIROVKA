package com.blokirovka.core.model

/**
 * Базовые правила маршрутизации: домены для ByeDPI (Zapret), точечного VPN,
 * прямого доступа и известные пакеты для исключения из TUN.
 */
object DefaultRules {
    /** Сервисы могут вернуть страницу регионального отказа уже после установления TLS. */
    val regionalAiDomains: List<String> = listOf(
        "chatgpt.com", "openai.com", "oaistatic.com", "oaiusercontent.com",
        "gemini.google.com", "bard.google.com", "aistudio.google.com",
        "generativelanguage.googleapis.com", "alkalimakersuite-pa.clients6.google.com",
        "waa-pa.clients6.google.com", "aisandbox-pa.googleapis.com",
        "grok.com", "x.ai", "grok.x.com", "api.x.com",
        "claude.ai", "anthropic.com", "copilot.microsoft.com",
        "sydney.bing.com", "edgeservices.bing.com",
        "geminiweb-pa.clients6.google.com", "aitestkitchen.withgoogle.com",
        "notebooklm.google.com", "notebook.google.com", "jules.google.com",
        "stitch.withgoogle.com", "flow.google.com", "o.pki.goog",
        "sora.com", "auth0.com",
    )

    /**
     * Точные имена хостов для sing-box DNS `type: "hosts"` (аналог /system/etc/hosts из Unlock AI, но без root).
     * Тип `hosts` в sing-box сопоставляет полные доменные имена без подстановочных знаков.
     */
    val aiSmartDnsHosts: List<String> = listOf(
        // Google Gemini / Android Gemini / AI Studio
        "gemini.google.com", "bard.google.com", "geminiweb-pa.clients6.google.com",
        "aistudio.google.com", "generativelanguage.googleapis.com",
        "aitestkitchen.withgoogle.com", "aisandbox-pa.googleapis.com",
        "aisandbox-pa.clients6.google.com",
        "webchannel-alkalimakersuite-pa.clients6.google.com",
        "webchannel-alkalimakersuite-pa.googleapis.com",
        "alkalimakersuite-pa.clients6.google.com", "alkalimakersuite-pa.googleapis.com",
        "jnn-pa.googleapis.com", "waa-pa.clients6.google.com",
        "signaler-pa.googleapis.com", "assistant-s3-pa.googleapis.com",
        "proactivebackend-pa.googleapis.com",
        "proactivebackend-pa-webchannel.googleapis.com",
        "geller-pa.googleapis.com", "robinfrontend-pa.googleapis.com",
        "robinfrontend-pa.mtls.googleapis.com",
        "webchannel-robinfrontend-pa.googleapis.com",
        "assistantfrontend-pa.googleapis.com",
        "assistantfrontend-pa.mtls.googleapis.com",
        "speechs3proto2-pa.googleapis.com", "arstreamingsession-pa.googleapis.com",
        "scone-pa.googleapis.com", "searchapp-pa.googleapis.com",
        "searchlabspartnerservice-pa.googleapis.com", "zerostateproxy-pa.googleapis.com",
        "assistant.google.com", "deepmind.google", "labs.google",
        "notebooklm.google.com", "notebook.google.com", "jules.google.com",
        "stitch.withgoogle.com", "flow.google.com", "o.pki.goog",
        // OpenAI / ChatGPT
        "chatgpt.com", "ab.chatgpt.com", "webrtc.chatgpt.com",
        "android.chat.openai.com", "ios.chat.openai.com",
        "operator.chatgpt.com", "sora.chatgpt.com", "sora.com",
        "openai.com", "auth.openai.com", "auth0.openai.com",
        "platform.openai.com", "cdn.platform.openai.com", "api.openai.com",
        "tcr9i.chat.openai.com", "videos.openai.com", "developers.openai.com",
        "cdn.oaistatic.com", "files.oaiusercontent.com", "cdn.auth0.com",
        // Claude / Anthropic
        "claude.ai", "a.claude.ai", "platform.claude.com",
        "console.anthropic.com", "api.anthropic.com",
        // Grok / xAI
        "grok.com", "assets.grok.com", "grok.x.com",
        "accounts.x.ai", "api.x.com",
    )

    val geminiAndroidDomains: List<String> = listOf(
        "alkalimakersuite-pa.googleapis.com", "jnn-pa.googleapis.com",
        "webchannel-alkalimakersuite-pa.clients6.google.com",
        "webchannel-alkalimakersuite-pa.googleapis.com",
        "signaler-pa.googleapis.com", "proactivebackend-pa.googleapis.com",
        "proactivebackend-pa-webchannel.googleapis.com",
        "geller-pa.googleapis.com", "assistant-s3-pa.googleapis.com",
        "aisandbox-pa.clients6.google.com",
        "robinfrontend-pa.googleapis.com",
        "robinfrontend-pa.mtls.googleapis.com",
        "webchannel-robinfrontend-pa.googleapis.com",
        "assistantfrontend-pa.googleapis.com",
        "assistantfrontend-pa.mtls.googleapis.com",
        "speechs3proto2-pa.googleapis.com",
        "arstreamingsession-pa.googleapis.com",
        "scone-pa.googleapis.com",
        "searchapp-pa.googleapis.com",
        "searchlabspartnerservice-pa.googleapis.com",
        "zerostateproxy-pa.googleapis.com",
        "assistant.google.com",
        "deepmind.google",
        "labs.google",
    )

    val soundCloudDomains: List<String> = listOf(
        "soundcloud.com", "sndcdn.com", "soundcloud.cloud",
    )

    /** Домены, которые открываются напрямую через локальный ByeDPI (без расхода VPN-трафика). */
    val dpiDomains: List<String> = listOf(
        "youtube.com",
        "youtu.be",
        "googlevideo.com",
        "ytimg.com",
        "ggpht.com",
        "yt3.ggpht.com",
        "yt4.ggpht.com",
        "youtubei.googleapis.com",
        "googleapis.com",
        "googleusercontent.com",
        "gstatic.com",
        "youtube-nocookie.com",
        "yt.be",
        "withyoutube.com",
        "gvt1.com",
        "gvt2.com",
        "gvt3.com",
        "discord.com",
        "discordapp.com",
        "discord.gg",
        "discord.media",
        "discordapp.net",
        "discord.co",
        "discord.app",
        "discordcdn.com",
        "dis.gd",
        "discordstatus.com",
        "discord-attachments-uploads-prd.storage.googleapis.com",
        "twitch.tv",
        "ttvnw.net",
        "jtvnw.net",
        "ntc.party",
        "rutracker.org",
    )

    /** Домены с региональной или жёсткой блокировкой, направляемые в точечный VPN. */
    val splitDomains: List<String> = listOf(
        "chatgpt.com",
        "openai.com",
        "oaistatic.com",
        "oaiusercontent.com",
        "claude.ai",
        "anthropic.com",
        "gemini.google.com",
        "copilot.microsoft.com",
        "spotify.com",
        "scdn.co",
        "instagram.com",
        "cdninstagram.com",
        "facebook.com",
        "fbcdn.net",
        "x.com",
        "twitter.com",
        "twimg.com",
        "patreon.com",
        "notion.so",
        "canva.com",
        "chess.com",
        "chesscomfiles.com",
        "soundcloud.com",
        "sndcdn.com",
        "tiktok.com",
        "tiktokv.com",
        "tiktokcdn.com",
        "tiktokcdn-eu.com",
        "tiktokcdn-us.com",
        "tiktokcdn-in.com",
        "byteoversea.com",
        "ibytedtos.com",
        "ibyteimg.com",
        "muscdn.com",
        "musical.ly",
        "ttwstatic.com",
        "sgsnssdk.com",
        "snssdk.com",
        "bytegecko.com",
    )

    val directDomains: List<String> = listOf(
        ".ru",
        ".su",
        ".by",
        ".xn--p1ai",
        "gosuslugi.ru",
        "sberbank.ru",
        "tbank.ru",
        "tinkoff.ru",
        "vtb.ru",
        "alfabank.ru",
        "ya.ru",
        "yandex.ru",
        "yandex.net",
        "yandex.com",
        "yastatic.net",
        "vk.com",
        "vk.ru",
        "vk.me",
        "userapi.com",
        "mycdn.me",
        "ozon.ru",
        "ozonusercontent.com",
        "wildberries.ru",
        "wbbasket.ru",
        "avito.ru",
        "kinopoisk.ru",
    )

    /** Подсети DC Telegram для автоматического переключения на VPN на мобильной сети. */
    val telegramIpCidrs: List<String> = listOf(
        "91.108.4.0/22",
        "91.108.8.0/22",
        "91.108.12.0/22",
        "91.108.16.0/22",
        "91.108.20.0/22",
        "91.108.56.0/22",
        "91.105.192.0/23",
        "149.154.160.0/20",
        "185.76.151.0/24",
    )

    val telegramDomains: List<String> = listOf(
        "telegram.org",
        "t.me",
        "telesco.pe",
        "telegra.ph",
        "tdesktop.com",
        "tg.dev",
    )

    /** Пакеты Telegram-клиентов: исключаем из TUN на Wi-Fi при активном TgWsProxy, чтобы прокси не отключался. */
    val telegramPackages: List<String> = listOf(
        "org.telegram.messenger",
        "org.telegram.messenger.web",
        "org.thunderdog.challegram",
        "tw.nekomimi.nekogram",
        "nekox.messenger",
        "org.vidogram.messenger",
        "xyz.nextalone.nagram",
        "com.exteragram.messenger",
        "uz.unnarsx.cherrygram",
        "com.iMe.android",
    )

    /** Известные банки, госсервисы и популярные игры для быстрого исключения в Split-диалоге. */
    val recommendedDirectPackages: List<String> = listOf(
        "ru.sberbankmobile",
        "com.idamob.tinkoff.android",
        "ru.vtb24.mobilebanking.android",
        "ru.alfabank.mobile.android",
        "ru.rostel",
        "com.vkontakte.android",
        "ru.yandex.searchplugin",
        "com.axlebolt.standoff2",
        "com.tencent.ig",
        "com.supercell.brawlstars",
        "com.mobile.legends",
    )
}
