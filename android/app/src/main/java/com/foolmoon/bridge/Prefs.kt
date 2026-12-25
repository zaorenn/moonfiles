package com.foolmoon.bridge

import android.content.Context
import android.content.SharedPreferences
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.mutableStateOf

/** The user's choices. Each is a Compose state too, so a screen that shows one follows it. */
object Prefs {
    private lateinit var store: SharedPreferences

    /** The bridge is wanted: it comes back after a restart of the phone. */
    lateinit var wanted: Flag
    lateinit var notify: Flag
    /** No notifications to the PC while the phone itself is in use. */
    lateinit var notifyQuiet: Flag
    lateinit var clipIn: Flag
    lateinit var media: Flag
    lateinit var natural: Flag
    lateinit var haptics: Flag
    /** The computer's music among the phone's own players. */
    lateinit var song: Flag
    /** New photos go to the computer by themselves; [photoMark]: the last one that went. */
    lateinit var photos: Flag
    lateinit var photoMark: Word
    /** The numbers of the last pictures that were dealt with, and the number nothing before is looked at. */
    lateinit var photoDone: Word
    lateinit var photoFloor: Word
    /** "pc" (as the computer looks), "system", "night", "black" or "day". */
    lateinit var look: Word
    /** The computer's look as it last came. */
    lateinit var pcLook: Word
    /** The computer the remote and the files go to, when there is more than one. */
    lateinit var target: Word
    /** Apps whose notifications stay on the phone: package names, one a line. */
    lateinit var muted: Word
    lateinit var speed: Number
    lateinit var talk: Number

    fun open(context: Context) {
        if (::store.isInitialized) return
        store = context.applicationContext.getSharedPreferences("bridge", Context.MODE_PRIVATE)
        wanted = Flag("wanted", true)
        notify = Flag("notify", true)
        notifyQuiet = Flag("notify_quiet", false)
        clipIn = Flag("clip_in", true)
        media = Flag("media", true)
        natural = Flag("natural", true)
        haptics = Flag("haptics", true)
        song = Flag("song", true)
        photos = Flag("photos", false)
        photoMark = Word("photo_mark", "")
        photoDone = Word("photo_done", "")
        photoFloor = Word("photo_floor", "")
        look = Word("look", "pc")
        pcLook = Word("pc_look", "")
        target = Word("target", "")
        muted = Word("muted", "")
        speed = Number("speed", 100)
        talk = Number("talk", 0)
    }

    fun mutedApps(): Set<String> = muted.value.lineSequence().filter { it.isNotEmpty() }.toSet()

    fun mute(pkg: String, on: Boolean) {
        muted.value = (if (on) mutedApps() + pkg else mutedApps() - pkg).sorted().joinToString("\n")
    }

    class Flag(private val key: String, first: Boolean) {
        private val state: MutableState<Boolean> = mutableStateOf(store.getBoolean(key, first))
        var value: Boolean
            get() = state.value
            set(v) {
                state.value = v
                store.edit().putBoolean(key, v).apply()
            }
    }

    class Word(private val key: String, first: String) {
        private val state: MutableState<String> = mutableStateOf(store.getString(key, first) ?: first)
        var value: String
            get() = state.value
            set(v) {
                state.value = v
                store.edit().putString(key, v).apply()
            }
    }

    class Number(private val key: String, first: Int) {
        private val state: MutableState<Int> = mutableStateOf(store.getInt(key, first))
        var value: Int
            get() = state.value
            set(v) {
                state.value = v
                store.edit().putInt(key, v).apply()
            }
    }
}
