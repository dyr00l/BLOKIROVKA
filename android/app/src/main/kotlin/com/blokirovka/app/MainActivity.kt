package com.blokirovka.app

import android.Manifest
import android.app.Activity
import android.app.StatusBarManager
import android.content.ComponentName
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color as AndroidColor
import android.graphics.drawable.Icon as AndroidIcon
import android.net.VpnService
import android.os.Build
import android.os.Bundle
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandHorizontally
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkHorizontally
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationBarItemDefaults
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.blokirovka.core.data.ConfigStore
import com.blokirovka.core.model.AppConfig
import com.blokirovka.core.model.AppLanguage
import com.blokirovka.core.model.NavBarStyle
import com.blokirovka.core.ui.skinPressScale
import com.blokirovka.core.ui.BlokirovkaColors
import com.blokirovka.core.ui.BlokirovkaTheme
import com.blokirovka.core.ui.LocalUiSkin
import com.blokirovka.core.ui.LucideGlyphs
import com.blokirovka.core.ui.LucideIcon
import com.blokirovka.core.ui.Str
import com.blokirovka.core.ui.resolveUiSkin
import com.blokirovka.core.ui.skinClickable
import com.blokirovka.engine.vpn.VpnController
import com.blokirovka.feature.bypass.TgwsScreen
import com.blokirovka.feature.bypass.ZapretScreen
import com.blokirovka.feature.home.HomeScreen
import com.blokirovka.feature.settings.SettingsScreen
import com.blokirovka.feature.vpn.VpnScreen
import org.koin.android.ext.android.inject

private enum class TopRoute(
    val route: String,
    val glyph: String,
) {
    HOME("home", LucideGlyphs.COMPASS),
    VPN("vpn", LucideGlyphs.GLOBE),
    ZAPRET("zapret", LucideGlyphs.SHIELD),
    TGWS("tgws", LucideGlyphs.LINK),
    SETTINGS("settings", LucideGlyphs.GEAR);

    fun label(lang: AppLanguage): String = when (this) {
        HOME -> Str.pick(lang, "Обзор", "Home")
        VPN -> "VPN"
        ZAPRET -> "Zapret"
        TGWS -> "TgWsProxy"
        SETTINGS -> Str.pick(lang, "Настройки", "Settings")
    }

    companion object {
        val MAIN_PILLS = listOf(HOME, VPN, ZAPRET, TGWS)
    }
}

class MainActivity : ComponentActivity() {
    companion object {
        const val EXTRA_START_AUTO = "com.blokirovka.extra.START_AUTO"
    }

    private val vpnController: VpnController by inject()
    private val configStore: ConfigStore by inject()
    private val autoStartTrigger = mutableStateOf(false)

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        if (intent.getBooleanExtra(EXTRA_START_AUTO, false)) {
            autoStartTrigger.value = true
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (intent?.getBooleanExtra(EXTRA_START_AUTO, false) == true) {
            autoStartTrigger.value = true
        }
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(AndroidColor.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(AndroidColor.TRANSPARENT),
        )

        setContent {
            BlokirovkaTheme {
                val cfg by configStore.config.collectAsStateWithLifecycle(initialValue = AppConfig())
                val lang = cfg.language
                val resolvedSkin = resolveUiSkin(cfg.uiSkin)
                var selectedPage by remember { mutableIntStateOf(0) }
                val saveableStateHolder = rememberSaveableStateHolder()
                val currentRoute = TopRoute.entries[selectedPage].route

                val notifLauncher = rememberLauncherForActivityResult(
                    ActivityResultContracts.RequestPermission(),
                ) { _ -> }

                fun ensureNotificationPermission() {
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                        val granted = ContextCompat.checkSelfPermission(
                            this,
                            Manifest.permission.POST_NOTIFICATIONS,
                        ) == PackageManager.PERMISSION_GRANTED
                        if (!granted) {
                            notifLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
                        }
                    }
                }

                val vpnPermLauncher = rememberLauncherForActivityResult(
                    ActivityResultContracts.StartActivityForResult(),
                ) { res ->
                    if (res.resultCode == Activity.RESULT_OK) {
                        vpnController.start()
                        ensureNotificationPermission()
                    }
                }

                fun requestVpnStart() {
                    val prepareIntent = VpnService.prepare(this)
                    if (prepareIntent != null) {
                        vpnPermLauncher.launch(prepareIntent)
                    } else {
                        vpnController.start()
                        ensureNotificationPermission()
                    }
                }

                fun requestAddQuickSettingsTile() {
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                        val sbm = getSystemService(StatusBarManager::class.java)
                        sbm?.requestAddTileService(
                            ComponentName(this, BlokirovkaTileService::class.java),
                            "BLOKIROVKA",
                            AndroidIcon.createWithResource(this, R.drawable.ic_blokirovka_tile),
                            mainExecutor,
                        ) { status ->
                            val msg = when (status) {
                                StatusBarManager.TILE_ADD_REQUEST_RESULT_TILE_ADDED ->
                                    Str.pick(lang, "Плитка добавлена в шторку", "Tile added to Quick Settings")
                                StatusBarManager.TILE_ADD_REQUEST_RESULT_TILE_ALREADY_ADDED ->
                                    Str.pick(lang, "Плитка уже в шторке", "Tile already in Quick Settings")
                                else ->
                                    Str.pick(lang, "Добавьте плитку вручную в шторке", "Add tile manually in Quick Settings")
                            }
                            Toast.makeText(this, msg, Toast.LENGTH_SHORT).show()
                        }
                    } else {
                        Toast.makeText(
                            this,
                            Str.pick(lang, "Откройте шторку → Изменить → добавьте BLOKIROVKA", "Swipe down → Edit → add BLOKIROVKA tile"),
                            Toast.LENGTH_LONG,
                        ).show()
                    }
                }

                val pendingAutoStart by autoStartTrigger
                LaunchedEffect(pendingAutoStart) {
                    if (pendingAutoStart) {
                        autoStartTrigger.value = false
                        requestVpnStart()
                    }
                }

                fun selectPage(index: Int) {
                    val target = index.coerceIn(0, TopRoute.entries.lastIndex)
                    if (target != selectedPage) {
                        selectedPage = target
                    }
                }

                fun navigateTab(route: String) {
                    val idx = TopRoute.entries.indexOfFirst { it.route == route }
                    if (idx >= 0) selectPage(idx)
                }

                BackHandler(enabled = selectedPage != 0) {
                    selectPage(0)
                }

                val isFloating = cfg.navBarStyle == NavBarStyle.FLOATING

                CompositionLocalProvider(LocalUiSkin provides resolvedSkin) {
                    Scaffold(
                        containerColor = BlokirovkaColors.Bg,
                        contentWindowInsets = WindowInsets(0, 0, 0, 0),
                        bottomBar = {
                            if (!isFloating) {
                                StandardAndroidNavBar(
                                    currentRoute = currentRoute,
                                    lang = lang,
                                    onSelect = ::navigateTab,
                                )
                            }
                        },
                    ) { innerPadding ->
                        Box(
                            modifier = Modifier
                                .fillMaxSize()
                                .padding(innerPadding),
                        ) {
                            Box(
                                modifier = Modifier
                                    .fillMaxSize()
                                    .then(
                                        if (isFloating) {
                                            Modifier.navigationBarsPadding().padding(bottom = 88.dp)
                                        } else {
                                            Modifier
                                        },
                                    ),
                            ) {
                                AnimatedContent(
                                    targetState = selectedPage,
                                    transitionSpec = {
                                        val forward = targetState >= initialState
                                        (
                                            slideInHorizontally(
                                                animationSpec = tween(180, easing = FastOutSlowInEasing),
                                            ) { width -> if (forward) width / 6 else -width / 6 } +
                                                fadeIn(tween(170))
                                            ).togetherWith(
                                            slideOutHorizontally(
                                                animationSpec = tween(160, easing = FastOutSlowInEasing),
                                            ) { width -> if (forward) -width / 7 else width / 7 } +
                                                fadeOut(tween(120)),
                                        ).using(SizeTransform(clip = false))
                                    },
                                    label = "main_tab_transition",
                                    modifier = Modifier.fillMaxSize(),
                                ) { page ->
                                    saveableStateHolder.SaveableStateProvider(key = TopRoute.entries[page].route) {
                                        when (TopRoute.entries[page]) {
                                            TopRoute.HOME -> HomeScreen(
                                                onRequestVpnStart = ::requestVpnStart,
                                                onOpenVpnTab = { navigateTab(TopRoute.VPN.route) },
                                            )
                                            TopRoute.VPN -> VpnScreen(onRequestVpnStart = ::requestVpnStart)
                                            TopRoute.ZAPRET -> ZapretScreen(onRequestVpnStart = ::requestVpnStart)
                                            TopRoute.TGWS -> TgwsScreen(onRequestVpnStart = ::requestVpnStart)
                                            TopRoute.SETTINGS -> SettingsScreen(onRequestAddQsTile = ::requestAddQuickSettingsTile)
                                        }
                                    }
                                }
                            }

                            if (isFloating) {
                                KittyTuneFloatingBar(
                                    currentRoute = currentRoute,
                                    lang = lang,
                                    onSelect = ::navigateTab,
                                    modifier = Modifier
                                        .align(Alignment.BottomCenter)
                                        .navigationBarsPadding()
                                        .padding(horizontal = 12.dp, vertical = 12.dp),
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}

/**
 * Нижняя панель в стиле KittyTune (Material 3 Expressive):
 * - слева капсула 4 основных разделов, где у неактивных только иконка,
 *   а у активного плавно раскрывается подпись рядом с иконкой;
 * - справа отдельная скруглённая кнопка «Настройки» (squircle).
 */
@Composable
private fun KittyTuneFloatingBar(
    currentRoute: String,
    lang: AppLanguage,
    onSelect: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val settingsSelected = currentRoute == TopRoute.SETTINGS.route

    Row(
        modifier = modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.Center,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Surface(
            modifier = Modifier
                .height(56.dp),
            shape = RoundedCornerShape(999.dp),
            color = Color(0xFF14171F).copy(alpha = 0.96f),
            shadowElevation = 18.dp,
        ) {
            Row(
                modifier = Modifier
                    .fillMaxHeight()
                    .padding(5.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                for (tab in TopRoute.MAIN_PILLS) {
                    val selected = currentRoute == tab.route
                    val tint by animateColorAsState(
                        targetValue = if (selected) BlokirovkaColors.Accent else BlokirovkaColors.TextFaint,
                        animationSpec = tween(280, easing = FastOutSlowInEasing),
                        label = "kt_tint_${tab.route}",
                    )
                    val pillBg by animateColorAsState(
                        targetValue = if (selected) BlokirovkaColors.Accent.copy(alpha = 0.16f) else Color.Transparent,
                        animationSpec = tween(280, easing = FastOutSlowInEasing),
                        label = "kt_bg_${tab.route}",
                    )
                    val horizPad by animateDpAsState(
                        targetValue = if (selected) 12.dp else 10.dp,
                        animationSpec = spring(dampingRatio = 0.88f, stiffness = Spring.StiffnessMediumLow),
                        label = "kt_pad_${tab.route}",
                    )
                    val interaction = remember { MutableInteractionSource() }

                    Row(
                        modifier = Modifier
                            .fillMaxHeight()
                            .skinPressScale(interactionSource = interaction)
                            .clip(RoundedCornerShape(999.dp))
                            .background(pillBg)
                            .clickable(
                                interactionSource = interaction,
                                indication = null,
                            ) { onSelect(tab.route) }
                            .padding(horizontal = horizPad),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.Center,
                    ) {
                        LucideIcon(
                            glyph = tab.glyph,
                            tint = tint,
                            size = 21.dp,
                        )
                        AnimatedVisibility(
                            visible = selected,
                            enter = fadeIn(tween(240, delayMillis = 40)) +
                                expandHorizontally(
                                    animationSpec = spring(dampingRatio = 0.88f, stiffness = Spring.StiffnessMediumLow),
                                    expandFrom = Alignment.Start,
                                    clip = true,
                                ),
                            exit = fadeOut(tween(140)) +
                                shrinkHorizontally(
                                    animationSpec = tween(240, easing = FastOutSlowInEasing),
                                    shrinkTowards = Alignment.Start,
                                    clip = true,
                                ),
                        ) {
                            Row(
                                modifier = Modifier.padding(end = 2.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Spacer(Modifier.width(5.dp))
                                Text(
                                    text = tab.label(lang),
                                    fontSize = 11.5.sp,
                                    fontWeight = FontWeight.SemiBold,
                                    color = BlokirovkaColors.Accent,
                                    maxLines = 1,
                                    softWrap = false,
                                )
                            }
                        }
                    }
                }
            }
        }

        Spacer(Modifier.width(10.dp))

        val gearBg by animateColorAsState(
            targetValue = if (settingsSelected) BlokirovkaColors.Accent else Color(0xFF14171F).copy(alpha = 0.96f),
            animationSpec = tween(200),
            label = "kt_gear_bg",
        )
        val gearTint by animateColorAsState(
            targetValue = if (settingsSelected) BlokirovkaColors.Bg else BlokirovkaColors.TextDim,
            animationSpec = tween(200),
            label = "kt_gear_tint",
        )
        val gearInteraction = remember { MutableInteractionSource() }
        Surface(
            modifier = Modifier
                .size(56.dp)
                .skinPressScale(interactionSource = gearInteraction)
                .clip(RoundedCornerShape(16.dp))
                .clickable(
                    interactionSource = gearInteraction,
                    indication = null,
                ) { onSelect(TopRoute.SETTINGS.route) },
            shape = RoundedCornerShape(22.dp),
            color = gearBg,
            shadowElevation = 18.dp,
        ) {
            Box(contentAlignment = Alignment.Center) {
                LucideIcon(
                    glyph = LucideGlyphs.GEAR,
                    tint = gearTint,
                    size = 23.dp,
                )
            }
        }
    }
}

@Composable
private fun StandardAndroidNavBar(
    currentRoute: String,
    lang: AppLanguage,
    onSelect: (String) -> Unit,
) {
    val itemColors = NavigationBarItemDefaults.colors(
        selectedIconColor = BlokirovkaColors.Accent,
        selectedTextColor = BlokirovkaColors.Accent,
        indicatorColor = BlokirovkaColors.Accent.copy(alpha = 0.14f),
        unselectedIconColor = BlokirovkaColors.TextFaint,
        unselectedTextColor = BlokirovkaColors.TextFaint,
    )
    Column(
        modifier = Modifier
            .background(BlokirovkaColors.BgRaised)
            .navigationBarsPadding(),
    ) {
        HorizontalDivider(thickness = 1.dp, color = BlokirovkaColors.Stroke)
        NavigationBar(
            containerColor = BlokirovkaColors.BgRaised,
            contentColor = BlokirovkaColors.Text,
            windowInsets = WindowInsets(0, 0, 0, 0),
        ) {
            for (tab in TopRoute.entries) {
                val selected = currentRoute == tab.route
                NavigationBarItem(
                    selected = selected,
                    onClick = { onSelect(tab.route) },
                    icon = {
                        LucideIcon(
                            glyph = tab.glyph,
                            tint = if (selected) BlokirovkaColors.Accent else BlokirovkaColors.TextFaint,
                            size = 27.dp,
                        )
                    },
                    label = {
                        Text(
                            text = tab.label(lang),
                            fontSize = 9.5.sp,
                            maxLines = 1,
                            softWrap = false,
                            overflow = TextOverflow.Clip,
                        )
                    },
                    colors = itemColors,
                )
            }
        }
    }
}
