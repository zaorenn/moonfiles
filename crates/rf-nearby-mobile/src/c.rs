//! The same four calls for iOS (Swift imports `include/moonbridge.h`): UTF-8 C strings in; a string out is the caller's to give
//! back with `moonbridge_free`.

use std::ffi::{CStr, CString, c_char};
use std::time::Duration;

fn text(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

fn out(s: String) -> *mut c_char {
    CString::new(s.replace('\0', "")).unwrap_or_default().into_raw()
}

/// `""` when it runs, else why not.
#[unsafe(no_mangle)]
pub extern "C" fn moonbridge_start(dir: *const c_char, name: *const c_char, inbox: *const c_char, os: *const c_char) -> *mut c_char {
    out(crate::jni::start_global(text(dir), text(name), text(inbox), text(os)))
}

/// One request as JSON; the answer as JSON.
#[unsafe(no_mangle)]
pub extern "C" fn moonbridge_call(json: *const c_char) -> *mut c_char {
    let answer = match (crate::jni::core(), serde_json::from_str::<serde_json::Value>(&text(json))) {
        (None, _) => serde_json::json!({ "ok": false, "error": "not started" }),
        (_, Err(e)) => serde_json::json!({ "ok": false, "error": format!("not JSON: {e}") }),
        (Some(c), Ok(v)) => c.call(&v),
    };
    out(answer.to_string())
}

/// The next event as JSON, or NULL when none came within `timeout_ms`.
#[unsafe(no_mangle)]
pub extern "C" fn moonbridge_next(timeout_ms: u32) -> *mut c_char {
    let Some(c) = crate::jni::core() else {
        std::thread::sleep(Duration::from_millis(timeout_ms.min(1000) as u64));
        return std::ptr::null_mut();
    };
    c.next(Duration::from_millis(timeout_ms as u64)).map_or(std::ptr::null_mut(), |v| out(v.to_string()))
}

#[unsafe(no_mangle)]
pub extern "C" fn moonbridge_stop() {
    if let Some(c) = crate::jni::CORE.lock().unwrap_or_else(|e| e.into_inner()).take() {
        c.stop();
    }
}

/// Gives back a string this library handed out.
///
/// # Safety
/// `s` is NULL or a pointer one of these functions returned, given back once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn moonbridge_free(s: *mut c_char) {
    if !s.is_null() {
        drop(unsafe { CString::from_raw(s) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn before_start_a_call_says_so_and_strings_come_back_whole() {
        let req = CString::new(r#"{"do":"me"}"#).unwrap();
        let a = moonbridge_call(req.as_ptr());
        let s = unsafe { CStr::from_ptr(a) }.to_str().unwrap().to_string();
        unsafe { moonbridge_free(a) };
        let v: serde_json::Value = serde_json::from_str(&s).unwrap();
        assert!(v["error"] == "not started" && v["ok"] == false, "{s}");
        assert!(moonbridge_next(0).is_null());
    }
}
