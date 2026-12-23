package com.foolmoon.bridge

import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.drawable.Icon
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.Handler
import android.os.Looper
import android.util.Base64
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.spring
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.json.JSONObject

/** What a computer plays. */
class Song(val title: String, val artist: String, val playing: Boolean, val cover: Bitmap?)

/** The computers' music: on the first page and the remote, and, while it plays, among the phone's own players on the lock screen. */
object Songs {
    private const val SONG = 5
    /** Paused this long, it leaves the lock screen. */
    private const val REST = 5 * 60_000L
    private val all = mutableStateMapOf<String, Song>()
    private var session: MediaSession? = null
    private var app: Context? = null
    /** Swiped away: not shown again until another song. */
    private var hidden: String? = null
    private val main = Handler(Looper.getMainLooper())
    private val rest = Runnable { close() }

    fun now(): Song? = Bridge.target()?.let { all[it.id] }

    fun take(c: Context, peer: String, m: JSONObject) {
        val title = m.optString("title")
        if (title.isEmpty()) all.remove(peer)
        else all[peer] = Song(title, m.optString("artist"), m.optBoolean("playing"), picture(m.optString("cover")))
        changed(c)
    }

    /** The bridge closed, or a computer left: its song is not known any more. */
    fun left(c: Context, here: Set<String>) {
        if (all.keys.retainAll(here)) changed(c)
    }

    private fun picture(data: String): Bitmap? = try {
        if (data.isEmpty()) null else Base64.decode(data, Base64.DEFAULT).let { BitmapFactory.decodeByteArray(it, 0, it.size) }
    } catch (_: Exception) {
        null
    }

    /** The lock screen and the widget follow. */
    fun changed(c: Context) {
        app = c.applicationContext
        Shortcuts.changed(c)
        main.removeCallbacks(rest)
        val s = now()
        if (s == null || !Prefs.song.value || !Bridge.on.value) return close()
        val name = "${s.title}\u0000${s.artist}"
        if (hidden != null && hidden != name) hidden = null
        if (hidden == name || !s.playing && session == null) return
        if (!s.playing) main.postDelayed(rest, REST)
        val app = c.applicationContext
        val on = session ?: MediaSession(app, "FoolMoon").also {
            session = it
            it.setCallback(object : MediaSession.Callback() {
                override fun onPlay() = press("play_pause")
                override fun onPause() = press("play_pause")
                override fun onSkipToNext() = press("next")
                override fun onSkipToPrevious() = press("previous")
            }, main)
        }
        val can = PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or PlaybackState.ACTION_PLAY_PAUSE or PlaybackState.ACTION_SKIP_TO_NEXT or PlaybackState.ACTION_SKIP_TO_PREVIOUS
        on.setPlaybackState(PlaybackState.Builder().setActions(can).setState(if (s.playing) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED, PlaybackState.PLAYBACK_POSITION_UNKNOWN, 1f).build())
        val pc = Bridge.target()?.name.orEmpty()
        on.setMetadata(
            MediaMetadata.Builder().putString(MediaMetadata.METADATA_KEY_TITLE, s.title).putString(MediaMetadata.METADATA_KEY_ARTIST, s.artist.ifEmpty { pc })
                .putString(MediaMetadata.METADATA_KEY_ALBUM, pc).apply { s.cover?.let { putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, it) } }.build(),
        )
        on.isActive = true
        fun key(icon: Int, word: Int, name: String, n: Int) = Notification.Action.Builder(
            Icon.createWithResource(app, icon), app.getString(word),
            PendingIntent.getBroadcast(app, n, Intent(app, PressReceiver::class.java).putExtra("name", name), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT),
        ).build()
        val b = Notification.Builder(app, "song").setSmallIcon(R.drawable.ic_stat).setColor(BridgeService.RED).setContentTitle(s.title).setContentText(s.artist).setSubText(pc).setLargeIcon(s.cover)
            .setVisibility(Notification.VISIBILITY_PUBLIC).setShowWhen(false).setOngoing(s.playing).setOnlyAlertOnce(true)
            .setContentIntent(PendingIntent.getActivity(app, 24, Intent(app, MainActivity::class.java).putExtra("tab", "sound"), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))
            .setDeleteIntent(PendingIntent.getBroadcast(app, 25, Intent(app, PressReceiver::class.java).putExtra("name", HIDE), PendingIntent.FLAG_IMMUTABLE))
            .addAction(key(R.drawable.ic_prev, R.string.previous, "previous", 21)).addAction(key(R.drawable.ic_play, R.string.play_pause, "play_pause", 22)).addAction(key(R.drawable.ic_next, R.string.next, "next", 23))
            .setStyle(Notification.MediaStyle().setMediaSession(on.sessionToken).setShowActionsInCompactView(0, 1, 2))
        try {
            app.getSystemService(NotificationManager::class.java).notify(SONG, b.build())
        } catch (_: SecurityException) {
        }
    }

    const val HIDE = "hide"

    fun hide() {
        hidden = now()?.let { "${it.title}\u0000${it.artist}" }
        close()
    }

    private fun press(name: String) {
        Bridge.command(name)
    }

    private fun close() {
        val s = session ?: return
        session = null
        s.isActive = false
        s.release()
        app?.getSystemService(NotificationManager::class.java)?.cancel(SONG)
    }
}

/** The song's picture, or a note where it has none. */
@Composable
fun Cover(song: Song, size: Dp, round: Dp = 13.dp) {
    val s = skin
    val shape = RoundedCornerShape(round)
    AnimatedContent(song.cover, Modifier.size(size), transitionSpec = { (fadeIn() + scaleIn(spring(0.7f, 400f), 0.9f)) togetherWith fadeOut() }, label = "cover") { pic ->
        if (pic != null) Image(remember(pic) { pic.asImageBitmap() }, null, Modifier.fillMaxSize().clip(shape).border(1.dp, s.line, shape), contentScale = ContentScale.Crop)
        else Box(Modifier.fillMaxSize().clip(shape).background(s.sunk).border(1.dp, s.line, shape), contentAlignment = Alignment.Center) { Ico("note", size * 0.42f, s.ink3, s.accInk) }
    }
}

/** What the computer plays, with its keys. */
@Composable
fun SongCard(song: Song, modifier: Modifier = Modifier) {
    val c = LocalContext.current
    val s = skin
    val shape = RoundedCornerShape(22.dp)
    fun press(name: String) {
        if (!Bridge.command(name)) c.say(R.string.no_pc)
    }
    Row(
        modifier.fillMaxWidth().clip(shape).background(Brush.verticalGradient(listOf(s.top, s.plate), endY = 260f)).border(1.dp, Brush.verticalGradient(listOf(s.shine, s.line)), shape).padding(10.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Cover(song, 54.dp)
        Column(Modifier.weight(1f)) {
            T(song.title, weight = FontWeight.SemiBold, lines = 1)
            T(song.artist.ifEmpty { str(R.string.on_pc) }, size = 13.5.sp, color = s.ink2, lines = 1)
        }
        @Composable
        fun key(icon: String, name: String, strong: Boolean = false, does: String) = Box(
            Modifier.press(name = name, deep = 0.88f) { press(does) }.size(if (strong) 44.dp else 36.dp).clip(CircleShape).then(if (strong) Modifier.background(s.sunk).border(1.dp, s.line, CircleShape) else Modifier),
            contentAlignment = Alignment.Center,
        ) { Ico(icon, if (strong) 21.dp else 19.dp, if (strong) s.accInk else s.ink2) }
        key("prev", str(R.string.previous), does = "previous")
        key(if (song.playing) "pause" else "play", str(R.string.play_pause), true, "play_pause")
        key("next", str(R.string.next), does = "next")
    }
}
