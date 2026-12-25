package com.foolmoon.bridge

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.Uri
import android.net.wifi.WifiManager
import android.os.BatteryManager
import android.os.Build
import android.os.Environment
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.provider.Settings
import org.json.JSONObject
import java.io.File

/**
 * Keeps the bridge open while the user wants it: the core, the multicast lock mDNS needs, the battery and the network watch. One
 * thread waits for the core's events (blocking, no polling); nothing runs when nothing happens.
 */
class BridgeService : Service() {
    private var lock: WifiManager.MulticastLock? = null
    @Volatile private var running = false
    private val main = Handler(Looper.getMainLooper())
    private var lastBattery: Pair<Int, Boolean>? = null
    private var shownFor: String? = null

    private val battery = object : BroadcastReceiver() {
        override fun onReceive(c: Context, i: Intent) {
            val level = i.getIntExtra(BatteryManager.EXTRA_LEVEL, -1)
            val scale = i.getIntExtra(BatteryManager.EXTRA_SCALE, 100)
            if (level < 0 || scale <= 0) return
            val percent = level * 100 / scale
            val status = i.getIntExtra(BatteryManager.EXTRA_STATUS, -1)
            val charging = status == BatteryManager.BATTERY_STATUS_CHARGING || status == BatteryManager.BATTERY_STATUS_FULL
            if (worthTelling(lastBattery, percent, charging)) {
                lastBattery = percent to charging
                tellBattery(null)
            }
        }
    }

    /** The screen went on: listen for the computers' announcements again (it costs battery, so not while it is off). */
    private val screen = object : BroadcastReceiver() {
        override fun onReceive(c: Context, i: Intent) {
            if (i.action == Intent.ACTION_SCREEN_OFF) hear(false) else {
                hear(true)
                hello()
            }
        }
    }

    private val network = object : ConnectivityManager.NetworkCallback() {
        private var had: Network? = null
        override fun onCapabilitiesChanged(n: Network, c: NetworkCapabilities) {
            if (n == had) return
            had = n
            val kind = when {
                c.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) -> "wifi"
                c.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) -> "ethernet"
                else -> "other"
            }
            // (its addresses come a moment after the network itself)
            main.postDelayed({
                Bridge.request("do" to "link", "kind" to kind)
                hello()
            }, 700)
        }

        override fun onLost(n: Network) {
            if (n == had) had = null
        }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        Prefs.open(this)
        Files.open(this)
        live = this
        channels(this)
        startForeground(1, notification(), if (Build.VERSION.SDK_INT >= 29) ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE else 0)
        if (!Core.loaded) {
            Bridge.problem.value = getString(R.string.no_core)
            stopSelf()
            return
        }
        lock = (applicationContext.getSystemService(WIFI_SERVICE) as WifiManager).createMulticastLock("moonbridge").apply { setReferenceCounted(false) }
        hear((getSystemService(POWER_SERVICE) as PowerManager).isInteractive)
        // what a sending left behind when the phone went off in the middle of it
        File(cacheDir, "send").deleteRecursively()
        val inbox = File(getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS) ?: filesDir, "FoolMoon").apply { mkdirs() }
        val why = Core.start(File(filesDir, "ferry").absolutePath, deviceName(), inbox.absolutePath, "android")
        if (why.isNotEmpty()) {
            Bridge.problem.value = why
            stopSelf()
            return
        }
        Bridge.problem.value = null
        Bridge.on.value = true
        Bridge.request("do" to "visibility", "is" to "trusted")
        Bridge.request("do" to "link", "kind" to "wifi")
        running = true
        Thread(::events, "moonbridge-events").start()
        registerReceiver(battery, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
        registerReceiver(screen, IntentFilter(Intent.ACTION_SCREEN_ON).apply { addAction(Intent.ACTION_SCREEN_OFF) })
        getSystemService(ConnectivityManager::class.java).registerDefaultNetworkCallback(network)
        Bridge.refresh()
        hello()
        Shortcuts.changed(this)
        photos()
    }

    /** Watches for new photos while the user wants that. */
    fun photos() {
        val want = Prefs.photos.value && Photos.allowed(this)
        val live = Photos.live
        if (want && live == null) Photos(this) else if (!want) live?.close()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int) = START_STICKY

    override fun onDestroy() {
        live = null
        if (running) {
            running = false
            unregisterReceiver(battery)
            unregisterReceiver(screen)
            getSystemService(ConnectivityManager::class.java).unregisterNetworkCallback(network)
        }
        main.removeCallbacksAndMessages(null)
        Ringer.stop(this)
        Photos.live?.close()
        if (Bridge.on.value) Core.stop()
        Bridge.on.value = false
        Songs.left(this, emptySet())
        Bridge.batteries.clear()
        for (a in News.asks.toList()) News.over(this, a.key)
        Bridge.devices.clear()
        Bridge.transfers.clear()
        Bridge.code.value = null
        Bridge.pairing.value = null
        lock?.release()
        Shortcuts.changed(this)
        super.onDestroy()
    }

    private fun hear(on: Boolean) {
        val l = lock ?: return
        if (on && !l.isHeld) l.acquire() else if (!on && l.isHeld) l.release()
    }

    /** "I am here" to every paired computer, and a fresh look round. */
    fun hello() {
        Bridge.request("do" to "hello")
        Bridge.request("do" to "refresh")
    }

    private fun events() {
        while (running) {
            val e = Core.next(1000) ?: continue
            val v = try {
                JSONObject(e)
            } catch (_: org.json.JSONException) {
                continue
            }
            main.post { if (running) on(v) }
        }
    }

    private fun on(v: JSONObject) {
        when (v.optString("ev")) {
            "peers" -> peers()
            "code" -> {
                Bridge.code.value = v.getString("peer") to v.getString("code")
                if (!Bridge.front) askInShade()
            }
            "paired" -> {
                val ok = v.optBoolean("ok")
                Bridge.code.value = null
                Bridge.pairing.value = null
                Bridge.typed.value = false
                getSystemService(NotificationManager::class.java).cancel(ASK)
                Bridge.note.value = getString(if (ok) R.string.paired_ok else R.string.paired_no)
                Bridge.request("do" to "refresh")
                peers()
            }
            // a stranger's files are not taken (a paired computer's are, into the inbox)
            "offer" -> if (!v.optBoolean("trusted")) Bridge.request("do" to "reject", "offer" to v.getLong("offer"))
            "receiving" -> {
                val names = v.optJSONArray("names")
                val n = v.optInt("files")
                coming[v.getLong("transfer")] = v.optString("name")
                Bridge.transfers += Transfer(v.getLong("transfer"), if (n == 1 && names != null && names.length() > 0) names.getString(0) else resources.getQuantityString(R.plurals.n_files, n, n), false, 0, v.optLong("bytes"))
            }
            "progress" -> {
                val id = v.getLong("transfer")
                val i = Bridge.transfers.indexOfFirst { it.id == id }
                if (i >= 0) Bridge.transfers[i] = Bridge.transfers[i].copy(done = v.optLong("done"), total = v.optLong("total"))
                else Bridge.sending[id]?.let { Bridge.transfers += Transfer(id, it.name, true, v.optLong("done"), v.optLong("total")) }
            }
            "finished" -> finished(v)
            "bridge" -> word(v.optString("peer"), v.optString("name"), v.getJSONObject("msg"))
            "bridge_sent" -> if (!v.isNull("error")) {
                Talk.sent(this, v.optLong("id"), v.optString("error"))
                Bridge.refresh()
            }
            "remote_over" -> Bridge.remoteProblem.value = v.optString("error").let {
                when {
                    v.isNull("error") -> null
                    it.contains("is off") -> "off"
                    else -> "gone"
                }
            }
        }
    }

    private fun peers() {
        val had = Bridge.computers().map { it.id }.toSet()
        Bridge.refresh()
        val now = Bridge.computers()
        // a paired computer came in reach: it learns at once how this phone is
        for (pc in now) if (pc.id !in had) {
            tellBattery(pc.id)
            NotifyListener.live?.greet(pc.id)
            Photos.live?.soon()
        }
        val here = now.map { it.id }.toSet()
        if (here != had) {
            Bridge.batteries.keys.retainAll(here)
            Songs.left(this, here)
        }
        val name = Bridge.target()?.name
        if (name != shownFor) {
            shownFor = name
            getSystemService(NotificationManager::class.java).notify(1, notification())
            Shortcuts.changed(this)
        }
    }

    private val coming = HashMap<Long, String>()

    private fun finished(v: JSONObject) {
        val id = v.getLong("transfer")
        val was = Bridge.transfers.firstOrNull { it.id == id }
        Bridge.transfers.removeAll { it.id == id }
        val sent = Bridge.sending.remove(id)
        val from = coming.remove(id)
        val ok = v.optBoolean("ok")
        val now = System.currentTimeMillis()
        if (sent != null) {
            if (ok) Files.add(Item(sent.name, sent.bytes, now, sent.to, true, ""))
            if (ok && sent.photo > 0) {
                Photos.went()
                Photos.live?.soon()
            }
            Bridge.note.value = if (ok && sent.missed > 0) getString(R.string.sent_some, sent.missed) else getString(if (ok) R.string.sent else if (v.optBoolean("cancelled")) R.string.cancelled else R.string.not_sent)
            Thread { sent.dir.deleteRecursively() }.start()
            return
        }
        val paths = v.optJSONArray("paths") ?: return
        if (!ok || paths.length() == 0) {
            if (was != null && !v.optBoolean("cancelled")) Bridge.note.value = getString(R.string.not_arrived)
            return
        }
        Thread {
            val got = ArrayList<Item>()
            for (i in 0 until paths.length()) for (f in File(paths.getString(i)).walk().filter { it.isFile }) {
                val n = f.length()
                got += Item(f.name, n, now, from.orEmpty(), false, Files.publish(this, f).toString())
            }
            main.post {
                for (i in got) Files.add(i)
                Bridge.note.value = getString(R.string.arrived)
                if (!Bridge.front && got.isNotEmpty()) fileInShade(got, from.orEmpty())
            }
        }.start()
    }

    /** One word from a paired computer. */
    private fun word(peer: String, from: String, m: JSONObject) {
        when (m.optString("type")) {
            "clip" -> if (Prefs.clipIn.value) {
                Bridge.takeClip(this, m.optString("text"))
                Bridge.note.value = getString(R.string.clip_from_pc)
            }
            "reply" -> NotifyListener.live?.reply(m.optString("key"), m.optString("text"))
            "act" -> NotifyListener.live?.press(m.optString("key"), m.optInt("index"))
            "dismiss" -> NotifyListener.live?.dismiss(m.optString("key"))
            "player" -> NotifyListener.live?.player(m.optString("name"))
            "ring" -> if (m.optBoolean("on")) Ringer.start(this, from) else Ringer.stop(this)
            "open" -> open(m.optString("url"), from)
            "here" -> Bridge.refresh()
            "look" -> if (peer == Bridge.target()?.id || Prefs.pcLook.value.isEmpty()) Prefs.pcLook.value = m.toString()
            "media" -> Songs.take(this, peer, m)
            "battery" -> Bridge.batteries[peer] = m.optInt("percent") to m.optBoolean("charging")
            "tell" -> News.take(this, peer, from, m)
            "gone" -> News.over(this, m.optString("key"))
        }
    }

    /** A page from the computer: at once when the app is in front, else a notification to tap (Android lets no app open one from behind). */
    private fun open(url: String, from: String) {
        if (!Bridge.isAddress(url)) return
        val i = Intent(Intent.ACTION_VIEW, Uri.parse(url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        if (Bridge.front) try {
            startActivity(i)
            return
        } catch (_: Exception) {
        }
        show(
            PAGE,
            Notification.Builder(this, "come").setContentTitle(getString(R.string.page_from, from)).setContentText(url)
                .setContentIntent(PendingIntent.getActivity(this, PAGE, i, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)),
        )
    }

    private fun fileInShade(got: List<Item>, from: String) {
        val one = got.singleOrNull()
        val i = if (one != null) Intent(Intent.ACTION_VIEW).setDataAndType(Uri.parse(one.uri), Files.mime(one.name)).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
        else Intent(this, MainActivity::class.java).putExtra("tab", "files")
        show(
            FILE,
            Notification.Builder(this, "come").setContentTitle(one?.name ?: resources.getQuantityString(R.plurals.n_files, got.size, got.size))
                .setContentText(getString(R.string.file_from, from, size(got.sumOf { it.bytes })))
                .setContentIntent(PendingIntent.getActivity(this, FILE, i, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)),
        )
    }

    private fun askInShade() = show(
        ASK,
        Notification.Builder(this, "come").setContentTitle(getString(R.string.pair_asks)).setContentText(getString(R.string.pair_asks_text))
            .setContentIntent(PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)),
    )

    private fun show(id: Int, b: Notification.Builder) {
        try {
            getSystemService(NotificationManager::class.java).notify(id, b.setSmallIcon(R.drawable.ic_stat).setColor(RED).setAutoCancel(true).build())
        } catch (_: SecurityException) {
        }
    }

    /** To one computer, or to all of them. */
    private fun tellBattery(peer: String?) {
        val (p, c) = lastBattery ?: return
        val m = JSONObject().put("type", "battery").put("percent", p).put("charging", c)
        if (peer != null) Bridge.tell(peer, m) else Bridge.tellAll(m)
    }

    private fun deviceName(): String =
        Settings.Global.getString(contentResolver, Settings.Global.DEVICE_NAME)?.takeIf { it.isNotBlank() } ?: Build.MODEL

    private fun notification(): Notification {
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val clip = PendingIntent.getActivity(this, 1, Intent(this, ClipActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK), PendingIntent.FLAG_IMMUTABLE)
        val pc = shownFor
        return Notification.Builder(this, "bridge")
            .setSmallIcon(R.drawable.ic_stat)
            .setColor(RED)
            .setContentTitle(if (pc != null) getString(R.string.joined_with, pc) else getString(R.string.running))
            .setContentText(getString(if (pc != null) R.string.running_text else R.string.looking))
            .setContentIntent(open)
            .apply { if (pc != null) addAction(Notification.Action.Builder(null, getString(R.string.send_clip), clip).build()) }
            .setOngoing(true)
            .setShowWhen(false)
            .build()
    }

    companion object {
        const val RED = 0xFFDB3036.toInt()
        private const val PAGE = 2
        private const val FILE = 3
        private const val ASK = 4

        /** The running service, for the app's own screens. */
        var live: BridgeService? = null

        fun channels(c: Context) {
            val nm = c.getSystemService(NotificationManager::class.java)
            nm.createNotificationChannel(NotificationChannel("bridge", c.getString(R.string.ch_bridge), NotificationManager.IMPORTANCE_MIN).apply { setShowBadge(false) })
            nm.createNotificationChannel(NotificationChannel("come", c.getString(R.string.ch_come), NotificationManager.IMPORTANCE_HIGH))
            nm.createNotificationChannel(NotificationChannel("news", c.getString(R.string.ch_news), NotificationManager.IMPORTANCE_DEFAULT))
            nm.createNotificationChannel(NotificationChannel("song", c.getString(R.string.ch_song), NotificationManager.IMPORTANCE_LOW).apply { setShowBadge(false) })
            nm.createNotificationChannel(NotificationChannel("ring", c.getString(R.string.ch_ring), NotificationManager.IMPORTANCE_HIGH).apply { setSound(null, null) })
        }

        /** The battery is told when the charger changes, and every 5% (the PC's low marks are 20 and 10). */
        fun worthTelling(last: Pair<Int, Boolean>?, percent: Int, charging: Boolean): Boolean =
            last == null || last.second != charging || percent / 5 != last.first / 5
    }
}

/** After a restart of the phone, or an update of the app: the bridge is there again if it was. */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) {
        if (i.action != Intent.ACTION_BOOT_COMPLETED && i.action != Intent.ACTION_MY_PACKAGE_REPLACED) return
        Prefs.open(c)
        if (Prefs.wanted.value) try {
            Bridge.start(c)
        } catch (_: IllegalStateException) {
        }
    }
}
