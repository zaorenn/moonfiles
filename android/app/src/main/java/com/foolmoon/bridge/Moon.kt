package com.foolmoon.bridge

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.drawscope.scale
import kotlinx.coroutines.delay
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.sin
import kotlin.random.Random

enum class Mood { SLEEP, LOOK, JOINED }

/**
 * FoolMoon's moon as the bridge's state: asleep while it is off; its star goes round and round while it looks for the computer;
 * joined, the star comes to rest on its place in the logo. [part] draws how far a file is, round the moon.
 */
@Composable
fun MoonFace(mood: Mood, part: Float?, modifier: Modifier = Modifier) {
    val turn = remember { Animatable(REST) }
    val open by animateFloatAsState(if (mood == Mood.SLEEP) 0f else 1f, spring(0.7f, 160f), label = "eyes")
    val lit by animateFloatAsState(if (mood == Mood.JOINED) 1f else if (mood == Mood.LOOK) 0.75f else 0.18f, tween(600), label = "lit")
    val blink = remember { Animatable(1f) }
    val done by animateFloatAsState(part ?: 0f, spring(1f, 90f), label = "part")
    LaunchedEffect(mood) {
        when (mood) {
            Mood.LOOK -> turn.animateTo(turn.value + 360f, infiniteRepeatable(tween(2600, easing = LinearEasing), RepeatMode.Restart))
            // from where it is, once more round and to its place
            else -> {
                val from = ((turn.value % 360f) + 360f) % 360f
                turn.snapTo(from)
                turn.animateTo(REST + if (from > REST - 60f) 360f else 0f, spring(0.62f, 40f))
            }
        }
    }
    LaunchedEffect(mood) {
        blink.snapTo(1f)
        while (mood != Mood.SLEEP) {
            delay(Random.nextLong(2200, 6000))
            repeat(if (Random.nextInt(5) == 0) 2 else 1) {
                blink.animateTo(0.08f, tween(70))
                blink.animateTo(1f, tween(120))
            }
        }
    }
    Canvas(modifier) {
        val k = size.minDimension / 128f
        scale(k, k, Offset.Zero) { moon(turn.value, lit, (open * blink.value).coerceAtLeast(0.07f), open, if (part != null) done else null) }
    }
}

/** Where the star stands in the logo, in degrees round the orbit. */
private const val REST = 318f
private val RED = listOf(Color(0xFFFF7A6B), Color(0xFFE0343A), Color(0xFF8E1220))

private fun DrawScope.moon(turn: Float, lit: Float, eyes: Float, awake: Float, part: Float?) {
    val c = Offset(64f, 62f)
    val a = turn * PI.toFloat() / 180f
    val orb = Brush.horizontalGradient(listOf(Color(0xFF8E1220), Color(0xFFDB3036), Color(0xFFFF6A5E)), 12f, 116f)
    val box = Offset(c.x - 53f, c.y - 18f)
    val whole = Size(106f, 36f)
    // the star's place on the tilted orbit; behind the moon in the upper half
    val star = Offset(c.x + 53f * cos(a), c.y + 18f * sin(a))
    val behind = sin(a) < 0 && cos(a) < 0.62f && cos(a) > -0.62f
    rotate(-24f, c) {
        drawArc(orb, 180f, 180f, false, box, whole, alpha = 0.55f * lit, style = Stroke(2.2f, cap = StrokeCap.Round))
        if (behind) star(star, 7f, lit, -24f)
    }
    drawCircle(Brush.radialGradient(listOf(Color(0xFFDB3036).copy(alpha = 0.26f * lit), Color.Transparent), c, 62f), 62f, c)
    drawCircle(Brush.linearGradient(RED, Offset(92f, 24f), Offset(40f, 90f)), 36.5f, Offset(c.x + 3.6f, c.y - 3.6f), alpha = 0.35f + 0.65f * lit)
    drawCircle(Brush.radialGradient(listOf(Color(0xFF33232A), Color(0xFF171013), Color(0xFF0E090B)), Offset(74f, 46f), 52f), 32f, c)
    drawCircle(Brush.linearGradient(listOf(Color(0xFFFFA092), Color(0xFFFF6F63), Color(0xFFC2272F)), Offset(42f, 38f), Offset(86f, 88f)), 32f, c, alpha = 0.3f + 0.7f * lit, style = Stroke(1.7f))
    val h = 14f * eyes
    for (x in floatArrayOf(c.x - 10.5f, c.x + 10.5f)) {
        if (awake < 0.25f) drawLine(Color(0xFFFFF6F2).copy(alpha = 0.55f), Offset(x - 4.5f, c.y - 6f), Offset(x + 4.5f, c.y - 6f), 2.6f, StrokeCap.Round)
        else drawRoundRect(Color(0xFFFFF6F2), Offset(x - 3.4f, c.y - 7f - h / 2), Size(6.8f, h), androidx.compose.ui.geometry.CornerRadius(3.4f, minOf(3.4f, h / 2)))
    }
    rotate(-24f, c) {
        drawArc(orb, 0f, 180f, false, box, whole, alpha = lit, style = Stroke(3.6f, cap = StrokeCap.Round))
        if (!behind) star(star, 9.5f, lit, -24f)
    }
    if (part != null) {
        drawArc(Color(0x33FFFFFF), -90f, 360f, false, Offset(c.x - 45f, c.y - 45f), Size(90f, 90f), style = Stroke(2.4f))
        drawArc(orb, -90f, 360f * part, false, Offset(c.x - 45f, c.y - 45f), Size(90f, 90f), style = Stroke(3.4f, cap = StrokeCap.Round))
    }
}

private fun DrawScope.star(at: Offset, r: Float, lit: Float, back: Float) {
    val p = Path().apply {
        val w = r * 0.18f
        moveTo(at.x, at.y - r)
        quadraticTo(at.x + w, at.y - w, at.x + r, at.y)
        quadraticTo(at.x + w, at.y + w, at.x, at.y + r)
        quadraticTo(at.x - w, at.y + w, at.x - r, at.y)
        quadraticTo(at.x - w, at.y - w, at.x, at.y - r)
        close()
    }
    drawCircle(Brush.radialGradient(listOf(Color(0xFFFF6A5E).copy(alpha = 0.55f * lit), Color.Transparent), at, r * 1.9f), r * 1.9f, at)
    // (the star stays upright on the tilted orbit)
    rotate(-back, at) { drawPath(p, Brush.verticalGradient(listOf(Color(0xFFFFA092), Color(0xFFF0444A)), at.y - r, at.y + r), alpha = 0.3f + 0.7f * lit) }
}
