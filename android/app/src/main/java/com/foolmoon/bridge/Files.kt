package com.foolmoon.bridge

import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.webkit.MimeTypeMap
import androidx.compose.runtime.mutableStateListOf
import androidx.core.content.FileProvider
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

/** One line of "what went between the two": a file that came or went. */
data class Item(val name: String, val bytes: Long, val at: Long, val with: String, val out: Boolean, val uri: String)

/** The last files that came and went, newest first, kept over restarts. */
object Files {
    private const val KEEP = 60
    val list = mutableStateListOf<Item>()
    private var file: File? = null

    fun open(context: Context) {
        if (file != null) return
        file = File(context.filesDir, "files.json")
        try {
            val a = JSONArray(file!!.readText())
            for (i in 0 until a.length()) a.getJSONObject(i).let {
                list += Item(it.getString("n"), it.getLong("b"), it.getLong("t"), it.getString("w"), it.getBoolean("o"), it.optString("u"))
            }
        } catch (_: Exception) {
        }
    }

    fun add(i: Item) {
        list.add(0, i)
        while (list.size > KEEP) list.removeAt(list.size - 1)
        save()
    }

    fun drop(i: Item) {
        list.remove(i)
        save()
    }

    private fun save() {
        val a = JSONArray()
        for (i in list) a.put(JSONObject().put("n", i.name).put("b", i.bytes).put("t", i.at).put("w", i.with).put("o", i.out).put("u", i.uri))
        val f = file ?: return
        val new = File(f.path + ".new")
        new.writeText(a.toString())
        new.renameTo(f)
    }

    fun mime(name: String): String =
        MimeTypeMap.getSingleton().getMimeTypeFromExtension(name.substringAfterLast('.', "").lowercase()) ?: "application/octet-stream"

    /**
     * Puts a file that came where the phone's own apps find it: Downloads/FoolMoon. Its address, to open and share it. On Android 9
     * and older it stays in the app's folder (the public one would need a permission for the whole storage).
     */
    fun publish(context: Context, f: File): Uri {
        if (Build.VERSION.SDK_INT >= 29) try {
            val cr = context.contentResolver
            val v = ContentValues().apply {
                put(MediaStore.Downloads.DISPLAY_NAME, f.name)
                put(MediaStore.Downloads.MIME_TYPE, mime(f.name))
                put(MediaStore.Downloads.RELATIVE_PATH, Environment.DIRECTORY_DOWNLOADS + "/FoolMoon")
                put(MediaStore.Downloads.IS_PENDING, 1)
            }
            val uri = cr.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, v)
            if (uri != null) {
                try {
                    cr.openOutputStream(uri)!!.use { o -> f.inputStream().use { it.copyTo(o, 256 * 1024) } }
                    cr.update(uri, ContentValues().apply { put(MediaStore.Downloads.IS_PENDING, 0) }, null, null)
                    f.delete()
                    return uri
                } catch (e: Exception) {
                    cr.delete(uri, null, null)
                }
            }
        } catch (_: Exception) {
        }
        return FileProvider.getUriForFile(context, context.packageName + ".files", f)
    }

    fun view(context: Context, i: Item): Boolean = go(context, Intent(Intent.ACTION_VIEW).setDataAndType(Uri.parse(i.uri), mime(i.name)))

    fun share(context: Context, i: Item): Boolean =
        go(context, Intent.createChooser(Intent(Intent.ACTION_SEND).setType(mime(i.name)).putExtra(Intent.EXTRA_STREAM, Uri.parse(i.uri)).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION), null))

    private fun go(context: Context, i: Intent): Boolean = try {
        context.startActivity(i.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK))
        true
    } catch (e: Exception) {
        false
    }

    /** Takes the file itself away too. */
    fun delete(context: Context, i: Item) {
        try {
            if (!i.out && i.uri.isNotEmpty()) context.contentResolver.delete(Uri.parse(i.uri), null, null)
        } catch (_: Exception) {
        }
        drop(i)
    }
}

/** "3,4 MB" */
fun size(b: Long): String = when {
    b < 1000 -> "$b B"
    b < 1_000_000 -> "${b / 1000} KB"
    b < 100_000_000 -> String.format("%.1f MB", b / 1e6)
    b < 1_000_000_000 -> "${b / 1_000_000} MB"
    else -> String.format("%.2f GB", b / 1e9)
}
