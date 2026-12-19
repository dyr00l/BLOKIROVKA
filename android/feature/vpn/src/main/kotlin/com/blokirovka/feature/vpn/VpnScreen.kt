package com.blokirovka.feature.vpn

import android.content.ClipboardManager
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Apps
import androidx.compose.material.icons.rounded.ContentPaste
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import kotlinx.coroutines.launch
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.blokirovka.core.model.AppConfig
import com.blokirovka.core.model.SubState
import com.blokirovka.core.model.VpnMode
import com.blokirovka.core.ui.BlokirovkaCard
import com.blokirovka.core.ui.BlokirovkaColors
import com.blokirovka.core.ui.BlokirovkaScreenScaffold
import com.blokirovka.core.ui.LucideGlyphs
import com.blokirovka.core.ui.LucideIcon
import com.blokirovka.core.ui.PcDarkActionButton
import com.blokirovka.core.ui.PcHeroStage
import com.blokirovka.core.ui.PcModeTileCard
import com.blokirovka.core.ui.PcSubTabs
import com.blokirovka.core.ui.PillButton
import com.blokirovka.core.ui.ScreenHeader
import com.blokirovka.core.ui.StatusDot
import com.blokirovka.core.ui.Str
import com.blokirovka.core.ui.skinClickable
import org.koin.androidx.compose.koinViewModel

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun VpnScreen(
    onRequestVpnStart: () -> Unit = {},
    vm: VpnViewModel = koinViewModel(),
) {
    val cfg by vm.config.collectAsStateWithLifecycle()
    val snap by vm.snapshot.collectAsStateWithLifecycle()
    val busy by vm.busy.collectAsStateWithLifecycle()
    val message by vm.message.collectAsStateWithLifecycle()
    val installedApps by vm.apps.collectAsStateWithLifecycle()
    val lang = cfg.language
    val ctx = LocalContext.current

    val pagerState = androidx.compose.foundation.pager.rememberPagerState(pageCount = { 3 })
    val scope = androidx.compose.runtime.rememberCoroutineScope()
    var addExpanded by remember { mutableStateOf(false) }
    var input by remember { mutableStateOf("") }
    var showAppsDialog by remember { mutableStateOf(false) }
    var appFilter by remember { mutableStateOf("") }
    var newDomainInput by remember { mutableStateOf("") }
    var domainSearch by remember { mutableStateOf("") }

    val isAutoSelected = cfg.automaticServer
    val activeServer = cfg.resolveServer()
    val auraColor = when (snap.vpnState) {
        SubState.ERROR -> BlokirovkaColors.Danger
        SubState.STARTING -> BlokirovkaColors.Warn
        else -> BlokirovkaColors.Ok
    }
    val auraAlpha = when (snap.vpnState) {
        SubState.RUNNING -> 0.25f
        SubState.STARTING, SubState.ERROR -> 0.22f
        SubState.OFF -> 0.14f
    }

    BlokirovkaScreenScaffold(auraColor = auraColor, auraAlpha = auraAlpha) {
        Column(modifier = Modifier.fillMaxSize()) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(start = 20.dp, end = 20.dp, top = 16.dp, bottom = 10.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                ScreenHeader(
                    eyebrow = "",
                    title = "VPN",
                    subtitle = "${Str.pick(lang, "Серверов", "Servers")}: ${cfg.servers.size}    ${Str.pick(lang, "Трафик", "Traffic")}: ${formatBytes(snap.rxBytes + snap.txBytes)}",
                )

                PcSubTabs(
                    tabs = listOf(
                        Str.pick(lang, "Подключение", "Connection"),
                        Str.pick(lang, "Маршруты", "Routes"),
                        Str.pick(lang, "Параметры", "Settings"),
                    ),
                    selectedIndex = pagerState.currentPage,
                    onSelect = { idx -> scope.launch { pagerState.animateScrollToPage(idx) } },
                )

                if (snap.vpnState == SubState.ERROR && snap.errorMessage != null) {
                    BlokirovkaCard(
                        containerColor = Color(0xFF1D1014),
                        padding = PaddingValues(14.dp),
                    ) {
                        Text(snap.errorMessage!!, fontSize = 12.5.sp, color = BlokirovkaColors.Danger)
                    }
                }
            }

            androidx.compose.foundation.pager.HorizontalPager(
                state = pagerState,
                beyondViewportPageCount = 1,
                modifier = Modifier.weight(1f).fillMaxWidth(),
            ) { page ->
                LazyColumn(
                    modifier = Modifier.fillMaxSize(),
                    contentPadding = PaddingValues(start = 20.dp, end = 20.dp, top = 2.dp, bottom = 16.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    when (page) {
                0 -> {
                    item {
                        val heroTitle = when {
                            cfg.servers.isEmpty() && snap.vpnState == SubState.OFF ->
                                Str.pick(lang, "Добавьте VPN", "Add VPN")
                            snap.vpnState == SubState.RUNNING ->
                                Str.pick(lang, "Подключено", "Connected")
                            snap.vpnState == SubState.STARTING ->
                                Str.pick(lang, "Подключаю…", "Connecting…")
                            snap.vpnState == SubState.ERROR ->
                                Str.pick(lang, "Не отвечает", "Not responding")
                            else -> Str.pick(lang, "Отключено", "Disconnected")
                        }
                        val heroSubtitle = if (snap.vpnState == SubState.RUNNING && activeServer != null) {
                            val pingStr = activeServer.pingMs?.let { "$it мс · " }.orEmpty()
                            "$pingStr${activeServer.protocol.badge} · ${activeServer.name}"
                        } else if (snap.probeStatus != null) {
                            snap.probeStatus
                        } else {
                            null
                        }

                        PcHeroStage(
                            state = snap.vpnState,
                            title = heroTitle,
                            subtitle = heroSubtitle,
                            subtitleGlyph = if (heroSubtitle != null) LucideGlyphs.GLOBE else null,
                            onPowerClick = { vm.toggleVpn(onRequestVpnStart) },
                        ) {
                            Row(
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                if (cfg.servers.isNotEmpty()) {
                                    PcDarkActionButton(
                                        text = Str.pick(lang, "Подобрать лучший", "Pick fastest"),
                                        enabled = snap.probeStatus == null,
                                        onClick = vm::probeBestServer,
                                    )
                                }
                                if (cfg.servers.isNotEmpty() || cfg.subscriptions.isNotEmpty()) {
                                    PcDarkActionButton(
                                        text = "",
                                        glyph = LucideGlyphs.PLUS,
                                        modifier = Modifier.width(38.dp),
                                        onClick = { addExpanded = !addExpanded },
                                        accentHighlight = addExpanded,
                                    )
                                }
                            }
                        }
                    }

                    item {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .height(IntrinsicSize.Max),
                            horizontalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            PcModeTileCard(
                                title = Str.pick(lang, "Раздельный", "Split"),
                                detail = Str.pick(lang, "Только нужные сайты", "Only needed sites"),
                                iconGlyph = LucideGlyphs.BOLT,
                                selected = cfg.vpnMode == VpnMode.SPLIT,
                                onClick = { vm.setVpnMode(VpnMode.SPLIT) },
                                modifier = Modifier.weight(1f).fillMaxHeight(),
                            )
                            PcModeTileCard(
                                title = Str.pick(lang, "Весь трафик", "Full traffic"),
                                detail = Str.pick(lang, "Весь телефон через VPN", "All traffic via VPN"),
                                iconGlyph = LucideGlyphs.GLOBE,
                                selected = cfg.vpnMode == VpnMode.FULL,
                                onClick = { vm.setVpnMode(VpnMode.FULL) },
                                modifier = Modifier.weight(1f).fillMaxHeight(),
                            )
                        }
                    }

                    if (cfg.servers.isEmpty() || addExpanded) {
                        item {
                            BlokirovkaCard {
                                Text(
                                    text = if (cfg.servers.isEmpty()) {
                                        Str.pick(lang, "Добавить подключение", "Add connection")
                                    } else {
                                        Str.pick(lang, "Новый сервер или подписка", "New server or subscription")
                                    },
                                    fontSize = 15.sp,
                                    fontWeight = FontWeight.SemiBold,
                                    color = BlokirovkaColors.Text,
                                )
                                Spacer(Modifier.height(2.dp))
                                Text(
                                    text = Str.pick(
                                        lang,
                                        "вставьте ссылку подписки или ключ (vless, hy2, anytls, ssh, vmess, ss)",
                                        "paste subscription URL or key (vless, hy2, anytls, ssh, vmess, ss)",
                                    ),
                                    fontSize = 12.sp,
                                    color = BlokirovkaColors.TextFaint,
                                )
                                Spacer(Modifier.height(10.dp))
                                OutlinedTextField(
                                    value = input,
                                    onValueChange = { input = it },
                                    modifier = Modifier.fillMaxWidth(),
                                    maxLines = 4,
                                    label = { Text("https://… · vless:// · hy2://") },
                                )
                                Spacer(Modifier.height(10.dp))
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                ) {
                                    PillButton(
                                        text = Str.pick(lang, "Импорт", "Import"),
                                        glyph = LucideGlyphs.PLUS,
                                        enabled = !busy && input.isNotBlank(),
                                        onClick = {
                                            vm.importInput(input)
                                            input = ""
                                            addExpanded = false
                                        },
                                        modifier = Modifier.weight(1f),
                                    )
                                    PillButton(
                                        text = Str.pick(lang, "Из буфера", "From clipboard"),
                                        glyph = LucideGlyphs.CLIPBOARD,
                                        primary = false,
                                        enabled = !busy,
                                        onClick = {
                                            val cm = ctx.getSystemService(ClipboardManager::class.java)
                                            val clip = cm?.primaryClip?.getItemAt(0)?.coerceToText(ctx)?.toString().orEmpty()
                                            if (clip.isNotBlank()) {
                                                vm.importInput(clip)
                                                addExpanded = false
                                            }
                                        },
                                        modifier = Modifier.weight(1f),
                                    )
                                }
                                if (busy || snap.probeStatus != null) {
                                    Spacer(Modifier.height(10.dp))
                                    Row(verticalAlignment = Alignment.CenterVertically) {
                                        CircularProgressIndicator(modifier = Modifier.size(16.dp), strokeWidth = 2.dp)
                                        Spacer(Modifier.width(8.dp))
                                        Text(
                                            text = snap.probeStatus ?: Str.pick(lang, "Загружаю…", "Loading…"),
                                            fontSize = 12.5.sp,
                                        )
                                    }
                                }
                                message?.let { msg ->
                                    Spacer(Modifier.height(8.dp))
                                    Text(
                                        text = msg,
                                        fontSize = 12.5.sp,
                                        color = BlokirovkaColors.Danger,
                                        modifier = Modifier.clickable(onClick = vm::clearMessage),
                                    )
                                }
                            }
                        }
                    } else if (message != null || busy) {
                        item {
                            BlokirovkaCard(
                                modifier = if (message != null) Modifier.clickable(onClick = vm::clearMessage) else Modifier,
                                padding = PaddingValues(14.dp),
                            ) {
                                if (busy) {
                                    Row(verticalAlignment = Alignment.CenterVertically) {
                                        CircularProgressIndicator(modifier = Modifier.size(16.dp), strokeWidth = 2.dp)
                                        Spacer(Modifier.width(8.dp))
                                        Text(Str.pick(lang, "Обновляю…", "Refreshing…"), fontSize = 12.5.sp)
                                    }
                                }
                                message?.let { msg ->
                                    Text(msg, fontSize = 12.5.sp, color = BlokirovkaColors.Danger)
                                }
                            }
                        }
                    }

                    if (cfg.subscriptions.isNotEmpty()) {
                        item {
                            Column(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(top = 4.dp, bottom = 2.dp),
                                verticalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                cfg.subscriptions.forEach { sub ->
                                    val subServersCount = cfg.servers.count { it.subscriptionId == sub.id }
                                    Row(
                                        modifier = Modifier
                                            .fillMaxWidth()
                                            .padding(horizontal = 4.dp),
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        Text(
                                            text = sub.name,
                                            fontSize = 14.sp,
                                            fontWeight = FontWeight.SemiBold,
                                            color = BlokirovkaColors.TextDim,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                            modifier = Modifier.weight(1f, fill = false),
                                        )
                                        Spacer(Modifier.width(12.dp))
                                        Text(
                                            text = "$subServersCount",
                                            fontSize = 13.sp,
                                            fontWeight = FontWeight.Medium,
                                            color = BlokirovkaColors.TextFaint,
                                        )
                                        Spacer(Modifier.weight(1f))
                                        IconButton(
                                            enabled = snap.probeStatus == null && cfg.servers.isNotEmpty(),
                                            onClick = vm::probeBestServer,
                                            modifier = Modifier.size(40.dp),
                                        ) {
                                            LucideIcon(
                                                LucideGlyphs.BOLT,
                                                tint = if (snap.probeStatus == null) BlokirovkaColors.TextDim else BlokirovkaColors.Accent,
                                                size = 20.dp,
                                            )
                                        }
                                        IconButton(
                                            enabled = !busy,
                                            onClick = vm::refreshSubscriptions,
                                            modifier = Modifier.size(40.dp),
                                        ) {
                                            LucideIcon(LucideGlyphs.REFRESH, tint = BlokirovkaColors.TextDim, size = 20.dp)
                                        }
                                        IconButton(
                                            onClick = { vm.removeSubscription(sub.id) },
                                            modifier = Modifier.size(40.dp),
                                        ) {
                                            LucideIcon(LucideGlyphs.TRASH, tint = BlokirovkaColors.TextFaint, size = 19.dp)
                                        }
                                    }
                                }
                            }
                        }
                    }

                    itemsIndexed(cfg.servers, key = { idx, srv -> "${srv.id}_$idx" }) { _, srv ->
                        val selected = if (isAutoSelected) srv.id == activeServer?.id else srv.id == cfg.selectedServerId
                        val cardBg = if (selected) BlokirovkaColors.ActiveCard else BlokirovkaColors.Card
                        BlokirovkaCard(
                            modifier = Modifier
                                .clip(RoundedCornerShape(18.dp))
                                .skinClickable { vm.selectServer(srv.id) },
                            containerColor = cardBg,
                            padding = PaddingValues(start = 14.dp, end = 8.dp, top = 11.dp, bottom = 11.dp),
                        ) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Surface(
                                    shape = RoundedCornerShape(8.dp),
                                    color = if (selected) BlokirovkaColors.ActiveControl else Color(0xFF181C26),
                                ) {
                                    Text(
                                        text = srv.protocol.badge,
                                        fontSize = 10.sp,
                                        fontWeight = FontWeight.SemiBold,
                                        color = if (selected) BlokirovkaColors.Ok else BlokirovkaColors.TextDim,
                                        modifier = Modifier.padding(horizontal = 7.dp, vertical = 4.dp),
                                    )
                                }
                                Spacer(Modifier.width(10.dp))
                                Column(modifier = Modifier.weight(1f)) {
                                    Text(
                                        text = srv.name,
                                        fontSize = 14.sp,
                                        fontWeight = FontWeight.SemiBold,
                                        color = if (selected) BlokirovkaColors.Ok else BlokirovkaColors.Text,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                    Spacer(Modifier.height(1.dp))
                                    Text(
                                        text = "${srv.host}:${srv.port}",
                                        fontSize = 11.sp,
                                        color = BlokirovkaColors.TextFaint,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                                Spacer(Modifier.width(6.dp))
                                Row(verticalAlignment = Alignment.CenterVertically) {
                                    val ms = srv.pingMs
                                    if (ms != null) {
                                        val pingColor = when {
                                            ms < 180 -> BlokirovkaColors.Ok
                                            ms < 450 -> BlokirovkaColors.Warn
                                            else -> BlokirovkaColors.Danger
                                        }
                                        Surface(
                                            shape = RoundedCornerShape(999.dp),
                                            color = pingColor.copy(alpha = 0.14f),
                                        ) {
                                            Text(
                                                text = "$ms ${Str.pick(lang, "мс", "ms")}",
                                                fontSize = 11.sp,
                                                fontWeight = FontWeight.SemiBold,
                                                color = pingColor,
                                                modifier = Modifier.padding(horizontal = 8.dp, vertical = 3.dp),
                                            )
                                        }
                                    } else {
                                        Text(
                                            text = "—",
                                            fontSize = 12.sp,
                                            color = BlokirovkaColors.TextFaint,
                                            modifier = Modifier.padding(horizontal = 6.dp),
                                        )
                                    }
                                    if (selected) {
                                        Spacer(Modifier.width(6.dp))
                                        LucideIcon(LucideGlyphs.CHECK, tint = BlokirovkaColors.Ok, size = 16.dp)
                                    }
                                    IconButton(
                                        onClick = { vm.removeServer(srv.id) },
                                        modifier = Modifier.size(34.dp),
                                    ) {
                                        LucideIcon(LucideGlyphs.TRASH, tint = BlokirovkaColors.TextFaint, size = 15.dp)
                                    }
                                }
                            }
                        }
                    }
                }

                1 -> {
                    item {
                        BlokirovkaCard {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.SpaceBetween,
                            ) {
                                Column(modifier = Modifier.weight(1f)) {
                                    Text(
                                        text = "${Str.pick(lang, "Исключения программ", "Excluded apps")} (${cfg.excludedPackages.size})",
                                        fontSize = 15.sp,
                                        fontWeight = FontWeight.SemiBold,
                                        color = BlokirovkaColors.Text,
                                    )
                                    Text(
                                        text = Str.pick(lang, "Идут напрямую (банки, игры, госсервисы)", "Go directly (banks, games)"),
                                        fontSize = 12.sp,
                                        color = BlokirovkaColors.TextFaint,
                                    )
                                }
                                if (cfg.excludedPackages.isNotEmpty()) {
                                    IconButton(onClick = vm::clearExcludedApps) {
                                        LucideIcon(LucideGlyphs.CLOSE, tint = BlokirovkaColors.Danger, size = 18.dp)
                                    }
                                }
                            }
                            Spacer(Modifier.height(10.dp))
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                PillButton(
                                    text = Str.pick(lang, "Выбрать приложения", "Choose apps"),
                                    icon = Icons.Rounded.Apps,
                                    primary = false,
                                    onClick = {
                                        vm.loadInstalledApps()
                                        showAppsDialog = true
                                    },
                                    modifier = Modifier.weight(1f),
                                )
                                PillButton(
                                    text = Str.pick(lang, "Банки и игры", "Banks & games"),
                                    primary = false,
                                    onClick = vm::applyRecommendedApps,
                                )
                            }
                            if (cfg.excludedPackages.isNotEmpty()) {
                                Spacer(Modifier.height(10.dp))
                                FlowRow(
                                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                                    verticalArrangement = Arrangement.spacedBy(6.dp),
                                ) {
                                    for (pkg in cfg.excludedPackages.take(20)) {
                                        Surface(
                                            shape = RoundedCornerShape(10.dp),
                                            color = BlokirovkaColors.BgRaised,
                                            modifier = Modifier.clickable { vm.toggleExcludedApp(pkg) },
                                        ) {
                                            Row(
                                                modifier = Modifier.padding(horizontal = 9.dp, vertical = 5.dp),
                                                verticalAlignment = Alignment.CenterVertically,
                                            ) {
                                                Text(pkg, fontSize = 11.5.sp, color = BlokirovkaColors.TextDim)
                                                Spacer(Modifier.width(5.dp))
                                                LucideIcon(LucideGlyphs.CLOSE, tint = BlokirovkaColors.TextFaint, size = 12.dp)
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    item {
                        BlokirovkaCard {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.SpaceBetween,
                            ) {
                                Text(
                                    text = "${Str.pick(lang, "Домены в VPN", "Domains in VPN")} (${cfg.splitDomains.size})",
                                    fontSize = 15.sp,
                                    fontWeight = FontWeight.SemiBold,
                                    color = BlokirovkaColors.Text,
                                )
                                if (cfg.splitDomains.isNotEmpty()) {
                                    PcDarkActionButton(
                                        text = Str.pick(lang, "Очистить", "Clear"),
                                        onClick = vm::clearSplitDomains,
                                    )
                                }
                            }
                            Spacer(Modifier.height(8.dp))
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                OutlinedTextField(
                                    value = newDomainInput,
                                    onValueChange = { newDomainInput = it },
                                    singleLine = true,
                                    modifier = Modifier.weight(1f),
                                    label = { Text(Str.pick(lang, "Добавить домен", "Add domain")) },
                                )
                                PillButton(
                                    text = Str.pick(lang, "Добавить", "Add"),
                                    enabled = newDomainInput.isNotBlank(),
                                    onClick = {
                                        vm.addSplitDomain(newDomainInput)
                                        newDomainInput = ""
                                    },
                                )
                            }
                            Spacer(Modifier.height(8.dp))
                            OutlinedTextField(
                                value = domainSearch,
                                onValueChange = { domainSearch = it },
                                singleLine = true,
                                modifier = Modifier.fillMaxWidth(),
                                label = { Text(Str.pick(lang, "Поиск", "Search")) },
                            )
                            Spacer(Modifier.height(10.dp))
                            val visibleDomains = remember(cfg.splitDomains, domainSearch) {
                                val q = domainSearch.trim().lowercase()
                                if (q.isEmpty()) cfg.splitDomains else cfg.splitDomains.filter { it.contains(q) }
                            }
                            if (visibleDomains.isEmpty()) {
                                Text(
                                    text = Str.pick(lang, "Список пуст", "List is empty"),
                                    fontSize = 12.5.sp,
                                    color = BlokirovkaColors.TextFaint,
                                )
                            } else {
                                FlowRow(
                                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                                    verticalArrangement = Arrangement.spacedBy(6.dp),
                                ) {
                                    for (dom in visibleDomains) {
                                        Surface(
                                            shape = RoundedCornerShape(10.dp),
                                            color = BlokirovkaColors.BgRaised,
                                            modifier = Modifier.clickable { vm.removeSplitDomain(dom) },
                                        ) {
                                            Row(
                                                modifier = Modifier.padding(horizontal = 9.dp, vertical = 5.dp),
                                                verticalAlignment = Alignment.CenterVertically,
                                            ) {
                                                Text(dom, fontSize = 12.sp, color = BlokirovkaColors.TextDim)
                                                Spacer(Modifier.width(5.dp))
                                                LucideIcon(LucideGlyphs.CLOSE, tint = BlokirovkaColors.TextFaint, size = 12.dp)
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                else -> {
                    item {
                        BlokirovkaCard {
                            Text(
                                text = Str.pick(lang, "Параметры VPN", "VPN parameters"),
                                fontSize = 15.sp,
                                fontWeight = FontWeight.SemiBold,
                                color = BlokirovkaColors.Text,
                            )
                            Spacer(Modifier.height(10.dp))
                            val (dotCol, statusText) = when (snap.vpnState) {
                                SubState.RUNNING -> BlokirovkaColors.Ok to Str.pick(lang, "Туннель работает", "Tunnel active")
                                SubState.STARTING -> BlokirovkaColors.Warn to Str.pick(lang, "Туннель запускается", "Starting tunnel")
                                SubState.ERROR -> BlokirovkaColors.Danger to Str.pick(lang, "Туннель не отвечает", "Tunnel failed")
                                SubState.OFF -> BlokirovkaColors.TextFaint to Str.pick(lang, "VPN выключен", "VPN off")
                            }
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.SpaceBetween,
                            ) {
                                Text(
                                    text = Str.pick(lang, "Проверка туннеля", "Tunnel check"),
                                    fontSize = 13.sp,
                                    color = BlokirovkaColors.TextFaint,
                                )
                                Row(verticalAlignment = Alignment.CenterVertically) {
                                    StatusDot(dotCol)
                                    Spacer(Modifier.width(6.dp))
                                    Text(statusText, fontSize = 13.sp, color = dotCol, fontWeight = FontWeight.Medium)
                                }
                            }
                            HorizontalDivider(modifier = Modifier.padding(vertical = 10.dp), color = BlokirovkaColors.Stroke)
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.SpaceBetween,
                            ) {
                                Text(
                                    text = Str.pick(lang, "Локальная сеть и .ru", "LAN & .ru domains"),
                                    fontSize = 13.sp,
                                    color = BlokirovkaColors.TextFaint,
                                )
                                Text(
                                    text = Str.pick(lang, "Всегда напрямую", "Always direct"),
                                    fontSize = 13.sp,
                                    color = BlokirovkaColors.Ok,
                                )
                            }
                        }
                    }
                }
            }
                }
            }
        }
    }

    if (showAppsDialog) {
        val filtered = remember(installedApps, appFilter) {
            val q = appFilter.trim().lowercase()
            if (q.isEmpty()) installedApps else installedApps.filter {
                it.label.lowercase().contains(q) || it.packageName.lowercase().contains(q)
            }
        }
        AlertDialog(
            onDismissRequest = { showAppsDialog = false },
            containerColor = BlokirovkaColors.Card,
            title = {
                Text(Str.pick(lang, "Приложения напрямую (без TUN)", "Bypass VPN (Direct apps)"))
            },
            text = {
                Column(modifier = Modifier.fillMaxWidth()) {
                    PillButton(
                        text = Str.pick(lang, "Исключить банки и игры", "Exclude banks & games"),
                        primary = false,
                        onClick = vm::applyRecommendedApps,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    Spacer(Modifier.height(8.dp))
                    OutlinedTextField(
                        value = appFilter,
                        onValueChange = { appFilter = it },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                        label = { Text(Str.pick(lang, "Поиск", "Search")) },
                    )
                    Spacer(Modifier.height(8.dp))
                    LazyColumn(modifier = Modifier.height(290.dp)) {
                        items(filtered, key = { it.packageName }) { app ->
                            val checked = app.packageName in cfg.excludedPackages
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clickable { vm.toggleExcludedApp(app.packageName) }
                                    .padding(vertical = 6.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Checkbox(
                                    checked = checked,
                                    onCheckedChange = { vm.toggleExcludedApp(app.packageName) },
                                )
                                Spacer(Modifier.width(6.dp))
                                Column(modifier = Modifier.weight(1f)) {
                                    Text(app.label, color = BlokirovkaColors.Text, fontSize = 13.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                    Text(app.packageName, color = BlokirovkaColors.TextFaint, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                }
                            }
                        }
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = { showAppsDialog = false }) {
                    Text(Str.pick(lang, "Готово", "Done"))
                }
            },
        )
    }
}

private fun formatBytes(bytes: Long): String {
    if (bytes < 1024) return "$bytes Б"
    val kb = bytes / 1024.0
    if (kb < 1024) return "${"%.1f".format(kb)} КБ"
    val mb = kb / 1024.0
    if (mb < 1024) return "${"%.1f".format(mb)} МБ"
    return "${"%.2f".format(mb / 1024.0)} ГБ"
}
