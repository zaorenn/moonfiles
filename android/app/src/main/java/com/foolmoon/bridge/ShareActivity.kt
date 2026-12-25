package com.foolmoon.bridge

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.spring
import androidx.compose.animation.fadeIn
import androidx.compose.animation.slideInVertically
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** "Share" from any app: files go to the computer; text goes to its clipboard or into a note; an address is opened or downloaded there. */
class ShareActivity : ComponentActivity() {
    private val busy = mutableStateOf(false)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        Prefs.open(this)
        Files.open(this)
        enableEdgeToEdge()
        if (!Bridge.on.value) Bridge.start(this)
        val uris = streams(intent)
        val text = (intent.getStringExtra(Intent.EXTRA_TEXT) ?: intent.getCharSequenceExtra(Intent.EXTRA_PROCESS_TEXT)?.toString())?.trim().orEmpty()
        setContent { MoonTheme { Sheet(uris, text) } }
    }

    @Composable
    private fun Sheet(uris: List<Uri>, text: String) {
        var up by remember { mutableStateOf(false) }
        LaunchedEffect(Unit) { up = true }
        val pc = Bridge.target()
        Box(Modifier.fillMaxSize().clickable(remember { MutableInteractionSource() }, null) { if (!busy.value) finish() }.navigationBarsPadding().padding(12.dp), contentAlignment = Alignment.BottomCenter) {
            AnimatedVisibility(up, enter = slideInVertically(spring(0.8f, 420f)) { it } + fadeIn()) {
                Plate(Modifier.widthIn(max = 460.dp).clickable(remember { MutableInteractionSource() }, null) {}, pad = 18.dp, round = 28.dp) {
                    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            MoonFace(if (pc != null) Mood.JOINED else Mood.LOOK, null, Modifier.size(52.dp))
                            Column(Modifier.weight(1f)) {
                                T(pc?.name ?: str(R.string.state_looking), size = 17.sp, weight = FontWeight.SemiBold, lines = 1)
                                Quiet(if (uris.isNotEmpty()) androidx.compose.ui.res.pluralStringResource(R.plurals.n_files, uris.size, uris.size) else text.take(90))
                            }
                            if (busy.value) Spin()
                        }
                        Computers()
                        // an address is often shared with the page's title before it
                        val url = text.split(Regex("\\s+")).lastOrNull { Bridge.isAddress(it) }
                        if (uris.isNotEmpty()) Btn(str(R.string.send_to_pc), Modifier.fillMaxWidth(), "upload", true, !busy.value) { done(R.string.sending) { Bridge.sendFiles(this@ShareActivity, uris) } }
                        if (url != null) Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            Btn(str(R.string.open_there), Modifier.weight(1f), "globe", true, !busy.value) { done(R.string.opened) { Bridge.openThere(url) } }
                            Btn(str(R.string.download_on_pc), Modifier.weight(1f), "down", false, !busy.value) { done(R.string.sent) { Bridge.download(url) } }
                        }
                        if (text.isNotEmpty()) Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            Btn(str(R.string.to_clip), Modifier.weight(1f), "clip", url == null && uris.isEmpty(), !busy.value) { done(R.string.clip_sent) { Bridge.clip(text) } }
                            Btn(str(R.string.to_note), Modifier.weight(1f), "pen", false, !busy.value) { done(R.string.sent) { Bridge.memo(text) } }
                        }
                    }
                }
            }
        }
    }

    /** Runs [what] when the bridge is up (it may have just been started), says how it went and closes. */
    private fun done(word: Int, what: () -> Boolean) {
        busy.value = true
        Shortcuts.whenJoined(this, what) { ok ->
            Toast.makeText(applicationContext, getString(if (ok) word else R.string.no_pc), Toast.LENGTH_SHORT).show()
            finish()
        }
    }

    companion object {
        @Suppress("DEPRECATION")
        fun streams(i: Intent): List<Uri> = when (i.action) {
            Intent.ACTION_SEND -> listOfNotNull(i.getParcelableExtra(Intent.EXTRA_STREAM))
            Intent.ACTION_SEND_MULTIPLE -> i.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM).orEmpty()
            else -> emptyList()
        }
    }
}
