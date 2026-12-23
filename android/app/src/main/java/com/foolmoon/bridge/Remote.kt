package com.foolmoon.bridge

import android.os.SystemClock
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.changedToDown
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.min
import kotlin.math.sin

fun Modifier.turned(by: Float) = graphicsLayer { rotationZ = by }

/** The phone as the computer's touchpad and keyboard, its music keys, and the hand that turns a talk's slides. */
@Composable
fun Remote(add: () -> Unit) {
    val pc = Bridge.target()
    var at by rememberSaveable { mutableIntStateOf(0) }
    // the song on the lock screen leads here
    LaunchedEffect(App.sound.value) {
        if (App.sound.value) at = 1
        App.sound.value = false
    }
    val v = LocalView.current
    DisposableEffect(Unit) {
        v.keepScreenOn = true
        onDispose {
            v.keepScreenOn = false
            Bridge.remoteClose()
            Bridge.remoteProblem.value = null
        }
    }
    Column(Modifier.fillMaxSize().padding(horizontal = 18.dp).padding(top = 14.dp, bottom = 12.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Big(str(R.string.tab_remote), Modifier.weight(1f))
            if (pc != null) T(pc.name, Modifier.widthIn(max = 180.dp), 13.5.sp, skin.ink3, FontWeight.Medium, 1)
        }
        if (pc == null) {
            Empty("hand", str(R.string.none_here), str(R.string.remote_none), if (Bridge.devices.none { it.trusted }) str(R.string.add_pc) else null, add)
            return@Column
        }
        Pick(listOf(str(R.string.pad), str(R.string.media), str(R.string.slides)), at, icons = listOf("hand", "note", "screen")) { at = it }
        AnimatedContent(at, Modifier.weight(1f), transitionSpec = { fadeIn(tween(160, 40)) togetherWith fadeOut(tween(90)) }, label = "remote") {
            when (it) {
                0 -> Pad()
                1 -> Media()
                else -> Slides()
            }
        }
    }
}

// ---- the touchpad

@Composable
private fun Pad() {
    val problem by Bridge.remoteProblem
    val s = skin
    var typing by remember { mutableStateOf(false) }
    val focus = remember { FocusRequester() }
    val manager = LocalFocusManager.current
    Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Box(Modifier.weight(1f).fillMaxWidth()) {
            Surface(Modifier.fillMaxSize())
            if (problem == "off") Column(
                Modifier.fillMaxSize().clip(RoundedCornerShape(24.dp)).background(s.ground.copy(alpha = 0.94f)).padding(24.dp),
                Arrangement.spacedBy(14.dp, Alignment.CenterVertically), Alignment.CenterHorizontally,
            ) {
                Ico("shield", 34.dp, s.ink2, s.accInk)
                T(str(R.string.remote_off), weight = FontWeight.SemiBold, size = 17.sp, align = TextAlign.Center)
                Quiet(str(R.string.remote_off_text), align = TextAlign.Center)
                Btn(str(R.string.again), icon = "refresh", strong = true) { Bridge.remoteProblem.value = null }
            }
        }
        Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(7.dp)) {
            for ((word, key) in listOf("Esc" to "escape", "Tab" to "tab", "Win" to "win", "←" to "left", "↑" to "up", "↓" to "down", "→" to "right", "Del" to "delete", "Home" to "home", "End" to "end", "PgUp" to "page_up", "PgDn" to "page_down", "⏎" to "enter")) {
                Box(
                    Modifier.press(name = word, deep = 0.9f) { Bridge.remote("e" to "key", "key" to key) }.clip(RoundedCornerShape(12.dp)).background(Brush.verticalGradient(listOf(s.top, s.plate))).border(1.dp, s.shine, RoundedCornerShape(12.dp))
                        .widthIn(min = 46.dp).height(42.dp).padding(horizontal = 12.dp),
                    contentAlignment = Alignment.Center,
                ) { T(word, size = 14.sp, color = s.ink2, weight = FontWeight.SemiBold) }
            }
        }
        Row(Modifier.height(54.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Button(Modifier.weight(1f), "left", str(R.string.click_left))
            Key("keyb", str(R.string.keyboard), Modifier.fillMaxHeight().widthIn(min = 72.dp), size = 22.dp) { if (typing) manager.clearFocus() else focus.requestFocus() }
            Button(Modifier.weight(1f), "right", str(R.string.click_right))
        }
        Typed(focus) { typing = it }
    }
}

/** A mouse button: held while the finger is on it, so a window can be dragged with the other hand. */
@Composable
private fun Button(modifier: Modifier, button: String, name: String) {
    val s = skin
    val v = LocalView.current
    var down by remember { mutableStateOf(false) }
    val deep by animateFloatAsState(if (down) 0.96f else 1f, spring(0.55f, 900f), label = "button")
    Box(
        modifier.fillMaxHeight().graphicsLayer { scaleX = deep; scaleY = deep }.clip(RoundedCornerShape(18.dp)).background(Brush.verticalGradient(if (down) listOf(s.sunk, s.plate) else listOf(s.top, s.plate))).border(1.dp, s.shine, RoundedCornerShape(18.dp))
            .pointerInput(button) {
                detectTapGestures(onPress = {
                    down = true
                    tick(v)
                    Bridge.remoteProblem.value.let { p -> if (p == "gone") Bridge.remoteProblem.value = null }
                    Bridge.remote("e" to "hold", "button" to button, "down" to true)
                    tryAwaitRelease()
                    Bridge.remote("e" to "hold", "button" to button, "down" to false)
                    down = false
                })
            },
        contentAlignment = Alignment.Center,
    ) { T(name, size = 13.5.sp, color = s.ink2, weight = FontWeight.SemiBold) }
}

private const val SLOP = 5f

/** One finger moves the pointer, a tap clicks; two fingers scroll, their tap is the right button; tap and touch again to drag. */
@Composable
private fun Surface(modifier: Modifier) {
    val s = skin
    val v = LocalView.current
    val run = rememberCoroutineScope()
    val fingers = remember { mutableStateListOf<Offset>() }
    val wave = remember { Animatable(1f) }
    var waveAt by remember { mutableStateOf(Offset.Zero) }
    var used by rememberSaveable { mutableStateOf(false) }
    val hint by animateFloatAsState(if (used) 0f else 1f, tween(500), label = "hint")
    val shape = RoundedCornerShape(24.dp)
    Box(
        modifier.clip(shape).background(Brush.verticalGradient(listOf(s.sunk, s.plate))).border(1.dp, s.line, shape).pointerInput(Unit) {
            val dp = density
            awaitPointerEventScope {
                var lastTap = 0L
                while (true) {
                    var e = awaitPointerEvent()
                    val first = e.changes.firstOrNull { it.changedToDown() } ?: continue
                    if (Bridge.remoteProblem.value == "gone") Bridge.remoteProblem.value = null
                    val since = first.uptimeMillis
                    val again = since - lastTap < 260
                    var most = 1
                    var moved = 0f
                    var held = false
                    var last = since
                    var up = since
                    var at = first.position
                    while (true) {
                        val down = e.changes.filter { it.pressed }
                        fingers.clear()
                        fingers.addAll(down.map { it.position })
                        most = maxOf(most, down.size)
                        e.changes.forEach { it.consume() }
                        if (down.isEmpty()) {
                            up = e.changes.first().uptimeMillis
                            break
                        }
                        // (a finger that has just come has no way behind it)
                        val stayed = down.filter { it.previousPressed }
                        if (stayed.isNotEmpty()) {
                            var d = Offset.Zero
                            for (c in stayed) d += c.position - c.previousPosition
                            d = d / (stayed.size * dp)
                            val far = d.getDistance()
                            moved += far
                            at = stayed[0].position
                            val now = stayed[0].uptimeMillis
                            val ms = (now - last).coerceIn(1, 40)
                            last = now
                            if (moved > SLOP && far > 0f) {
                                if (most == 1) {
                                    if (again && !held) {
                                        held = true
                                        tick(v, true)
                                        Bridge.remote("e" to "hold", "button" to "left", "down" to true)
                                    }
                                    val gain = gain(far / ms) * Prefs.speed.value / 100f
                                    Bridge.remote("e" to "move", "x" to (d.x * gain).toDouble(), "y" to (d.y * gain).toDouble())
                                } else if (down.size >= 2) {
                                    val way = if (Prefs.natural.value) 1 else -1
                                    // a page follows the fingers: down with them means the wheel turns up
                                    Bridge.remote("e" to "scroll", "x" to (-d.x / 34f * way).toDouble(), "y" to (d.y / 34f * way).toDouble())
                                }
                            }
                        }
                        e = awaitPointerEvent()
                    }
                    used = true
                    if (held) Bridge.remote("e" to "hold", "button" to "left", "down" to false)
                    else if (moved <= SLOP && up - since < 320) {
                        val b = if (most == 1) "left" else if (most == 2) "right" else "middle"
                        tick(v)
                        Bridge.remote("e" to "click", "button" to b, "times" to 1)
                        waveAt = at
                        run.launch {
                            wave.snapTo(0f)
                            wave.animateTo(1f, tween(420))
                        }
                    }
                    lastTap = if (!held && most == 1 && moved <= SLOP) up else 0L
                }
            }
        },
        contentAlignment = Alignment.Center,
    ) {
        Canvas(Modifier.fillMaxSize()) {
            // a field of small stars, brighter round the finger
            val step = 26.dp.toPx()
            var y = step / 2
            while (y < size.height) {
                var x = step / 2
                while (x < size.width) {
                    var near = 0f
                    for (f in fingers) near = maxOf(near, 1f - (Offset(x, y) - f).getDistance() / 120.dp.toPx())
                    drawCircle(if (near > 0) s.acc else s.ink3, (0.8f + 1.5f * near.coerceAtLeast(0f)) * density, Offset(x, y), alpha = 0.22f + 0.7f * near.coerceAtLeast(0f))
                    x += step
                }
                y += step
            }
            for (f in fingers) drawCircle(Brush.radialGradient(listOf(s.acc.copy(alpha = 0.34f), Color.Transparent), f, 74.dp.toPx()), 74.dp.toPx(), f)
            if (wave.value < 1f) drawCircle(s.acc, (12 + 54 * wave.value).dp.toPx(), waveAt, alpha = (1f - wave.value) * 0.7f, style = Stroke(2.dp.toPx()))
        }
        if (hint > 0.01f) Column(Modifier.alpha(hint).padding(24.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(9.dp)) {
            Ico("hand", 30.dp, s.ink3, s.accInk)
            Quiet(str(R.string.pad_hint), align = TextAlign.Center)
        }
    }
}

/** Pixels on the computer for a finger's way: slow and exact when it is slow, far when it is quick. */
fun gain(dpPerMs: Float): Float = 1.15f + (dpPerMs * 2.6f).coerceAtMost(3.4f)

/** What a change of the hidden field means to the computer's keyboard: so many letters taken back, then these written. Pure. */
fun typed(old: String, new: String): Pair<Int, String> {
    var same = old.commonPrefixWith(new).length
    // (never between the two halves of an emoji)
    if (same > 0 && same < new.length && old[same - 1].isHighSurrogate()) same--
    return old.substring(same).let { it.codePointCount(0, it.length) } to new.substring(same)
}

/** A line that keeps something to delete, so that the keyboard's backspace is always heard. */
private const val KEEP = "\u200B\u200B\u200B"

@Composable
private fun Typed(focus: FocusRequester, onFocus: (Boolean) -> Unit) {
    val s = skin
    var on by remember { mutableStateOf(false) }
    var value by remember { mutableStateOf(TextFieldValue(KEEP, TextRange(KEEP.length))) }
    Box(Modifier.fillMaxWidth().animateContentSize().then(if (on) Modifier.well(16.dp).padding(horizontal = 14.dp, vertical = 12.dp) else Modifier.height(1.dp).alpha(0f))) {
        BasicTextField(
            value,
            { n ->
                val (back, text) = typed(value.text, n.text)
                repeat(min(back, 200)) { Bridge.remote("e" to "key", "key" to "backspace") }
                val lines = text.replace("\u200B", "").split('\n')
                lines.forEachIndexed { i, l ->
                    if (i > 0) Bridge.remote("e" to "key", "key" to "enter")
                    if (l.isNotEmpty()) Bridge.remote("e" to "text", "text" to l)
                }
                value = if (lines.size > 1 || n.text.length < KEEP.length || n.text.length > 400) TextFieldValue(KEEP, TextRange(KEEP.length)) else n
            },
            Modifier.fillMaxWidth().focusRequester(focus).onFocusChanged {
                on = it.isFocused
                onFocus(it.isFocused)
                if (!it.isFocused) value = TextFieldValue(KEEP, TextRange(KEEP.length))
            },
            textStyle = androidx.compose.ui.text.TextStyle(color = s.ink, fontSize = 15.sp),
            cursorBrush = androidx.compose.ui.graphics.SolidColor(s.acc),
            maxLines = 2,
            keyboardOptions = KeyboardOptions(KeyboardCapitalization.None, keyboardType = KeyboardType.Text),
            decorationBox = { inner ->
                Box {
                    if (value.text.length <= KEEP.length) T(str(R.string.type_hint), color = s.ink3)
                    inner()
                }
            },
        )
    }
}

// ---- music and sound

@Composable
private fun Media() {
    val c = LocalContext.current
    fun press(name: String) {
        if (!Bridge.command(name)) c.say(R.string.no_pc)
    }
    Column(Modifier.fillMaxSize(), Arrangement.spacedBy(22.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
        Knob(Modifier.weight(1f, false).widthIn(max = 300.dp).fillMaxWidth().aspectRatio(1f), { press(if (it) "volume_up" else "volume_down") }) { press("mute") }
        val song = Songs.now()
        AnimatedContent(song, contentKey = { it?.title }, transitionSpec = { fadeIn(tween(220, 60)) togetherWith fadeOut(tween(120)) }, label = "song") { s ->
            if (s != null) Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
                Cover(s, 60.dp)
                Column(Modifier.weight(1f)) {
                    T(s.title, size = 17.sp, weight = FontWeight.SemiBold, lines = 2)
                    if (s.artist.isNotEmpty()) T(s.artist, size = 14.sp, color = skin.ink2, lines = 1)
                }
            } else Box(Modifier.fillMaxWidth())
        }
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Key("prev", str(R.string.previous), Modifier.weight(1f)) { press("previous") }
            Key(if (song?.playing == true) "pause" else "play", str(R.string.play_pause), Modifier.weight(1.5f), size = 28.dp) { press("play_pause") }
            Key("next", str(R.string.next), Modifier.weight(1f)) { press("next") }
        }
    }
}

/** The volume as a wheel to turn: each notch of it is one step there; a tap in its middle mutes. */
@Composable
private fun Knob(modifier: Modifier, turn: (Boolean) -> Unit, mute: () -> Unit) {
    val s = skin
    val v = LocalView.current
    var angle by remember { mutableFloatStateOf(0f) }
    var rest by remember { mutableFloatStateOf(0f) }
    var muted by remember { mutableStateOf(false) }
    Box(
        modifier.pointerInput(Unit) {
            detectDragGestures { change, d ->
                change.consume()
                val mid = Offset(size.width / 2f, size.height / 2f)
                val a = change.position - mid
                val b = a - d
                if (a.getDistance() < 20f || b.getDistance() < 20f) return@detectDragGestures
                var by = (atan2(a.y, a.x) - atan2(b.y, b.x)) * 180f / PI.toFloat()
                if (by > 180) by -= 360 else if (by < -180) by += 360
                angle += by
                rest += by
                while (abs(rest) >= STEP) {
                    turn(rest > 0)
                    tick(v)
                    muted = false
                    rest -= if (rest > 0) STEP else -STEP
                }
            }
        },
        contentAlignment = Alignment.Center,
    ) {
        Canvas(Modifier.fillMaxSize()) {
            val r = size.minDimension / 2
            val n = 48
            for (i in 0 until n) {
                val a = 2 * PI.toFloat() * i / n
                val away = abs(((i * 360f / n - angle + 90f) % 360f + 540f) % 360f - 180f)
                val lit = (1f - away / 70f).coerceIn(0f, 1f)
                val from = r * (0.9f - 0.03f * lit)
                drawLine(if (lit > 0) s.acc else s.ink3, center + Offset(cos(a), sin(a)) * from, center + Offset(cos(a), sin(a)) * (r * 0.985f), (1.6f + 1.4f * lit) * density, StrokeCap.Round, alpha = 0.3f + 0.7f * lit)
            }
            drawCircle(Brush.radialGradient(listOf(Color(0x55000000), Color.Transparent), center + Offset(0f, r * 0.07f), r * 0.86f), r * 0.86f, center + Offset(0f, r * 0.07f))
            drawCircle(Brush.linearGradient(listOf(s.top, s.plate), Offset(center.x, center.y - r * 0.8f), Offset(center.x, center.y + r * 0.8f)), r * 0.78f)
            drawCircle(Brush.verticalGradient(listOf(s.shine, s.line)), r * 0.78f, style = Stroke(1.5f * density))
            rotate(angle, center) { drawCircle(Brush.radialGradient(listOf(Color(0xFFFF7A6B), s.acc), Offset(center.x, center.y - r * 0.63f), r * 0.05f), r * 0.045f, Offset(center.x, center.y - r * 0.63f)) }
            drawCircle(s.sunk, r * 0.4f)
            drawCircle(s.line, r * 0.4f, style = Stroke(density))
        }
        Box(
            Modifier.press(name = str(R.string.mute)) {
                muted = !muted
                mute()
            }.size(110.dp),
            contentAlignment = Alignment.Center,
        ) { Ico(if (muted) "mute" else "vol", 34.dp, s.ink, s.accInk) }
    }
}

private const val STEP = 15f

// ---- slides

@Composable
private fun Slides() {
    val c = LocalContext.current
    val v = LocalView.current
    val s = skin
    var from by rememberSaveable { mutableLongStateOf(0L) }
    var now by remember { mutableLongStateOf(SystemClock.elapsedRealtime()) }
    var count by rememberSaveable { mutableIntStateOf(0) }
    val minutes = Prefs.talk.value
    DisposableEffect(Unit) {
        App.slides = true
        onDispose { App.slides = false }
    }
    val sec = if (from == 0L) 0 else ((now - from) / 1000).toInt().coerceAtLeast(0)
    LaunchedEffect(from) {
        while (from != 0L) {
            now = SystemClock.elapsedRealtime()
            delay(1000 - (now - from) % 1000)
        }
    }
    // a talk's last minute, and its end, are felt in the hand
    LaunchedEffect(sec) { if (minutes > 0 && from != 0L && (sec == minutes * 60 - 60 || sec == minutes * 60)) repeat(if (sec == minutes * 60) 3 else 1) { tick(v, true); delay(160) } }
    fun turn(name: String) {
        if (from == 0L) from = SystemClock.elapsedRealtime().also { now = it }
        if (name == "slide_next") count++ else if (count > 0) count--
        tick(v)
        if (!Bridge.command(name)) c.say(R.string.no_pc)
    }
    Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Plate {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    val over = minutes > 0 && sec >= minutes * 60
                    T("%d:%02d".format(sec / 60, sec % 60), size = 34.sp, weight = FontWeight.SemiBold, color = if (over) s.accInk else s.ink)
                    Quiet(if (minutes > 0) str(if (over) R.string.talk_over else R.string.talk_left, "%d:%02d".format(abs(minutes * 60 - sec) / 60, abs(minutes * 60 - sec) % 60)) else str(R.string.talk_free))
                }
                Key("refresh", str(R.string.talk_again), size = 20.dp) {
                    from = 0L
                    count = 0
                }
            }
            if (minutes > 0) Bar(sec / (minutes * 60f), Modifier.padding(top = 12.dp))
            val all = listOf(0, 5, 10, 20, 45)
            Pick(all.map { if (it == 0) "∞" else "$it" }, all.indexOf(minutes).coerceAtLeast(0), Modifier.padding(top = 14.dp)) { Prefs.talk.value = all[it] }
        }
        val beat = remember { Animatable(1f) }
        val run = rememberCoroutineScope()
        Box(
            Modifier.weight(1f).fillMaxWidth().press(name = str(R.string.slide_next), deep = 0.98f) {
                turn("slide_next")
                run.launch {
                    beat.snapTo(0f)
                    beat.animateTo(1f, tween(520))
                }
            }.clip(RoundedCornerShape(26.dp)).background(Brush.verticalGradient(listOf(s.sunk, s.plate))).border(1.dp, s.line, RoundedCornerShape(26.dp)),
            contentAlignment = Alignment.Center,
        ) {
            Canvas(Modifier.fillMaxSize()) {
                val mid = center - Offset(0f, 26.dp.toPx())
                drawCircle(Brush.radialGradient(listOf(s.acc.copy(alpha = 0.34f), Color.Transparent), mid, 190.dp.toPx()), 190.dp.toPx(), mid)
                if (beat.value < 1f) drawCircle(s.acc, (58 + 90 * beat.value).dp.toPx(), mid, alpha = (1f - beat.value) * 0.8f, style = Stroke(2.5.dp.toPx()))
            }
            Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Box(Modifier.size(112.dp).clip(androidx.compose.foundation.shape.CircleShape).background(Brush.verticalGradient(listOf(Color(0xFFF05A58), Color(0xFFBE1F2A)))).border(1.dp, Color(0x55FFFFFF), androidx.compose.foundation.shape.CircleShape), contentAlignment = Alignment.Center) { Ico("send", 46.dp, Color.White) }
                T(str(R.string.slide_next), Modifier.padding(top = 12.dp), 17.sp, weight = FontWeight.SemiBold)
                Quiet(str(R.string.slide_keys), align = TextAlign.Center)
            }
        }
        Btn(str(R.string.slide_previous), Modifier.fillMaxWidth(), "back") { turn("slide_previous") }
    }
}

@Composable
fun Empty(icon: String, title: String, text: String, button: String? = null, onClick: () -> Unit = {}) {
    val s = skin
    Column(Modifier.fillMaxWidth().padding(vertical = 56.dp, horizontal = 24.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Box(Modifier.size(76.dp).well(26.dp), contentAlignment = Alignment.Center) { Ico(icon, 34.dp, s.ink2, s.accInk) }
        T(title, size = 18.sp, weight = FontWeight.SemiBold, align = TextAlign.Center)
        Quiet(text, align = TextAlign.Center)
        if (button != null) Btn(button, Modifier.padding(top = 6.dp), "plus", true, onClick = onClick)
    }
}
