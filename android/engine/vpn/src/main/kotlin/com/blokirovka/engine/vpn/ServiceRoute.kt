package com.blokirovka.engine.vpn

enum class ServiceRoute(val domains: List<String>, val probes: List<String>) {
    STEAM(
        listOf("steampowered.com", "steamcommunity.com", "steamstatic.com", "steamcontent.com", "steamserver.net", "steam-chat.com"),
        listOf("https://store.steampowered.com/", "https://steamcommunity.com/"),
    ),
    TWITCH(
        listOf("twitch.tv", "ttvnw.net", "jtvnw.net", "twitchcdn.net", "twitch-ext.com"),
        listOf("https://gql.twitch.tv/gql", "https://usher.ttvnw.net/", "https://irc-ws.chat.twitch.tv/"),
    ),
    SPOTIFY(
        listOf("spotify.com", "scdn.co", "spotifycdn.com", "spotifycdn.net", "spotify.link", "pscdn.co"),
        listOf("https://open.spotify.com/", "https://spclient.wg.spotify.com/"),
    ),
    TELEGRAM(emptyList(), emptyList()),
}
