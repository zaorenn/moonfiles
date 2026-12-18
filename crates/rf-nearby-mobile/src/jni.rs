//! The four calls for the Android app's `com.foolmoon.bridge.Core` (Kotlin `external fun`s): strings in, strings out, one core
//! per process.

use std::ffi::{CStr, CString, c_char};
use std::sync::Mutex;
use std::time::Duration;

use jni_sys::{JNIEnv, jclass, jint, jstring};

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

unsafe fn text(env: *mut JNIEnv, s: jstring) -> String {
    if s.is_null() {
        return String::new();
    }
    unsafe {
        let f = &(**env).v1_1;
        let p = (f.GetStringUTFChars)(env, s, std::ptr::null_mut());
        if p.is_null() {
            return String::new();
        }
        // (Java's "modified UTF-8" differs only for NUL and the supplementary planes: lossy is enough for names and JSON)
        let out = CStr::from_ptr(p).to_string_lossy().into_owned();
        (f.ReleaseStringUTFChars)(env, s, p);
        out
    }
}

unsafe fn string(env: *mut JNIEnv, s: &str) -> jstring {
    // a NUL cannot cross; JSON escapes it anyway
    let c = CString::new(s.replace('\0', "")).unwrap_or_default();
    unsafe { ((**env).v1_1.NewStringUTF)(env, c.as_ptr() as *const c_char) }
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
