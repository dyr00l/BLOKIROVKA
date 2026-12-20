package com.blokirovka.core.ui

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.os.SystemClock
import android.os.VibrationAttributes
import android.os.VibrationEffect
import android.os.Vibrator
import android.view.HapticFeedbackConstants
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.remember
import com.blokirovka.core.model.AppConfig
import com.blokirovka.core.model.EngineSnapshot
import com.blokirovka.core.model.SubState
import kotlinx.coroutines.delay
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.platform.LocalView

val LocalHapticsEnabled = staticCompositionLocalOf { true }

enum class HapticAction { TAP, SELECT, TOGGLE, TOGGLE_OFF, ACTION, POWER_PRESS, POWER_READY }

@Composable
fun hapticCallback(action: HapticAction, onClick: () -> Unit): () -> Unit {
    val view = LocalView.current
    val enabled = LocalHapticsEnabled.current
    return {
        if (enabled) {
            val effect = when (action) {
                HapticAction.TAP -> HapticFeedbackConstants.KEYBOARD_TAP
                HapticAction.SELECT -> if (Build.VERSION.SDK_INT >= 34) HapticFeedbackConstants.SEGMENT_TICK
                    else HapticFeedbackConstants.CLOCK_TICK
                HapticAction.TOGGLE -> if (Build.VERSION.SDK_INT >= 34) HapticFeedbackConstants.TOGGLE_ON
                    else HapticFeedbackConstants.VIRTUAL_KEY
                HapticAction.TOGGLE_OFF -> if (Build.VERSION.SDK_INT >= 34) HapticFeedbackConstants.TOGGLE_OFF
                    else HapticFeedbackConstants.VIRTUAL_KEY
                HapticAction.POWER_PRESS -> HapticFeedbackConstants.VIRTUAL_KEY
                HapticAction.POWER_READY -> if (Build.VERSION.SDK_INT >= 30) HapticFeedbackConstants.CONFIRM
                    else HapticFeedbackConstants.CLOCK_TICK
                HapticAction.ACTION -> if (Build.VERSION.SDK_INT >= 30) HapticFeedbackConstants.CONFIRM
                    else HapticFeedbackConstants.LONG_PRESS
            }
            val played = when (action) {
                HapticAction.POWER_PRESS -> playPowerEffect(view, ready = false)
                HapticAction.POWER_READY -> playPowerEffect(view, ready = true)
                else -> false
            }
            if (!played && !view.performHapticFeedback(effect) && effect != HapticFeedbackConstants.VIRTUAL_KEY) {
                view.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
            }
        }
        onClick()
    }
}


private fun playPowerEffect(view: android.view.View, ready: Boolean): Boolean {
    if (Build.VERSION.SDK_INT < 33 || !view.isHapticFeedbackEnabled) return false
    val context: Context = view.context
    if (context.checkSelfPermission(Manifest.permission.VIBRATE) != PackageManager.PERMISSION_GRANTED) return false
    if (android.provider.Settings.System.getInt(context.contentResolver,
            android.provider.Settings.System.HAPTIC_FEEDBACK_ENABLED, 1) == 0) return false
    val vibrator = context.getSystemService(Vibrator::class.java) ?: return false
    val rise = VibrationEffect.Composition.PRIMITIVE_SLOW_RISE
    val effect = when {
        ready && vibrator.areAllPrimitivesSupported(rise) ->
            VibrationEffect.startComposition().addPrimitive(rise, 0.34f).compose()
        ready && vibrator.hasAmplitudeControl() ->
            VibrationEffect.createOneShot(38, 42)
        !ready && vibrator.hasAmplitudeControl() -> VibrationEffect.createOneShot(18, 110)
        else -> return false
    }
    vibrator.vibrate(effect, VibrationAttributes.createForUsage(VibrationAttributes.USAGE_TOUCH))
    return true
}

enum class PowerControl { AUTO, VPN, ZAPRET, TGWS }

val LocalPowerHapticRequest = staticCompositionLocalOf<(PowerControl, Boolean) -> Unit> { { _, _ -> } }

@Composable
fun rememberPowerHapticRequest(snapshot: EngineSnapshot, config: AppConfig): (PowerControl, Boolean) -> Unit {
    val enabled = LocalHapticsEnabled.current
    val complete = hapticCallback(HapticAction.POWER_READY) {}
    val pending = remember { mutableStateMapOf<PowerControl, Long>() }

    for (control in PowerControl.entries) {
        val requestedAt = pending[control]
        val state = when (control) {
            PowerControl.AUTO -> when {
                snapshot.errorMessage != null || snapshot.vpnState == SubState.ERROR ||
                    snapshot.dpiState == SubState.ERROR || snapshot.tgwsState == SubState.ERROR -> SubState.ERROR
                config.autoMode && snapshot.auto && snapshot.running &&
                    (!config.vpnEnabled || snapshot.vpnState == SubState.RUNNING) &&
                    (!config.dpiEnabled || snapshot.dpiState == SubState.RUNNING) &&
                    (!config.tgwsEnabled || snapshot.tgwsState == SubState.RUNNING) -> SubState.RUNNING
                else -> SubState.OFF
            }
            PowerControl.VPN -> snapshot.vpnState
            PowerControl.ZAPRET -> snapshot.dpiState
            PowerControl.TGWS -> snapshot.tgwsState
        }
        LaunchedEffect(enabled, control, requestedAt, state) {
            if (requestedAt == null) return@LaunchedEffect
            val elapsed = SystemClock.elapsedRealtime() - requestedAt
            when {
                !enabled || state == SubState.ERROR || elapsed >= 15_000L -> pending.remove(control)
                state == SubState.RUNNING -> {
                    delay((120L - elapsed).coerceAtLeast(0))
                    pending.remove(control)
                    complete()
                }
                else -> {
                    delay(15_000L - elapsed)
                    pending.remove(control)
                }
            }
        }
    }
    return remember(enabled) {
        { control, starting ->
            if (enabled && starting) pending[control] = SystemClock.elapsedRealtime()
            else pending.remove(control)
        }
    }
}
