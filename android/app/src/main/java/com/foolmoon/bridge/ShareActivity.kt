package com.foolmoon.bridge

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import android.widget.Toast

/** "Share" from any app: files go to the computer; text goes to its clipboard; an address can be downloaded there by MoonGet. */
class ShareActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (!Bridge.on.value) Bridge.startService(this)
        val uris = streams(intent)
        val text = intent.getStringExtra(Intent.EXTRA_TEXT)?.trim().orEmpty()
        val url = text.takeIf { isAddress(it) }
        setContent {
            MoonTheme {
                Sheet(
                    files = uris.isNotEmpty(),
                    url = url,
                    text = text.isNotEmpty(),
                )
            }
        }
    }

    @Composable
    private fun Sheet(files: Boolean, url: String?, text: Boolean) {
        Box(Modifier.fillMaxSize().padding(16.dp), contentAlignment = Alignment.BottomCenter) {
            Plate {
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Title(stringResource(R.string.app_name).uppercase())
                    if (files) Pill(stringResource(R.string.send_to_pc), Modifier.fillMaxWidth(), strong = true) { done { Bridge.sendFiles(this@ShareActivity, streams(intent)) } }
                    if (url != null) Pill(stringResource(R.string.download_on_pc), Modifier.fillMaxWidth(), strong = true) { done { Bridge.download(url) } }
                    if (text) Pill(stringResource(R.string.clip_to_pc), Modifier.fillMaxWidth()) {
                        done { Bridge.clip(Bridge.cut(intent.getStringExtra(Intent.EXTRA_TEXT).orEmpty(), 64 * 1024)) }
                    }
                }
            }
        }
    }

    /** Runs [what] when the bridge is up (it may have just been started), says how it went and closes. */
    private fun done(what: () -> Boolean) {
        Thread {
            var waited = 0
            while (!Bridge.on.value || Bridge.computers().isEmpty()) {
                if (waited >= 4000) break
                Thread.sleep(100)
                waited += 100
            }
            val ok = Bridge.on.value && what()
            runOnUiThread {
                Toast.makeText(this, getString(if (ok) R.string.sent else R.string.no_pc), Toast.LENGTH_SHORT).show()
                finish()
            }
        }.start()
    }

    companion object {
        fun isAddress(s: String) = (s.startsWith("https://") || s.startsWith("http://")) && s.none { it.isWhitespace() } && s.length <= 4096

        @Suppress("DEPRECATION")
        fun streams(i: Intent): List<Uri> = when (i.action) {
            Intent.ACTION_SEND -> listOfNotNull(i.getParcelableExtra(Intent.EXTRA_STREAM))
            Intent.ACTION_SEND_MULTIPLE -> i.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM).orEmpty()
            else -> emptyList()
        }
    }
}
