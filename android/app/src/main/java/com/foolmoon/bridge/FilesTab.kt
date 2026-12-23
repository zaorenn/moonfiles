package com.foolmoon.bridge

import android.text.format.DateUtils
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Everything that goes and came: send, what is on its way, and the last files, to open or pass on. */
@Composable
fun FilesTab(add: () -> Unit) {
    val c = LocalContext.current
    val pick = pickFiles()
    val photos = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia()) { sendAll(c, it) }
    val pc = Bridge.target()
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(18.dp, 14.dp, 18.dp, 24.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
        item { Big(str(R.string.tab_files)) }
        item { Computers() }
        item {
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Key("image", str(R.string.send_photos), Modifier.weight(1f), true, enabled = pc != null) { photos.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageAndVideo)) }
                Key("doc", str(R.string.send_files), Modifier.weight(1f), true, enabled = pc != null) { pick("*/*") }
            }
        }
        items(Bridge.transfers, { it.id }) { t ->
            Plate(Modifier.animateItem()) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    Ico(if (t.out) "upload" else "down", 22.dp, skin.ink2, skin.accInk)
                    Column(Modifier.weight(1f)) {
                        T(t.name, weight = FontWeight.Medium, lines = 1)
                        Quiet("${size(t.done)} / ${size(t.total)}")
                    }
                    Box(Modifier.press(name = str(R.string.cancel)) { Bridge.request("do" to "cancel", "transfer" to t.id) }.padding(8.dp)) { Ico("x", 18.dp, skin.ink3) }
                }
                Bar(t.part, Modifier.padding(top = 12.dp))
            }
        }
        if (Files.list.isEmpty() && Bridge.transfers.isEmpty()) item {
            Empty("folder", str(R.string.no_files), str(R.string.no_files_text), if (Bridge.devices.none { it.trusted }) str(R.string.add_pc) else null, add)
        }
        items(Files.list, { "${it.at} ${it.name} ${it.uri}" }) { f -> Plate(Modifier.animateItem(), pad = 0.dp, round = 18.dp) { FileRow(f) } }
    }
}

/** A file that came or went; touched, it shows what can be done with it. */
@Composable
fun FileRow(f: Item) {
    val c = LocalContext.current
    val s = skin
    var open by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxWidth().animateContentSize()) {
        Row(Modifier.fillMaxWidth().press(deep = 0.985f) { open = !open }.padding(horizontal = 14.dp, vertical = 11.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Box(Modifier.size(38.dp).well(12.dp), contentAlignment = Alignment.Center) {
                val m = Files.mime(f.name)
                Ico(if (m.startsWith("image/")) "image" else if (m.startsWith("video/")) "cam" else if (m.startsWith("audio/")) "note" else "doc", 19.dp, s.ink2, s.accInk)
            }
            Column(Modifier.weight(1f)) {
                T(f.name, size = 14.5.sp, weight = FontWeight.Medium, lines = 1)
                T("${size(f.bytes)} · ${if (f.out) "→" else "←"} ${f.with} · ${if (System.currentTimeMillis() - f.at < 60_000) str(R.string.just_now) else DateUtils.getRelativeTimeSpanString(f.at, System.currentTimeMillis(), DateUtils.MINUTE_IN_MILLIS, DateUtils.FORMAT_ABBREV_RELATIVE)}", size = 12.5.sp, color = s.ink3, lines = 1)
            }
            Ico("chevd", 17.dp, s.ink3, modifier = Modifier.turned(if (open) 180f else 0f))
        }
        AnimatedVisibility(open) {
            Row(Modifier.padding(start = 14.dp, end = 14.dp, bottom = 13.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (!f.out) {
                    Btn(str(R.string.open), Modifier.weight(1f), strong = true) { if (!Files.view(c, f)) c.say(R.string.cannot_open) }
                    Btn(str(R.string.share), Modifier.weight(1f)) { Files.share(c, f) }
                    Btn(str(R.string.delete), Modifier.weight(1f)) { Files.delete(c, f) }
                } else Btn(str(R.string.forget_line), Modifier.weight(1f)) { Files.drop(f) }
            }
        }
    }
}
