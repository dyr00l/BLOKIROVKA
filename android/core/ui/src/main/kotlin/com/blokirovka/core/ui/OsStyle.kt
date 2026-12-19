package com.blokirovka.core.ui

import android.os.Build
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.blokirovka.core.model.UiSkin

val LocalUiSkin = staticCompositionLocalOf { UiSkin.BLOKIROVKA }

fun resolveUiSkin(configured: UiSkin): UiSkin {
    if (configured != UiSkin.AUTO) return configured
    val mfg = "${Build.MANUFACTURER} ${Build.BRAND}".lowercase()
    return when {
        "oneplus" in mfg || "oppo" in mfg || "realme" in mfg -> UiSkin.COLOR_OS
        "google" in mfg -> UiSkin.PIXEL
        "xiaomi" in mfg || "redmi" in mfg || "poco" in mfg -> UiSkin.HYPER_OS
        else -> UiSkin.BLOKIROVKA
    }
}

fun detectedOsLabel(): String {
    val mfg = "${Build.MANUFACTURER} ${Build.BRAND}".lowercase()
    return when {
        "oneplus" in mfg || "oppo" in mfg || "realme" in mfg -> "ColorOS / OnePlus"
        "google" in mfg -> "Pixel / Material You"
        "xiaomi" in mfg || "redmi" in mfg || "poco" in mfg -> "HyperOS / Xiaomi"
        else -> Build.MANUFACTURER.replaceFirstChar { it.uppercase() }
    }
}

fun skinCardRadius(skin: UiSkin): Dp = when (skin) {
    UiSkin.COLOR_OS -> 24.dp
    UiSkin.HYPER_OS -> 22.dp
    UiSkin.PIXEL, UiSkin.BLOKIROVKA, UiSkin.AUTO -> 20.dp
}

fun Modifier.skinClickable(
    enabled: Boolean = true,
    haptic: HapticAction = HapticAction.TAP,
    onClick: () -> Unit,
): Modifier = composed {
    val src = remember { MutableInteractionSource() }
    this
        .skinPressScale(interactionSource = src, enabled = enabled)
        .clickable(
            interactionSource = src,
            indication = ripple(),
            enabled = enabled,
            onClick = hapticCallback(haptic, onClick),
        )
}

fun Modifier.skinPressScale(
    interactionSource: MutableInteractionSource? = null,
    enabled: Boolean = true,
): Modifier = composed {
    val skin = LocalUiSkin.current
    val src = interactionSource ?: remember { MutableInteractionSource() }
    val pressed by src.collectIsPressedAsState()
    val targetScale = when {
        !enabled || !pressed -> 1f
        skin == UiSkin.COLOR_OS || skin == UiSkin.HYPER_OS -> 0.965f
        else -> 0.985f
    }
    val damping = when (skin) {
        UiSkin.COLOR_OS -> 0.65f
        UiSkin.HYPER_OS -> 0.72f
        else -> 0.85f
    }
    val stiffness = when (skin) {
        UiSkin.COLOR_OS -> 420f
        UiSkin.HYPER_OS -> 480f
        else -> 550f
    }
    val scale by animateFloatAsState(
        targetValue = targetScale,
        animationSpec = spring(dampingRatio = damping, stiffness = stiffness),
        label = "skin_press_scale",
    )
    this.graphicsLayer {
        scaleX = scale
        scaleY = scale
    }
}
