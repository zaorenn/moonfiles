//! The four calls for the Android app's `com.foolmoon.bridge.Core` (Kotlin `external fun`s): strings in, strings out, one core
//! per process.

use std::sync::Mutex;
use std::time::Duration;

use jni_sys::{JNIEnv, jbyteArray, jclass, jint, jsize, jstring};

use crate::Core;

pub(crate) static CORE: Mutex<Option<std::sync::Arc<Core>>> = Mutex::new(None);

/// Starts the one core of the process (the phone's settings); `""` when it runs (also when it ran already), else why not.
pub(crate) fn start_global(dir: String, name: String, inbox: String, os: String) -> String {
    let mut slot = CORE.lock().unwrap_or_else(|e| e.into_inner());
    if slot.is_some() {
        return String::new();
    }
    let config = rf_nearby::Config {
        name,
        os,
        state_dir: dir,
        inbox,
        // a paired computer's files are taken into the inbox; a stranger's are refused by the app
        auto_accept_trusted: true,
        port: 0,
        discovery: true,
        everyone_minutes: 10,
        local_only: false,
    };
    match Core::start(config) {
        Ok(c) => {
            *slot = Some(std::sync::Arc::new(c));
            String::new()
        }
        Err(e) => e,
    }
}

pub(crate) fn core() -> Option<std::sync::Arc<Core>> {
    CORE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

// Java's own form is UTF-16. Its "UTF" calls speak a dialect in which an emoji is two broken halves: a notification with one in
// it arrived as question marks, and a text with one going to Java ended the app.
unsafe fn text(env: *mut JNIEnv, s: jstring) -> String {
    if s.is_null() {
        return String::new();
    }
    unsafe {
        let f = &(**env).v1_1;
        let n = (f.GetStringLength)(env, s);
        let p = (f.GetStringChars)(env, s, std::ptr::null_mut());
        if p.is_null() || n < 0 {
            return String::new();
        }
        let out = String::from_utf16_lossy(std::slice::from_raw_parts(p, n as usize));
        (f.ReleaseStringChars)(env, s, p);
        out
    }
}

unsafe fn string(env: *mut JNIEnv, s: &str) -> jstring {
    let u: Vec<u16> = s.encode_utf16().collect();
    unsafe { ((**env).v1_1.NewString)(env, u.as_ptr(), u.len() as jsize) }
}

/// `start(stateDir, name, inbox, os)`: `""` when it runs, else why not. Starting again while it runs is `""`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_foolmoon_bridge_Core_start(env: *mut JNIEnv, _c: jclass, dir: jstring, name: jstring, inbox: jstring, os: jstring) -> jstring {
    unsafe {
        let why = start_global(text(env, dir), text(env, name), text(env, inbox), text(env, os));
        string(env, &why)
    }
}

/// `call(json)`: the answer as JSON.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_foolmoon_bridge_Core_call(env: *mut JNIEnv, _c: jclass, req: jstring) -> jstring {
    unsafe {
        let answer = match (core(), serde_json::from_str::<serde_json::Value>(&text(env, req))) {
            (None, _) => serde_json::json!({ "ok": false, "error": "not started" }),
            (_, Err(e)) => serde_json::json!({ "ok": false, "error": format!("not JSON: {e}") }),
            (Some(c), Ok(v)) => c.call(&v),
        };
        string(env, &answer.to_string())
    }
}

/// `next(timeoutMs)`: the next event as JSON, or null when none came (or it is not running).
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_foolmoon_bridge_Core_next(env: *mut JNIEnv, _c: jclass, timeout_ms: jint) -> jstring {
    let Some(c) = core() else {
        std::thread::sleep(Duration::from_millis(timeout_ms.clamp(0, 1000) as u64));
        return std::ptr::null_mut();
    };
    match c.next(Duration::from_millis(timeout_ms.max(0) as u64)) {
        Some(v) => unsafe { string(env, &v.to_string()) },
        None => std::ptr::null_mut(),
    }
}

/// `stop()`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_foolmoon_bridge_Core_stop(_env: *mut JNIEnv, _c: jclass) {
    if let Some(c) = CORE.lock().unwrap_or_else(|e| e.into_inner()).take() {
        c.stop();
    }
}

/// `pairLink(link)`: `{"address","id","name"}` from a QR link of a PC, or null when it is not one.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_foolmoon_bridge_Core_pairLink(env: *mut JNIEnv, _c: jclass, link: jstring) -> jstring {
    unsafe {
        match crate::pair_link(&text(env, link)) {
            Some((a, id, n)) => string(env, &serde_json::json!({ "address": a, "id": id, "name": n }).to_string()),
            None => std::ptr::null_mut(),
        }
    }
}

/// `readQr(luma, width, height, stride)`: the text of a QR code in the camera's picture (its brightness, a byte a pixel, `stride`
/// bytes a row), or null when there is none to read.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_foolmoon_bridge_Core_readQr(env: *mut JNIEnv, _c: jclass, luma: jbyteArray, width: jint, height: jint, stride: jint) -> jstring {
    if luma.is_null() || width <= 0 || height <= 0 || stride < width {
        return std::ptr::null_mut();
    }
    unsafe {
        let f = &(**env).v1_1;
        let n = (f.GetArrayLength)(env, luma);
        let mut bytes = vec![0u8; n.max(0) as usize];
        (f.GetByteArrayRegion)(env, luma, 0, n, bytes.as_mut_ptr().cast());
        match crate::read_qr(&bytes, width as usize, height as usize, stride as usize) {
            Some(t) => string(env, &t),
            None => std::ptr::null_mut(),
        }
    }
}
