package com.foolmoon.bridge

import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.net.Uri
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

@Composable
fun SettingsTab(add: () -> Unit, apps: () -> Unit) {
    val c = LocalContext.current
    val s = skin
    val listens = remember(App.seen.intValue) { NotifyListener.allowed(c) }
    val stays = remember(App.seen.intValue) { awake(c) }
    Page {
        Big(str(R.string.tab_settings))
        Section(str(R.string.computers)) {
            Plate(pad = 0.dp) {
                Column(Modifier.padding(horizontal = 16.dp, vertical = 4.dp)) {
                    for (d in Bridge.devices.filter { it.trusted }) {
                        Known(d)
                        Hair()
                    }
                    Row3("plus", str(R.string.add_pc), null, add)
                }
            }
        }
        Section(str(R.string.notifications)) {
            Plate(pad = 0.dp) {
                Column(Modifier.padding(horizontal = 16.dp, vertical = 4.dp)) {
                    if (!listens) Row3("chats", str(R.string.allow_listen), str(R.string.allow_listen_text), { openListening(c) }) { Ico("chevd", 18.dp, s.ink3, modifier = Modifier.turned(-90f)) }
                    else {
                        Row3("chats", str(R.string.notify_on), str(R.string.notify_on_text)) { Toggle(Prefs.notify.value, str(R.string.notify_on)) { Prefs.notify.value = it } }
                        Hair()
                        Row3("eye", str(R.string.notify_quiet), str(R.string.notify_quiet_text)) { Toggle(Prefs.notifyQuiet.value, str(R.string.notify_quiet)) { Prefs.notifyQuiet.value = it } }
                        Hair()
                        val n = Prefs.mutedApps().size
                        Row3("tune", str(R.string.notify_apps), if (n == 0) str(R.string.notify_apps_all) else str(R.string.notify_apps_some, n), apps) { Ico("chevd", 18.dp, s.ink3, modifier = Modifier.turned(-90f)) }
                        Hair()
                        Row3("note", str(R.string.media_on), str(R.string.media_on_text)) {
                            Toggle(Prefs.media.value, str(R.string.media_on)) {
                                Prefs.media.value = it
                                NotifyListener.live?.again()
                            }
                        }
                    }
                }
            }
        }
        Section(str(R.string.between)) {
            Plate(pad = 0.dp) {
                Column(Modifier.padding(horizontal = 16.dp, vertical = 4.dp)) {
                    Row3("clip", str(R.string.clip_in), str(R.string.clip_in_text)) { Toggle(Prefs.clipIn.value, str(R.string.clip_in)) { Prefs.clipIn.value = it } }
                    Hair()
                    Row3("image", str(R.string.photos), str(R.string.photos_text)) { PhotoSwitch() }
                    Hair()
                    Row3("note", str(R.string.song_on), str(R.string.song_on_text)) {
                        Toggle(Prefs.song.value, str(R.string.song_on)) {
                            Prefs.song.value = it
                            Songs.changed(c)
                        }
                    }
                    Hair()
                    Row3("power", str(R.string.allow_awake), str(if (stays) R.string.awake_yes else R.string.allow_awake_text), if (stays) null else {
                        { open(c, Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:${c.packageName}")), Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS)) }
                    }) { if (stays) Ico("check", 20.dp, s.ok) else Ico("chevd", 18.dp, s.ink3, modifier = Modifier.turned(-90f)) }
                }
            }
        }
        Section(str(R.string.tab_remote)) {
            Plate {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    T(str(R.string.pointer_speed), Modifier.weight(1f), weight = FontWeight.Medium)
                    T("%${Prefs.speed.value}".let { p -> if (c.resources.configuration.locales[0].language == "tr") p else p.drop(1) + "%" }, color = s.ink3)
                }
                Slide((Prefs.speed.value - 40) / 210f, Modifier.padding(top = 12.dp, bottom = 6.dp)) { Prefs.speed.value = (40 + it * 210).toInt() / 5 * 5 }
                Row3("refresh", str(R.string.natural), str(R.string.natural_text)) { Toggle(Prefs.natural.value, str(R.string.natural)) { Prefs.natural.value = it } }
                Hair()
                Row3("hand", str(R.string.haptics), str(R.string.haptics_text)) { Toggle(Prefs.haptics.value, str(R.string.haptics)) { Prefs.haptics.value = it } }
            }
        }
        Section(str(R.string.look)) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for ((id, name) in listOf("pc" to R.string.look_pc, "system" to R.string.look_system, "night" to R.string.look_night, "black" to R.string.look_black, "day" to R.string.look_day)) Swatch(id, str(name), Modifier.weight(1f))
            }
        }
        Section(str(R.string.about)) {
            Plate(pad = 0.dp) {
                Column(Modifier.padding(horizontal = 16.dp, vertical = 4.dp)) {
                    Row3("shield", str(R.string.safe), str(R.string.safe_text))
                    Hair()
                    Row3("moon", "FoolMoon", str(R.string.version, c.packageManager.getPackageInfo(c.packageName, 0).versionName.orEmpty()), { open(c, Intent(Intent.ACTION_VIEW, Uri.parse("https://github.com/zaorenn/moonfiles"))) }) { Ico("ext", 17.dp, s.ink3) }
                }
            }
        }
    }
}

/** New photos to the computer: Android is asked for the gallery when it is turned on. */
@Composable
private fun PhotoSwitch() {
    val c = LocalContext.current
    fun set(on: Boolean) {
        if (on) Photos.begin(c)
        Prefs.photos.value = on
        BridgeService.live?.photos()
    }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { ok ->
        // (Android 14 may give a few chosen pictures only: new ones would not be among them)
        if (ok && Photos.allowed(c)) set(true) else Bridge.note.value = c.getString(R.string.photos_no)
    }
    Toggle(Prefs.photos.value && remember(App.seen.intValue, Prefs.photos.value) { Photos.allowed(c) }, str(R.string.photos)) { if (!it || Photos.allowed(c)) set(it) else ask.launch(Photos.permission) }
}

/** A paired computer; touched, it can be let go. */
@Composable
private fun Known(d: Device) {
    var open by remember { mutableStateOf(false) }
    val s = skin
    Column(Modifier.animateContentSize()) {
        Row3("screen", d.name, str(if (d.here) R.string.here else R.string.not_here), { open = !open }) { Box(Modifier.size(9.dp).background(if (d.here) s.ok else s.ink3.copy(alpha = 0.5f), CircleShape)) }
        AnimatedVisibility(open) {
            Column(Modifier.padding(bottom = 13.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Quiet(str(R.string.forget_text))
                Btn(str(R.string.forget), Modifier.fillMaxWidth(), "trash") { Bridge.forget(d.id) }
            }
        }
    }
}

@Composable
private fun Slide(at: Float, modifier: Modifier = Modifier, onChange: (Float) -> Unit) {
    val s = skin
    val v = LocalView.current
    BoxWithConstraints(
        modifier.fillMaxWidth().height(32.dp)
            .pointerInput(Unit) { detectTapGestures { onChange((it.x / size.width).coerceIn(0f, 1f)); tick(v) } }
            .pointerInput(Unit) { detectHorizontalDragGestures { ch, _ -> onChange((ch.position.x / size.width).coerceIn(0f, 1f)) } },
        contentAlignment = Alignment.CenterStart,
    ) {
        val x = (maxWidth - 24.dp) * at.coerceIn(0f, 1f)
        Box(Modifier.fillMaxWidth().height(7.dp).clip(CircleShape).background(s.sunk).border(1.dp, s.line, CircleShape))
        Box(Modifier.size(x + 12.dp, 7.dp).clip(CircleShape).background(s.acc))
        Box(Modifier.offset(x = x).size(24.dp).background(Brush.verticalGradient(listOf(Color.White, Color(0xFFE4DADA))), CircleShape).border(1.dp, Color(0x22000000), CircleShape))
    }
}

/** A look, drawn small with its own colours. */
@Composable
private fun Swatch(id: String, name: String, modifier: Modifier) {
    val s = skin
    val on = Prefs.look.value == id
    val shape = RoundedCornerShape(16.dp)
    Column(modifier.press(name = name) { Prefs.look.value = id }, horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(7.dp)) {
        Row(Modifier.fillMaxWidth().height(62.dp).clip(shape).border(if (on) 2.dp else 1.dp, if (on) s.acc else s.shine, shape)) {
            val both = if (id == "system") listOf(skinOf("night", true), skinOf("day", false)) else listOf(skinOf(id, androidx.compose.foundation.isSystemInDarkTheme()))
            for (k in both) Box(Modifier.weight(1f).fillMaxHeight().background(k.ground).padding(8.dp)) {
                Column(verticalArrangement = Arrangement.spacedBy(5.dp)) {
                    Box(Modifier.fillMaxWidth().height(17.dp).clip(RoundedCornerShape(6.dp)).background(Brush.verticalGradient(listOf(k.top, k.plate))).border(1.dp, k.shine, RoundedCornerShape(6.dp)))
                    Box(Modifier.fillMaxWidth(0.55f).height(8.dp).background(k.acc, CircleShape))
                    Box(Modifier.fillMaxWidth(0.8f).height(4.dp).background(k.ink3, CircleShape))
                }
            }
        }
        T(name, size = 12.5.sp, color = if (on) s.ink else s.ink3, weight = FontWeight.Medium, lines = 1)
    }
}

private class Installed(val pkg: String, val name: String, val icon: ImageBitmap?)

/** Which apps' notifications go to the computer. */
@Composable
fun Apps(back: () -> Unit) {
    val c = LocalContext.current
    var find by remember { mutableStateOf("") }
    val all by produceState(emptyList<Installed>()) {
        value = withContext(Dispatchers.IO) {
            val pm = c.packageManager
            pm.queryIntentActivities(Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER), 0).map { it.activityInfo.packageName }.distinct().filter { it != c.packageName }.map { p ->
                val icon = try {
                    Bitmap.createBitmap(96, 96, Bitmap.Config.ARGB_8888).also { b -> pm.getApplicationIcon(p).run { setBounds(0, 0, 96, 96); draw(Canvas(b)) } }.asImageBitmap()
                } catch (_: Exception) {
                    null
                }
                Installed(p, NotifyListener.label(c, p), icon)
            }.sortedBy { it.name.lowercase() }
        }
    }
    val muted = Prefs.mutedApps()
    val shown = all.filter { it.name.contains(find.trim(), true) }
    Sub(str(R.string.notify_apps), back) {
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(18.dp, 4.dp, 18.dp, 24.dp)) {
            item {
                Quiet(str(R.string.notify_apps_text), Modifier.padding(bottom = 12.dp))
                Field(find, str(R.string.find_app), Modifier.padding(bottom = 8.dp)) { find = it }
            }
            items(shown, { it.pkg }) { a ->
                Row(Modifier.fillMaxWidth().animateItem().padding(vertical = 8.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(13.dp)) {
                    if (a.icon != null) Image(a.icon, null, Modifier.size(38.dp))
                    T(a.name, Modifier.weight(1f), weight = FontWeight.Medium, lines = 1)
                    Toggle(a.pkg !in muted, a.name) { Prefs.mute(a.pkg, !it) }
                }
            }
        }
    }
}
