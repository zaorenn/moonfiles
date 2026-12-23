package com.foolmoon.bridge

/** The Rust core (crates/rf-nearby-mobile): the same Ferry as MoonFiles, behind JSON strings. */
object Core {
    /** False in a build without libmoonbridge.so: the app says so instead of crashing. */
    val loaded: Boolean = try {
        System.loadLibrary("moonbridge")
        true
    } catch (e: UnsatisfiedLinkError) {
        false
    }

    /** "" when it runs, else why not. */
    @JvmStatic external fun start(stateDir: String, name: String, inbox: String, os: String): String

    /** One request as JSON (`{"do":"pair","peer":"…"}`); the answer as JSON. */
    @JvmStatic external fun call(json: String): String

    /** The next event as JSON, or null when none came within [timeoutMs]. */
    @JvmStatic external fun next(timeoutMs: Int): String?

    @JvmStatic external fun stop()

    /** `{"address","id","name"}` from the PC's QR link, or null. */
    @JvmStatic external fun pairLink(link: String): String?

    /** The text of a QR code in a picture's brightness (a byte a pixel, [stride] bytes a row), or null. */
    @JvmStatic external fun readQr(luma: ByteArray, width: Int, height: Int, stride: Int): String?
}
