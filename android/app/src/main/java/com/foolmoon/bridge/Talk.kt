package com.foolmoon.bridge

import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.RemoteInput
import android.content.ActivityNotFoundException
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build
import android.speech.RecognizerIntent
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedContent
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
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import org.json.JSONObject

/** One thing said to Moon from here, and what came back. [word]: the core's number for the word on its way. */
data class Said(val text: String, val answer: String?, val failed: Boolean, val at: Long, val word: Long, val to: String)

/** MoonAgent on the computer, spoken to from the phone. Kept while the app lives; the computer keeps the conversation itself. */
object Talk {
    private const val KEEP = 40
    /** As long as an answer is waited for. */
    const val PATIENCE = 180_000L
    val all = mutableStateListOf<Said>()

    val waits get() = all.lastOrNull()?.let { it.answer == null } == true

    fun say(text: String): Boolean {
        val t = text.trim()
        val pc = Bridge.target() ?: return false
        if (t.isEmpty()) return false
        val r = Bridge.request("do" to "bridge", "peer" to pc.id, "msg" to JSONObject().put("type", "say").put("text", Bridge.cut(t, 4000)))
        if (!r.optBoolean("ok")) return false
        all += Said(t, null, false, System.currentTimeMillis(), r.optLong("id"), pc.name)
        while (all.size > KEEP) all.removeAt(0)
        return true
    }

    /** The word did not get there, or is not allowed to. */
    fun sent(c: Context, id: Long, error: String?) {
        if (error == null) return
        val i = all.indexOfLast { it.word == id && it.answer == null }
        if (i >= 0) all[i] = all[i].copy(answer = c.getString(if (error.contains("is off")) R.string.talk_off else R.string.no_pc), failed = true)
    }

    /** What the computer answered: to the one whose words it repeats, else to the one that waits longest (it answers them in turn). */
    fun answer(title: String, body: String) {
        val i = all.indexOfFirst { it.answer == null && title.isNotBlank() && (it.text == title.trim() || it.text.startsWith(title.trim().trimEnd('…'))) }.takeIf { it >= 0 } ?: all.indexOfFirst { it.answer == null }
        val text = body.ifBlank { title }
        if (i >= 0) all[i] = all[i].copy(answer = text)
        else all += Said(title, text, false, System.currentTimeMillis(), 0, "")
    }
}

/** A question of the computer's that waits for a yes or a no. */
data class Ask(val key: String, val peer: String, val from: String, val title: String, val body: String)

/** What the computer tells while nobody sits at it, in this phone's notifications. */
object News {
    val asks = mutableStateListOf<Ask>()
    private const val NEWS = 20
    private const val ASKS = 21
    private const val ANSWER = 22
    const val INPUT = "text"
    private var count = 0

    fun take(c: Context, peer: String, from: String, m: JSONObject) {
        val title = m.optString("title")
        val body = m.optString("body")
        val key = m.optString("key")
        when (val kind = m.optString("kind")) {
            "answer" -> {
                Talk.answer(title, body)
                if (!Bridge.front) answered(c, title, body.ifBlank { title })
            }
            "ask" -> {
                asks.removeAll { it.key == key }
                val a = Ask(key, peer, from, title, body)
                asks += a
                if (!Bridge.front) ask(c, a)
            }
            else -> {
                val b = Notification.Builder(c, "news").setContentTitle(title).setSubText(from).setContentIntent(app(c, if (kind == "agent") "talk" else ""))
                if (body.isNotBlank()) b.setContentText(body).setStyle(Notification.BigTextStyle().bigText(body))
                if (kind == "timer" || kind == "call") b.setCategory(if (kind == "timer") Notification.CATEGORY_ALARM else Notification.CATEGORY_MISSED_CALL)
                show(c, "news${count++ % 12}", NEWS, b)
            }
        }
    }

    /** The question was answered there, or is not asked any more. */
    fun over(c: Context, key: String) {
        asks.removeAll { it.key == key }
        c.getSystemService(NotificationManager::class.java).cancel(key, ASKS)
    }

    fun allow(c: Context, a: Ask, yes: Boolean) {
        over(c, a.key)
        if (!Bridge.tell(a.peer, JSONObject().put("type", "allow").put("key", a.key).put("yes", yes))) Bridge.note.value = c.getString(R.string.no_pc)
    }

    private fun ask(c: Context, a: Ask) {
        fun press(yes: Boolean, word: Int, n: Int): Notification.Action {
            val i = Intent(c, NewsReceiver::class.java).setAction("allow").putExtra("key", a.key).putExtra("peer", a.peer).putExtra("yes", yes)
            val p = PendingIntent.getBroadcast(c, a.key.hashCode() * 2 + n, i, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
            // (a phone that lies about says yes only for the one who can unlock it)
            return Notification.Action.Builder(null, c.getString(word), p).apply { if (yes && Build.VERSION.SDK_INT >= 31) setAuthenticationRequired(true) }.build()
        }
        show(
            c, a.key, ASKS,
            Notification.Builder(c, "come").setContentTitle(a.title).setContentText(a.body.ifBlank { c.getString(R.string.moon_asks) }).setSubText(a.from)
                .setStyle(Notification.BigTextStyle().bigText(a.body.ifBlank { c.getString(R.string.moon_asks) })).setContentIntent(app(c, ""))
                .addAction(press(false, R.string.deny, 0)).addAction(press(true, R.string.allow, 1)).setTimeoutAfter(120_000).setGroup(a.key),
        )
    }

    private fun answered(c: Context, title: String, text: String) {
        val i = Intent(c, NewsReceiver::class.java).setAction("say")
        val p = PendingIntent.getBroadcast(c, 40, i, PendingIntent.FLAG_UPDATE_CURRENT or if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0)
        val more = Notification.Action.Builder(null, c.getString(R.string.talk_more), p).addRemoteInput(RemoteInput.Builder(INPUT).setLabel(c.getString(R.string.talk_hint)).build()).build()
        show(
            c, "moon", ANSWER,
            Notification.Builder(c, "come").setContentTitle(title).setContentText(text).setStyle(Notification.BigTextStyle().bigText(text)).setContentIntent(app(c, "talk")).setGroup("moon").addAction(more),
        )
    }

    /** Written under the notification: said, and the notification shows it until the answer comes. */
    fun saidInShade(c: Context, text: String) {
        val ok = Talk.say(text)
        show(
            c, "moon", ANSWER,
            Notification.Builder(c, "news").setContentTitle(text).setContentText(c.getString(if (ok) R.string.talk_works else R.string.no_pc)).setContentIntent(app(c, "talk")),
        )
    }

    private fun app(c: Context, tab: String): PendingIntent =
        PendingIntent.getActivity(c, 30 + tab.length, Intent(c, MainActivity::class.java).putExtra("tab", tab), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)

    private fun show(c: Context, tag: String, id: Int, b: Notification.Builder) {
        try {
            c.getSystemService(NotificationManager::class.java).notify(tag, id, b.setSmallIcon(R.drawable.ic_stat).setColor(BridgeService.RED).setAutoCancel(true).build())
        } catch (_: SecurityException) {
        }
    }
}

/** The buttons under those notifications. */
class NewsReceiver : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) {
        when (i.action) {
            // (Android 11 and older press a button on the lock screen for anybody)
            "allow" -> if (i.getBooleanExtra("yes", false) && c.getSystemService(android.app.KeyguardManager::class.java).isDeviceLocked) {
                android.widget.Toast.makeText(c, R.string.unlock_first, android.widget.Toast.LENGTH_LONG).show()
            } else News.allow(c, Ask(i.getStringExtra("key") ?: return, i.getStringExtra("peer") ?: return, "", "", ""), i.getBooleanExtra("yes", false))
            "say" -> RemoteInput.getResultsFromIntent(i)?.getCharSequence(News.INPUT)?.toString()?.let { News.saidInShade(c, it) }
        }
    }
}

// ---- the page

/** Speech to words with the phone's own recogniser; null when it has none. */
@Composable
fun hear(then: (String) -> Unit): (() -> Unit) {
    val c = LocalContext.current
    val go = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { r ->
        r.data?.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS)?.firstOrNull()?.takeIf { it.isNotBlank() }?.let(then)
    }
    return {
        try {
            go.launch(Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH).putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM).putExtra(RecognizerIntent.EXTRA_PROMPT, c.getString(R.string.talk_hint)))
        } catch (_: ActivityNotFoundException) {
            c.say(R.string.no_ears)
        }
    }
}

/** The conversation: what was said here is on the right, Moon's answers on the left. */
@Composable
fun TalkPage(back: () -> Unit) {
    val c = LocalContext.current
    val s = skin
    var text by rememberSaveable { mutableStateOf("") }
    val list = rememberLazyListState()
    val all = Talk.all
    fun say(t: String) {
        if (Talk.say(t)) text = "" else if (t.isNotBlank()) c.say(R.string.no_pc)
    }
    val ears = hear(::say)
    LaunchedEffect(all.size, all.lastOrNull()?.answer) { if (all.isNotEmpty()) list.animateScrollToItem(all.size - 1) }
    // an answer that never comes is not waited for for ever
    LaunchedEffect(all.lastOrNull()?.at) {
        val l = all.lastOrNull()?.takeIf { it.answer == null } ?: return@LaunchedEffect
        delay((l.at + Talk.PATIENCE - System.currentTimeMillis()).coerceAtLeast(0))
        val i = all.indexOfFirst { it.at == l.at && it.answer == null }
        if (i >= 0) all[i] = all[i].copy(answer = c.getString(R.string.talk_silent), failed = true)
    }
    Sub(str(R.string.talk), back) {
        Column(Modifier.fillMaxSize().padding(horizontal = 18.dp)) {
            if (all.isEmpty()) Column(Modifier.weight(1f).fillMaxWidth(), Arrangement.spacedBy(10.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
                MoonFace(Mood.JOINED, null, Modifier.size(150.dp))
                T(str(R.string.talk_first), size = 19.sp, weight = FontWeight.SemiBold, align = TextAlign.Center)
                Quiet(str(R.string.talk_first_text), Modifier.widthIn(max = 320.dp), TextAlign.Center)
            } else LazyColumn(Modifier.weight(1f), list, PaddingValues(vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
                items(all, { it.at }) { Turn(it, Modifier.animateItem()) }
            }
            Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(bottom = 10.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for (w in listOf(R.string.talk_try1, R.string.talk_try2, R.string.talk_try3, R.string.talk_try4)) {
                    val word = str(w)
                    Box(Modifier.press { say(word) }.clip(CircleShape).background(s.plate).border(1.dp, s.shine, CircleShape).padding(horizontal = 14.dp, vertical = 9.dp)) { T(word, size = 13.sp, color = s.ink2, weight = FontWeight.Medium, lines = 1) }
                }
            }
            Row(Modifier.padding(bottom = 14.dp), verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(9.dp)) {
                Field(text, str(R.string.talk_hint), Modifier.weight(1f), options = KeyboardOptions(imeAction = ImeAction.Send), actions = KeyboardActions(onSend = { say(text) }), max = 5) { text = it }
                val send = text.isNotBlank()
                Box(
                    Modifier.press(name = str(if (send) R.string.talk_send else R.string.talk_voice), deep = 0.9f) { if (send) say(text) else ears() }.size(48.dp).clip(CircleShape).background(s.fill).border(1.dp, s.shine, CircleShape),
                    contentAlignment = Alignment.Center,
                ) { Ico(if (send) "send" else "mic", 21.dp, s.onAcc) }
            }
        }
    }
}

@Composable
private fun Turn(t: Said, modifier: Modifier) {
    val s = skin
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Box(Modifier.align(Alignment.End).padding(start = 44.dp).clip(RoundedCornerShape(20.dp, 20.dp, 6.dp, 20.dp)).background(s.fill).padding(horizontal = 15.dp, vertical = 10.dp)) { T(t.text, color = s.onAcc) }
        val shape = RoundedCornerShape(20.dp, 20.dp, 20.dp, 6.dp)
        Box(Modifier.padding(end = 34.dp).clip(shape).background(Brush.verticalGradient(listOf(s.top, s.plate))).border(1.dp, Brush.verticalGradient(listOf(s.shine, s.line)), shape).padding(horizontal = 15.dp, vertical = 11.dp)) {
            AnimatedContent(t.answer, transitionSpec = { fadeIn(tween(220, 80)) togetherWith fadeOut(tween(90)) using SizeTransform(clip = false) { _, _ -> spring(0.8f, 420f) } }, label = "answer") { a ->
                if (a == null) Dots() else SelectionContainer { T(a, color = if (t.failed) s.accInk else s.ink) }
            }
        }
    }
}

/** Moon thinks. */
@Composable
fun Dots() {
    val s = skin
    val t = rememberInfiniteTransition(label = "dots")
    Row(Modifier.padding(vertical = 5.dp), horizontalArrangement = Arrangement.spacedBy(5.dp)) {
        for (i in 0..2) {
            val a by t.animateFloat(0f, 1f, infiniteRepeatable(tween(900, i * 140, LinearEasing), RepeatMode.Restart), label = "dot")
            Box(
                Modifier.size(7.dp).graphicsLayer {
                    val up = kotlin.math.sin(a * Math.PI).toFloat()
                    translationY = -up * 5.dp.toPx()
                    alpha = 0.45f + up * 0.55f
                }.background(s.accInk, CircleShape),
            )
        }
    }
}

/** On the first page: the way to Moon, with its last words. */
@Composable
fun MoonLine(open: () -> Unit) {
    val s = skin
    val c = LocalContext.current
    val last = Talk.all.lastOrNull()
    val ears = hear { if (Talk.say(it)) open() else c.say(R.string.no_pc) }
    val shape = RoundedCornerShape(22.dp)
    Row(
        Modifier.press(name = str(R.string.talk), deep = 0.98f, onClick = open).fillMaxWidth().clip(shape).background(Brush.verticalGradient(listOf(s.top, s.plate), endY = 260f))
            .border(1.dp, Brush.verticalGradient(listOf(s.shine, s.line)), shape).padding(start = 16.dp, end = 8.dp, top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(13.dp),
    ) {
        Ico("sparkle", 23.dp, s.ink2, s.accInk)
        Column(Modifier.weight(1f)) {
            T(last?.text ?: str(R.string.talk), weight = FontWeight.Medium, lines = 1)
            if (last != null && last.answer == null) Dots() else T(last?.answer ?: str(R.string.talk_text), size = 13.5.sp, color = s.ink2, lines = 2)
        }
        Box(Modifier.press(name = str(R.string.talk_voice), deep = 0.9f, onClick = ears).size(46.dp).clip(CircleShape).background(s.sunk).border(1.dp, s.line, CircleShape), contentAlignment = Alignment.Center) { Ico("mic", 21.dp, s.accInk) }
    }
}
