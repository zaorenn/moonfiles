package com.foolmoon.bridge

import android.content.Intent
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

enum class Tab(val icon: String, val word: Int) {
    HOME("moon", R.string.tab_home), REMOTE("hand", R.string.tab_remote), FILES("folder", R.string.tab_files), SETTINGS("tune", R.string.tab_settings)
}

class MainActivity : ComponentActivity() {
    private val asked = mutableStateOf<Tab?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        Prefs.open(this)
        Files.open(this)
        setContent {
            MoonTheme {
                val s = skin
                LaunchedEffect(s.light) {
                    val clear = android.graphics.Color.TRANSPARENT
                    val bar = if (s.light) SystemBarStyle.light(clear, s.ground.toArgb()) else SystemBarStyle.dark(clear)
                    enableEdgeToEdge(bar, bar)
                    if (android.os.Build.VERSION.SDK_INT >= 29) window.isNavigationBarContrastEnforced = false
                }
                Shell(asked.value) { asked.value = null }
            }
        }
        take(intent)
    }

    override fun onStart() {
        super.onStart()
        Bridge.front = true
        App.seen.intValue++
        if (Prefs.wanted.value && !Bridge.on.value) Bridge.start(this) else BridgeService.live?.hello()
        Bridge.refresh()
    }

    override fun onStop() {
        Bridge.front = false
        Bridge.remoteClose()
        super.onStop()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        take(intent)
    }

    /** A page of the app asked for by a shortcut or a notification, or the PC's QR code read by the phone's own camera. */
    private fun take(i: Intent?) {
        when (i?.getStringExtra("tab")) {
            "remote" -> asked.value = Tab.REMOTE
            "files" -> asked.value = Tab.FILES
            "sound" -> {
                App.sound.value = true
                asked.value = Tab.REMOTE
            }
            "talk" -> App.talk.value = true
        }
        val link = i?.data?.toString() ?: return
        setIntent(Intent())
        // any page and any app can send such a link: nothing is done before the user says so (Notch)
        if (Core.loaded && Core.pairLink(link) != null) {
            Prefs.wanted.value = true
            Bridge.invited.value = link
        }
    }

    /** A talk is held with the phone in the pocket of the hand: its volume keys turn the slides. */
    override fun onKeyDown(code: Int, e: KeyEvent): Boolean {
        if (App.slides && (code == KeyEvent.KEYCODE_VOLUME_UP || code == KeyEvent.KEYCODE_VOLUME_DOWN)) {
            if (e.repeatCount == 0) Bridge.command(if (code == KeyEvent.KEYCODE_VOLUME_UP) "slide_next" else "slide_previous")
            return true
        }
        return super.onKeyDown(code, e)
    }

    override fun onKeyUp(code: Int, e: KeyEvent): Boolean =
        if (App.slides && (code == KeyEvent.KEYCODE_VOLUME_UP || code == KeyEvent.KEYCODE_VOLUME_DOWN)) true else super.onKeyUp(code, e)
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Shell(asked: Tab?, taken: () -> Unit) {
    val s = skin
    var tab by rememberSaveable { mutableStateOf(Tab.HOME) }
    var sub by rememberSaveable { mutableStateOf("") }
    LaunchedEffect(asked) {
        if (asked != null) {
            sub = ""
            tab = asked
            taken()
        }
    }
    val talk by App.talk
    LaunchedEffect(talk) {
        if (talk) {
            App.talk.value = false
            sub = "talk"
        }
    }
    BackHandler(tab != Tab.HOME && sub.isEmpty()) { tab = Tab.HOME }
    Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(s.plate, s.ground, s.ground)))) {
        Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding().imePadding(), horizontalAlignment = Alignment.CenterHorizontally) {
            AnimatedContent(
                tab, Modifier.weight(1f).widthIn(max = 640.dp),
                transitionSpec = {
                    val way = if (targetState.ordinal > initialState.ordinal) 1 else -1
                    (slideInHorizontally(spring(0.9f, 420f)) { it / 7 * way } + fadeIn(tween(190, 50))) togetherWith (slideOutHorizontally(tween(150)) { -it / 9 * way } + fadeOut(tween(110)))
                },
                label = "tabs",
            ) {
                when (it) {
                    Tab.HOME -> Home({ t -> tab = t }, { sub = "talk" }) { sub = "add" }
                    Tab.REMOTE -> Remote { sub = "add" }
                    Tab.FILES -> FilesTab { sub = "add" }
                    Tab.SETTINGS -> SettingsTab({ sub = "add" }) { sub = "apps" }
                }
            }
            AnimatedVisibility(!WindowInsets.isImeVisible, enter = expandVertically() + fadeIn(), exit = shrinkVertically() + fadeOut()) { Tabs(tab) { tab = it } }
        }
        AnimatedContent(
            sub, transitionSpec = {
                if (targetState.isNotEmpty()) (slideInHorizontally(spring(0.95f, 460f)) { it } + fadeIn()) togetherWith fadeOut(tween(200))
                else fadeIn(tween(1)) togetherWith (slideOutHorizontally(tween(220)) { it } + fadeOut(tween(220)))
            }, label = "sub",
        ) {
            when (it) {
                "add" -> AddComputer { sub = "" }
                "apps" -> Apps { sub = "" }
                "talk" -> TalkPage { sub = "" }
                else -> Box(Modifier)
            }
        }
        Notch()
    }
}

/** The dock: a plate that floats at the lower edge; the light under the open tab slides along. */
@Composable
private fun Tabs(at: Tab, onPick: (Tab) -> Unit) {
    val s = skin
    val shape = RoundedCornerShape(26.dp)
    BoxWithConstraints(Modifier.padding(horizontal = 18.dp, vertical = 8.dp).widthIn(max = 460.dp).fillMaxWidth().height(66.dp).clip(shape).background(Brush.verticalGradient(listOf(s.top, s.plate))).border(1.dp, Brush.verticalGradient(listOf(s.shine, s.line)), shape).padding(6.dp)) {
        val w = maxWidth / Tab.entries.size
        val x by animateDpAsState(w * at.ordinal, spring(0.72f, 420f), label = "tab")
        Box(Modifier.offset(x = x).width(w).fillMaxHeight().clip(RoundedCornerShape(20.dp)).background(s.sunk).border(1.dp, s.line, RoundedCornerShape(20.dp)))
        Row(Modifier.fillMaxSize()) {
            for (t in Tab.entries) {
                val on = t == at
                Column(Modifier.weight(1f).fillMaxHeight().press(name = str(t.word), deep = 0.92f) { onPick(t) }, Arrangement.spacedBy(3.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
                    Ico(t.icon, 22.dp, if (on) s.ink else s.ink3, if (on) s.accInk else s.ink3)
                    T(str(t.word), size = 11.sp, color = if (on) s.ink else s.ink3, weight = FontWeight.SemiBold, lines = 1)
                }
            }
        }
    }
}

/** A tab's page: one column that scrolls. */
@Composable
fun Page(content: @Composable ColumnScope.() -> Unit) = Column(
    Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(18.dp, 14.dp, 18.dp, 24.dp),
    verticalArrangement = Arrangement.spacedBy(20.dp), content = content,
)

/** A page over the tabs, with the way back at its head. */
@Composable
fun Sub(title: String, back: () -> Unit, content: @Composable () -> Unit) {
    BackHandler(onBack = back)
    val s = skin
    Column(Modifier.fillMaxSize().background(s.ground).statusBarsPadding().navigationBarsPadding().imePadding(), horizontalAlignment = Alignment.CenterHorizontally) {
        Row(Modifier.widthIn(max = 640.dp).fillMaxWidth().padding(horizontal = 10.dp, vertical = 10.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            Box(Modifier.press(name = str(R.string.back), onClick = back).size(44.dp), contentAlignment = Alignment.Center) { Ico("back", 23.dp) }
            T(title, size = 20.sp, weight = FontWeight.SemiBold, lines = 1)
        }
        Box(Modifier.widthIn(max = 640.dp).weight(1f)) { content() }
    }
}
