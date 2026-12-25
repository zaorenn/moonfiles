package com.foolmoon.bridge

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay

/** What the notch shows now; the first that is so. */
private sealed class Shown {
    data object None : Shown()
    data class Ring(val by: String) : Shown()
    data class Code(val digits: String, val name: String) : Shown()
    data class Pairing(val name: String) : Shown()
    data class Asks(val a: Ask) : Shown()
    data class Invited(val link: String) : Shown()
    data class Note(val text: String) : Shown()
}

/** The six digits typed from the computer's screen; the last one, when all are right, pairs. */
@Composable
private fun Digits(right: String) {
    val typed = remember(right) { androidx.compose.runtime.mutableStateOf("") }
    val text = typed.value
    val wrong = text.length == right.length && text != right
    val shape = RoundedCornerShape(12.dp)
    androidx.compose.foundation.text.BasicTextField(
        text, { v -> typed.value = v.filter { it in '0'..'9' }.take(right.length); if (typed.value == right) Bridge.confirm(true, right) },
        Modifier.clip(shape).background(Color(0xFF211A1B)).border(1.dp, if (wrong) Color(0xFFFF6B66) else Color(0x24FFFFFF), shape).padding(18.dp, 12.dp),
        textStyle = androidx.compose.ui.text.TextStyle(White, 27.sp, FontWeight.SemiBold, fontFamily = FontFamily.Monospace, letterSpacing = 6.sp, textAlign = TextAlign.Center),
        singleLine = true, cursorBrush = androidx.compose.ui.graphics.SolidColor(White),
        keyboardOptions = androidx.compose.foundation.text.KeyboardOptions(keyboardType = androidx.compose.ui.text.input.KeyboardType.NumberPassword),
    )
    if (wrong) T(str(R.string.wrong_code), size = 12.5.sp, color = Color(0xFFFF6B66))
}

/** The phone's own notch: short words, a pairing's digits and "found it" come down from the top edge, as on the computer. */
@Composable
fun Notch() {
    val c = LocalContext.current
    val v = LocalView.current
    val note by Bridge.note
    val code by Bridge.code
    val pairing by Bridge.pairing
    val invited by Bridge.invited
    val ring by Ringer.by
    LaunchedEffect(note) {
        if (note != null) {
            delay(2600)
            Bridge.note.value = null
        }
    }
    // a computer that never answers must not leave the notch turning for ever
    LaunchedEffect(pairing, code) {
        if (pairing != null && code == null) {
            delay(20_000)
            Bridge.pairing.value = null
            c.say(R.string.paired_no)
        }
    }
    val shown = when {
        ring != null -> Shown.Ring(ring!!)
        code != null -> Shown.Code(code!!.second, Bridge.devices.firstOrNull { it.id == code!!.first }?.name ?: pairing.orEmpty())
        pairing != null -> Shown.Pairing(pairing!!)
        invited != null -> Shown.Invited(invited!!)
        News.asks.isNotEmpty() -> Shown.Asks(News.asks.first())
        note != null -> Shown.Note(note!!)
        else -> Shown.None
    }
    val asks = shown is Shown.Code || shown is Shown.Invited || shown is Shown.Ring || shown is Shown.Asks
    LaunchedEffect(asks) { if (asks) tick(v, true) }
    AnimatedVisibility(asks, enter = fadeIn(), exit = fadeOut()) {
        Box(Modifier.fillMaxSize().background(Color(0x99000000)).clickable(remember { MutableInteractionSource() }, null) {})
    }
    BackHandler(asks) { if (ring != null) Ringer.stop(c) else if (shown is Shown.Asks) News.allow(c, shown.a, false) else if (shown is Shown.Invited) Bridge.invited.value = null else Bridge.confirm(false) }
    Box(Modifier.fillMaxSize().statusBarsPadding().padding(8.dp), contentAlignment = Alignment.TopCenter) {
        AnimatedVisibility(shown !is Shown.None, enter = slideInVertically(spring(0.68f, 380f)) { -it * 2 } + fadeIn(), exit = slideOutVertically(spring(1f, 500f)) { -it * 2 } + fadeOut()) {
            val shape = RoundedCornerShape(26.dp)
            Box(Modifier.widthIn(max = 420.dp).clip(shape).background(Color(0xFF0C0909)).border(1.dp, Color(0x24FFFFFF), shape)) {
                AnimatedContent(
                    shown,
                    transitionSpec = { fadeIn(tween(180, 60)) togetherWith fadeOut(tween(90)) using SizeTransform(clip = true) { _, _ -> spring(0.74f, 420f) } },
                    contentKey = { it::class },
                    label = "notch",
                ) { s ->
                    when (s) {
                        is Shown.None -> Box(Modifier.size(120.dp, 36.dp))
                        is Shown.Note -> T(s.text, Modifier.padding(horizontal = 20.dp, vertical = 12.dp), 14.sp, White, FontWeight.Medium, 3, TextAlign.Center)
                        is Shown.Pairing -> Row(Modifier.padding(horizontal = 18.dp, vertical = 13.dp), horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                            Spin()
                            Column {
                                T(str(R.string.pairing_with, s.name), size = 14.sp, color = White, weight = FontWeight.SemiBold, lines = 1)
                                T(str(R.string.pairing_text), size = 12.5.sp, color = Pale)
                            }
                        }
                        is Shown.Code -> Column(Modifier.padding(18.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(16.dp)) {
                            val byHand = Bridge.typed.value
                            T(str(if (byHand) R.string.type_code else R.string.same_code, s.name.ifEmpty { "FoolMoon" }), size = 15.sp, color = White, weight = FontWeight.Medium, align = TextAlign.Center)
                            if (byHand) Digits(s.digits) else Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                                s.digits.forEachIndexed { i, d ->
                                    if (i == 3) Box(Modifier.size(8.dp, 2.dp).background(Pale, RoundedCornerShape(1.dp)))
                                    Box(Modifier.size(42.dp, 54.dp).clip(RoundedCornerShape(12.dp)).background(Color(0xFF211A1B)).border(1.dp, Color(0x24FFFFFF), RoundedCornerShape(12.dp)), contentAlignment = Alignment.Center) {
                                        androidx.compose.material3.Text(d.toString(), color = White, fontSize = 27.sp, fontFamily = FontFamily.Monospace, fontWeight = FontWeight.SemiBold)
                                    }
                                }
                            }
                            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                                Dark(str(R.string.no), Modifier.weight(1f), false) { Bridge.confirm(false) }
                                if (!byHand) Dark(str(R.string.yes_same), Modifier.weight(1.4f), true) { Bridge.confirm(true) }
                            }
                        }
                        is Shown.Invited -> Column(Modifier.padding(18.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                            T(str(R.string.invited), size = 16.sp, color = White, weight = FontWeight.SemiBold)
                            T(str(R.string.invited_text), size = 13.sp, color = Pale)
                            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                                Dark(str(R.string.no), Modifier.weight(1f), false) { Bridge.invited.value = null }
                                Dark(str(R.string.pair), Modifier.weight(1.4f), true) {
                                    Bridge.typed.value = true
                                    if (!Bridge.on.value) Bridge.start(c)
                                    Bridge.pairLink(s.link, android.os.Handler(android.os.Looper.getMainLooper()))
                                }
                            }
                        }
                        is Shown.Asks -> Column(Modifier.padding(18.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                            T(str(R.string.asks_from, s.a.from), size = 12.5.sp, color = Pale, weight = FontWeight.Medium)
                            T(s.a.title, size = 16.sp, color = White, weight = FontWeight.SemiBold)
                            // the whole of it: a harmful second line must not hide behind the first
                            if (s.a.body.isNotBlank()) Box(Modifier.fillMaxWidth().heightIn(max = 260.dp).clip(RoundedCornerShape(12.dp)).background(Color(0xFF211A1B)).verticalScroll(rememberScrollState()).padding(12.dp)) {
                                T(s.a.body, size = 13.sp, color = Pale)
                            }
                            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                                Dark(str(R.string.deny), Modifier.weight(1f), false) { News.allow(c, s.a, false) }
                                Dark(str(R.string.allow), Modifier.weight(1.4f), true) { News.allow(c, s.a, true) }
                            }
                        }
                        is Shown.Ring -> Column(Modifier.padding(18.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(14.dp)) {
                            Ico("mobile", 40.dp, White, Color(0xFFFF6B66))
                            T(str(R.string.ringing_text, s.by), size = 16.sp, color = White, weight = FontWeight.Medium, align = TextAlign.Center)
                            Dark(str(R.string.found), Modifier.fillMaxWidth(), true) { Ringer.stop(c) }
                        }
                    }
                }
            }
        }
    }
}

private val White = Color(0xFFF5EEEE)
private val Pale = Color(0xFFB4ACAC)

/** A button on the notch's own black. */
@Composable
private fun Dark(text: String, modifier: Modifier, strong: Boolean, onClick: () -> Unit) {
    val shape = RoundedCornerShape(15.dp)
    Box(modifier.press(onClick = onClick).clip(shape).background(if (strong) skin.fill else SolidColor(Color(0xFF241D1E))).border(1.dp, Color(0x24FFFFFF), shape).padding(vertical = 13.dp, horizontal = 12.dp), contentAlignment = Alignment.Center) {
        T(text, size = 14.5.sp, color = if (strong) skin.onAcc else White, weight = FontWeight.SemiBold, align = TextAlign.Center)
    }
}

@Composable
fun Spin(color: Color = Color(0xFFFF6B66)) {
    val a by rememberInfiniteTransition(label = "spin").animateFloat(0f, 360f, infiniteRepeatable(tween(900, easing = LinearEasing), RepeatMode.Restart), label = "spin")
    Canvas(Modifier.size(20.dp)) { drawArc(color, a, 250f, false, style = Stroke(2.4.dp.toPx(), cap = StrokeCap.Round)) }
}
