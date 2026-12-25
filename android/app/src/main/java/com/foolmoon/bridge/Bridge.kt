package com.foolmoon.bridge

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.OpenableColumns
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.concurrent.atomic.AtomicInteger

/** A device the core knows: paired or not, in reach or not. */
data class Device(val id: String, val name: String, val os: String, val trusted: Boolean, val here: Boolean) {
    val isComputer get() = os == "windows" || os == "macos" || os == "linux"
}

/** Files on their way, in or out. */
data class Transfer(val id: Long, val name: String, val out: Boolean, val done: Long, val total: Long) {
    val part get() = if (total > 0) (done.toFloat() / total).coerceIn(0f, 1f) else 0f
}

/** What the screens show; the service keeps it current. Touched on the main thread only, apart from [on]. */
object Bridge {
    val on = mutableStateOf(false)
    val devices = mutableStateListOf<Device>()
    val transfers = mutableStateListOf<Transfer>()
    /** A pairing waiting for the user: (peer, six digits). */
    val code = mutableStateOf<Pair<String, String>?>(null)
    /** The pairing began with a link from outside the app (another app, a web page): its digits are typed from the computer's screen, not just agreed to. */
    val typed = mutableStateOf(false)
    /** A link from outside that asks to pair, until the user says that it is their own wish. */
    val invited = mutableStateOf<String?>(null)
    /** A pairing on its way, before its digits came: the computer's name. */
    val pairing = mutableStateOf<String?>(null)
    /** A short line for the user ("Eşleşti", "Gönderildi"). */
    val note = mutableStateOf<String?>(null)
    val problem = mutableStateOf<String?>(null)
    /** Why the touchpad does not answer: "off" (the PC does not allow it) or "gone". */
    val remoteProblem = mutableStateOf<String?>(null)
    /** The computers' batteries (laptops): percent, charging. */
    val batteries = androidx.compose.runtime.mutableStateMapOf<String, Pair<Int, Boolean>>()
    /** An app's own screen is in front. */
    @Volatile var front = false

    private val batch = AtomicInteger()

    fun computers() = devices.filter { it.isComputer && it.trusted && it.here }

    /** The computer the remote and the files go to: the chosen one, else the first in reach. */
    fun target(): Device? = computers().let { l -> l.firstOrNull { it.id == Prefs.target.value } ?: l.firstOrNull() }

    fun request(vararg kv: Pair<String, Any?>): JSONObject {
        if (!on.value) return JSONObject().put("ok", false).put("error", "off")
        val o = JSONObject()
        for ((k, v) in kv) o.put(k, v)
        return JSONObject(Core.call(o.toString()))
    }

    /** Says one word to every paired computer in reach (battery, notifications, what is playing); false when there was none. */
    fun tellAll(msg: JSONObject): Boolean {
        val pcs = computers()
        for (pc in pcs) tell(pc.id, msg)
        return pcs.isNotEmpty()
    }

    fun tell(peer: String, msg: JSONObject): Boolean = request("do" to "bridge", "peer" to peer, "msg" to msg).optBoolean("ok")

    /** Says one word to the chosen computer. */
    fun say(type: String, vararg kv: Pair<String, Any?>): Boolean {
        val pc = target() ?: return false
        val o = JSONObject().put("type", type)
        for ((k, v) in kv) o.put(k, v)
        return tell(pc.id, o)
    }

    fun clip(text: String) = say("clip", "text" to cut(text, 64 * 1024))
    fun command(name: String) = say("command", "name" to name)
    fun download(url: String) = say("download", "url" to url)
    fun openThere(url: String) = say("open", "url" to url)
    /** A quick note into MoonNotes on the computer. */
    fun memo(text: String) = say("note", "text" to cut(text, 64 * 1024))

    /** A touch or a key for the chosen computer; the connection opens with the first one. */
    fun remote(vararg kv: Pair<String, Any?>): Boolean {
        // (each touch would open a new connection to a computer that has just said no)
        if (remoteProblem.value != null) return false
        val pc = target() ?: return false
        val o = JSONObject()
        for ((k, v) in kv) o.put(k, v)
        return request("do" to "remote", "peer" to pc.id, "event" to o).optBoolean("ok")
    }

    fun remoteClose() {
        for (pc in computers()) request("do" to "remote_close", "peer" to pc.id)
    }

    fun pair(peer: String, name: String, address: String? = null) {
        if (address == null) typed.value = false
        pairing.value = name.ifEmpty { "…" }
        val r = request("do" to "pair", "peer" to peer, "address" to address)
        if (!r.optBoolean("ok")) pairing.value = null
    }

    /** Pairs with the computer a scanned or opened link names; false when the link is not one. Waits (off the main thread) for a bridge that is just starting. */
    fun pairLink(link: String, main: android.os.Handler): Boolean {
        if (!Core.loaded) return false
        val p = Core.pairLink(link)?.let(::JSONObject) ?: return false
        invited.value = null
        pairing.value = p.optString("name").ifEmpty { "…" }
        Thread {
            var left = 80
            while (!on.value && left-- > 0) Thread.sleep(100)
            main.post { if (on.value) pair(p.getString("id"), p.optString("name"), p.getString("address")) else pairing.value = null }
        }.start()
        return true
    }

    /** [digits]: what was typed, where that is asked for. */
    fun confirm(yes: Boolean, digits: String = "") {
        val (peer, right) = code.value ?: return
        if (yes && typed.value && digits != right) return
        typed.value = false
        code.value = null
        if (!yes) pairing.value = null
        request("do" to "confirm", "peer" to peer, "yes" to yes)
    }

    fun forget(peer: String) {
        request("do" to "forget", "peer" to peer)
        refresh()
    }

    /** Reads the paired and the seen devices again. */
    fun refresh() {
        if (!on.value) return
        val seen = request("do" to "peers").optJSONArray("peers") ?: JSONArray()
        val known = request("do" to "trusted").optJSONArray("peers") ?: JSONArray()
        val list = LinkedHashMap<String, Device>()
        for ((l, here) in listOf(seen to true, known to false)) for (i in 0 until l.length()) {
            val p = l.getJSONObject(i)
            val id = p.getString("id")
            if (id !in list) list[id] = Device(id, p.getString("name"), p.getString("os"), p.optBoolean("trusted") || !here, here)
        }
        val next = list.values.sortedWith(compareBy({ !it.trusted }, { !it.here }, { it.name.lowercase() }))
        if (next != devices.toList()) {
            devices.clear()
            devices.addAll(next)
        }
    }

    /** The clipboard, to the computer. Android lets only the app in front read it: from a button, a tile or a widget, through a screen. */
    fun sendClip(context: Context): Int {
        val cm = context.getSystemService(ClipboardManager::class.java)
        val text = cm.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(context)?.toString().orEmpty()
        return when {
            text.isBlank() -> R.string.clip_empty
            clip(text) -> R.string.clip_sent
            else -> R.string.no_pc
        }
    }

    fun takeClip(context: Context, text: String) {
        context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("FoolMoon", text))
    }

    /** Copies what was shared (content addresses) into the cache and sends it to the chosen computer. Not on the main thread. */
    fun sendFiles(context: Context, uris: List<Uri>, photo: Long = 0): Boolean {
        val pc = target() ?: return false
        // (each sending has a folder of its own: a second one must not take the first one's files away)
        val dir = File(context.cacheDir, "send/${System.currentTimeMillis()}-${batch.incrementAndGet()}").apply { mkdirs() }
        val paths = JSONArray()
        var missed = 0
        for (uri in uris) {
            val out = free(dir, nameOf(context, uri))
            try {
                context.contentResolver.openInputStream(uri)?.use { i -> out.outputStream().use { i.copyTo(it, 256 * 1024) } } ?: throw java.io.IOException()
            } catch (e: Exception) {
                out.delete()
                missed++
                continue
            }
            paths.put(out.absolutePath)
        }
        if (paths.length() == 0) {
            dir.deleteRecursively()
            return false
        }
        val r = request("do" to "send", "peer" to pc.id, "paths" to paths)
        if (!r.optBoolean("ok")) {
            dir.deleteRecursively()
            return false
        }
        sending[r.optLong("transfer")] = Sent(dir, if (paths.length() == 1) File(paths.getString(0)).name else context.resources.getQuantityString(R.plurals.n_files, paths.length(), paths.length()), dir.walk().sumOf { if (it.isFile) it.length() else 0 }, pc.name, photo, missed)
        return true
    }

    /** [photo]: the number of the last new photo in it, when it went by itself. [missed]: files that could not be read and stayed here. */
    class Sent(val dir: File, val name: String, val bytes: Long, val to: String, val photo: Long, val missed: Int = 0)

    /** What is being sent, by the core's number for it. */
    val sending = java.util.concurrent.ConcurrentHashMap<Long, Sent>()

    private fun nameOf(context: Context, uri: Uri): String {
        try {
            context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
                if (c.moveToFirst()) c.getString(0)?.let { return safeName(it) }
            }
        } catch (_: Exception) {
        }
        return safeName(uri.lastPathSegment ?: "")
    }

    /** A name that stays a name (no folders, nothing hidden). */
    fun safeName(n: String): String {
        val s = n.substringAfterLast('/').substringAfterLast('\\').filter { it >= ' ' }.trim().trimStart('.')
        return s.ifEmpty { "file" }.take(120)
    }

    /** A name in [dir] that no file has yet: "a.jpg", "a (2).jpg"… */
    fun free(dir: File, name: String): File {
        var f = File(dir, name)
        var n = 2
        val dot = name.lastIndexOf('.').takeIf { it > 0 } ?: name.length
        while (f.exists()) f = File(dir, name.substring(0, dot) + " (${n++})" + name.substring(dot))
        return f
    }

    fun start(context: Context) {
        context.startForegroundService(Intent(context, BridgeService::class.java))
    }

    fun stop(context: Context) {
        context.stopService(Intent(context, BridgeService::class.java))
    }

    fun isAddress(s: String) = (s.startsWith("https://", true) || s.startsWith("http://", true)) && s.none { it.isWhitespace() } && s.length in 11..4096

    /** The first [max] bytes of [s] in UTF-8, cut at a whole character (the PC refuses longer words). */
    fun cut(s: String, max: Int): String {
        if (s.length * 3 <= max || s.toByteArray().size <= max) return s
        var n = 0
        val b = StringBuilder()
        var i = 0
        while (i < s.length) {
            val c = s.codePointAt(i)
            n += if (c < 0x80) 1 else if (c < 0x800) 2 else if (c < 0x10000) 3 else 4
            if (n > max) break
            b.appendCodePoint(c)
            i += Character.charCount(c)
        }
        return b.toString()
    }
}
