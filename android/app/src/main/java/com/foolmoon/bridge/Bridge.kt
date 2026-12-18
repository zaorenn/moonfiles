package com.foolmoon.bridge

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.OpenableColumns
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

/** A device the core sees. */
data class Device(val id: String, val name: String, val os: String, val trusted: Boolean) {
    val isComputer get() = os == "windows" || os == "macos" || os == "linux"
}

/** What the screens show; the service keeps it current. */
object Bridge {
    val on = mutableStateOf(false)
    val devices = mutableStateListOf<Device>()
    /** A pairing waiting for the user: (peer, six digits). */
    val code = mutableStateOf<Pair<String, String>?>(null)
    /** A short line for the user ("Eşleşti", "Gönderildi"). */
    val note = mutableStateOf<String?>(null)
    val problem = mutableStateOf<String?>(null)

    fun computers() = devices.filter { it.isComputer && it.trusted }

    fun request(vararg kv: Pair<String, Any?>): JSONObject {
        if (!on.value) return JSONObject().put("ok", false).put("error", "off")
        val o = JSONObject()
        for ((k, v) in kv) o.put(k, v)
        return JSONObject(Core.call(o.toString()))
    }

    /** Says one word to every paired computer in reach; false when there was none. */
    fun tell(msg: JSONObject): Boolean {
        val pcs = computers()
        for (pc in pcs) request("do" to "bridge", "peer" to pc.id, "msg" to msg)
        return pcs.isNotEmpty()
    }

    fun clip(text: String) = tell(JSONObject().put("type", "clip").put("text", text))
    fun command(name: String) = tell(JSONObject().put("type", "command").put("name", name))
    fun download(url: String) = tell(JSONObject().put("type", "download").put("url", url))
    /** A quick note into MoonNotes on the computer. */
    fun memo(text: String) = tell(JSONObject().put("type", "note").put("text", cut(text, 64 * 1024)))

    fun pair(peer: String, address: String? = null) {
        request("do" to "pair", "peer" to peer, "address" to address)
    }

    fun confirm(yes: Boolean) {
        val (peer, _) = code.value ?: return
        code.value = null
        request("do" to "confirm", "peer" to peer, "yes" to yes)
    }

    /** Copies what was shared (content URIs) into the cache and sends it to the first paired computer in reach. */
    fun sendFiles(context: Context, uris: List<Uri>): Boolean {
        val pc = computers().firstOrNull() ?: return false
        val dir = File(context.cacheDir, "send").apply { deleteRecursively(); mkdirs() }
        val paths = JSONArray()
        for (uri in uris) {
            val name = nameOf(context, uri)
            val out = File(dir, name)
            context.contentResolver.openInputStream(uri)?.use { i -> out.outputStream().use { i.copyTo(it) } } ?: continue
            paths.put(out.absolutePath)
        }
        if (paths.length() == 0) return false
        return request("do" to "send", "peer" to pc.id, "paths" to paths).optBoolean("ok")
    }

    private fun nameOf(context: Context, uri: Uri): String {
        context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
            if (c.moveToFirst()) c.getString(0)?.let { return safeName(it) }
        }
        return safeName(uri.lastPathSegment ?: "dosya")
    }

    /** A name that stays a name (no folders, nothing hidden). */
    fun safeName(n: String): String {
        val s = n.substringAfterLast('/').substringAfterLast('\\').trim().trimStart('.')
        return s.ifEmpty { "dosya" }.take(120)
    }

    fun startService(context: Context) {
        context.startForegroundService(Intent(context, BridgeService::class.java))
    }

    fun stopService(context: Context) {
        context.stopService(Intent(context, BridgeService::class.java))
    }

    /** The first [max] bytes of [s] in UTF-8, cut at a whole character (the PC refuses longer words). */
    fun cut(s: String, max: Int): String {
        if (s.toByteArray().size <= max) return s
        var n = 0
        val b = StringBuilder()
        for (ch in s.codePoints().toArray()) {
            val c = String(Character.toChars(ch))
            n += c.toByteArray().size
            if (n > max) break
            b.append(c)
        }
        return b.toString()
    }
}
