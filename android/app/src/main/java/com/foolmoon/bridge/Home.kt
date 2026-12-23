package com.foolmoon.bridge

import android.Manifest
import android.annotation.SuppressLint
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.PowerManager
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.spring
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** The state in one look, the four things done most, one field that knows what was written in it. */
@Composable
fun Home(go: (Tab) -> Unit, talk: () -> Unit, add: () -> Unit) {
    val c = LocalContext.current
    val on by Bridge.on
    val pc = Bridge.target()
    val known = Bridge.devices.filter { it.isComputer && it.trusted }
    val sending = pickFiles()
    val moving = Bridge.transfers.firstOrNull()
    val s = skin
    Page {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Big(str(R.string.app_name), Modifier.weight(1f))
            Toggle(on, str(R.string.app_name)) {
                Prefs.wanted.value = it
                if (it) Bridge.start(c) else Bridge.stop(c)
            }
        }
        Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
            MoonFace(if (!on) Mood.SLEEP else if (pc != null) Mood.JOINED else Mood.LOOK, moving?.part, Modifier.size(196.dp))
            val word = when {
                !on -> str(R.string.state_off)
                pc != null -> pc.name
                known.isEmpty() -> str(R.string.state_first)
                else -> str(R.string.state_looking)
            }
            val under = when {
                moving != null -> str(if (moving.out) R.string.going else R.string.coming, moving.name)
                !on -> str(R.string.state_off_text)
                pc != null -> Bridge.batteries[pc.id]?.let { (p, c) -> str(if (c) R.string.state_battery_charging else R.string.state_battery, p) } ?: str(R.string.state_joined_text)
                known.isEmpty() -> str(R.string.state_first_text)
                else -> str(R.string.state_looking_text, known.first().name)
            }
            AnimatedContent(word to under, transitionSpec = { fadeIn() togetherWith fadeOut() }, label = "state") { (a, b) ->
                Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(3.dp)) {
                    T(a, size = 21.sp, weight = FontWeight.SemiBold, align = TextAlign.Center)
                    Quiet(b, align = TextAlign.Center)
                }
            }
        }
        Bridge.problem.value?.let { Plate { Quiet(it) } }
        Computers()

        if (on && known.isEmpty()) {
            Btn(str(R.string.add_pc), Modifier.fillMaxWidth(), "plus", true, onClick = add)
            Plate {
                for ((i, t) in listOf(R.string.step1, R.string.step2, R.string.step3).withIndex()) Row(Modifier.padding(vertical = 7.dp), horizontalArrangement = Arrangement.spacedBy(13.dp), verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.size(27.dp).clip(CircleShape).background(s.sunk).border(1.dp, s.line, CircleShape), contentAlignment = Alignment.Center) { T("${i + 1}", size = 13.sp, color = s.accInk, weight = FontWeight.Bold) }
                    Quiet(str(t), Modifier.weight(1f))
                }
            }
        }
        if (pc != null) {
            MoonLine(talk)
            AnimatedContent(Songs.now(), contentKey = { it == null }, transitionSpec = { fadeIn() togetherWith fadeOut() }, label = "song") { if (it != null) SongCard(it) else Box(Modifier.fillMaxWidth()) }
            Row(Modifier.height(IntrinsicSize.Max), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Key("clip", str(R.string.send_clip), Modifier.weight(1f).fillMaxHeight(), true) { c.say(Bridge.sendClip(c)) }
                Key("folder", str(R.string.send_files), Modifier.weight(1f).fillMaxHeight(), true) { sending("*/*") }
                Key("hand", str(R.string.tab_remote), Modifier.weight(1f).fillMaxHeight(), true) { go(Tab.REMOTE) }
                Key("lock", str(R.string.lock_pc), Modifier.weight(1f).fillMaxHeight(), true) { c.say(if (Bridge.command("lock")) R.string.locked else R.string.no_pc) }
            }
            Quick()
        }
        Setup()
        if (Files.list.isNotEmpty()) Section(str(R.string.last_files)) {
            Plate(pad = 0.dp) {
                Files.list.take(3).forEachIndexed { i, f ->
                    if (i > 0) Hair()
                    FileRow(f)
                }
            }
        }
    }
}

/** More than one paired computer: which one is meant. */
@Composable
fun Computers() {
    val all = Bridge.devices.filter { it.isComputer && it.trusted }
    if (all.size < 2) return
    val now = Bridge.target()?.id
    val s = skin
    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        for (d in all) Row(
            Modifier.press(d.here) { Prefs.target.value = d.id }.clip(CircleShape).background(if (d.id == now) s.acc else s.plate).border(1.dp, s.shine, CircleShape).padding(horizontal = 14.dp, vertical = 9.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            val ink = if (d.id == now) androidx.compose.ui.graphics.Color.White else s.ink
            Ico("screen", 16.dp, ink)
            T(d.name, size = 13.5.sp, color = ink, weight = FontWeight.SemiBold, lines = 1)
        }
    }
}

/** One field: an address can be opened or downloaded there, other words go to the clipboard or into a note. */
@Composable
private fun Quick() {
    val c = LocalContext.current
    var text by rememberSaveable { mutableStateOf("") }
    val url = text.trim().let { t -> if (Bridge.isAddress(t)) t else if (Regex("^[\\w-]+(\\.[\\w-]+)+(/\\S*)?$").matches(t) && t.substringBefore('/').substringAfterLast('.').let { it.length >= 2 && it.all(Char::isLetter) }) "https://$t" else null }
    fun done(ok: Boolean, word: Int) {
        c.say(if (ok) word else R.string.no_pc)
        if (ok) text = ""
    }
    Column(Modifier.animateContentSize(spring(0.8f, 500f)), verticalArrangement = Arrangement.spacedBy(9.dp)) {
        Box(contentAlignment = Alignment.CenterEnd) {
            Field(text, str(R.string.quick_hint)) { text = it }
            if (text.isEmpty()) Box(
                Modifier.press(name = str(R.string.paste)) {
                    text = c.getSystemService(ClipboardManager::class.java).primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(c)?.toString().orEmpty().take(20_000)
                }.padding(13.dp),
            ) { Ico("clip", 20.dp, skin.ink3, skin.accInk) }
        }
        AnimatedVisibility(text.isNotBlank()) {
            Row(horizontalArrangement = Arrangement.spacedBy(9.dp)) {
                if (url != null) {
                    Btn(str(R.string.open_there), Modifier.weight(1f), "globe", true) { done(Bridge.openThere(url), R.string.opened) }
                    Btn(str(R.string.download_on_pc), Modifier.weight(1f), "down") { done(Bridge.download(url), R.string.sent) }
                } else {
                    Btn(str(R.string.to_clip), Modifier.weight(1f), "clip", true) { done(Bridge.clip(text), R.string.clip_sent) }
                    Btn(str(R.string.to_note), Modifier.weight(1f), "pen") { done(Bridge.memo(text), R.string.sent) }
                }
            }
        }
    }
}

/** What the phone still has to allow; gone when all is done. Looked at again whenever the app comes to the front. */
@SuppressLint("BatteryLife")
@Composable
private fun Setup() {
    val c = LocalContext.current
    val seen = App.seen.intValue
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { App.seen.intValue++ }
    val left = remember(seen) {
        buildList {
            if (Build.VERSION.SDK_INT >= 33 && c.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) add(0)
            if (!NotifyListener.allowed(c)) add(1)
            if (!awake(c)) add(2)
        }
    }
    if (left.isEmpty()) return
    Section(str(R.string.setup)) {
        Plate(pad = 0.dp) {
            Column(Modifier.padding(horizontal = 16.dp, vertical = 6.dp)) {
                left.forEachIndexed { i, n ->
                    if (i > 0) Hair()
                    val (icon, title, text) = listOf(
                        Triple("bulb", R.string.allow_shade, R.string.allow_shade_text),
                        Triple("chats", R.string.allow_listen, R.string.allow_listen_text),
                        Triple("power", R.string.allow_awake, R.string.allow_awake_text),
                    )[n]
                    Row3(icon, str(title), str(text), {
                        when (n) {
                            0 -> if (Build.VERSION.SDK_INT >= 33) ask.launch(Manifest.permission.POST_NOTIFICATIONS)
                            1 -> openListening(c)
                            else -> open(c, Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:${c.packageName}")), Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS))
                        }
                    }) { Ico("chevd", 18.dp, skin.ink3, modifier = Modifier.turned(-90f)) }
                }
            }
        }
    }
}

fun awake(c: Context): Boolean = c.getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(c.packageName)

/** Android's page for this app's reading of notifications; on older phones, the list of all such apps. */
fun openListening(c: Context) {
    val me = android.content.ComponentName(c, NotifyListener::class.java).flattenToString()
    val list = Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS)
    if (Build.VERSION.SDK_INT >= 30) open(c, Intent(Settings.ACTION_NOTIFICATION_LISTENER_DETAIL_SETTINGS).putExtra(Settings.EXTRA_NOTIFICATION_LISTENER_COMPONENT_NAME, me), list)
    else open(c, list)
}

/** Opens the first of [all] this phone has. */
fun open(c: Context, vararg all: Intent) {
    for (i in all) try {
        c.startActivity(i)
        return
    } catch (_: Exception) {
    }
}

/** The system's file picker; what is picked goes to the computer. */
@Composable
fun pickFiles(): (String) -> Unit {
    val c = LocalContext.current
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.GetMultipleContents()) { sendAll(c, it) }
    return { pick.launch(it) }
}

fun sendAll(c: Context, uris: List<Uri>) {
    if (uris.isEmpty()) return
    Bridge.note.value = c.getString(R.string.preparing)
    val app = c.applicationContext
    Thread { if (!Bridge.sendFiles(app, uris)) Bridge.note.value = app.getString(if (Bridge.target() == null) R.string.no_pc else R.string.not_sent) }.start()
}

/** The state shared by the screens and the activity. */
object App {
    /** Counted up when the app comes to the front: permissions may have changed. */
    val seen = mutableIntStateOf(0)
    /** The conversation with Moon was asked for from outside; and the remote's page of sound. */
    val talk = mutableStateOf(false)
    val sound = mutableStateOf(false)
    /** The slides' screen is open: the volume keys turn them. */
    @Volatile var slides = false
}
