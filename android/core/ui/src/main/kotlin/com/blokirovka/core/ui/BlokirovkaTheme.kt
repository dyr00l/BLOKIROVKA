package com.blokirovka.core.ui

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp

/**
 * Токены дизайн-системы BLOKIROVKA (по docs/DESIGN.md).
 */
object BlokirovkaColors {
    val Bg = Color(0xFF08090C)
    val BgRaised = Color(0xFF0C0E12)
    val Card = Color(0xFF101217)
    val CardHover = Color(0xFF161920)
    val Field = Color(0xFF0B0D11)
    val Stroke = Color(0xFF1D2128)
    val StrokeStrong = Color(0xFF2E343F)

    val Text = Color(0xFFF2F4F8)
    val TextDim = Color(0xFFC6CCD8)
    val TextFaint = Color(0xFF8C93A2)

    val Ok = Color(0xFF74D696)
    val Accent = Ok
    val ActiveCard = lerp(Color(0xFF0E1217), Accent, 0.13f)
    val ActiveControl = lerp(Card, Accent, 0.23f)
    val Warn = Color(0xFFECC566)
    val Danger = Color(0xFFFF929F)
}

private val DarkScheme = darkColorScheme(
    primary = BlokirovkaColors.Accent,
    onPrimary = BlokirovkaColors.Bg,
    secondary = BlokirovkaColors.Ok,
    onSecondary = BlokirovkaColors.Bg,
    background = BlokirovkaColors.Bg,
    onBackground = BlokirovkaColors.Text,
    surface = BlokirovkaColors.Card,
    onSurface = BlokirovkaColors.Text,
    surfaceVariant = BlokirovkaColors.BgRaised,
    onSurfaceVariant = BlokirovkaColors.TextDim,
    outline = BlokirovkaColors.Stroke,
    error = BlokirovkaColors.Danger,
)

private val BlokirovkaTypography = Typography(
    headlineLarge = TextStyle(
        fontSize = 30.sp,
        fontWeight = FontWeight.SemiBold,
        letterSpacing = (-0.5).sp,
        color = BlokirovkaColors.Text,
    ),
    titleLarge = TextStyle(
        fontSize = 20.sp,
        fontWeight = FontWeight.SemiBold,
        color = BlokirovkaColors.Text,
    ),
    titleMedium = TextStyle(
        fontSize = 15.sp,
        fontWeight = FontWeight.SemiBold,
        color = BlokirovkaColors.Text,
    ),
    bodyMedium = TextStyle(
        fontSize = 14.sp,
        color = BlokirovkaColors.TextDim,
    ),
    labelSmall = TextStyle(
        fontSize = 11.sp,
        fontWeight = FontWeight.SemiBold,
        letterSpacing = 0.8.sp,
        color = BlokirovkaColors.TextFaint,
    ),
)

@Composable
fun BlokirovkaTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = DarkScheme,
        typography = BlokirovkaTypography,
        content = content,
    )
}
