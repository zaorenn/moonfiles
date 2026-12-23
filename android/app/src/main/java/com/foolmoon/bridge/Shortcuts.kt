package com.foolmoon.bridge

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import android.widget.RemoteViews
import android.widget.Toast
import androidx.activity.ComponentActivity

/** The ways in from outside the app: the tile, the widget, the text a finger marked. */
object Shortcuts {
    /** The computer came or went: the widget and the tile say so. */
    fun changed(c: Context) {
        val m = AppWidgetManager.getInstance(c) ?: return
        val ids = m.getAppWidgetIds(ComponentName(c, RemoteWidget::class.java))
        if (ids.isNotEmpty()) m.updateAppWidget(ids, RemoteWidget.view(c))
        try {
            TileService.requestListeningState(c, ComponentName(c, ClipTile::class.java))
        } catch (_: Exception) {
        }
    }

    /** Runs [what] when a computer is in reach (the bridge may have just been started), then [then] with how it went. Waits five seconds at most. */
    fun whenJoined(c: Context, what: () -> Boolean, then: (Boolean) -> Unit) {
        val main = Handler(Looper.getMainLooper())
        if (!Bridge.on.value) Bridge.start(c)
        var left = 50
        fun look() {
            if (Bridge.on.value && Bridge.target() != null) Thread {
                val ok = what()
                main.post { then(ok) }
            }.start()
            else if (left-- > 0) main.postDelayed(::look, 100)
            else then(false)
        }
        look()
    }
}

/** Reads the clipboard (only a screen in front may) and sends it: for the tile, the widget and the notification's button. No picture of its own. */
class ClipActivity : ComponentActivity() {
    private var done = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        Prefs.open(this)
        // text marked in another app: "Bilgisayara gönder"
        val marked = intent.getCharSequenceExtra(Intent.EXTRA_PROCESS_TEXT)?.toString()
        if (marked != null) {
            done = true
            Shortcuts.whenJoined(this, { Bridge.clip(marked) }) { say(if (it) R.string.clip_sent else R.string.no_pc) }
        }
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (!hasFocus || done) return
        done = true
        var what = R.string.no_pc
        Shortcuts.whenJoined(this, { what = Bridge.sendClip(this); true }) { say(what) }
    }

    private fun say(what: Int) {
        Toast.makeText(applicationContext, what, Toast.LENGTH_SHORT).show()
        finish()
        @Suppress("DEPRECATION")
        overridePendingTransition(0, 0)
    }
}

/** The quick settings' tile: this phone's clipboard to the computer. */
class ClipTile : TileService() {
    override fun onStartListening() {
        val t = qsTile ?: return
        val pc = if (Bridge.on.value) Bridge.target() else null
        t.state = if (pc != null) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
        t.label = getString(R.string.tile_clip)
        if (Build.VERSION.SDK_INT >= 29) t.subtitle = pc?.name ?: getString(R.string.none_here)
        t.updateTile()
    }

    override fun onClick() {
        val i = Intent(this, ClipActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        if (Build.VERSION.SDK_INT >= 34) startActivityAndCollapse(PendingIntent.getActivity(this, 2, i, PendingIntent.FLAG_IMMUTABLE))
        else @Suppress("DEPRECATION") startActivityAndCollapse(i)
    }
}

/** The home screen's remote: music, sound, the clipboard and the lock. */
class RemoteWidget : AppWidgetProvider() {
    override fun onUpdate(c: Context, m: AppWidgetManager, ids: IntArray) = m.updateAppWidget(ids, view(c))

    companion object {
        fun view(c: Context): RemoteViews {
            val v = RemoteViews(c.packageName, R.layout.widget)
            val song = if (Bridge.on.value) Songs.now()?.takeIf { it.playing } else null
            v.setTextViewText(R.id.w_name, song?.let { listOf(it.title, it.artist).filter(String::isNotEmpty).joinToString(" · ") } ?: (if (Bridge.on.value) Bridge.target()?.name else null) ?: c.getString(R.string.none_here))
            v.setImageViewResource(R.id.w_play, if (song != null) R.drawable.ic_pause else R.drawable.ic_play)
            fun press(id: Int, name: String, n: Int) = v.setOnClickPendingIntent(
                id,
                PendingIntent.getBroadcast(c, n, Intent(c, PressReceiver::class.java).putExtra("name", name), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT),
            )
            press(R.id.w_prev, "previous", 10)
            press(R.id.w_play, "play_pause", 11)
            press(R.id.w_next, "next", 12)
            press(R.id.w_down, "volume_down", 13)
            press(R.id.w_up, "volume_up", 14)
            press(R.id.w_lock, "lock", 15)
            v.setOnClickPendingIntent(R.id.w_clip, PendingIntent.getActivity(c, 16, Intent(c, ClipActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK), PendingIntent.FLAG_IMMUTABLE))
            v.setOnClickPendingIntent(R.id.w_name, PendingIntent.getActivity(c, 17, Intent(c, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE))
            return v
        }
    }
}

/** A key of the widget. */
class PressReceiver : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) {
        val name = i.getStringExtra("name") ?: return
        if (name == Songs.HIDE) return Songs.hide()
        if (!Bridge.on.value || !Bridge.command(name)) Toast.makeText(c, R.string.no_pc, Toast.LENGTH_SHORT).show()
    }
}
