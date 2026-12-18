package com.foolmoon.bridge

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.net.wifi.WifiManager
import android.os.BatteryManager
import android.os.Build
import android.os.Environment
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.provider.Settings
import org.json.JSONObject
import java.io.File

/**
 * Keeps the bridge open while the user wants it: the core, the multicast lock mDNS needs, the battery watch. One thread waits for
 * the core's events (blocking, no polling); nothing runs when nothing happens.
 */
class BridgeService : Service() {
    private var lock: WifiManager.MulticastLock? = null
    @Volatile private var running = false
    private val main = Handler(Looper.getMainLooper())
    private var lastBattery: Pair<Int, Boolean>? = null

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
                tellBattery()
            }
        }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        startForeground(1, notification(), if (Build.VERSION.SDK_INT >= 29) ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE else 0)
        if (!Core.loaded) {
            Bridge.problem.value = getString(R.string.no_core)
            stopSelf()
            return
        }
        lock = (applicationContext.getSystemService(WIFI_SERVICE) as WifiManager).createMulticastLock("moonbridge").apply {
            setReferenceCounted(false)
            acquire()
        }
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
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int) = START_STICKY

    override fun onDestroy() {
        running = false
        try {
            unregisterReceiver(battery)
        } catch (_: IllegalArgumentException) {
        }
        if (Bridge.on.value) Core.stop()
        Bridge.on.value = false
        Bridge.devices.clear()
        lock?.release()
        super.onDestroy()
    }

    private fun events() {
        while (running) {
            val e = Core.next(1000) ?: continue
            val v = JSONObject(e)
            main.post { on(v) }
        }
    }

    private fun on(v: JSONObject) {
        when (v.optString("ev")) {
            "peers" -> {
                val list = v.getJSONArray("peers")
                val had = Bridge.computers().map { it.id }.toSet()
                Bridge.devices.clear()
                for (i in 0 until list.length()) {
                    val p = list.getJSONObject(i)
                    Bridge.devices += Device(p.getString("id"), p.getString("name"), p.getString("os"), p.getBoolean("trusted"))
                }
                // a paired computer came in reach: it learns the battery at once
                if (Bridge.computers().any { it.id !in had }) tellBattery()
            }
            "code" -> Bridge.code.value = v.getString("peer") to v.getString("code")
            "paired" -> {
                Bridge.code.value = null
                Bridge.note.value = getString(if (v.optBoolean("ok")) R.string.paired_ok else R.string.paired_no)
                Bridge.request("do" to "refresh")
            }
            // a stranger's files are not taken (a paired computer's are, into the inbox)
            "offer" -> if (!v.optBoolean("trusted")) Bridge.request("do" to "reject", "offer" to v.getLong("offer"))
            "finished" -> if (v.optBoolean("ok") && v.optJSONArray("paths")?.length() ?: 0 > 0) Bridge.note.value = getString(R.string.arrived)
            "bridge" -> {
                val msg = v.getJSONObject("msg")
                if (msg.optString("type") == "clip") {
                    val cm = getSystemService(CLIPBOARD_SERVICE) as ClipboardManager
                    cm.setPrimaryClip(ClipData.newPlainText("FoolMoon", msg.optString("text")))
                    Bridge.note.value = getString(R.string.clip_from_pc)
                }
            }
        }
    }

    private fun tellBattery() {
        val (p, c) = lastBattery ?: return
        Bridge.tell(JSONObject().put("type", "battery").put("percent", p).put("charging", c))
    }

    private fun deviceName(): String =
        Settings.Global.getString(contentResolver, Settings.Global.DEVICE_NAME)?.takeIf { it.isNotBlank() } ?: Build.MODEL

    private fun notification(): Notification {
        val nm = getSystemService(NOTIFICATION_SERVICE) as NotificationManager
        nm.createNotificationChannel(NotificationChannel("bridge", getString(R.string.bridge), NotificationManager.IMPORTANCE_MIN))
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        return Notification.Builder(this, "bridge")
            .setSmallIcon(R.drawable.ic_moon)
            .setContentTitle(getString(R.string.running))
            .setContentText(getString(R.string.running_text))
            .setContentIntent(open)
            .setOngoing(true)
            .build()
    }

    companion object {
        /** The battery is told when the charger changes, and every 5% (the PC's low marks are 20 and 10). */
        fun worthTelling(last: Pair<Int, Boolean>?, percent: Int, charging: Boolean): Boolean =
            last == null || last.second != charging || percent / 5 != last.first / 5
    }
}
