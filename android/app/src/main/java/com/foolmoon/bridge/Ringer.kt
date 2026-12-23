package com.foolmoon.bridge

import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.media.AudioAttributes
import android.media.AudioManager
import android.media.MediaPlayer
import android.media.RingtoneManager
import android.os.Handler
import android.os.Looper
import android.os.VibrationEffect
import android.os.Vibrator
import androidx.compose.runtime.mutableStateOf

/** "Where is my phone?": rings as an alarm does, also when the phone is silent, until it is found or a minute went by. */
object Ringer {
    private const val ID = 5
    private var player: MediaPlayer? = null
    private var volume = -1
    private val main = Handler(Looper.getMainLooper())
    /** Who is looking for the phone, while it rings. */
    val by = mutableStateOf<String?>(null)

    fun start(c: Context, from: String) {
        if (by.value != null) return
        by.value = from.ifEmpty { "FoolMoon" }
        val audio = c.getSystemService(AudioManager::class.java)
        val how = AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_ALARM).setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION).build()
        try {
            volume = audio.getStreamVolume(AudioManager.STREAM_ALARM)
            audio.setStreamVolume(AudioManager.STREAM_ALARM, audio.getStreamMaxVolume(AudioManager.STREAM_ALARM), 0)
        } catch (_: SecurityException) {
        }
        for (kind in listOf(RingtoneManager.TYPE_ALARM, RingtoneManager.TYPE_RINGTONE)) try {
            player = MediaPlayer().apply {
                setAudioAttributes(how)
                setDataSource(c, RingtoneManager.getActualDefaultRingtoneUri(c, kind) ?: RingtoneManager.getDefaultUri(kind))
                isLooping = true
                prepare()
                start()
            }
            break
        } catch (_: Exception) {
            player = null
        }
        c.getSystemService(Vibrator::class.java)?.vibrate(VibrationEffect.createWaveform(longArrayOf(0, 500, 300, 500, 900), 0), how)
        val stop = PendingIntent.getBroadcast(c, 5, Intent(c, FoundReceiver::class.java), PendingIntent.FLAG_IMMUTABLE)
        val open = PendingIntent.getActivity(c, 6, Intent(c, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        // (the app in front shows it itself, in its notch)
        if (!Bridge.front) try {
            c.getSystemService(NotificationManager::class.java).notify(
                ID,
                Notification.Builder(c, "ring").setSmallIcon(R.drawable.ic_stat).setColor(BridgeService.RED).setCategory(Notification.CATEGORY_ALARM)
                    .setContentTitle(c.getString(R.string.ringing)).setContentText(c.getString(R.string.ringing_text, by.value))
                    .setContentIntent(open).setDeleteIntent(stop).setOngoing(true)
                    .addAction(Notification.Action.Builder(null, c.getString(R.string.found), stop).build()).build(),
            )
        } catch (_: SecurityException) {
        }
        main.postDelayed({ stop(c) }, 60_000)
    }

    fun stop(c: Context) {
        if (by.value == null) return
        by.value = null
        main.removeCallbacksAndMessages(null)
        player?.release()
        player = null
        c.getSystemService(Vibrator::class.java)?.cancel()
        if (volume >= 0) try {
            c.getSystemService(AudioManager::class.java).setStreamVolume(AudioManager.STREAM_ALARM, volume, 0)
        } catch (_: SecurityException) {
        }
        volume = -1
        c.getSystemService(NotificationManager::class.java).cancel(ID)
    }
}

/** "I found it", from the notification. */
class FoundReceiver : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) = Ringer.stop(c)
}
