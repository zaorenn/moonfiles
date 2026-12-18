package com.foolmoon.bridge

import android.app.Notification
import android.content.pm.PackageManager
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import org.json.JSONObject

/**
 * The phone's notifications to the paired computer's notch, only after the user turned this on in Android's settings. Not the
 * ongoing ones (music, navigation, downloads), not group summaries, not this app's own; a notification the app marked secret
 * goes without its text.
 */
class NotifyListener : NotificationListenerService() {
    override fun onNotificationPosted(sbn: StatusBarNotification) {
        if (!Bridge.on.value || !passes(sbn)) return
        val n = sbn.notification
        val x = n.extras
        val title = x.getCharSequence(Notification.EXTRA_TITLE)?.toString().orEmpty()
        val secret = n.visibility == Notification.VISIBILITY_SECRET
        val body = if (secret) "" else (x.getCharSequence(Notification.EXTRA_BIG_TEXT) ?: x.getCharSequence(Notification.EXTRA_TEXT))?.toString().orEmpty()
        if (title.isBlank() && body.isBlank()) return
        Bridge.tell(
            JSONObject()
                .put("type", "notify")
                .put("app", Bridge.cut(label(sbn.packageName), 100))
                .put("title", Bridge.cut(title, 400))
                .put("body", Bridge.cut(body, 4000)),
        )
    }

    private fun passes(sbn: StatusBarNotification): Boolean {
        val n = sbn.notification
        return sbn.packageName != packageName && !sbn.isOngoing && n.flags and Notification.FLAG_GROUP_SUMMARY == 0 &&
            n.category !in setOf(Notification.CATEGORY_PROGRESS, Notification.CATEGORY_TRANSPORT, Notification.CATEGORY_SERVICE, Notification.CATEGORY_SYSTEM)
    }

    private fun label(pkg: String): String = try {
        packageManager.getApplicationLabel(packageManager.getApplicationInfo(pkg, 0)).toString()
    } catch (e: PackageManager.NameNotFoundException) {
        pkg
    }
}
