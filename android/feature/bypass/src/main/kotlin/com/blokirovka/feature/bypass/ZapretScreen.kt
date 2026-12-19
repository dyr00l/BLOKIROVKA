package com.blokirovka.feature.bypass

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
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
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.blokirovka.core.model.DpiPresets
import com.blokirovka.core.model.SubState
import com.blokirovka.core.ui.BlokirovkaCard
import com.blokirovka.core.ui.BlokirovkaColors
import com.blokirovka.core.ui.BlokirovkaScreenScaffold
import com.blokirovka.core.ui.LucideGlyphs
import com.blokirovka.core.ui.LucideIcon
import com.blokirovka.core.ui.PcDarkActionButton
import com.blokirovka.core.ui.PcHeroStage
import com.blokirovka.core.ui.PcSubTabs
import com.blokirovka.core.ui.PillButton
import com.blokirovka.core.ui.ScreenHeader
import com.blokirovka.core.ui.Str
import com.blokirovka.core.ui.skinClickable
import org.koin.androidx.compose.koinViewModel

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ZapretScreen(
    onRequestVpnStart: () -> Unit = {},
    vm: BypassViewModel = koinViewModel(),
) {
    val cfg by vm.config.collectAsStateWithLifecycle()
    val snap by vm.snapshot.collectAsStateWithLifecycle()
    val lang = cfg.language
    val isEn = Str.isEnglish(lang)

    val pagerState = androidx.compose.foundation.pager.rememberPagerState(pageCount = { 3 })
    val scope = androidx.compose.runtime.rememberCoroutineScope()
    var customArgsInput by remember(cfg.dpiCustomArgs) { mutableStateOf(cfg.dpiCustomArgs) }
    var newDomainInput by remember { mutableStateOf("") }
    var domainSearch by remember { mutableStateOf("") }

    LaunchedEffect(cfg.dpiCustomArgs) { customArgsInput = cfg.dpiCustomArgs }

    val effectivePresetId = if (snap.dpiState == SubState.RUNNING && snap.activeDpiPreset != null) {
        snap.activeDpiPreset!!
    } else {
        cfg.dpiPresetId
    }
    val currentPreset = DpiPresets.find(effectivePresetId)
    val currentName = if (isEn) currentPreset.nameEn else currentPreset.nameRu

    val auraColor = when (snap.dpiState) {
        SubState.ERROR -> BlokirovkaColors.Danger
        SubState.STARTING -> BlokirovkaColors.Warn
        else -> BlokirovkaColors.Ok
    }
    val auraAlpha = when (snap.dpiState) {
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
                    title = "Zapret",
                    subtitle = "${Str.pick(lang, "Доменов", "Domains")}: ${cfg.dpiDomains.size}    ByeDPI",
                )

                PcSubTabs(
                    tabs = listOf(
                        Str.pick(lang, "Обход", "Bypass"),
                        Str.pick(lang, "Домены", "Domains"),
                        Str.pick(lang, "Настройки", "Settings"),
                    ),
                    selectedIndex = pagerState.currentPage,
                    onSelect = { idx -> scope.launch { pagerState.animateScrollToPage(idx) } },
                )

                if (snap.dpiState == SubState.ERROR && snap.errorMessage != null) {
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
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    when (page) {
                0 -> {
                    item {
                        val heroTitle = when (snap.dpiState) {
                            SubState.RUNNING -> Str.pick(lang, "Подключено", "Connected")
                            SubState.STARTING -> Str.pick(lang, "Подключаю…", "Connecting…")
                            SubState.ERROR -> Str.pick(lang, "Ошибка запуска", "Failed to start")
                            SubState.OFF -> Str.pick(lang, "Отключено", "Disconnected")
                        }
                        val heroSub = if (snap.probeStatus != null) {
                            snap.probeStatus
                        } else if (snap.dpiState == SubState.RUNNING || snap.dpiState == SubState.STARTING) {
                            currentName
                        } else {
                            null
                        }
                        PcHeroStage(
                            state = snap.dpiState,
                            title = heroTitle,
                            subtitle = heroSub,
                            subtitleGlyph = if (heroSub != null) LucideGlyphs.SHIELD else null,
                            onPowerClick = { vm.toggleDpi(onRequestVpnStart) },
                        ) {
                            PcDarkActionButton(
                                text = if (snap.probeStatus != null) {
                                    Str.pick(lang, "Подбираю…", "Picking…")
                                } else {
                                    Str.pick(lang, "Подобрать лучший", "Find best")
                                },
                                enabled = snap.probeStatus == null,
                                onClick = vm::probeDpi,
                            )
                        }
                    }

                    item {
                        BlokirovkaCard {
                            Text(
                                text = Str.pick(lang, "Профили", "Profiles"),
                                fontSize = 15.sp,
                                fontWeight = FontWeight.SemiBold,
                                color = BlokirovkaColors.Text,
                            )
                            Spacer(Modifier.height(10.dp))
                            val rows = DpiPresets.all.chunked(2)
                            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                for (pair in rows) {
                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                                    ) {
                                        for (preset in pair) {
                                            val selected = effectivePresetId == preset.id
                                            val ms = snap.dpiProbeResults[preset.id]
                                            val fill = if (selected) BlokirovkaColors.ActiveCard else BlokirovkaColors.BgRaised
                                            Surface(
                                                modifier = Modifier
                                                    .weight(1f)
                                                    .clip(RoundedCornerShape(12.dp))
                                                    .skinClickable { vm.selectDpiPreset(preset.id) },
                                                shape = RoundedCornerShape(12.dp),
                                                color = fill,
                                            ) {
                                                Column(
                                                    modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
                                                ) {
                                                    Row(
                                                        modifier = Modifier.fillMaxWidth(),
                                                        verticalAlignment = Alignment.CenterVertically,
                                                        horizontalArrangement = Arrangement.SpaceBetween,
                                                    ) {
                                                        Text(
                                                            text = if (isEn) preset.nameEn else preset.nameRu,
                                                            fontSize = 13.sp,
                                                            fontWeight = FontWeight.Medium,
                                                            color = if (selected) BlokirovkaColors.Ok else BlokirovkaColors.TextDim,
                                                            maxLines = 1,
                                                            overflow = TextOverflow.Ellipsis,
                                                            modifier = Modifier.weight(1f),
                                                        )
                                                        if (ms != null) {
                                                            Spacer(Modifier.width(4.dp))
                                                            Text(
                                                                text = "${ms}мс",
                                                                fontSize = 10.5.sp,
                                                                color = BlokirovkaColors.Ok,
                                                            )
                                                        }
                                                    }
                                                    Spacer(Modifier.height(2.dp))
                                                    Text(
                                                        text = if (isEn) preset.descriptionEn else preset.descriptionRu,
                                                        fontSize = 11.sp,
                                                        color = BlokirovkaColors.TextFaint,
                                                        maxLines = 2,
                                                        overflow = TextOverflow.Ellipsis,
                                                    )
                                                }
                                            }
                                        }
                                        if (pair.size == 1) {
                                            Spacer(Modifier.weight(1f))
                                        }
                                    }
                                }
                            }

                            if (effectivePresetId == DpiPresets.CUSTOM_ID) {
                                Spacer(Modifier.height(12.dp))
                                OutlinedTextField(
                                    value = customArgsInput,
                                    onValueChange = { customArgsInput = it },
                                    modifier = Modifier.fillMaxWidth(),
                                    singleLine = true,
                                    label = { Text(Str.pick(lang, "Аргументы ciadpi", "ciadpi flags")) },
                                    placeholder = { Text("-r-8+se -d1") },
                                )
                                Spacer(Modifier.height(8.dp))
                                PillButton(
                                    text = Str.pick(lang, "Применить аргументы", "Apply flags"),
                                    primary = false,
                                    onClick = { vm.setDpiCustomArgs(customArgsInput) },
                                    modifier = Modifier.fillMaxWidth(),
                                )
                            }
                        }
                    }
                }

                1 -> {
                    item {
                        BlokirovkaCard {
                            Text(
                                text = Str.pick(lang, "Добавить домен", "Add domain"),
                                fontSize = 15.sp,
                                fontWeight = FontWeight.SemiBold,
                                color = BlokirovkaColors.Text,
                            )
                            Text(
                                text = Str.pick(lang, "несколько через пробел или запятую", "several separated by space or comma"),
                                fontSize = 12.sp,
                                color = BlokirovkaColors.TextFaint,
                            )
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
                                    label = { Text("youtube.com, discord.com") },
                                )
                                PillButton(
                                    text = Str.pick(lang, "Добавить", "Add"),
                                    enabled = newDomainInput.isNotBlank(),
                                    onClick = {
                                        vm.addDpiDomain(newDomainInput)
                                        newDomainInput = ""
                                    },
                                )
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
                                    text = "${Str.pick(lang, "Домены", "Domains")} (${cfg.dpiDomains.size})",
                                    fontSize = 15.sp,
                                    fontWeight = FontWeight.SemiBold,
                                    color = BlokirovkaColors.Text,
                                )
                                PcDarkActionButton(
                                    text = Str.pick(lang, "По умолчанию", "Defaults"),
                                    onClick = vm::resetDpiDomains,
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
                            val visible = remember(cfg.dpiDomains, domainSearch) {
                                val q = domainSearch.trim().lowercase()
                                if (q.isEmpty()) cfg.dpiDomains else cfg.dpiDomains.filter { it.contains(q) }
                            }
                            if (visible.isEmpty()) {
                                Text(
                                    text = Str.pick(lang, "Список доменов пуст", "Domain list is empty"),
                                    fontSize = 12.5.sp,
                                    color = BlokirovkaColors.TextFaint,
                                )
                            } else {
                                FlowRow(
                                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                                    verticalArrangement = Arrangement.spacedBy(6.dp),
                                ) {
                                    for (dom in visible) {
                                        Surface(
                                            shape = RoundedCornerShape(10.dp),
                                            color = BlokirovkaColors.BgRaised,
                                            modifier = Modifier.clickable { vm.removeDpiDomain(dom) },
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
                                text = Str.pick(lang, "Свой профиль ByeDPI", "Custom ByeDPI flags"),
                                fontSize = 15.sp,
                                fontWeight = FontWeight.SemiBold,
                                color = BlokirovkaColors.Text,
                            )
                            Spacer(Modifier.height(4.dp))
                            Text(
                                text = Str.pick(
                                    lang,
                                    "Используется при выборе профиля «Свой (аргументы)»",
                                    "Used when the Custom profile is selected",
                                ),
                                fontSize = 12.sp,
                                color = BlokirovkaColors.TextFaint,
                            )
                            Spacer(Modifier.height(10.dp))
                            OutlinedTextField(
                                value = customArgsInput,
                                onValueChange = { customArgsInput = it },
                                singleLine = true,
                                modifier = Modifier.fillMaxWidth(),
                                label = { Text("ciadpi") },
                                placeholder = { Text("-r-8+se -d1") },
                            )
                            Spacer(Modifier.height(10.dp))
                            PillButton(
                                text = Str.pick(lang, "Сохранить и выбрать", "Save & select"),
                                primary = false,
                                onClick = {
                                    vm.setDpiCustomArgs(customArgsInput)
                                    vm.selectDpiPreset(DpiPresets.CUSTOM_ID)
                                },
                                modifier = Modifier.fillMaxWidth(),
                            )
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
                                    text = Str.pick(lang, "Сохранённые по сетям", "Saved per network"),
                                    fontSize = 15.sp,
                                    fontWeight = FontWeight.SemiBold,
                                    color = BlokirovkaColors.Text,
                                )
                                if (cfg.bestDpiByNetwork.isNotEmpty()) {
                                    PcDarkActionButton(
                                        text = Str.pick(lang, "Сбросить", "Reset"),
                                        onClick = vm::clearBestDpiByNetwork,
                                    )
                                }
                            }
                            Spacer(Modifier.height(8.dp))
                            if (cfg.bestDpiByNetwork.isEmpty()) {
                                Text(
                                    text = Str.pick(lang, "Пока нет — запустите «Подобрать лучший».", "None yet - run Find best."),
                                    fontSize = 12.5.sp,
                                    color = BlokirovkaColors.TextFaint,
                                )
                            } else {
                                cfg.bestDpiByNetwork.entries.forEachIndexed { idx, (net, presetId) ->
                                    if (idx > 0) {
                                        HorizontalDivider(modifier = Modifier.padding(vertical = 8.dp), color = BlokirovkaColors.Stroke)
                                    }
                                    val p = DpiPresets.find(presetId)
                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        horizontalArrangement = Arrangement.SpaceBetween,
                                    ) {
                                        Text(net, fontSize = 12.5.sp, fontFamily = FontFamily.Monospace, color = BlokirovkaColors.TextDim)
                                        Text(if (isEn) p.nameEn else p.nameRu, fontSize = 12.5.sp, color = BlokirovkaColors.Ok)
                                    }
                                }
                            }
                        }
                    }
                }
            }
                }
            }
        }
    }
}
