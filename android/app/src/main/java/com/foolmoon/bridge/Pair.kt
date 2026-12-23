package com.foolmoon.bridge

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.ImageFormat
import android.graphics.Matrix
import android.graphics.SurfaceTexture
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CaptureRequest
import android.media.ImageReader
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.util.Size
import android.view.Surface
import android.view.TextureView
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView

/** Adds a computer: its code read by the camera, or its name picked from those in the same network. */
@Composable
fun AddComputer(back: () -> Unit) {
    val c = LocalContext.current
    val s = skin
    var allowed by remember { mutableStateOf(c.checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) }
    var asked by remember { mutableStateOf(false) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        allowed = it
        asked = true
    }
    val had = remember { Bridge.devices.filter { it.trusted }.map { it.id }.toSet() }
    val done = Bridge.devices.any { it.trusted && it.id !in had }
    LaunchedEffect(done) { if (done) back() }
    // seen by the computers in this network while this screen is open, and only then
    DisposableEffect(Bridge.on.value) {
        Bridge.request("do" to "visibility", "is" to "everyone")
        Bridge.request("do" to "refresh")
        onDispose { Bridge.request("do" to "visibility", "is" to "trusted") }
    }
    LaunchedEffect(Unit) { if (!Bridge.on.value) Bridge.start(c) }
    val main = remember { Handler(Looper.getMainLooper()) }
    var bad by remember { mutableStateOf(false) }
    Sub(str(R.string.add_pc), back) {
        Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(18.dp, 4.dp, 18.dp, 24.dp), Arrangement.spacedBy(18.dp), Alignment.CenterHorizontally) {
            Quiet(str(R.string.scan_text), align = TextAlign.Center)
            Box(Modifier.widthIn(max = 380.dp).fillMaxWidth().aspectRatio(1f).clip(RoundedCornerShape(30.dp)).background(Color(0xFF0C0909)).border(1.dp, s.shine, RoundedCornerShape(30.dp)), contentAlignment = Alignment.Center) {
                if (allowed) {
                    Eye(Modifier.fillMaxSize()) { text ->
                        main.post { if (Bridge.pairing.value == null && Bridge.code.value == null) bad = !Bridge.pairLink(text, main) }
                    }
                    Frame()
                    if (bad) T(str(R.string.scan_other), Modifier.align(Alignment.BottomCenter).padding(18.dp).clip(RoundedCornerShape(12.dp)).background(Color(0xCC0C0909)).padding(12.dp, 8.dp), color = Color.White, align = TextAlign.Center)
                } else Column(Modifier.padding(26.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(14.dp)) {
                    Ico("cam", 38.dp, Color(0xFFF5EEEE), Color(0xFFFF6B66))
                    T(str(if (asked) R.string.camera_no else R.string.camera_ask), color = Color(0xFFB4ACAC), align = TextAlign.Center)
                    Btn(str(R.string.camera_open), icon = "cam", strong = true) {
                        if (asked) open(c, android.content.Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS, android.net.Uri.parse("package:${c.packageName}"))) else ask.launch(Manifest.permission.CAMERA)
                    }
                }
            }
            val near = Bridge.devices.filter { it.isComputer && !it.trusted && it.here }
            Section(str(R.string.near)) {
                Plate(pad = 0.dp) {
                    Column(Modifier.padding(horizontal = 16.dp, vertical = 4.dp)) {
                        if (near.isEmpty()) Row3("search", str(R.string.near_none), str(R.string.near_none_text)) { Spin(s.ink3) }
                        near.forEachIndexed { i, d ->
                            if (i > 0) Hair()
                            Row3("screen", d.name, str(R.string.not_trusted)) { Btn(str(R.string.pair), strong = true) { Bridge.pair(d.id, d.name) } }
                        }
                    }
                }
            }
        }
    }
}

/** Four corners that breathe, and a line that looks for the code. */
@Composable
private fun Frame() {
    val t = rememberInfiniteTransition(label = "scan")
    val y by t.animateFloat(0f, 1f, infiniteRepeatable(tween(1900), RepeatMode.Reverse), label = "line")
    val b by t.animateFloat(0.98f, 1.02f, infiniteRepeatable(tween(1100), RepeatMode.Reverse), label = "breath")
    Canvas(Modifier.fillMaxSize().padding(46.dp).graphicsLayer { scaleX = b; scaleY = b }) {
        val l = 34.dp.toPx()
        val w = 3.5.dp.toPx()
        for (x in listOf(0f, size.width)) for (q in listOf(0f, size.height)) {
            val dx = if (x == 0f) l else -l
            val dy = if (q == 0f) l else -l
            drawLine(Color(0xFFFF6B66), Offset(x, q), Offset(x + dx, q), w, StrokeCap.Round)
            drawLine(Color(0xFFFF6B66), Offset(x, q), Offset(x, q + dy), w, StrokeCap.Round)
        }
        drawLine(Color(0xFFDB3036), Offset(14.dp.toPx(), size.height * y), Offset(size.width - 14.dp.toPx(), size.height * y), 2.dp.toPx(), StrokeCap.Round, alpha = 0.75f)
    }
}

/** The camera's picture, and every QR code read in it. Closed with the screen it is on. */
@Composable
private fun Eye(modifier: Modifier, onCode: (String) -> Unit) {
    val c = LocalContext.current
    val eye = remember { Camera(c.applicationContext, onCode) }
    DisposableEffect(Unit) { onDispose { eye.close() } }
    AndroidView({ TextureView(it).apply {
            eye.view = this
            surfaceTextureListener = eye
        } }, modifier)
}

/** The back camera through Android's own camera2: a picture on the screen and, a few times a second, its brightness to the core's reader. */
private class Camera(private val context: Context, private val onCode: (String) -> Unit) : TextureView.SurfaceTextureListener {
    private val thread = HandlerThread("moonbridge-eye").apply { start() }
    private val h = Handler(thread.looper)
    private var device: CameraDevice? = null
    private var session: CameraCaptureSession? = null
    private var reader: ImageReader? = null
    private var closed = false
    private var last = 0L
    private var lastText = ""
    private var lastTextAt = 0L

    override fun onSurfaceTextureAvailable(t: SurfaceTexture, w: Int, hh: Int) = open(t, w, hh)
    override fun onSurfaceTextureSizeChanged(t: SurfaceTexture, w: Int, hh: Int) {}
    override fun onSurfaceTextureUpdated(t: SurfaceTexture) {}
    override fun onSurfaceTextureDestroyed(t: SurfaceTexture): Boolean {
        close()
        return true
    }

    var view: TextureView? = null

    /** The picture fills the square and is cut, not stretched. (A phone held upright turns the camera's wide picture by a quarter.) */
    private fun fit(w: Int, h: Int, picture: Size) {
        val v = view ?: return
        val r = v.display?.rotation ?: Surface.ROTATION_0
        val upright = r == Surface.ROTATION_0 || r == Surface.ROTATION_180
        val aspect = if (upright) picture.height.toFloat() / picture.width else picture.width.toFloat() / picture.height
        val m = Matrix()
        val mine = w.toFloat() / h
        if (aspect < mine) m.setScale(1f, mine / aspect, w / 2f, h / 2f) else m.setScale(aspect / mine, 1f, w / 2f, h / 2f)
        if (!upright) m.postRotate(if (r == Surface.ROTATION_90) -90f else 90f, w / 2f, h / 2f)
        v.setTransform(m)
    }

    @SuppressLint("MissingPermission")
    private fun open(t: SurfaceTexture, w: Int, hh: Int) {
        val m = context.getSystemService(CameraManager::class.java)
        try {
            val id = m.cameraIdList.firstOrNull { m.getCameraCharacteristics(it).get(CameraCharacteristics.LENS_FACING) == CameraCharacteristics.LENS_FACING_BACK } ?: m.cameraIdList.firstOrNull() ?: return
            val map = m.getCameraCharacteristics(id).get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP) ?: return
            // big enough for a code on a screen across a desk, small enough to be read many times a second
            val size = map.getOutputSizes(ImageFormat.YUV_420_888).filter { it.width in 640..1920 && it.height >= 480 }.minByOrNull { kotlin.math.abs(it.width * it.height - 1280 * 720) } ?: Size(640, 480)
            t.setDefaultBufferSize(size.width, size.height)
            fit(w, hh, size)
            val out = Surface(t)
            val r = ImageReader.newInstance(size.width, size.height, ImageFormat.YUV_420_888, 2).also { reader = it }
            r.setOnImageAvailableListener({ look(it) }, h)
            m.openCamera(id, object : CameraDevice.StateCallback() {
                override fun onOpened(d: CameraDevice) {
                    if (closed) return d.close()
                    device = d
                    @Suppress("DEPRECATION")
                    d.createCaptureSession(listOf(out, r.surface), object : CameraCaptureSession.StateCallback() {
                        override fun onConfigured(s: CameraCaptureSession) {
                            if (closed) return
                            session = s
                            try {
                                val q = d.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW).apply {
                                    addTarget(out)
                                    addTarget(r.surface)
                                    set(CaptureRequest.CONTROL_AF_MODE, CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_PICTURE)
                                }
                                s.setRepeatingRequest(q.build(), null, h)
                            } catch (_: Exception) {
                            }
                        }

                        override fun onConfigureFailed(s: CameraCaptureSession) {}
                    }, h)
                }

                override fun onDisconnected(d: CameraDevice) = d.close()
                override fun onError(d: CameraDevice, error: Int) = d.close()
            }, h)
        } catch (_: Exception) {
        }
    }

    private fun look(r: ImageReader) {
        val img = try {
            r.acquireLatestImage()
        } catch (_: IllegalStateException) {
            null
        } ?: return
        try {
            val now = android.os.SystemClock.uptimeMillis()
            if (now - last < 120) return
            last = now
            val p = img.planes[0]
            val b = ByteArray(p.buffer.remaining()).also { p.buffer.get(it) }
            val text = Core.readQr(b, img.width, img.height, p.rowStride) ?: return
            // (the same code is in every picture while the phone is held on it)
            if (text == lastText && now - lastTextAt < 4000) return
            lastText = text
            lastTextAt = now
            onCode(text)
        } finally {
            img.close()
        }
    }

    fun close() {
        if (closed) return
        closed = true
        h.post {
            try {
                session?.close()
                device?.close()
                reader?.close()
            } catch (_: Exception) {
            }
            thread.quitSafely()
        }
    }
}
