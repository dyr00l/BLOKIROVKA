package com.blokirovka.feature.home

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.blokirovka.core.model.AppLanguage
import com.blokirovka.core.model.DpiPresets
import com.blokirovka.core.model.SubState
import com.blokirovka.core.ui.BlokirovkaAuraHeader
import com.blokirovka.core.ui.BlokirovkaBrandBar
import com.blokirovka.core.ui.BlokirovkaColors
import com.blokirovka.core.ui.BlokirovkaScreenScaffold
import com.blokirovka.core.ui.LocalDockInset
import com.blokirovka.core.ui.LucideGlyphs
import com.blokirovka.core.ui.PowerControl
import com.blokirovka.core.ui.PcAutoPill
import com.blokirovka.core.ui.PcOverviewCard
import com.blokirovka.core.ui.PcRepairPill
import com.blokirovka.core.ui.Str
import org.koin.androidx.compose.koinViewModel

@Composable
fun HomeScreen(
    onRequestVpnStart: () -> Unit,
    onOpenVpnTab: () -> Unit,
    vm: HomeViewModel = koinViewModel(),
) {
    val dockInset = LocalDockInset.current
    val cfg by vm.config.collectAsStateWithLifecycle()
    val snap by vm.snapshot.collectAsStateWithLifecycle()
    val lang = cfg.language

    val activeServer = if (
        cfg.selectedServerId == com.blokirovka.core.model.AppConfig.AUTO_SERVER_ID ||
        cfg.selectedServerId.isNullOrBlank()
    ) {
        cfg.servers.filter { (it.pingMs ?: 0) > 0 }.minByOrNull { it.pingMs!! } ?: cfg.servers.firstOrNull()
    } else {
        cfg.servers.firstOrNull { it.id == cfg.selectedServerId } ?: cfg.servers.firstOrNull()
    }
    val isStarting = snap.vpnState == SubState.STARTING ||
        snap.dpiState == SubState.STARTING ||
        snap.tgwsState == SubState.STARTING
    val hasAnyError = snap.vpnState == SubState.ERROR ||
        snap.dpiState == SubState.ERROR ||
        snap.tgwsState == SubState.ERROR

    val heroTitle = when {
        snap.vpnState == SubState.ERROR -> Str.pick(lang, "VPN не работает", "VPN isn't working")
        snap.dpiState == SubState.ERROR -> Str.pick(lang, "Zapret не запустился", "Zapret failed to start")
        snap.tgwsState == SubState.ERROR -> Str.pick(lang, "TgWsProxy не запустился", "TgWsProxy failed to start")
        snap.errorMessage != null || hasAnyError -> Str.pick(lang, "Нужно внимание", "Attention needed")
        isStarting -> Str.pick(lang, "Запускаю…", "Starting…")
        snap.running && cfg.autoMode -> Str.pick(lang, "Интернет под контролем", "Internet under control")
        snap.running -> Str.pick(lang, "Работает вручную", "Manual mode")
        else -> Str.pick(lang, "Всё выключено", "Everything is off")
    }

    val activeNames = buildList {
        if (snap.vpnState == SubState.RUNNING) add("VPN")
        if (snap.dpiState == SubState.RUNNING) add("Zapret")
        if (snap.tgwsState == SubState.RUNNING) add("TgWsProxy")
    }
    val allOk = (!cfg.vpnEnabled || cfg.servers.isEmpty() || snap.vpnState == SubState.RUNNING) &&
        (!cfg.dpiEnabled || snap.dpiState == SubState.RUNNING) &&
        (!cfg.tgwsEnabled || snap.tgwsState == SubState.RUNNING)

    var nowMs by androidx.compose.runtime.remember { androidx.compose.runtime.mutableLongStateOf(System.currentTimeMillis()) }
    androidx.compose.runtime.LaunchedEffect(snap.running, snap.lastCheckedAtMs) {
        nowMs = System.currentTimeMillis()
        while (snap.running) {
            kotlinx.coroutines.delay(1_000L)
            nowMs = System.currentTimeMillis()
        }
    }
    val checkedText = if (snap.running && snap.lastCheckedAtMs > 0L) {
        val elapsedSec = ((nowMs - snap.lastCheckedAtMs) / 1_000L).coerceAtLeast(0L)
        when {
            elapsedSec < 3L -> Str.pick(lang, "Проверено только что", "Checked just now")
            elapsedSec < 60L -> Str.pick(lang, "Проверено $elapsedSec сек. назад", "Checked ${elapsedSec}s ago")
            else -> {
                val mins = elapsedSec / 60L
                Str.pick(lang, "Проверено $mins мин. назад", "Checked ${mins}m ago")
            }
        }
    } else null

    val heroSub = when {
        snap.errorMessage != null -> snap.errorMessage!!
        snap.probeStatus != null -> snap.probeStatus!!
        snap.healthWarning != null -> snap.healthWarning!!
        snap.repairResult != null -> snap.repairResult!!
        activeNames.isNotEmpty() && allOk ->
            checkedText ?: Str.pick(lang, "работают все службы", "all services running")
        activeNames.isNotEmpty() ->
            if (checkedText != null) "${activeNames.joinToString(", ")} · $checkedText"
            else "${Str.pick(lang, "работают", "running")}: ${activeNames.joinToString(", ")}"
        else -> ""
    }

    val auraColor = when {
        snap.errorMessage != null || hasAnyError -> BlokirovkaColors.Danger
        isStarting || snap.probeStatus != null -> BlokirovkaColors.Warn
        else -> BlokirovkaColors.Ok
    }
    val auraAlpha = when {
        snap.errorMessage != null || hasAnyError -> 0.24f
        snap.running || isStarting -> 0.28f
        else -> 0.16f
    }

    val activePreset = DpiPresets.find(snap.activeDpiPreset ?: cfg.dpiPresetId)
    val presetName = if (lang == AppLanguage.EN) activePreset.nameEn else activePreset.nameRu

    val vpnDetail = when (snap.vpnState) {
        SubState.RUNNING -> snap.activeServerName ?: activeServer?.name ?: Str.pick(lang, "подключён", "connected")
        SubState.STARTING -> Str.pick(lang, "запуск…", "starting…")
        SubState.ERROR -> Str.pick(lang, "не отвечает", "not responding")
        SubState.OFF -> if (cfg.servers.isEmpty()) {
            Str.pick(lang, "Добавьте VPN", "Add VPN")
        } else {
            Str.pick(lang, "выключено", "off")
        }
    }

    val dpiDetail = when (snap.dpiState) {
        SubState.RUNNING -> presetName
        SubState.STARTING -> Str.pick(lang, "запуск…", "starting…")
        SubState.ERROR -> Str.pick(lang, "ошибка запуска", "failed to start")
        SubState.OFF -> Str.pick(lang, "выключено", "off")
    }

    val tgDetail = when (snap.tgwsState) {
        SubState.RUNNING -> "127.0.0.1:${snap.tgwsPort}"
        SubState.STARTING -> Str.pick(lang, "запуск…", "starting…")
        SubState.ERROR -> Str.pick(lang, "не отвечает", "not responding")
        SubState.OFF -> Str.pick(lang, "выключено", "off")
    }

    val autoActive = cfg.autoMode && snap.running
    val autoBusy = cfg.autoMode && (isStarting || snap.probeStatus != null)
    val repairing = snap.repairing

    BlokirovkaScreenScaffold(
        auraColor = auraColor,
        auraAlpha = auraAlpha,
    ) {
        Box(Modifier.fillMaxSize()) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(bottom = 62.dp + dockInset)
                .padding(horizontal = 20.dp, vertical = 14.dp),
        ) {
            BlokirovkaBrandBar()

            Spacer(Modifier.height(10.dp))

            BlokirovkaAuraHeader(
                eyebrow = "",
                title = heroTitle,
                subtitle = heroSub.ifBlank { "\u00A0" },
                subtitleColor = if (snap.errorMessage != null || hasAnyError) {
                    BlokirovkaColors.Danger
                } else {
                    BlokirovkaColors.TextFaint
                },
                showSpinner = isStarting || snap.probeStatus != null,
            )

            Spacer(Modifier.height(18.dp))

            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                PcOverviewCard(
                    title = "VPN",
                    detail = vpnDetail,
                    state = snap.vpnState,
                    powerControl = PowerControl.VPN,
                    iconGlyph = LucideGlyphs.GLOBE,
                    onToggle = {
                        vm.toggleVpnCard(
                            onNeedVpnPermission = onRequestVpnStart,
                            onNoServer = onOpenVpnTab,
                        )
                    },
                )

                PcOverviewCard(
                    title = "Zapret",
                    detail = dpiDetail,
                    state = snap.dpiState,
                    powerControl = PowerControl.ZAPRET,
                    iconGlyph = LucideGlyphs.SHIELD,
                    onToggle = { vm.toggleDpiCard(onRequestVpnStart) },
                )

                PcOverviewCard(
                    title = "TgWsProxy",
                    detail = tgDetail,
                    state = snap.tgwsState,
                    iconGlyph = LucideGlyphs.LINK,
                    powerControl = PowerControl.TGWS,
                    onToggle = { vm.toggleTgwsCard(onRequestVpnStart) },
                )
            }

            Spacer(Modifier.height(22.dp))

            Column(
                modifier = Modifier.fillMaxWidth(),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                PcAutoPill(
                    label = Str.pick(lang, "Автоматически", "Automatic"),
                    active = autoActive,
                    busy = autoBusy,
                    onClick = { vm.toggleAutoPill(onRequestVpnStart) },
                    modifier = Modifier.fillMaxWidth(0.70f),
                )
            }

        }
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .align(Alignment.BottomCenter)
                    .padding(bottom = 8.dp + dockInset),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                PcRepairPill(
                    label = if (repairing) {
                        Str.pick(lang, "Чиню интернет…", "Fixing internet…")
                    } else {
                        Str.pick(lang, "Починить интернет", "Fix internet")
                    },
                    busy = repairing,
                    warning = hasAnyError || snap.repairFailed,
                    onClick = vm::repair,
                    modifier = Modifier.fillMaxWidth(0.58f),
                )
            }
        }
    }
}
