package com.blokirovka.core.ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.ui.graphics.lerp
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.blokirovka.core.model.SubState
import com.blokirovka.core.model.UiSkin

/**
 * Полноэкранная сцена с фоновым радиальным свечением, доходящим вплоть до верхнего края
 * экрана (под строку состояния), как единое пространство.
 */
@Composable
fun BlokirovkaScreenScaffold(
    auraColor: Color = BlokirovkaColors.Accent,
    auraAlpha: Float = 0.16f,
    modifier: Modifier = Modifier,
    content: @Composable BoxScope.() -> Unit,
) {
    val animatedAura by animateColorAsState(
        targetValue = auraColor.copy(alpha = (auraAlpha * 0.24f).coerceIn(0f, 0.06f)),
        animationSpec = tween(durationMillis = 360),
        label = "screen_aura",
    )
    Box(
        modifier = modifier
            .fillMaxSize()
            .background(BlokirovkaColors.Bg)
            .drawWithCache {
                val radius = minOf(260.dp.toPx(), size.width * 0.72f)
                val center = Offset(size.width * 0.88f, 0f)
                val brush = if (radius > 0f && auraAlpha > 0f) {
                    Brush.radialGradient(
                        0f to animatedAura,
                        0.38f to animatedAura.copy(alpha = animatedAura.alpha * 0.48f),
                        0.73f to animatedAura.copy(alpha = animatedAura.alpha * 0.10f),
                        1f to animatedAura.copy(alpha = 0f),
                        center = center,
                        radius = radius,
                    )
                } else {
                    null
                }
                onDrawBehind {
                    if (brush != null) {
                        drawRect(brush)
                    }
                }
            }
            .statusBarsPadding(),
        content = content,
    )
}

/**
 * Карточка без грубой обводки — как `widgets::card` на ПК (`SHAPE.border = 0.0`).
 */
@Composable
fun BlokirovkaCard(
    modifier: Modifier = Modifier,
    borderColor: Color = Color.Transparent,
    containerColor: Color = BlokirovkaColors.Card,
    padding: PaddingValues = PaddingValues(18.dp),
    content: @Composable ColumnScope.() -> Unit,
) {
    val skin = LocalUiSkin.current
    Surface(
        modifier = modifier.fillMaxWidth(),
        shape = RoundedCornerShape(skinCardRadius(skin)),
        color = containerColor,
        border = if (borderColor != Color.Transparent) BorderStroke(1.dp, borderColor) else null,
    ) {
        Column(modifier = Modifier.padding(padding), content = content)
    }
}

/**
 * Переключатель, подстраивающийся под стиль ОС (ColorOS 17 / Pixel Material You / HyperOS / ПК).
 */
@Composable
fun BlokirovkaSwitch(
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
) {
    val toggle = hapticCallback(if (checked) HapticAction.TOGGLE_OFF else HapticAction.TOGGLE) {
        onCheckedChange(!checked)
    }
    val skin = LocalUiSkin.current
    val trackW = if (skin == UiSkin.BLOKIROVKA) 46.dp else 52.dp
    val trackH = when (skin) {
        UiSkin.PIXEL -> 32.dp
        UiSkin.COLOR_OS -> 30.dp
        UiSkin.HYPER_OS -> 28.dp
        else -> 26.dp
    }
    val thumbSize by animateDpAsState(
        targetValue = when (skin) {
            UiSkin.PIXEL -> if (checked) 24.dp else 16.dp
            UiSkin.COLOR_OS -> 24.dp
            UiSkin.HYPER_OS -> 22.dp
            else -> 18.dp
        },
        animationSpec = spring(
            dampingRatio = if (skin == UiSkin.COLOR_OS) 0.68f else 0.78f,
            stiffness = if (skin == UiSkin.COLOR_OS) 440f else 520f,
        ),
        label = "sw_thumb_size",
    )
    val startPad = if (skin == UiSkin.PIXEL && !checked) 7.dp else (trackH - thumbSize) / 2
    val endPad = trackW - thumbSize - (trackH - thumbSize) / 2
    val thumbX by animateDpAsState(
        targetValue = if (checked) endPad else startPad,
        animationSpec = spring(
            dampingRatio = if (skin == UiSkin.COLOR_OS) 0.70f else 0.78f,
            stiffness = if (skin == UiSkin.COLOR_OS) 430f else 520f,
        ),
        label = "sw_thumb_x",
    )
    val trackColor by animateColorAsState(
        targetValue = when {
            checked && skin == UiSkin.COLOR_OS -> BlokirovkaColors.Ok
            checked && skin == UiSkin.HYPER_OS -> Color(0xFF47C77A)
            checked -> BlokirovkaColors.Ok
            skin == UiSkin.COLOR_OS -> Color(0xFF282C36)
            else -> BlokirovkaColors.Field
        },
        animationSpec = tween(180),
        label = "sw_track",
    )
    val thumbColor = when {
        skin == UiSkin.COLOR_OS -> Color.White
        skin == UiSkin.HYPER_OS -> Color.White
        checked && skin == UiSkin.PIXEL -> Color(0xFF0A2416)
        checked -> BlokirovkaColors.Bg
        else -> BlokirovkaColors.TextFaint
    }

    Box(
        modifier = modifier
            .size(width = trackW, height = trackH)
            .clip(RoundedCornerShape(999.dp))
            .background(trackColor)
            .then(
                if (!checked && skin == UiSkin.PIXEL) {
                    Modifier.border(1.5.dp, BlokirovkaColors.StrokeStrong, RoundedCornerShape(999.dp))
                } else {
                    Modifier
                },
            )
            .toggleable(
                value = checked,
                role = Role.Switch,
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                onValueChange = { toggle() },
            ),
        contentAlignment = Alignment.CenterStart,
    ) {
        Box(
            modifier = Modifier
                .offset(x = thumbX)
                .size(thumbSize)
                .clip(CircleShape)
                .background(thumbColor),
            contentAlignment = Alignment.Center,
        ) {
            if (skin == UiSkin.PIXEL && checked) {
                LucideIcon(
                    glyph = LucideGlyphs.CHECK,
                    tint = BlokirovkaColors.Ok,
                    size = 13.dp,
                )
            }
        }
    }
}

@Composable
fun StatusDot(
    color: Color,
    modifier: Modifier = Modifier,
) {
    Box(
        modifier = modifier
            .size(8.dp)
            .clip(CircleShape)
            .background(color),
    )
}

/**
 * Верхний заголовок окна с иконкой-замком и надписью BLOKIROVKA — как в `App::titlebar` на ПК.
 */
@Composable
fun BlokirovkaBrandBar(
    modifier: Modifier = Modifier,
    rightContent: (@Composable RowScope.() -> Unit)? = null,
) {
    Row(
        modifier = modifier
            .fillMaxWidth()
            .padding(vertical = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Image(
            painter = painterResource(id = R.drawable.ic_blokirovka_logo),
            contentDescription = "BLOKIROVKA",
            modifier = Modifier
                .size(24.dp)
                .clip(RoundedCornerShape(6.dp)),
        )
        Spacer(Modifier.width(10.dp))
        Text(
            text = "BLOKIROVKA",
            fontSize = 14.sp,
            fontWeight = FontWeight.Bold,
            letterSpacing = 0.9.sp,
            color = BlokirovkaColors.Text,
            modifier = Modifier.weight(1f),
        )
        if (rightContent != null) {
            rightContent()
        }
    }
}

@Composable
fun PillButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    icon: ImageVector? = null,
    glyph: String? = null,
    primary: Boolean = true,
    enabled: Boolean = true,
    containerColor: Color = if (primary) BlokirovkaColors.Accent else BlokirovkaColors.Card,
    contentColor: Color = if (primary) BlokirovkaColors.Bg else BlokirovkaColors.Text,
) {
    if (primary) {
        Button(
            onClick = hapticCallback(if (primary) HapticAction.ACTION else HapticAction.TAP, onClick),
            enabled = enabled,
            modifier = modifier
                .skinPressScale(enabled = enabled)
                .height(42.dp),
            shape = RoundedCornerShape(999.dp),
            colors = ButtonDefaults.buttonColors(
                containerColor = containerColor,
                contentColor = contentColor,
            ),
            contentPadding = PaddingValues(horizontal = 18.dp),
        ) {
            if (glyph != null) {
                LucideIcon(glyph, tint = contentColor, size = 16.dp)
                Spacer(Modifier.width(7.dp))
            } else if (icon != null) {
                Icon(icon, contentDescription = null, modifier = Modifier.size(17.dp))
                Spacer(Modifier.width(7.dp))
            }
            Text(text, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    } else {
        OutlinedButton(
            onClick = hapticCallback(if (primary) HapticAction.ACTION else HapticAction.TAP, onClick),
            enabled = enabled,
            modifier = modifier
                .skinPressScale(enabled = enabled)
                .height(42.dp),
            shape = RoundedCornerShape(999.dp),
            border = null,
            colors = ButtonDefaults.outlinedButtonColors(
                containerColor = containerColor,
                contentColor = contentColor,
            ),
            contentPadding = PaddingValues(horizontal = 16.dp),
        ) {
            if (glyph != null) {
                LucideIcon(glyph, tint = contentColor, size = 16.dp)
                Spacer(Modifier.width(7.dp))
            } else if (icon != null) {
                Icon(icon, contentDescription = null, modifier = Modifier.size(17.dp))
                Spacer(Modifier.width(7.dp))
            }
            Text(text, fontSize = 13.sp, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

/**
 * Компактная тёмная кнопка действия (как `dark_action_button` на ПК, без грубой обводки).
 */
@Composable
fun PcDarkActionButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    glyph: String? = null,
    enabled: Boolean = true,
    accentHighlight: Boolean = false,
    customIcon: (@Composable (Color) -> Unit)? = null,
) {
    val fill = if (accentHighlight) Color(0xFF142E21) else Color(0xFF15181F)
    val fg = if (accentHighlight) BlokirovkaColors.Ok else BlokirovkaColors.TextDim
    Surface(
        modifier = modifier
            .height(34.dp)
            .clip(RoundedCornerShape(12.dp))
            .skinClickable(enabled = enabled, onClick = onClick),
        shape = RoundedCornerShape(12.dp),
        color = if (enabled) fill else fill.copy(alpha = 0.55f),
    ) {
        Row(
            modifier = Modifier.padding(horizontal = if (text.isEmpty()) 0.dp else 10.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.Center,
        ) {
            if (customIcon != null) {
                customIcon(fg)
                if (text.isNotEmpty()) Spacer(Modifier.width(6.dp))
            } else if (glyph != null) {
                LucideIcon(glyph = glyph, tint = fg, size = 15.dp)
                if (text.isNotEmpty()) Spacer(Modifier.width(6.dp))
            }
            if (text.isNotEmpty()) {
                Text(
                    text = text,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.Medium,
                    color = if (enabled) fg else BlokirovkaColors.TextFaint,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

@Composable
fun ScreenHeader(
    eyebrow: String,
    title: String,
    subtitle: String? = null,
) {
    BlokirovkaAuraHeader(
        eyebrow = eyebrow,
        title = title,
        subtitle = subtitle,
    )
}

@Composable
fun BlokirovkaAuraHeader(
    eyebrow: String,
    title: String,
    subtitle: String? = null,
    subtitleColor: Color = BlokirovkaColors.TextFaint,
    showSpinner: Boolean = false,
) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 58.dp)
            .padding(vertical = 2.dp),
    ) {
        if (eyebrow.isNotBlank()) {
            Text(
                text = eyebrow.uppercase(),
                style = MaterialTheme.typography.labelSmall,
            )
            Spacer(Modifier.height(4.dp))
        }
        Text(
            text = title,
            fontSize = 25.sp,
            lineHeight = 30.sp,
            fontWeight = FontWeight.SemiBold,
            letterSpacing = (-0.4).sp,
            color = BlokirovkaColors.Text,
            maxLines = 1,
            softWrap = false,
            overflow = TextOverflow.Ellipsis,
        )
        if (!subtitle.isNullOrBlank()) {
            Spacer(Modifier.height(5.dp))
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    text = subtitle,
                    style = MaterialTheme.typography.bodyMedium,
                    fontSize = 13.sp,
                    color = subtitleColor,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false),
                )
                if (showSpinner) {
                    Spacer(Modifier.width(8.dp))
                    CircularProgressIndicator(
                        modifier = Modifier.size(12.dp),
                        strokeWidth = 1.8.dp,
                        color = BlokirovkaColors.Ok,
                    )
                }
            }
        }
    }
}

/**
 * Вкладки раздела 1-в-1 с ПК (`widgets::tabs`): прозрачные текстовые кнопки с тонкой зелёной чертой снизу.
 */
@Composable
fun PcSubTabs(
    tabs: List<String>,
    selectedIndex: Int,
    onSelect: (Int) -> Unit,
    modifier: Modifier = Modifier,
) {
    Row(
        modifier = modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(18.dp),
    ) {
        tabs.forEachIndexed { idx, label ->
            val selected = idx == selectedIndex
            Column(
                modifier = Modifier
                    .clip(RoundedCornerShape(8.dp))
                    .clickable(onClick = hapticCallback(HapticAction.SELECT) { if (!selected) onSelect(idx) })
                    .padding(horizontal = 4.dp, vertical = 6.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Text(
                    text = label,
                    fontSize = 13.5.sp,
                    fontWeight = if (selected) FontWeight.Medium else FontWeight.Normal,
                    color = if (selected) BlokirovkaColors.Accent else BlokirovkaColors.TextFaint,
                    maxLines = 1,
                )
                Spacer(Modifier.height(5.dp))
                Box(
                    modifier = Modifier
                        .width(if (selected) 34.dp else 0.dp)
                        .height(2.dp)
                        .background(if (selected) BlokirovkaColors.Accent else Color.Transparent),
                )
            }
        }
    }
}

/**
 * Карточка подсистемы на «Обзоре» 1-в-1 с `draw_overview_card` на ПК:
 * - голая Lucide-иконка ровно как на ПК без круглого фона/обводки;
 * - без обводки карточки и без кнопки настроек;
 * - галочка / спиннер / ошибка — ровно в ПРАВОМ ВЕРХНЕМ углу (`top = 14.dp, end = 14.dp`).
 */
@Composable
fun PcOverviewCard(
    title: String,
    detail: String,
    state: SubState,
    iconGlyph: String,
    onToggle: () -> Unit,
    modifier: Modifier = Modifier,
    powerControl: PowerControl? = null,
) {
    val requestPowerHaptic = LocalPowerHapticRequest.current
    val starting = state == SubState.OFF || state == SubState.ERROR
    val powerClick = {
        powerControl?.let { requestPowerHaptic(it, starting) }
        onToggle()
    }
    val skin = LocalUiSkin.current
    val radius = skinCardRadius(skin)
    val stateColor = when (state) {
        SubState.RUNNING -> BlokirovkaColors.Ok
        SubState.STARTING -> BlokirovkaColors.Warn
        SubState.ERROR -> BlokirovkaColors.Danger
        SubState.OFF -> BlokirovkaColors.TextDim
    }
    val targetFill = if (state == SubState.OFF) Color(0xFF0D0F14)
        else lerp(Color(0xFF0E1217), stateColor, 0.13f)
    val fillColor by animateColorAsState(targetFill, tween(220), label = "ov_fill")
    val iconColor by animateColorAsState(stateColor, tween(220), label = "ov_icon")

    Surface(
        modifier = modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(radius))
            .skinClickable(
                haptic = if (starting) HapticAction.POWER_PRESS else HapticAction.TOGGLE_OFF,
                onClick = powerClick,
            ),
        shape = RoundedCornerShape(radius),
        color = fillColor,
    ) {
        Box(modifier = Modifier.fillMaxWidth()) {
            // Значок состояния строго справа сверху — как на ПК (`rect.right() - 24, rect.top() + 26`).
            Box(
                modifier = Modifier
                    .align(Alignment.TopEnd)
                    .padding(top = 14.dp, end = 14.dp),
            ) {
                when (state) {
                    SubState.RUNNING -> {
                        Box(
                            modifier = Modifier
                                .size(22.dp)
                                .clip(CircleShape)
                                .background(BlokirovkaColors.Ok.copy(alpha = 0.16f)),
                            contentAlignment = Alignment.Center,
                        ) {
                            LucideIcon(
                                glyph = LucideGlyphs.CHECK,
                                tint = BlokirovkaColors.Ok,
                                size = 13.dp,
                            )
                        }
                    }
                    SubState.STARTING -> {
                        CircularProgressIndicator(
                            modifier = Modifier.size(16.dp),
                            strokeWidth = 2.dp,
                            color = BlokirovkaColors.Warn,
                        )
                    }
                    SubState.ERROR -> {
                        Box(
                            modifier = Modifier
                                .size(22.dp)
                                .clip(CircleShape)
                                .background(BlokirovkaColors.Danger.copy(alpha = 0.16f)),
                            contentAlignment = Alignment.Center,
                        ) {
                            LucideIcon(
                                glyph = LucideGlyphs.CLOSE,
                                tint = BlokirovkaColors.Danger,
                                size = 13.dp,
                            )
                        }
                    }
                    SubState.OFF -> Unit
                }
            }

            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 18.dp, vertical = 15.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                LucideIcon(
                    glyph = iconGlyph,
                    tint = iconColor,
                    size = 38.dp,
                )
                Spacer(Modifier.width(14.dp))
                Column(modifier = Modifier.weight(1f).padding(end = 26.dp)) {
                    Text(
                        text = title,
                        fontSize = 17.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = BlokirovkaColors.Text,
                        maxLines = 1,
                    )
                    Spacer(Modifier.height(3.dp))
                    Text(
                        text = detail,
                        fontSize = 13.sp,
                        color = if (state == SubState.OFF) BlokirovkaColors.TextFaint else BlokirovkaColors.TextDim,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
}

/**
 * Главная карточка с круглой кнопкой питания (Power Orb) 1-в-1 с `card_hero` + `power_orb` на ПК (без обводки).
 */
@Composable
fun PcHeroStage(
    state: SubState,
    title: String,
    subtitle: String? = null,
    subtitleGlyph: String? = null,
    onPowerClick: () -> Unit,
    modifier: Modifier = Modifier,
    powerControl: PowerControl? = null,
    trailingContent: (@Composable ColumnScope.() -> Unit)? = null,
) {
    val requestPowerHaptic = LocalPowerHapticRequest.current
    val starting = state == SubState.OFF || state == SubState.ERROR
    val powerClick = {
        powerControl?.let { requestPowerHaptic(it, starting) }
        onPowerClick()
    }
    val skin = LocalUiSkin.current
    val active = state == SubState.RUNNING
    val busy = state == SubState.STARTING
    val orbColor = when (state) {
        SubState.RUNNING -> BlokirovkaColors.Ok
        SubState.STARTING -> BlokirovkaColors.Warn
        SubState.ERROR -> BlokirovkaColors.Danger
        SubState.OFF -> BlokirovkaColors.TextFaint
    }
    val cardFill = when (state) {
        SubState.RUNNING -> BlokirovkaColors.ActiveCard
        SubState.STARTING -> Color(0xFF1A170E)
        SubState.ERROR -> Color(0xFF1C1014)
        SubState.OFF -> BlokirovkaColors.Card
    }

    Surface(
        modifier = modifier.fillMaxWidth(),
        shape = RoundedCornerShape(skinCardRadius(skin)),
        color = cardFill,
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 14.dp, vertical = 16.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                modifier = Modifier
                    .size(66.dp)
                    .clip(CircleShape)
                    .background(orbColor.copy(alpha = if (active) 0.14f else 0.08f))
                    .skinClickable(
                        haptic = if (starting) HapticAction.POWER_PRESS else HapticAction.TOGGLE_OFF,
                        onClick = powerClick,
                    ),
                contentAlignment = Alignment.Center,
            ) {
                Box(
                    modifier = Modifier
                        .size(56.dp)
                        .clip(CircleShape)
                        .background(
                            if (active) orbColor.copy(alpha = 0.16f) else BlokirovkaColors.Card,
                        ),
                    contentAlignment = Alignment.Center,
                ) {
                    if (busy) {
                        CircularProgressIndicator(
                            modifier = Modifier.size(48.dp),
                            strokeWidth = 2.dp,
                            color = orbColor,
                        )
                    }
                    LucideIcon(
                        glyph = LucideGlyphs.POWER,
                        tint = if (active) orbColor else BlokirovkaColors.TextDim,
                        size = 30.dp,
                    )
                }
            }

            Spacer(Modifier.width(12.dp))

            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = title,
                    fontSize = 19.sp,
                    fontWeight = FontWeight.SemiBold,
                    color = BlokirovkaColors.Text,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                if (!subtitle.isNullOrBlank()) {
                    Spacer(Modifier.height(4.dp))
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        if (subtitleGlyph != null) {
                            LucideIcon(glyph = subtitleGlyph, tint = orbColor, size = 14.dp)
                            Spacer(Modifier.width(6.dp))
                        }
                        Text(
                            text = subtitle,
                            fontSize = 13.sp,
                            color = BlokirovkaColors.TextDim,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                if (trailingContent != null) {
                    Spacer(Modifier.height(10.dp))
                    trailingContent()
                }
            }
        }
    }
}

/**
 * Компактная карточка выбора в точном стиле ПК (без грубой обводки, с галочкой справа сверху).
 */
@Composable
fun PcModeTileCard(
    title: String,
    detail: String,
    iconGlyph: String,
    selected: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val skin = LocalUiSkin.current
    val fill = if (selected) BlokirovkaColors.ActiveCard else Color(0xFF0D0F14)
    val iconCol = if (selected) BlokirovkaColors.Ok else BlokirovkaColors.TextDim

    Surface(
        modifier = modifier
            .clip(RoundedCornerShape(skinCardRadius(skin)))
            .skinClickable(haptic = HapticAction.SELECT, onClick = onClick),
        shape = RoundedCornerShape(skinCardRadius(skin)),
        color = fill,
    ) {
        Box(modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 12.dp)) {
            if (selected) {
                Box(
                    modifier = Modifier
                        .align(Alignment.TopEnd)
                        .size(20.dp)
                        .clip(CircleShape)
                        .background(BlokirovkaColors.Ok.copy(alpha = 0.16f)),
                    contentAlignment = Alignment.Center,
                ) {
                    LucideIcon(glyph = LucideGlyphs.CHECK, tint = BlokirovkaColors.Ok, size = 12.dp)
                }
            }
            Column(modifier = Modifier.fillMaxWidth()) {
                LucideIcon(glyph = iconGlyph, tint = iconCol, size = 22.dp)
                Spacer(Modifier.height(10.dp))
                Text(
                    text = title,
                    fontSize = 14.sp,
                    lineHeight = 17.sp,
                    fontWeight = FontWeight.SemiBold,
                    color = BlokirovkaColors.Text,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Spacer(Modifier.height(3.dp))
                Text(
                    text = detail,
                    fontSize = 11.5.sp,
                    lineHeight = 14.sp,
                    color = if (selected) BlokirovkaColors.TextDim else BlokirovkaColors.TextFaint,
                    maxLines = 2,
                    minLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

/**
 * Пилюля «Автоматически» с увеличенной под телефон областью нажатия и иконкой Lucide 1-в-1 с ПК.
 */
@Composable
fun PcAutoPill(
    label: String,
    active: Boolean,
    busy: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    powerControl: PowerControl? = PowerControl.AUTO,
) {
    val requestPowerHaptic = LocalPowerHapticRequest.current
    val starting = !active && !busy
    val powerClick = {
        powerControl?.let { requestPowerHaptic(it, starting) }
        onClick()
    }
    val targetFill = if (active) lerp(BlokirovkaColors.Card, BlokirovkaColors.Accent, 0.18f) else BlokirovkaColors.Card
    val targetFg = if (active) BlokirovkaColors.Accent else BlokirovkaColors.Text
    val fill by animateColorAsState(targetFill, tween(220), label = "auto_fill")
    val fg by animateColorAsState(targetFg, tween(220), label = "auto_fg")

    Surface(
        modifier = modifier
            .height(46.dp)
            .clip(RoundedCornerShape(999.dp))
            .skinClickable(
                haptic = if (starting) HapticAction.POWER_PRESS else HapticAction.TOGGLE_OFF,
                onClick = powerClick,
            ),
        shape = RoundedCornerShape(999.dp),
        color = fill,
    ) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 18.dp),
            contentAlignment = Alignment.Center,
        ) {
            Box(modifier = Modifier.align(Alignment.CenterStart)) {
                if (busy) {
                    CircularProgressIndicator(
                        modifier = Modifier.size(15.dp),
                        strokeWidth = 1.8.dp,
                        color = fg,
                    )
                } else {
                    LucideIcon(
                        glyph = if (active) LucideGlyphs.CHECK else LucideGlyphs.BOLT,
                        tint = fg,
                        size = 16.dp,
                    )
                }
            }
            Text(
                text = label,
                fontSize = 14.sp,
                fontWeight = FontWeight.Medium,
                color = fg,
                maxLines = 1,
            )
        }
    }
}

/**
 * Пилюля «Починить интернет» в нижней части экрана, с точной иконкой Lucide (wrench) как на ПК.
 */
@Composable
fun PcRepairPill(
    label: String,
    busy: Boolean,
    warning: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val fg = when {
        busy -> BlokirovkaColors.Accent
        warning -> BlokirovkaColors.Warn
        else -> BlokirovkaColors.TextDim
    }
    Surface(
        modifier = modifier
            .height(40.dp)
            .clip(RoundedCornerShape(999.dp))
            .skinClickable(enabled = !busy, haptic = HapticAction.ACTION, onClick = onClick),
        shape = RoundedCornerShape(999.dp),
        color = Color(0xFF0E1015),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        ) {
            Box {
                if (busy) {
                    CircularProgressIndicator(
                        modifier = Modifier.size(14.dp),
                        strokeWidth = 1.8.dp,
                        color = fg,
                    )
                } else {
                    LucideIcon(
                        glyph = LucideGlyphs.WRENCH,
                        tint = fg,
                        size = 18.dp,
                    )
                }
            }
            Text(
                text = label,
                fontSize = 13.sp,
                fontWeight = FontWeight.Medium,
                color = fg,
                maxLines = 1,
            )
        }
    }
}

@Composable
fun <T> SegmentedPillRow(
    items: List<Pair<T, String>>,
    selected: T,
    onSelect: (T) -> Unit,
    modifier: Modifier = Modifier,
) {
    Surface(
        modifier = modifier.fillMaxWidth(),
        shape = RoundedCornerShape(14.dp),
        color = BlokirovkaColors.Field,
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(4.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            for ((value, label) in items) {
                val active = value == selected
                Surface(
                    modifier = Modifier
                        .weight(1f)
                        .clip(RoundedCornerShape(10.dp))
                        .skinClickable { onSelect(value) },
                    shape = RoundedCornerShape(10.dp),
                    color = if (active) Color(0xFF142E21) else Color.Transparent,
                ) {
                    Box(
                        modifier = Modifier.padding(vertical = 10.dp, horizontal = 6.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            text = label,
                            fontSize = 12.5.sp,
                            fontWeight = if (active) FontWeight.SemiBold else FontWeight.Medium,
                            color = if (active) BlokirovkaColors.Ok else BlokirovkaColors.TextDim,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
        }
    }
}

@Composable
fun PcChoicePill(
    label: String,
    selected: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Surface(
        modifier = modifier
            .clip(RoundedCornerShape(12.dp))
            .skinClickable(haptic = HapticAction.SELECT, onClick = onClick),
        shape = RoundedCornerShape(12.dp),
        color = if (selected) Color(0xFF142E21) else BlokirovkaColors.BgRaised,
    ) {
        Box(
            modifier = Modifier.padding(horizontal = 12.dp, vertical = 9.dp),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                text = label,
                fontSize = 12.5.sp,
                fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                color = if (selected) BlokirovkaColors.Ok else BlokirovkaColors.TextDim,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}
