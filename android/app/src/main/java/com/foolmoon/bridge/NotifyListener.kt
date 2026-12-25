package com.foolmoon.bridge

import android.app.ActivityOptions
import android.app.KeyguardManager
import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.RemoteInput
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Canvas
import android.media.MediaMetadata
import android.media.session.MediaController
import android.media.session.MediaSessionManager
import android.media.session.PlaybackState
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.provider.Settings
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import android.util.Base64
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayOutputStream

/**
 * The phone's notifications to the paired computers' notch, and the answers back, only after the user turned this on in Android's
 * settings. Not the ongoing ones (music, navigation, downloads; a call that rings is one that goes), not group summaries, not this
 * app's own, not those of apps the user keeps on the phone; a notification its app marked secret goes without its text.
 */
class NotifyListener : NotificationListenerService() {
    /** What a notification that was told can do when the computer asks. */
    private class Told(val words: String, val reply: Notification.Action?, val buttons: List<PendingIntent>)

    private val told = object : LinkedHashMap<String, Told>() {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, Told>?) = size > 80
    }
    private val main = Handler(Looper.getMainLooper())
    /** Icons that went already: "computer app". */
    private val drawn = HashSet<String>()

    override fun onListenerConnected() {
        Prefs.open(this)
        live = this
        music(true)
    }

    override fun onListenerDisconnected() {
        live = null
        music(false)
    }

    override fun onDestroy() {
        live = null
        music(false)
        super.onDestroy()
    }

    override fun onNotificationPosted(sbn: StatusBarNotification) {
        if (!Bridge.on.value || !Prefs.notify.value) return
        val n = sbn.notification
        val call = n.category == Notification.CATEGORY_CALL
        val rings = call && rings(n)
        if (!passes(sbn, rings)) {
            // a call that was taken on the phone stays as an ongoing one: it rings no more
            if (call) gone(sbn.key)
            return
        }
        if (!rings && (silent(sbn.key) || Prefs.notifyQuiet.value && inUse())) return
        val x = n.extras
        // answered (here or on the computer): the app shows the user's own words now, which are no news
        if (mine(x)) return gone(sbn.key)
        var title = plain(x.getCharSequence(Notification.EXTRA_TITLE)).orEmpty()
        val secret = n.visibility == Notification.VISIBILITY_SECRET
        val chat = n.category == Notification.CATEGORY_MESSAGE || x.containsKey(Notification.EXTRA_MESSAGES)
        var body = if (secret) "" else lastMessage(x) ?: plain(x.getCharSequence(Notification.EXTRA_BIG_TEXT) ?: x.getCharSequence(Notification.EXTRA_TEXT)).orEmpty()
        // a group: "Ailem", and in it "Ayşe: geliyorum"
        plain(x.getCharSequence(Notification.EXTRA_CONVERSATION_TITLE))?.takeIf { it.isNotBlank() && it != title }?.let { group ->
            if (!secret && title.isNotBlank() && !title.contains(group)) body = "$title: $body"
            title = group
        }
        if (title.isBlank() && body.isBlank()) return
        val reply = n.actions?.firstOrNull { a -> a.remoteInputs?.any { it.allowFreeFormInput } == true }
        val (words, buttons) = buttons(n, rings)
        val key = sbn.key.takeIf { it.toByteArray().size <= 300 }.orEmpty()
        val said = listOf(title, body, words.joinToString("|"), rings).joinToString("\u0000")
        // (apps post the same thing again and again: a counter, a picture that came later)
        if (told[key]?.words == said && key.isNotEmpty()) {
            told[key] = Told(said, reply, buttons)
            return
        }
        told[key] = Told(said, reply, buttons)
        icon(sbn.packageName)
        Bridge.tellAll(
            JSONObject()
                .put("type", "notify")
                .put("app", Bridge.cut(label(this, sbn.packageName), 100))
                .put("title", Bridge.cut(title, 400))
                .put("body", Bridge.cut(body, 4000))
                .put("key", key)
                .put("reply", reply != null && key.isNotEmpty())
                .put("actions", JSONArray(words))
                .put("kind", if (rings) "call" else if (chat) "chat" else ""),
        )
    }

    override fun onNotificationRemoved(sbn: StatusBarNotification) = gone(sbn.key)

    private fun gone(key: String) {
        if (told.remove(key) != null && key.isNotEmpty()) Bridge.tellAll(JSONObject().put("type", "gone").put("key", key))
    }

    private fun passes(sbn: StatusBarNotification, rings: Boolean): Boolean {
        val n = sbn.notification
        if (sbn.packageName == packageName || sbn.packageName in Prefs.mutedApps()) return false
        if (rings) return true
        return !sbn.isOngoing && n.flags and Notification.FLAG_GROUP_SUMMARY == 0 &&
            n.category !in setOf(Notification.CATEGORY_PROGRESS, Notification.CATEGORY_TRANSPORT, Notification.CATEGORY_SERVICE, Notification.CATEGORY_SYSTEM, Notification.CATEGORY_CALL)
    }

    /** A call that waits for an answer (not one that is being talked). */
    private fun rings(n: Notification): Boolean {
        val type = n.extras.getInt("android.callType", 0)
        if (type != 0) return type == 1
        return n.fullScreenIntent != null && (n.actions?.size ?: 0) >= 2
    }

    /** What the phone itself only lists without a sound is not worth a card on the computer. */
    private fun silent(key: String): Boolean {
        val r = Ranking()
        return currentRanking?.getRanking(key, r) == true && r.importance < NotificationManager.IMPORTANCE_DEFAULT
    }

    private fun inUse(): Boolean = getSystemService(PowerManager::class.java).isInteractive && !getSystemService(KeyguardManager::class.java).isKeyguardLocked

    /** Words without the marks that only say which way to write them (the dialer puts them round a number). */
    private fun plain(t: CharSequence?): String? = t?.filter { it !in '\u202A'..'\u202E' && it !in '\u2066'..'\u2069' && it != '\u200E' && it != '\u200F' }?.toString()

    private fun last(x: Bundle): Bundle? = @Suppress("DEPRECATION") (x.getParcelableArray(Notification.EXTRA_MESSAGES)?.lastOrNull() as? Bundle)

    /** The last message of the talk is the user's own (Android leaves its sender out). */
    private fun mine(x: Bundle): Boolean = last(x)?.let { it.getCharSequence("sender") == null && !it.containsKey("sender_person") } == true

    private fun lastMessage(x: Bundle): String? {
        val b = last(x) ?: return null
        val text = plain(b.getCharSequence("text"))?.takeIf { it.isNotBlank() } ?: return null
        val who = plain(b.getCharSequence("sender"))
        return if (x.getBoolean(Notification.EXTRA_IS_GROUP_CONVERSATION) && !who.isNullOrBlank()) "$who: $text" else text
    }

    /** The buttons' words and what they do, at most four. The one that takes a written answer is not among them. */
    private fun buttons(n: Notification, rings: Boolean): Pair<List<String>, List<PendingIntent>> {
        val words = ArrayList<String>()
        val does = ArrayList<PendingIntent>()
        fun add(w: String, p: PendingIntent?) {
            if (p != null && w.isNotBlank() && words.size < 4) {
                words += Bridge.cut(w.trim(), 80)
                does += p
            }
        }
        if (rings && Build.VERSION.SDK_INT >= 31) {
            @Suppress("DEPRECATION")
            add(getString(R.string.call_answer), n.extras.getParcelable("android.answerIntent"))
            @Suppress("DEPRECATION")
            add(getString(R.string.call_decline), n.extras.getParcelable("android.declineIntent"))
            if (words.isNotEmpty()) return words to does
        }
        for (a in n.actions.orEmpty()) {
            if (!a.remoteInputs.isNullOrEmpty()) continue
            // (a button that opens a screen on the phone does nothing for someone at the computer)
            if (!rings && Build.VERSION.SDK_INT >= 31 && a.actionIntent?.isActivity == true) continue
            add(a.title?.toString().orEmpty(), a.actionIntent)
        }
        return words to does
    }

    // ---- what the computer asks

    fun reply(key: String, text: String) {
        val a = told[key]?.reply ?: return lost(text)
        val i = Intent().addFlags(Intent.FLAG_RECEIVER_FOREGROUND)
        val b = Bundle()
        for (r in a.remoteInputs) if (r.allowFreeFormInput) b.putCharSequence(r.resultKey, text)
        RemoteInput.addResultsToIntent(a.remoteInputs, i, b)
        if (Build.VERSION.SDK_INT >= 28) RemoteInput.setResultsSource(i, RemoteInput.SOURCE_FREE_FORM_INPUT)
        if (!send(a.actionIntent, i)) lost(text)
    }

    /** The notification has gone meanwhile, and with it the way to answer: the computer is told, with the words that did not go. */
    private fun lost(text: String) {
        Bridge.tellAll(JSONObject().put("type", "notify").put("app", getString(R.string.app_name)).put("title", getString(R.string.reply_lost)).put("body", Bridge.cut(text, 4000)).put("key", "").put("reply", false).put("actions", JSONArray()).put("kind", ""))
    }

    fun press(key: String, index: Int) {
        send(told[key]?.buttons?.getOrNull(index) ?: return, null)
    }

    private fun send(p: PendingIntent, fill: Intent?): Boolean {
        try {
            val o = if (Build.VERSION.SDK_INT >= 34) ActivityOptions.makeBasic().setPendingIntentBackgroundActivityStartMode(ActivityOptions.MODE_BACKGROUND_ACTIVITY_START_ALLOWED).toBundle() else null
            p.send(this, 0, fill, null, null, null, o)
            return true
        } catch (_: PendingIntent.CanceledException) {
            return false
        }
    }

    fun dismiss(key: String) {
        try {
            cancelNotification(key)
        } catch (_: SecurityException) {
        }
    }

    // ---- icons

    /** An app's icon goes once to each computer, before the app's first notification. */
    private fun icon(pkg: String) {
        val to = Bridge.computers().filter { drawn.add("${it.id} $pkg") }
        if (to.isEmpty()) return
        val data = try {
            val d = packageManager.getApplicationIcon(pkg)
            val b = Bitmap.createBitmap(ICON, ICON, Bitmap.Config.ARGB_8888)
            d.setBounds(0, 0, ICON, ICON)
            d.draw(Canvas(b))
            val o = ByteArrayOutputStream()
            @Suppress("DEPRECATION")
            b.compress(if (Build.VERSION.SDK_INT >= 30) Bitmap.CompressFormat.WEBP_LOSSY else Bitmap.CompressFormat.WEBP, 82, o)
            Base64.encodeToString(o.toByteArray(), Base64.NO_WRAP)
        } catch (_: Exception) {
            return
        }
        if (data.length <= 24 * 1024) for (pc in to) Bridge.tell(pc.id, JSONObject().put("type", "icon").put("pkg", pkg).put("data", data))
    }

    // ---- what plays

    private val sessions = MediaSessionManager.OnActiveSessionsChangedListener { follow(it.orEmpty()) }
    private var following: MediaController? = null
    private var saidPlaying: String? = null

    private val changes = object : MediaController.Callback() {
        override fun onMetadataChanged(metadata: MediaMetadata?) = later()
        override fun onPlaybackStateChanged(state: PlaybackState?) = later()
        override fun onSessionDestroyed() = music(true)
    }

    private fun music(on: Boolean) {
        val m = getSystemService(Context.MEDIA_SESSION_SERVICE) as MediaSessionManager
        val me = ComponentName(this, NotifyListener::class.java)
        try {
            m.removeOnActiveSessionsChangedListener(sessions)
            if (on) {
                m.addOnActiveSessionsChangedListener(sessions, me, main)
                follow(m.getActiveSessions(me))
            } else follow(emptyList())
        } catch (_: SecurityException) {
        }
    }

    /** The one that plays, else the first one that could. */
    private fun follow(there: List<MediaController>) {
        // (the computer's own music is among them, shown here by Songs: it does not go back there)
        val all = there.filter { it.packageName != packageName }
        val c = all.firstOrNull { it.playbackState?.state == PlaybackState.STATE_PLAYING } ?: all.firstOrNull { it.metadata != null }
        if (c?.sessionToken != following?.sessionToken) {
            following?.unregisterCallback(changes)
            following = c
            c?.registerCallback(changes, main)
        }
        later()
    }

    /** (A song's change comes as four or five changes in a row.) */
    private fun later() {
        main.removeCallbacks(tellMusic)
        main.postDelayed(tellMusic, 250)
    }

    private val tellMusic = Runnable {
        if (!Bridge.on.value) return@Runnable
        val m = playing()
        if (m.toString() != saidPlaying) {
            saidPlaying = m.toString()
            Bridge.tellAll(m)
        }
    }

    private fun playing(): JSONObject {
        val c = following.takeIf { Prefs.media.value }
        val d = c?.metadata
        val title = (d?.getString(MediaMetadata.METADATA_KEY_TITLE) ?: d?.getString(MediaMetadata.METADATA_KEY_DISPLAY_TITLE)).orEmpty()
        val artist = (d?.getString(MediaMetadata.METADATA_KEY_ARTIST) ?: d?.getString(MediaMetadata.METADATA_KEY_DISPLAY_SUBTITLE)).orEmpty()
        return JSONObject().put("type", "media").put("title", Bridge.cut(title, 400)).put("artist", Bridge.cut(artist, 400))
            .put("playing", title.isNotEmpty() && c?.playbackState?.state == PlaybackState.STATE_PLAYING)
            .put("cover", if (title.isEmpty()) "" else cover(d))
    }

    /** The song's picture, small, for the notch. */
    private fun cover(d: MediaMetadata?): String = try {
        val b = d?.getBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART) ?: d?.getBitmap(MediaMetadata.METADATA_KEY_ART) ?: d?.getBitmap(MediaMetadata.METADATA_KEY_DISPLAY_ICON)
        if (b == null) "" else {
            val k = 160f / maxOf(b.width, b.height, 160)
            val o = ByteArrayOutputStream()
            Bitmap.createScaledBitmap(b, maxOf(1, (b.width * k).toInt()), maxOf(1, (b.height * k).toInt()), true).compress(Bitmap.CompressFormat.JPEG, 82, o)
            Base64.encodeToString(o.toByteArray(), Base64.NO_WRAP).takeIf { it.length <= 48 * 1024 }.orEmpty()
        }
    } catch (_: Exception) {
        ""
    }

    fun player(name: String) {
        val t = following?.transportControls ?: return
        when (name) {
            "play_pause" -> if (following?.playbackState?.state == PlaybackState.STATE_PLAYING) t.pause() else t.play()
            "next" -> t.skipToNext()
            "previous" -> t.skipToPrevious()
        }
    }

    /** A computer came in reach: it learns what plays, if anything does. */
    fun greet(peer: String) {
        val m = playing()
        if (m.optString("title").isNotEmpty()) Bridge.tell(peer, m)
    }

    /** After a change in the app's settings. */
    fun again() = main.post(tellMusic)

    companion object {
        private const val ICON = 96
        var live: NotifyListener? = null

        fun allowed(c: Context): Boolean {
            val list = Settings.Secure.getString(c.contentResolver, "enabled_notification_listeners") ?: return false
            val me = ComponentName(c, NotifyListener::class.java)
            return list.split(':').any { ComponentName.unflattenFromString(it) == me }
        }

        fun label(c: Context, pkg: String): String = try {
            c.packageManager.getApplicationLabel(c.packageManager.getApplicationInfo(pkg, 0)).toString()
        } catch (e: PackageManager.NameNotFoundException) {
            pkg
        }
    }
}
