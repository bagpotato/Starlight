package io.github.bagpotato.starlight.ui

import android.content.Context
import android.os.PowerManager
import android.provider.Settings
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import kotlin.math.PI
import kotlin.math.sin
import kotlin.random.Random

private class Star(val x: Float, val y: Float, val r: Float, val phase: Float, val speed: Float, val warm: Boolean)

/** Reduced motion (animations off) or battery saver: keep the sky still. */
fun lowMotion(context: Context): Boolean {
    val scale = Settings.Global.getFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f)
    val saver = context.getSystemService(PowerManager::class.java)?.isPowerSaveMode == true
    return scale == 0f || saver
}

/**
 * "The grid as a sky": a light version of the desktop Star-Vids background.
 * Slate night with twinkling stars in dark mode, porcelain dawn in light mode.
 */
@Composable
fun StarField(modifier: Modifier = Modifier, animate: Boolean = true, tint: Color) {
    val c = Sl
    val context = LocalContext.current
    val still = remember(animate) { !animate || lowMotion(context) }
    val stars = remember {
        val rnd = Random(0x5747)
        List(120) {
            Star(
                x = rnd.nextFloat(), y = rnd.nextFloat(),
                r = 0.6f + rnd.nextFloat() * rnd.nextFloat() * 2.2f,
                phase = rnd.nextFloat() * 2f * PI.toFloat(),
                speed = (1 + rnd.nextInt(3)).toFloat(), // whole multiples keep the loop seamless
                warm = rnd.nextFloat() < 0.12f,
            )
        }
    }
    val t = if (!still) {
        rememberInfiniteTransition(label = "twinkle").animateFloat(
            initialValue = 0f,
            targetValue = 2f * PI.toFloat(),
            animationSpec = infiniteRepeatable(tween(9000, easing = LinearEasing), RepeatMode.Restart),
            label = "t",
        )
    } else null

    Canvas(modifier) {
        val top = if (c.dark) Color(0xFF070B16) else Color(0xFFF7FAFE)
        val bottom = if (c.dark) Color(0xFF111A33) else Color(0xFFE2EBF8)
        drawRect(Brush.verticalGradient(listOf(top, c.canvas, bottom)))
        val glow = tint.copy(alpha = if (c.dark) 0.22f else 0.14f)
        drawCircle(
            Brush.radialGradient(listOf(glow, Color.Transparent), center = Offset(size.width * 0.85f, size.height * 0.1f), radius = size.width),
            radius = size.width, center = Offset(size.width * 0.85f, size.height * 0.1f),
        )
        drawCircle(
            Brush.radialGradient(listOf(c.private.copy(alpha = if (c.dark) 0.16f else 0.08f), Color.Transparent),
                center = Offset(size.width * 0.1f, size.height * 0.8f), radius = size.width * 0.8f),
            radius = size.width * 0.8f, center = Offset(size.width * 0.1f, size.height * 0.8f),
        )
        val time = t?.value ?: 0f
        for (s in stars) {
            val twinkle = 0.55f + 0.45f * sin(time * s.speed + s.phase)
            val color = when {
                !c.dark -> Color(0xFF6F8BC4)
                s.warm -> Color(0xFFFFE3B8)
                else -> Color(0xFFDCE8FF)
            }
            val alpha = if (c.dark) 0.25f + 0.65f * twinkle else 0.12f + 0.25f * twinkle
            drawCircle(color.copy(alpha = alpha), radius = s.r * density * 0.8f, center = Offset(s.x * size.width, s.y * size.height))
        }
    }
}
