package com.foolmoon.bridge

import android.content.Context
import android.view.HapticFeedbackConstants
import android.view.View
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.json.JSONObject

/** The colours of FoolMoon's own materials (moonstone by night, paper by day), and a black one for screens that light each dot. */
data class Skin(
    val light: Boolean,
    val ground: Color,
    val top: Color,
    val plate: Color,
    val sunk: Color,
    val ink: Color,
    val ink2: Color,
    val ink3: Color,
    val line: Color,
    val shine: Color,
    val acc: Color = Color(0xFFDB3036),
    /** The accent as text on the ground. */
    val accInk: Color,
    val ok: Color,
    /** What is written on the accent. */
    val onAcc: Color = Color.White,
) {
    /** A key that matters: the accent, lit from above. */
    val fill get() = Brush.verticalGradient(listOf(lerp(acc, Color.White, 0.13f), lerp(acc, Color.Black, 0.1f)))
}

private val NIGHT = Skin(
    false, Color(0xFF1A1615), Color(0xFF302B2A), Color(0xFF262120), Color(0xFF161111), Color(0xFFF5EEEE), Color(0xFFBCB5B5), Color(0xFF928B8A),
    Color(0x17F5EEEE), Color(0x24FFFFFF), accInk = Color(0xFFFF6B66), ok = Color(0xFF57C793),
)
private val BLACK = Skin(
    false, Color(0xFF000000), Color(0xFF1B1717), Color(0xFF131010), Color(0xFF0A0808), Color(0xFFF5EEEE), Color(0xFFB4ACAC), Color(0xFF8B8383),
    Color(0x1FF5EEEE), Color(0x1AFFFFFF), accInk = Color(0xFFFF6B66), ok = Color(0xFF57C793),
)
private val DAY = Skin(
    true, Color(0xFFEAE3D5), Color(0xFFFAF6EE), Color(0xFFF5EEE0), Color(0xFFE0D8C8), Color(0xFF201C17), Color(0xFF4E4C45), Color(0xFF65615A),
    Color(0x1F201C17), Color(0xD9FFFFFF), accInk = Color(0xFFC30A22), ok = Color(0xFF007242),
)

val LocalSkin = staticCompositionLocalOf { NIGHT }
val skin: Skin @Composable get() = LocalSkin.current

/** The computer's colours as FoolMoon there names them (a word of kind "look"); null when none came yet or it is not whole. */
fun skinOfPc(look: String): Skin? = try {
    val o = JSONObject(look)
    val m = o.getJSONObject("colors")
    // "#rrggbb" or "#rrggbbaa"
    fun c(k: String): Color = m.getString(k).drop(1).let { h -> Color((if (h.length == 8) h.substring(6).toLong(16) else 0xFF).shl(24) or h.substring(0, 6).toLong(16)) }
    val light = o.getBoolean("light")
    val raise = c("raise")
    Skin(
        light, c("canvas"), lerp(raise, Color.White, if (light) 0.4f else 0.05f), raise, c("sunk"), c("ink1"), c("ink2"), c("ink3"), c("line"), c("rim"),
        c("accent"), c("accentInk"), c("ok"), c("onAccent"),
    )
} catch (_: Exception) {
    null
}

fun skinOf(name: String, dark: Boolean): Skin = when (name) {
    "pc" -> skinOfPc(Prefs.pcLook.value) ?: skinOf("system", dark)
    "night" -> NIGHT
    "black" -> BLACK
    "day" -> DAY
    else -> if (dark) NIGHT else DAY
}

@Composable
fun MoonTheme(content: @Composable () -> Unit) {
    val dark = isSystemInDarkTheme()
    val look = Prefs.look.value
    val came = Prefs.pcLook.value
    val s = turning(remember(look, came, dark) { skinOf(look, dark) })
    CompositionLocalProvider(LocalSkin provides s) {
        MaterialTheme(
            colorScheme = if (s.light) lightColorScheme(background = s.ground, surface = s.plate, primary = s.acc, onBackground = s.ink, onSurface = s.ink)
            else darkColorScheme(background = s.ground, surface = s.plate, primary = s.acc, onBackground = s.ink, onSurface = s.ink),
            content = content,
        )
    }
}

/** One look goes over into the next, colour by colour, as on the computer. */
@Composable
private fun turning(to: Skin): Skin {
    @Composable
    fun c(v: Color) = animateColorAsState(v, tween(420), label = "look").value
    return Skin(to.light, c(to.ground), c(to.top), c(to.plate), c(to.sunk), c(to.ink), c(to.ink2), c(to.ink3), c(to.line), c(to.shine), c(to.acc), c(to.accInk), c(to.ok), c(to.onAcc))
}

// ---- icons

private val drawn = HashMap<String, List<Pair<Path, Line>>>()

private fun shapes(name: String) = drawn.getOrPut(name) { ICONS[name].orEmpty().map { PathParser().parsePathString(it.d).toPath() to it } }

/** One of the family's icons; [key] colours the part that says what it does. */
@Composable
fun Ico(name: String, size: Dp = 22.dp, color: Color = skin.ink, key: Color = color, modifier: Modifier = Modifier) {
    val l = remember(name) { shapes(name) }
    Canvas(modifier.size(size)) {
        val k = this.size.width / 24f
        scale(k, k, Offset.Zero) {
            for ((p, how) in l) {
                val c = if (how.key) key else color
                if (how.filled) drawPath(p, c)
                drawPath(p, c, style = Stroke(if (how.width > 0) how.width else 1.8f, cap = StrokeCap.Round, join = StrokeJoin.Round))
            }
        }
    }
}

// ---- touch

/** A light tick under the finger, when the user wants them. */
fun tick(v: View, strong: Boolean = false) {
    if (Prefs.haptics.value) v.performHapticFeedback(if (strong) HapticFeedbackConstants.LONG_PRESS else HapticFeedbackConstants.KEYBOARD_TAP)
}

/** Pressed, it gives way a little, as everything in FoolMoon does. */
fun Modifier.press(enabled: Boolean = true, name: String? = null, deep: Float = 0.96f, onClick: () -> Unit): Modifier = composed {
    val v = LocalView.current
    val src = remember { MutableInteractionSource() }
    val down by src.collectIsPressedAsState()
    val s by animateFloatAsState(if (down) deep else 1f, spring(0.55f, 900f), label = "press")
    val dim by animateFloatAsState(if (enabled) 1f else 0.45f, label = "dim")
    graphicsLayer {
        scaleX = s
        scaleY = s
        alpha = dim
    }
        .then(if (name != null) Modifier.semantics { contentDescription = name } else Modifier)
        .clickable(src, null, enabled, role = Role.Button) {
            tick(v)
            onClick()
        }
}

// ---- type

@Composable
fun T(
    text: String, modifier: Modifier = Modifier, size: TextUnit = 15.sp, color: Color = skin.ink, weight: FontWeight = FontWeight.Normal,
    lines: Int = Int.MAX_VALUE, align: TextAlign? = null, track: TextUnit = TextUnit.Unspecified,
) = Text(
    text, modifier, maxLines = lines, overflow = TextOverflow.Ellipsis, textAlign = align,
    style = TextStyle(color = color, fontSize = size, fontWeight = weight, lineHeight = size * 1.35f, letterSpacing = track),
)

@Composable
fun Big(text: String, modifier: Modifier = Modifier) = T(text, modifier, 27.sp, weight = FontWeight.SemiBold, track = (-0.5).sp)

@Composable
fun Quiet(text: String, modifier: Modifier = Modifier, align: TextAlign? = null) = T(text, modifier, 13.5.sp, skin.ink2, align = align)

// ---- surfaces

/** A raised plate: the light comes from above, a hairline holds its edge. */
@Composable
fun Plate(modifier: Modifier = Modifier, pad: Dp = 16.dp, round: Dp = 22.dp, content: @Composable ColumnScope.() -> Unit) {
    val s = skin
    val shape = RoundedCornerShape(round)
    Column(
        modifier.fillMaxWidth().clip(shape).background(Brush.verticalGradient(listOf(s.top, s.plate), endY = 260f))
            .border(1.dp, Brush.verticalGradient(listOf(s.shine, s.line)), shape).padding(pad),
        content = content,
    )
}

/** A well: what a key, a field or a list row lies in. */
@Composable
fun Modifier.well(round: Dp = 14.dp): Modifier {
    val shape = RoundedCornerShape(round)
    return clip(shape).background(skin.sunk).border(1.dp, skin.line, shape)
}

@Composable
fun Btn(text: String, modifier: Modifier = Modifier, icon: String? = null, strong: Boolean = false, enabled: Boolean = true, onClick: () -> Unit) {
    val s = skin
    val shape = RoundedCornerShape(16.dp)
    Row(
        modifier.press(enabled, onClick = onClick).clip(shape)
            .background(if (strong) s.fill else Brush.verticalGradient(listOf(s.top, s.plate)))
            .border(1.dp, if (strong) Color(0x40FFFFFF) else s.shine, shape).padding(horizontal = 16.dp, vertical = 13.dp),
        horizontalArrangement = Arrangement.spacedBy(9.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val c = if (strong) s.onAcc else s.ink
        if (icon != null) Ico(icon, 19.dp, c, if (strong) c else s.accInk)
        T(text, size = 14.5.sp, color = c, weight = FontWeight.SemiBold, lines = 2, align = TextAlign.Center)
    }
}

/** A square key with an icon and, under it, its word. */
@Composable
fun Key(icon: String, name: String, modifier: Modifier = Modifier, word: Boolean = false, size: Dp = 24.dp, enabled: Boolean = true, onClick: () -> Unit) {
    val s = skin
    val shape = RoundedCornerShape(18.dp)
    Column(
        modifier.press(enabled, name, 0.93f, onClick).clip(shape).background(Brush.verticalGradient(listOf(s.top, s.plate)))
            .border(1.dp, Brush.verticalGradient(listOf(s.shine, s.line)), shape).padding(vertical = 15.dp, horizontal = 8.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterVertically),
    ) {
        Ico(icon, size, key = s.accInk)
        if (word) T(name, size = 13.sp, color = s.ink2, weight = FontWeight.Medium, lines = 2, align = TextAlign.Center)
    }
}

@Composable
fun Toggle(on: Boolean, name: String = "", onChange: (Boolean) -> Unit) {
    val s = skin
    val x by animateDpAsState(if (on) 21.dp else 3.dp, spring(0.6f, 700f), label = "knob")
    val back by animateColorAsState(if (on) s.acc else s.sunk, label = "track")
    Box(
        Modifier.semantics { contentDescription = name }.press { onChange(!on) }.size(48.dp, 30.dp).clip(CircleShape).background(back).border(1.dp, if (on) Color(0x33FFFFFF) else s.line, CircleShape),
        contentAlignment = Alignment.CenterStart,
    ) { Box(Modifier.offset(x = x).size(24.dp).background(if (on) s.onAcc else s.ink3, CircleShape)) }
}

/** A row of a list: an icon, a word, a line under it, and what stands at its end. */
@Composable
fun Row3(icon: String?, title: String, text: String? = null, onClick: (() -> Unit)? = null, end: @Composable () -> Unit = {}) {
    val s = skin
    Row(
        Modifier.fillMaxWidth().then(if (onClick != null) Modifier.press(deep = 0.985f, onClick = onClick) else Modifier).padding(vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(13.dp),
    ) {
        if (icon != null) Ico(icon, 22.dp, s.ink2, s.accInk)
        Column(Modifier.weight(1f)) {
            T(title, weight = FontWeight.Medium)
            if (text != null) Quiet(text)
        }
        end()
    }
}

@Composable
fun Hair() = Box(Modifier.fillMaxWidth().height(1.dp).background(skin.line))

@Composable
fun Section(title: String, content: @Composable ColumnScope.() -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(9.dp)) {
        T(title, Modifier.padding(start = 6.dp), 13.sp, skin.ink3, FontWeight.SemiBold)
        content()
    }
}

/** A few words of which one holds; the plate under it slides from one to the next. */
@Composable
fun Pick(words: List<String>, at: Int, modifier: Modifier = Modifier, icons: List<String>? = null, onPick: (Int) -> Unit) {
    val s = skin
    BoxWithConstraints(modifier.fillMaxWidth().height(46.dp).well(16.dp).padding(4.dp)) {
        val w = maxWidth / words.size
        val x by animateDpAsState(w * at, spring(0.75f, Spring.StiffnessMediumLow), label = "pick")
        Box(Modifier.offset(x = x).width(w).fillMaxHeight().clip(RoundedCornerShape(12.dp)).background(Brush.verticalGradient(listOf(s.top, s.plate))).border(1.dp, s.shine, RoundedCornerShape(12.dp)))
        Row(Modifier.fillMaxWidth().fillMaxHeight()) {
            words.forEachIndexed { i, word ->
                Row(Modifier.weight(1f).fillMaxHeight().press { onPick(i) }, horizontalArrangement = Arrangement.spacedBy(7.dp, Alignment.CenterHorizontally), verticalAlignment = Alignment.CenterVertically) {
                    if (icons != null) Ico(icons[i], 17.dp, if (i == at) s.ink else s.ink3, if (i == at) s.accInk else s.ink3)
                    T(word, size = 13.5.sp, color = if (i == at) s.ink else s.ink3, weight = FontWeight.SemiBold, lines = 1)
                }
            }
        }
    }
}

@Composable
fun Field(value: String, hint: String, modifier: Modifier = Modifier, lines: Int = 1, options: KeyboardOptions = KeyboardOptions.Default, actions: KeyboardActions = KeyboardActions.Default, max: Int = 8, onChange: (String) -> Unit) {
    val s = skin
    BasicTextField(
        value, onChange, modifier.fillMaxWidth().well(16.dp).padding(horizontal = 14.dp, vertical = 13.dp),
        textStyle = TextStyle(color = s.ink, fontSize = 15.sp, lineHeight = 21.sp),
        cursorBrush = SolidColor(s.acc), minLines = lines, maxLines = max, keyboardOptions = options, keyboardActions = actions,
        decorationBox = { inner ->
            Box {
                if (value.isEmpty()) T(hint, color = s.ink3)
                inner()
            }
        },
    )
}

/** A line that fills: a file on its way. */
@Composable
fun Bar(part: Float, modifier: Modifier = Modifier) {
    val s = skin
    val p by animateFloatAsState(part, spring(1f, 120f), label = "bar")
    Box(modifier.fillMaxWidth().height(6.dp).clip(CircleShape).background(s.sunk)) {
        Box(Modifier.fillMaxWidth(p.coerceIn(0f, 1f)).fillMaxHeight().background(Brush.horizontalGradient(listOf(lerp(s.acc, Color.Black, 0.1f), lerp(s.acc, Color.White, 0.25f))), CircleShape))
    }
}

fun Context.say(what: Int) {
    Bridge.note.value = getString(what)
}

@Composable
fun str(id: Int, vararg a: Any) = stringResource(id, *a)
