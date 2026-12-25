package com.foolmoon.bridge

import android.Manifest
import android.content.ContentUris
import android.content.Context
import android.content.pm.PackageManager
import android.database.ContentObserver
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.provider.MediaStore

/**
 * New photos and screenshots go to the computer by themselves, when the user wants that: on Wi-Fi, when it is here; those taken
 * elsewhere follow on the way home. Nothing older than the moment it was turned on. Android itself says when there is a new picture.
 */
class Photos(private val c: Context) {
    private val thread = HandlerThread("moonbridge-photos").apply { start() }
    private val own = Handler(thread.looper)
    private val watch = object : ContentObserver(own) {
        override fun onChange(selfChange: Boolean) = soon()
    }

    init {
        c.contentResolver.registerContentObserver(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, true, watch)
        live = this
        soon()
    }

    fun close() {
        live = null
        c.contentResolver.unregisterContentObserver(watch)
        own.removeCallbacksAndMessages(null)
        thread.quitSafely()
    }

    /** (The camera writes a picture in several steps, and a burst is many pictures.) */
    fun soon() {
        own.removeCallbacks(look)
        own.postDelayed(look, 2500)
    }

    private val look = Runnable {
        if (!Prefs.photos.value || !allowed(c) || Bridge.target() == null || !wifi() || Bridge.sending.values.any { it.photo > 0 }) return@Runnable
        val (uris, last) = fresh(Prefs.photoMark.value.toLongOrNull() ?: return@Runnable)
        // what could not go is tried again when the computer is here the next time
        if (uris.isNotEmpty()) Bridge.sendFiles(c, uris, last)
    }

    /**
     * The new pictures, thirty at a time, and the number of the last of them. A picture still being worked on (night mode, a long
     * burst) is not shown until it is ready, and may then stand before one that went already: so the last few hundred numbers are
     * looked through each time, and what was dealt with is remembered by its number.
     */
    private fun fresh(mark: Long): Pair<List<Uri>, Long> {
        val out = ArrayList<Uri>()
        var last = mark
        seen.clear()
        val floor = Prefs.photoFloor.value.toLongOrNull() ?: mark.also { Prefs.photoFloor.value = it.toString() }
        val from = maxOf(floor, mark - BACK)
        val done = Prefs.photoDone.value.split(',').mapNotNull { it.toLongOrNull() }.toHashSet()
        val path = if (Build.VERSION.SDK_INT >= 29) MediaStore.Images.Media.RELATIVE_PATH else @Suppress("DEPRECATION") MediaStore.Images.Media.DATA
        val own = if (Build.VERSION.SDK_INT >= 29) " AND ${MediaStore.Images.Media.IS_PENDING} = 0" else ""
        try {
            c.contentResolver.query(
                MediaStore.Images.Media.EXTERNAL_CONTENT_URI, arrayOf(MediaStore.Images.Media._ID, path),
                "${MediaStore.Images.Media._ID} > ?$own", arrayOf(from.toString()), "${MediaStore.Images.Media._ID} ASC",
            )?.use { q ->
                while (q.moveToNext() && out.size < 30) {
                    val id = q.getLong(0)
                    if (id in done) continue
                    seen += id
                    last = maxOf(last, id)
                    if (taken(q.getString(1).orEmpty())) out += ContentUris.withAppendedId(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, id)
                }
            }
        } catch (_: Exception) {
        }
        // (pictures of chats and saved ones are passed over)
        if (out.isEmpty() && seen.isNotEmpty()) went()
        return out to last
    }

    private fun wifi(): Boolean {
        val m = c.getSystemService(ConnectivityManager::class.java)
        val n = m.getNetworkCapabilities(m.activeNetwork) ?: return false
        return n.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) || n.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET)
    }

    companion object {
        var live: Photos? = null
        private const val BACK = 400L
        /** The numbers of those looked at last, dealt with once they went. */
        private val seen = java.util.Collections.synchronizedList(ArrayList<Long>())

        /** What was looked at last has gone, or was not to go. */
        fun went() {
            val now = synchronized(seen) { seen.toList().also { seen.clear() } }
            val top = maxOf(Prefs.photoMark.value.toLongOrNull() ?: 0L, now.maxOrNull() ?: 0L)
            val done = (Prefs.photoDone.value.split(',').mapNotNull { it.toLongOrNull() } + now).filter { it > top - BACK }.toSortedSet()
            Prefs.photoDone.value = done.joinToString(",")
            Prefs.photoMark.value = top.toString()
        }

        val permission = if (Build.VERSION.SDK_INT >= 33) Manifest.permission.READ_MEDIA_IMAGES else Manifest.permission.READ_EXTERNAL_STORAGE

        /** (Only the whole gallery: of a few chosen pictures no new one would ever be seen.) */
        fun allowed(c: Context) = c.checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED

        /** Taken with the camera, or of the screen. */
        fun taken(path: String): Boolean = path.contains("DCIM/", true) || path.contains("Screenshots", true)

        /** From now on: the newest picture there is marks the start. */
        fun begin(c: Context) {
            Prefs.photoMark.value = newest(c).toString()
            Prefs.photoFloor.value = Prefs.photoMark.value
            Prefs.photoDone.value = ""
        }

        private fun newest(c: Context): Long = try {
            c.contentResolver.query(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, arrayOf(MediaStore.Images.Media._ID), null, null, "${MediaStore.Images.Media._ID} DESC")?.use { if (it.moveToFirst()) it.getLong(0) else 0 } ?: 0
        } catch (_: Exception) {
            0
        }
    }
}
