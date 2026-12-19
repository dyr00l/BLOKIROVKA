package com.blokirovka.feature.bypass

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import kotlinx.coroutines.launch
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.blokirovka.core.model.SubState
import com.blokirovka.core.ui.BlokirovkaCard
import com.blokirovka.core.ui.BlokirovkaColors
import com.blokirovka.core.ui.BlokirovkaScreenScaffold
import com.blokirovka.core.ui.LocalDockInset
import com.blokirovka.core.ui.rememberSessionPager
import com.blokirovka.core.ui.BlokirovkaSwitch
import com.blokirovka.core.ui.LucideGlyphs
import com.blokirovka.core.ui.PcDarkActionButton
import com.blokirovka.core.ui.PcHeroStage
import com.blokirovka.core.ui.PcModeTileCard
import com.blokirovka.core.ui.PcSubTabs
import com.blokirovka.core.ui.ScreenHeader
import com.blokirovka.core.ui.Str
import org.koin.androidx.compose.koinViewModel

@Composable
fun TgwsScreen(
    onRequestVpnStart: () -> Unit = {},
    vm: BypassViewModel = koinViewModel(),
) {
    val dockInset = LocalDockInset.current
    val cfg by vm.config.collectAsStateWithLifecycle()
    val snap by vm.snapshot.collectAsStateWithLifecycle()
    val lang = cfg.language
    val ctx = LocalContext.current

    val pagerState = rememberSessionPager(vm.tgwsTab, 2) { vm.tgwsTab = it }
    val scope = androidx.compose.runtime.rememberCoroutineScope()
    var tgPortInput by rememberSaveable(cfg.tgwsPort) { mutableStateOf(cfg.tgwsPort.toString()) }
    var workerInput by rememberSaveable(cfg.tgwsWorkerDomain) { mutableStateOf(cfg.tgwsWorkerDomain) }
    var copyFeedback by remember { mutableStateOf<String?>(null) }

    val tgUri = remember(cfg.tgwsPort, cfg.tgwsSecret) {
        vm.telegramProxyUri(cfg.tgwsPort, cfg.tgwsSecret)
    }

    val auraColor = when (snap.tgwsState) {
        SubState.ERROR -> BlokirovkaColors.Danger
        SubState.STARTING -> BlokirovkaColors.Warn
        else -> BlokirovkaColors.Ok
    }
    val auraAlpha = when (snap.tgwsState) {
        SubState.RUNNING -> 0.25f
        SubState.STARTING, SubState.ERROR -> 0.22f
        SubState.OFF -> 0.14f
    }

    val presetTitle = when (cfg.tgwsPreset) {
        "eco" -> Str.pick(lang, "Экономный", "Eco")
        "fast" -> Str.pick(lang, "Быстрый", "Fast")
        else -> Str.pick(lang, "Оптимальный", "Optimal")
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
                    title = "TgWsProxy",
                    subtitle = "${Str.pick(lang, "Активных", "Active")}: ${snap.tgwsActiveConns}    ${Str.pick(lang, "Всего", "Total")}: ${snap.tgwsTotalConns}",
                )

                PcSubTabs(
                    tabs = listOf(
                        Str.pick(lang, "Подключение", "Connection"),
                        Str.pick(lang, "Настройка", "Settings"),
                    ),
                    selectedIndex = pagerState.currentPage,
                    onSelect = { idx -> scope.launch { pagerState.animateScrollToPage(idx) } },
                )

                if (snap.tgwsState == SubState.ERROR && snap.errorMessage != null) {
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
                modifier = Modifier.weight(1f).fillMaxWidth(),
            ) { page ->
                LazyColumn(
                    modifier = Modifier.fillMaxSize(),
                    contentPadding = PaddingValues(start = 20.dp, end = 20.dp, top = 2.dp, bottom = 16.dp + dockInset),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    if (page == 0) {
                item {
                    val heroTitle = when (snap.tgwsState) {
                        SubState.RUNNING -> Str.pick(lang, "Подключено", "Connected")
                        SubState.STARTING -> Str.pick(lang, "Запускаю…", "Starting…")
                        SubState.ERROR -> Str.pick(lang, "Ошибка запуска", "Failed to start")
                        SubState.OFF -> Str.pick(lang, "Отключено", "Disconnected")
                    }
                    val activeSubtitle = if (snap.tgwsState == SubState.RUNNING) {
                        "$presetTitle · 127.0.0.1:${snap.tgwsPort}"
                    } else {
                        null
                    }
                    PcHeroStage(
                        state = snap.tgwsState,
                        title = heroTitle,
                        subtitle = activeSubtitle,
                        subtitleGlyph = if (activeSubtitle != null) LucideGlyphs.BOLT else null,
                        onPowerClick = { vm.toggleTgws(onRequestVpnStart) },
                    ) {
                        Row(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            PcDarkActionButton(
                                text = Str.pick(lang, "Добавить в Telegram", "Add to Telegram"),
                                modifier = Modifier.weight(1f, fill = false),
                                onClick = {
                                    val intent = Intent(Intent.ACTION_VIEW, Uri.parse(tgUri))
                                    runCatching { ctx.startActivity(intent) }
                                },
                            )
                            PcDarkActionButton(
                                text = "",
                                customIcon = { tint ->
                                    com.blokirovka.core.ui.CopyIcon(tint = tint, size = 15.dp)
                                },
                                modifier = Modifier.width(38.dp),
                                onClick = {
                                    val cm = ctx.getSystemService(ClipboardManager::class.java)
                                    cm?.setPrimaryClip(ClipData.newPlainText("BLOKIROVKA Telegram Proxy", tgUri))
                                    copyFeedback = Str.pick(lang, "Ссылка скопирована", "Link copied")
                                },
                            )
                        }
                        copyFeedback?.let { fb ->
                            Spacer(Modifier.height(6.dp))
                            Text(fb, fontSize = 12.sp, color = BlokirovkaColors.Ok)
                        }
                    }
                }

                // Три карточки пресетов 1-в-1 с `src/ui/tgws.rs`: Экономный / Оптимальный / Быстрый.
                item {
                    Column(
                        modifier = Modifier.fillMaxWidth(),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        com.blokirovka.core.ui.PcOverviewCard(
                            title = Str.pick(lang, "Экономный", "Eco"),
                            detail = Str.pick(lang, "64 КБ · 2 потока", "64 KB · 2 streams"),
                            state = if (cfg.tgwsPreset == "eco") SubState.RUNNING else SubState.OFF,
                            iconGlyph = LucideGlyphs.SHIELD,
                            onToggle = { vm.setTgwsPreset("eco") },
                        )
                        com.blokirovka.core.ui.PcOverviewCard(
                            title = Str.pick(lang, "Оптимальный", "Optimal"),
                            detail = Str.pick(lang, "128 КБ · 2 потока", "128 KB · 2 streams"),
                            state = if (cfg.tgwsPreset == "optimal") SubState.RUNNING else SubState.OFF,
                            iconGlyph = LucideGlyphs.BOLT,
                            onToggle = { vm.setTgwsPreset("optimal") },
                        )
                        com.blokirovka.core.ui.PcOverviewCard(
                            title = Str.pick(lang, "Быстрый", "Fast"),
                            detail = Str.pick(lang, "256 КБ · 4 потока", "256 KB · 4 streams"),
                            state = if (cfg.tgwsPreset == "fast") SubState.RUNNING else SubState.OFF,
                            iconGlyph = LucideGlyphs.ROCKET,
                            onToggle = { vm.setTgwsPreset("fast") },
                        )
                    }
                }
            } else {
                item {
                    BlokirovkaCard {
                        Text(
                            text = Str.pick(lang, "Свой домен Cloudflare Worker", "Custom Cloudflare Worker domain"),
                            fontSize = 15.sp,
                            fontWeight = FontWeight.SemiBold,
                            color = BlokirovkaColors.Text,
                        )
                        Spacer(Modifier.height(8.dp))
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            OutlinedTextField(
                                value = workerInput,
                                onValueChange = {
                                    workerInput = it
                                    vm.setTgwsWorker(it)
                                },
                                isError = !vm.isWorkerInputValid(workerInput),
                                singleLine = true,
                                modifier = Modifier.weight(1f),
                                label = { Text("my-worker.workers.dev") },
                            )
                            if (workerInput.isNotBlank()) {
                                PcDarkActionButton(
                                    text = Str.pick(lang, "Очистить", "Clear"),
                                    onClick = {
                                        workerInput = ""
                                        vm.setTgwsWorker("")
                                    },
                                )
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
                                text = Str.pick(lang, "Локальный порт прокси", "Local proxy port"),
                                fontSize = 14.sp,
                                color = BlokirovkaColors.Text,
                                modifier = Modifier.weight(1f),
                            )
                            Spacer(Modifier.width(12.dp))
                            OutlinedTextField(
                                value = tgPortInput,
                                onValueChange = {
                                    tgPortInput = it.filter { char -> char in '0'..'9' }.take(5)
                                    vm.setTgwsPort(tgPortInput)
                                },
                                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                                isError = tgPortInput.toIntOrNull()?.let { it !in 1024..65535 } != false,
                                singleLine = true,
                                modifier = Modifier.width(110.dp),
                            )
                        }
                        HorizontalDivider(modifier = Modifier.padding(vertical = 10.dp), color = BlokirovkaColors.Stroke)
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Text(
                                text = Str.pick(lang, "Telegram через VPN при сбое прокси", "Use VPN if the Telegram proxy fails"),
                                fontSize = 13.5.sp,
                                color = BlokirovkaColors.TextDim,
                                modifier = Modifier.weight(1f),
                            )
                            BlokirovkaSwitch(
                                checked = cfg.tgwsUseVpnFallback,
                                onCheckedChange = vm::setTgwsVpnFallback,
                            )
                        }
                        Spacer(Modifier.height(10.dp))
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Text(
                                text = Str.pick(
                                    lang,
                                    "На мобильной сети переключать Telegram на VPN",
                                    "Auto-VPN for Telegram on mobile",
                                ),
                                fontSize = 13.5.sp,
                                color = BlokirovkaColors.TextDim,
                                modifier = Modifier.weight(1f).padding(end = 8.dp),
                            )
                            BlokirovkaSwitch(
                                checked = cfg.autoVpnTelegramOnMobile,
                                onCheckedChange = vm::setAutoVpnTelegramOnMobile,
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
