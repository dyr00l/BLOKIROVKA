package com.blokirovka.core.ui

import android.graphics.BlendMode
import android.graphics.Color
import android.graphics.ColorMatrix
import android.graphics.ColorMatrixColorFilter
import android.graphics.ComposeShader
import android.graphics.LinearGradient
import android.graphics.RenderEffect
import android.graphics.Shader
import android.os.Build
import androidx.annotation.RequiresApi
import androidx.compose.runtime.Composable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.graphics.asComposeRenderEffect
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.layer.drawLayer
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.rememberGraphicsLayer
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp

val LocalDockInset = staticCompositionLocalOf<Dp> { 0.dp }

@Composable
fun Modifier.dockBackdrop(height: Dp): Modifier {
    if (Build.VERSION.SDK_INT < 31) return this
    val scene = rememberGraphicsLayer()
    val strip = rememberGraphicsLayer()
    return drawWithCache {
        val width = size.width.toInt()
        val depth = minOf(height.roundToPx(), size.height.toInt())
        if (width <= 0 || depth <= 0) {
            onDrawWithContent { drawContent() }
        } else {
            val radius = 6.dp.toPx()
            val margin = (radius * 3f).toInt().coerceAtMost(size.height.toInt() - depth)
            val top = size.height - depth - margin
            val stripSize = IntSize(width, depth + margin)
            val effect = dockBlurEffect(width.toFloat(), depth.toFloat(), margin.toFloat(), radius)
            onDrawWithContent {
                if (!drawContext.canvas.nativeCanvas.isHardwareAccelerated) {
                    drawContent()
                    return@onDrawWithContent
                }
                scene.record { this@onDrawWithContent.drawContent() }
                drawLayer(scene)
                strip.renderEffect = effect
                strip.record(size = stripSize) {
                    translate(top = -top) { drawLayer(scene) }
                }
                translate(top = top) { drawLayer(strip) }
            }
        }
    }
}

@RequiresApi(31)
private fun dockBlurEffect(width: Float, depth: Float, margin: Float, radius: Float):
    androidx.compose.ui.graphics.RenderEffect {
    val vertical = LinearGradient(
        0f, margin, 0f, margin + depth,
        intArrayOf(Color.TRANSPARENT, Color.BLACK),
        floatArrayOf(0f, 0.38f),
        Shader.TileMode.CLAMP,
    )
    val horizontal = LinearGradient(
        0f, 0f, width, 0f,
        intArrayOf(Color.TRANSPARENT, Color.BLACK, Color.BLACK, Color.TRANSPARENT),
        floatArrayOf(0f, 0.06f, 0.94f, 1f),
        Shader.TileMode.CLAMP,
    )
    val mask = RenderEffect.createShaderEffect(ComposeShader(vertical, horizontal, BlendMode.DST_IN))
    val blur = RenderEffect.createBlurEffect(radius, radius, Shader.TileMode.CLAMP)
    // Уменьшаем контраст ярких деталей в самом размытии, сохраняя прозрачность маски.
    val dim = ColorMatrix().apply { setScale(0.66f, 0.66f, 0.66f, 1f) }
    val tonedBlur = RenderEffect.createColorFilterEffect(ColorMatrixColorFilter(dim), blur)
    return RenderEffect.createBlendModeEffect(tonedBlur, mask, BlendMode.DST_IN).asComposeRenderEffect()
}
