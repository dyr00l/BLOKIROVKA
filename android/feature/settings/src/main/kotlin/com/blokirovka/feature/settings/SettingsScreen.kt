package com.blokirovka.feature.settings

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.net.Uri
import android.os.PowerManager
import android.provider.Settings
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.BatteryChargingFull
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.DeleteSweep
import androidx.compose.material.icons.rounded.Widgets
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import kotlinx.coroutines.launch
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.blokirovka.core.model.AppLanguage
import com.blokirovka.core.model.NavBarStyle
import com.blokirovka.core.ui.BlokirovkaCard
import com.blokirovka.core.ui.BlokirovkaColors
import com.blokirovka.core.ui.BlokirovkaScreenScaffold
import com.blokirovka.core.ui.LocalDockInset
import com.blokirovka.core.ui.rememberSessionPager
import com.blokirovka.core.ui.BlokirovkaSwitch
import com.blokirovka.core.ui.PcSubTabs
import com.blokirovka.core.ui.PillButton
import com.blokirovka.core.ui.ScreenHeader
import com.blokirovka.core.ui.SegmentedPillRow
import com.blokirovka.core.ui.StatusDot
import com.blokirovka.core.ui.Str
import org.koin.androidx.compose.koinViewModel

@Composable
fun SettingsScreen(
    onRequestAddQsTile: () -> Unit = {},
    vm: SettingsViewModel = koinViewModel(),
) {
    val dockInset = LocalDockInset.current
    val cfg by vm.config.collectAsStateWithLifecycle()
    val snap by vm.snapshot.collectAsStateWithLifecycle()
    val lang = cfg.language
    val ctx = LocalContext.current
    val pm = ctx.getSystemService(PowerManager::class.java)
    var ignoringBattery by remember {
        androidx.compose.runtime.mutableStateOf(pm?.isIgnoringBatteryOptimizations(ctx.packageName) == true)
    }
    val lifecycleOwner = androidx.lifecycle.compose.LocalLifecycleOwner.current
    androidx.compose.runtime.DisposableEffect(lifecycleOwner, ctx) {
        val observer = androidx.lifecycle.LifecycleEventObserver { _, event ->
            if (event == androidx.lifecycle.Lifecycle.Event.ON_RESUME) {
                ignoringBattery = pm?.isIgnoringBatteryOptimizations(ctx.packageName) == true
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    val pagerState = rememberSessionPager(vm.settingsTab, 2) { vm.settingsTab = it }
    val scope = androidx.compose.runtime.rememberCoroutineScope()

    BlokirovkaScreenScaffold(
        auraColor = BlokirovkaColors.Accent,
        auraAlpha = 0.14f,
    ) {
        Column(modifier = Modifier.fillMaxSize()) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(start = 20.dp, end = 20.dp, top = 16.dp, bottom = 10.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                ScreenHeader(
                    eyebrow = "",
                    title = Str.pick(lang, "Настройки", "Settings"),
                )

                PcSubTabs(
                    tabs = listOf(
                        Str.pick(lang, "Основное", "General"),
                        Str.pick(lang, "Журнал", "Logs"),
                    ),
                    selectedIndex = pagerState.currentPage,
                    onSelect = { idx -> scope.launch { pagerState.animateScrollToPage(idx) } },
                )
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
                    BlokirovkaCard {
                        Text(
                            text = Str.pick(lang, "Язык интерфейса", "Interface language"),
                            fontSize = 15.sp,
                            fontWeight = FontWeight.SemiBold,
                            color = BlokirovkaColors.Text,
                        )
                        Spacer(Modifier.height(10.dp))
                        SegmentedPillRow(
                            items = listOf(
                                AppLanguage.SYSTEM to Str.pick(lang, "Системный", "System"),
                                AppLanguage.RU to "Русский",
                                AppLanguage.EN to "English",
                            ),
                            selected = cfg.language,
                            onSelect = vm::setLanguage,
                        )
                    }
                }

                item {
                    BlokirovkaCard {
                        Text(
                            text = Str.pick(lang, "Нижняя панель", "Navigation bar"),
                            fontSize = 15.sp,
                            fontWeight = FontWeight.SemiBold,
                            color = BlokirovkaColors.Text,
                        )
                        Spacer(Modifier.height(2.dp))
                        Text(
                            text = Str.pick(
                                lang,
                                "Плавающая с раскрытием или стандартная Android",
                                "Floating expandable dock or standard Android bar",
                            ),
                            fontSize = 12.sp,
                            color = BlokirovkaColors.TextFaint,
                        )
                        Spacer(Modifier.height(10.dp))
                        SegmentedPillRow(
                            items = listOf(
                                NavBarStyle.FLOATING to Str.pick(lang, "Плавающая", "Floating"),
                                NavBarStyle.STANDARD to Str.pick(lang, "Стандартная", "Standard"),
                            ),
                            selected = cfg.navBarStyle,
                            onSelect = vm::setNavBarStyle,
                        )
                    }
                }

                item {
                    BlokirovkaCard {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(
                                text = Str.pick(lang, "Виброотклик", "Haptic feedback"),
                                modifier = Modifier.weight(1f),
                                fontSize = 15.sp,
                                fontWeight = FontWeight.SemiBold,
                            )
                            BlokirovkaSwitch(cfg.hapticsEnabled, vm::setHapticsEnabled)
                        }
                    }
                }

                item {
                    BlokirovkaCard {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            StatusDot(
                                if (snap.aiSmartDnsName != null) BlokirovkaColors.Ok
                                else BlokirovkaColors.TextFaint,
                            )
                            Spacer(Modifier.width(8.dp))
                            Text(
                                text = Str.pick(lang, "AI без VPN (SmartDNS)", "AI without VPN (SmartDNS)"),
                                fontSize = 15.sp,
                                fontWeight = FontWeight.SemiBold,
                                color = BlokirovkaColors.Text,
                            )
                        }
                        Spacer(Modifier.height(4.dp))
                        val smartDns = snap.aiSmartDnsName
                        Text(
                            text = if (smartDns != null) {
                                Str.pick(
                                    lang,
                                    "Активен: $smartDns — Gemini, ChatGPT, Claude, Grok без root",
                                    "Active: $smartDns — Gemini, ChatGPT, Claude, Grok without root",
                                )
                            } else {
                                Str.pick(
                                    lang,
                                    "Открывает Gemini, ChatGPT, Claude и Grok без root и без VPN (аналог Unlock AI).",
                                    "Unlocks Gemini, ChatGPT, Claude and Grok without root or VPN (like Unlock AI).",
                                )
                            },
                            fontSize = 12.5.sp,
                            color = BlokirovkaColors.TextDim,
                        )
                        Spacer(Modifier.height(10.dp))
                        SegmentedPillRow(
                            items = listOf(
                                true to Str.pick(lang, "Вкл", "On"),
                                false to Str.pick(lang, "Выкл", "Off"),
                            ),
                            selected = cfg.aiSmartDnsEnabled,
                            onSelect = vm::setAiSmartDnsEnabled,
                        )
                    }
                }

                item {
                    BlokirovkaCard {
                        Text(
                            text = Str.pick(lang, "Верхняя шторка (виджет)", "Quick Settings tile"),
                            fontSize = 15.sp,
                            fontWeight = FontWeight.SemiBold,
                            color = BlokirovkaColors.Text,
                        )
                        Spacer(Modifier.height(4.dp))
                        Text(
                            text = Str.pick(
                                lang,
                                "Добавляет плитку «Блокировка» в верхнюю шторку быстрых настроек.",
                                "Adds a BLOKIROVKA Auto toggle tile to the Android notification shade.",
                            ),
                            fontSize = 12.5.sp,
                            color = BlokirovkaColors.TextDim,
                        )
                        Spacer(Modifier.height(10.dp))
                        PillButton(
                            text = Str.pick(lang, "Добавить в шторку", "Add to Quick Settings"),
                            icon = Icons.Rounded.Widgets,
                            primary = false,
                            onClick = onRequestAddQsTile,
                            modifier = Modifier.fillMaxWidth(),
                        )
                    }
                }

                item {
                    BlokirovkaCard {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            StatusDot(if (ignoringBattery) BlokirovkaColors.Ok else BlokirovkaColors.Warn)
                            Spacer(Modifier.width(8.dp))
                            Text(
                                text = Str.pick(lang, "Работа в фоне", "Background work"),
                                fontSize = 15.sp,
                                fontWeight = FontWeight.SemiBold,
                                color = BlokirovkaColors.Text,
                            )
                        }
                        Spacer(Modifier.height(6.dp))
                        Text(
                            text = if (ignoringBattery) {
                                Str.pick(
                                    lang,
                                    "Ограничения батареи отключены — туннель стабилен в фоне.",
                                    "Battery optimization ignored - tunnel stays stable.",
                                )
                            } else {
                                Str.pick(
                                    lang,
                                    "Отключите оптимизацию батареи, чтобы Android не останавливал VPN.",
                                    "Disable battery optimization so Android does not stop the VPN.",
                                )
                            },
                            fontSize = 13.sp,
                            color = BlokirovkaColors.TextDim,
                        )
                        if (!ignoringBattery) {
                            Spacer(Modifier.height(10.dp))
                            PillButton(
                                text = Str.pick(lang, "Разрешить работу в фоне", "Allow background usage"),
                                icon = Icons.Rounded.BatteryChargingFull,
                                primary = false,
                                onClick = {
                                    val directIntent = Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS).apply {
                                        data = Uri.parse("package:${ctx.packageName}")
                                    }
                                    val opened = runCatching { ctx.startActivity(directIntent) }.isSuccess
                                    if (!opened) {
                                        val details = Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS).apply {
                                            data = Uri.parse("package:${ctx.packageName}")
                                        }
                                        runCatching { ctx.startActivity(details) }
                                    }
                                },
                                modifier = Modifier.fillMaxWidth(),
                            )
                        }
                        Spacer(Modifier.height(8.dp))
                        PillButton(
                            text = Str.pick(lang, "Настройки приложения (Батарея)", "App battery settings"),
                            primary = false,
                            onClick = {
                                val details = Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS).apply {
                                    data = Uri.parse("package:${ctx.packageName}")
                                }
                                runCatching { ctx.startActivity(details) }
                            },
                            modifier = Modifier.fillMaxWidth(),
                        )
                    }
                }

                item {
                    BlokirovkaCard {
                        Text(
                            text = Str.pick(lang, "Системные настройки", "System settings"),
                            fontSize = 15.sp,
                            fontWeight = FontWeight.SemiBold,
                            color = BlokirovkaColors.Text,
                        )
                        Spacer(Modifier.height(10.dp))
                        PillButton(
                            text = Str.pick(lang, "Настройки VPN Android", "Android VPN settings"),
                            primary = false,
                            onClick = { ctx.startActivity(Intent(Settings.ACTION_VPN_SETTINGS)) },
                            modifier = Modifier.fillMaxWidth(),
                        )
                        if (android.os.Build.VERSION.SDK_INT >= 26) {
                            Spacer(Modifier.height(8.dp))
                            PillButton(
                                text = Str.pick(lang, "Уведомления", "Notifications"),
                                primary = false,
                                onClick = {
                                    ctx.startActivity(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                                        .putExtra(Settings.EXTRA_APP_PACKAGE, ctx.packageName))
                                },
                                modifier = Modifier.fillMaxWidth(),
                            )
                        }
                    }
                }

                item {
                    BlokirovkaCard {
                        Text(
                            text = "BLOKIROVKA Android",
                            fontSize = 15.sp,
                            fontWeight = FontWeight.SemiBold,
                            color = BlokirovkaColors.Text,
                        )
                        Spacer(Modifier.height(4.dp))
                        Text(
                            text = Str.pick(
                                lang,
                                "Версия 0.1.0-alpha · Единый VPN, ByeDPI и TgWsProxy",
                                "Version 0.1.0-alpha · Unified VPN, ByeDPI and TgWsProxy",
                            ),
                            fontSize = 12.5.sp,
                            color = BlokirovkaColors.TextFaint,
                        )
                    }
                }
            } else {
                // Журнал с фиксированной высотой (~10 строк) и видимым ползунком скролла справа, как на ПК.
                item {
                    val logScroll = rememberScrollState()
                    LaunchedEffect(snap.logs.size) {
                        if (logScroll.maxValue > 0) {
                            logScroll.scrollTo(logScroll.maxValue)
                        }
                    }

                    BlokirovkaCard {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Text(
                                text = Str.pick(lang, "Журнал движка", "Engine logs"),
                                fontSize = 15.sp,
                                fontWeight = FontWeight.SemiBold,
                                color = BlokirovkaColors.Text,
                            )
                            Text(
                                text = "${snap.logs.size}",
                                fontSize = 12.sp,
                                color = BlokirovkaColors.TextFaint,
                            )
                        }
                        Spacer(Modifier.height(10.dp))
                        if (snap.logs.isEmpty()) {
                            Text(
                                text = Str.pick(lang, "Событий пока нет.", "No events yet."),
                                fontSize = 12.5.sp,
                                color = BlokirovkaColors.TextFaint,
                            )
                        } else {
                            Box(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .height(220.dp)
                                    .clip(RoundedCornerShape(14.dp))
                                    .background(BlokirovkaColors.Field)
                                    .drawWithContent {
                                        drawContent()
                                        if (logScroll.maxValue > 0) {
                                            val totalH = size.height
                                            val thumbH = (totalH * (totalH / (totalH + logScroll.maxValue))).coerceAtLeast(24.dp.toPx())
                                            val thumbY = (logScroll.value.toFloat() / logScroll.maxValue.toFloat()) * (totalH - thumbH - 8.dp.toPx()) + 4.dp.toPx()
                                            drawRoundRect(
                                                color = BlokirovkaColors.TextFaint.copy(alpha = 0.45f),
                                                topLeft = Offset(size.width - 7.dp.toPx(), thumbY),
                                                size = Size(3.5.dp.toPx(), thumbH),
                                                cornerRadius = CornerRadius(4.dp.toPx(), 4.dp.toPx()),
                                            )
                                        }
                                    },
                            ) {
                                Text(
                                    text = snap.logs.joinToString("\n"),
                                    fontSize = 11.5.sp,
                                    lineHeight = 16.5.sp,
                                    fontFamily = FontFamily.Monospace,
                                    color = BlokirovkaColors.TextDim,
                                    modifier = Modifier
                                        .fillMaxSize()
                                        .verticalScroll(logScroll)
                                        .padding(start = 12.dp, top = 10.dp, end = 14.dp, bottom = 10.dp),
                                )
                            }
                            Spacer(Modifier.height(12.dp))
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                PillButton(
                                    text = Str.pick(lang, "Копировать", "Copy"),
                                    icon = Icons.Rounded.ContentCopy,
                                    primary = false,
                                    onClick = {
                                        val cm = ctx.getSystemService(ClipboardManager::class.java)
                                        cm?.setPrimaryClip(ClipData.newPlainText("BLOKIROVKA Logs", snap.logs.joinToString("\n")))
                                    },
                                    modifier = Modifier.weight(1f),
                                )
                                PillButton(
                                    text = Str.pick(lang, "Очистить", "Clear"),
                                    icon = Icons.Rounded.DeleteSweep,
                                    primary = false,
                                    onClick = vm::clearLogs,
                                    modifier = Modifier.weight(1f),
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
}
