package com.blokirovka.core.ui

import android.graphics.Paint
import android.graphics.Rect
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

val LucideFontFamily = FontFamily(Font(R.font.lucide))

/**
 * Кодовые точки Lucide ровно из `src/ui/icons.rs` ПК-версии BLOKIROVKA.
 */
object LucideGlyphs {
    const val COMPASS = "\uE09B"
    const val GLOBE = "\uE0E8"
    const val SHIELD = "\uE158"
    const val LINK = "\uE102"
    const val GEAR = "\uE154"
    const val BOLT = "\uE1B4"
    const val CHECK = "\uE06C"
    const val WRENCH = "\uE1B1"
    const val POWER = "\uE140"
    const val PLUS = "\uE13D"
    const val TRASH = "\uE18E"
    const val CLOSE = "\uE1B2"
    const val REFRESH = "\uE145"
    const val CLIPBOARD = "\uE085"
    const val SPARKLES = "\uE412"
    const val GRID = "\uE0FF"
    const val SHARE = "\uE156"
    const val LOCK = "\uE104"
    const val ROCKET = "\uE286"
}

@Volatile
private var cachedLucideTypeface: android.graphics.Typeface? = null

private fun resolveLucideTypeface(context: android.content.Context): android.graphics.Typeface? {
    cachedLucideTypeface?.let { return it }
    return runCatching { context.applicationContext.resources.getFont(R.font.lucide) }
        .getOrNull()
        ?.also { cachedLucideTypeface = it }
}

/**
 * Отрисовка глифа Lucide с точным геометрическим центрированием по реальному bounding box
 * (как `mesh_bounds.center()` в `src/ui/icons.rs` на ПК).
 */
@Composable
fun LucideIcon(
    glyph: String,
    tint: Color,
    size: Dp = 22.dp,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val typeface = remember { resolveLucideTypeface(context) }
    val paint = remember {
        Paint(Paint.ANTI_ALIAS_FLAG).apply {
            isSubpixelText = true
            textAlign = Paint.Align.LEFT
        }
    }
    val bounds = remember { Rect() }

    Canvas(modifier = modifier.size(size)) {
        val side = this.size.minDimension
        paint.color = tint.toArgb()
        paint.textSize = side * 0.92f
        if (typeface != null) {
            paint.typeface = typeface
        }
        paint.getTextBounds(glyph, 0, glyph.length, bounds)
        val x = if (bounds.isEmpty) {
            side * 0.5f - paint.measureText(glyph) * 0.5f
        } else {
            side * 0.5f - bounds.exactCenterX()
        }
        val y = if (bounds.isEmpty) {
            side * 0.5f - (paint.ascent() + paint.descent()) * 0.5f
        } else {
            side * 0.5f - bounds.exactCenterY()
        }
        drawContext.canvas.nativeCanvas.drawText(glyph, x, y, paint)
    }
}

/**
 * Иконка копирования 1-в-1 с `Icon::Copy` из `src/ui/icons.rs` ПК-версии.
 */
@Composable
fun CopyIcon(
    tint: Color,
    size: Dp = 16.dp,
    modifier: Modifier = Modifier,
) {
    Canvas(modifier = modifier.size(size)) {
        val s = this.size.minDimension
        val strokePx = (s * 0.11f).coerceIn(2.0f, 5.0f)
        val boxS = s * 0.60f
        val margin = s * 0.11f
        val frontPos = s - margin - boxS
        val corner = s * 0.12f

        val backPath = Path().apply {
            moveTo(margin, margin + boxS * 0.72f)
            lineTo(margin, margin + corner)
            quadraticTo(margin, margin, margin + corner, margin)
            lineTo(margin + boxS * 0.72f, margin)
        }
        drawPath(
            path = backPath,
            color = tint,
            style = Stroke(width = strokePx, cap = StrokeCap.Round, join = StrokeJoin.Round),
        )
        drawRoundRect(
            color = tint,
            topLeft = Offset(frontPos, frontPos),
            size = Size(boxS, boxS),
            cornerRadius = CornerRadius(corner, corner),
            style = Stroke(width = strokePx, cap = StrokeCap.Round, join = StrokeJoin.Round),
        )
    }
}
