package com.foolmoon.bridge

import android.Manifest
import android.content.ClipboardManager
import android.content.ComponentName
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import org.json.JSONObject

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (Build.VERSION.SDK_INT >= 33) requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 1)
        Bridge.startService(this)
        setContent { MoonTheme { Home() } }
        takeLink(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        takeLink(intent)
    }

    /** The PC's QR code: pair with the address it carries (the core waits until it runs). */
    private fun takeLink(intent: Intent?) {
        val link = intent?.data?.toString() ?: return
        if (!Core.loaded) return
        val p = Core.pairLink(link)?.let(::JSONObject) ?: return
        Thread {
            repeat(50) {
                if (Bridge.on.value) {
                    runOnUiThread { Bridge.pair(p.getString("id"), p.getString("address")) }
                    return@Thread
                }
                Thread.sleep(100)
            }
        }.start()
    }
}

@Composable
private fun Home() {
    val context = LocalContext.current
    val on by Bridge.on
    val code by Bridge.code
    val note by Bridge.note
    val problem by Bridge.problem
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.GetMultipleContents()) { uris ->
        if (uris.isNotEmpty()) Thread {
            val ok = Bridge.sendFiles(context, uris)
            Bridge.note.value = context.getString(if (ok) R.string.sending else R.string.no_pc)
        }.start()
    }
    LaunchedEffect(note) {
        if (note != null) {
            delay(2600)
            Bridge.note.value = null
        }
    }

    Column(
        Modifier
            .fillMaxSize()
            .background(Ink.night)
            .safeDrawingPadding()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 20.dp, vertical = 16.dp),
        verticalArrangement = Arrangement.spacedBy(22.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(stringResource(R.string.app_name), color = Ink.text, fontSize = 30.sp, fontWeight = FontWeight.SemiBold)
                Quiet(note ?: stringResource(R.string.bridge_text))
            }
            Switch(
                checked = on,
                onCheckedChange = { if (it) Bridge.startService(context) else Bridge.stopService(context) },
                colors = SwitchDefaults.colors(checkedTrackColor = Ink.red),
            )
        }
        problem?.let { Plate { Quiet(it) } }

        val pcs = Bridge.devices.filter { it.isComputer }
        Section(stringResource(R.string.computers)) {
            if (pcs.isEmpty()) Plate { Quiet(stringResource(R.string.none_yet)) }
            for (pc in pcs) Plate {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text(pc.name, color = Ink.text, fontSize = 17.sp, fontWeight = FontWeight.Medium)
                        Quiet(stringResource(if (pc.trusted) R.string.trusted else R.string.not_trusted))
                    }
                    if (!pc.trusted) Pill(stringResource(R.string.pair), strong = true) { Bridge.pair(pc.id) }
                }
            }
        }

        if (Bridge.computers().isNotEmpty()) {
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Pill(stringResource(R.string.send_clip), Modifier.weight(1f)) {
                    // (Android lets only the app in front read the clipboard: this button is the way)
                    val cm = context.getSystemService(ClipboardManager::class.java)
                    val text = cm.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(context)?.toString().orEmpty()
                    Bridge.note.value = context.getString(
                        when {
                            text.isBlank() -> R.string.clip_empty
                            Bridge.clip(Bridge.cut(text, 64 * 1024)) -> R.string.clip_sent
                            else -> R.string.no_pc
                        },
                    )
                }
                Pill(stringResource(R.string.send_files), Modifier.weight(1f), strong = true) { pick.launch("*/*") }
            }
            Section(stringResource(R.string.quick_note)) {
                var memo by remember { mutableStateOf("") }
                Plate {
                    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        OutlinedTextField(
                            value = memo,
                            onValueChange = { memo = it },
                            placeholder = { Quiet(stringResource(R.string.quick_note_hint)) },
                            modifier = Modifier.fillMaxWidth(),
                            colors = OutlinedTextFieldDefaults.colors(focusedBorderColor = Ink.red, unfocusedBorderColor = Ink.edge, cursorColor = Ink.red),
                            minLines = 2,
                        )
                        Pill(stringResource(R.string.quick_note_send), Modifier.fillMaxWidth(), strong = memo.isNotBlank()) {
                            if (memo.isNotBlank()) {
                                Bridge.note.value = context.getString(if (Bridge.memo(memo)) R.string.sent else R.string.no_pc)
                                memo = ""
                            }
                        }
                    }
                }
            }
            Section(stringResource(R.string.remote)) {
                Plate {
                    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        KeyRow("⏮" to { Bridge.command("previous") }, "⏯" to { Bridge.command("play_pause") }, "⏭" to { Bridge.command("next") })
                        KeyRow("−" to { Bridge.command("volume_down") }, "∅" to { Bridge.command("mute") }, "+" to { Bridge.command("volume_up") })
                    }
                }
            }
            Section(stringResource(R.string.slides)) {
                Plate {
                    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        KeyRow("‹" to { Bridge.command("slide_previous") }, "›" to { Bridge.command("slide_next") })
                        Pill(stringResource(R.string.lock_pc), Modifier.fillMaxWidth()) { Bridge.command("lock") }
                    }
                }
            }
        }

        Section(stringResource(R.string.notifications)) {
            Plate {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) { Quiet(stringResource(R.string.notifications_text)) }
                    Spacer(Modifier.padding(6.dp))
                    if (listening(context)) Quiet(stringResource(R.string.notifications_on))
                    else Pill(stringResource(R.string.notifications_allow)) {
                        context.startActivity(Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS))
                    }
                }
            }
        }
    }

    code?.let { (_, digits) ->
        AlertDialog(
            onDismissRequest = {},
            containerColor = Ink.plate,
            title = { Quiet(stringResource(R.string.same_code)) },
            text = {
                Text(
                    digits.chunked(3).joinToString("  "),
                    color = Ink.text,
                    fontSize = 40.sp,
                    fontFamily = FontFamily.Monospace,
                    fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.fillMaxWidth(),
                )
            },
            confirmButton = { Pill(stringResource(R.string.yes_same), strong = true) { Bridge.confirm(true) } },
            dismissButton = { Pill(stringResource(R.string.no)) { Bridge.confirm(false) } },
        )
    }
}

private fun listening(context: android.content.Context): Boolean {
    val list = Settings.Secure.getString(context.contentResolver, "enabled_notification_listeners") ?: return false
    val me = ComponentName(context, NotifyListener::class.java).flattenToString()
    return list.split(':').any { it == me }
}
