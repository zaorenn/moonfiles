//! FoolMoon Ecosystem Bridge for MoonFiles:
//! 1. Registers MoonFiles in `%APPDATA%\FoolMoon\shared\apps.json` so FoolMoon Launcher & Hub discover it.
//! 2. Watches `%APPDATA%\FoolMoon\shared\theme.json` and applies FoolMoon's live accent colour to MoonFiles.
//! 3. Serves a fast Windows Named Pipe (`\\.\pipe\FoolMoon.Files.Search`) so FoolMoon Launcher's
//!    Alt+Space search queries MoonFiles' multi-drive Rust index directly with zero duplicate indexing.

use gpui_kit::App;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub const SEARCH_PIPE: &str = r"\\.\pipe\FoolMoon.Files.Search";

#[derive(Deserialize, Debug, Default)]
struct SharedTheme {
    #[serde(default)]
    accent: String,
    #[serde(default)]
    colors: BTreeMap<String, String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
struct SearchHit {
    path: String,
    name: String,
    dir: bool,
    mtime: u64,
    size: u64,
}

pub fn shared_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("FoolMoon")
        .join("shared")
}

fn parse_hex_rgb(s: &str) -> Option<u32> {
    let h = s.trim().strip_prefix('#')?;
    if h.len() != 6 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(h, 16).ok()
}

fn apply_shared_theme_once() -> bool {
    let p = shared_dir().join("theme.json");
    let Ok(bytes) = std::fs::read(&p) else { return false };
    let Ok(t) = serde_json::from_slice::<SharedTheme>(&bytes) else { return false };
    let hex = if !t.accent.is_empty() {
        t.accent.as_str()
    } else if let Some(c) = t.colors.get("acc") {
        c.as_str()
    } else {
        return false;
    };
    let Some(rgb) = parse_hex_rgb(hex) else { return false };
    if rf_win::accent::override_color() == Some(rgb) {
        return false;
    }
    rf_win::accent::set_override(Some(rgb));
    true
}

fn register_app() {
    let dir = shared_dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("apps.json");
    let mut map: serde_json::Map<String, serde_json::Value> = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    map.insert(
        "moonfiles".into(),
        serde_json::json!({
            "name": "MoonFiles",
            "exe": exe,
            "version": env!("CARGO_PKG_VERSION"),
            "pipe": SEARCH_PIPE,
            "updatedAt": now,
        }),
    );
    if let Ok(bytes) = serde_json::to_vec_pretty(&map) {
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

/// Initializes the FoolMoon ecosystem bridge inside MoonFiles.
pub fn init(cx: &mut App) {
    // 1. Register MoonFiles in shared apps.json
    std::thread::spawn(register_app);

    // 2. Apply FoolMoon's shared theme now and watch for live Studio changes
    apply_shared_theme_once();
    let dir = shared_dir();
    let _ = std::fs::create_dir_all(&dir);
    let (tx, mut rx) = futures::channel::mpsc::unbounded::<()>();
    let watch = rf_win::watch::watch_dir(&dir, std::time::Duration::from_millis(120), move || {
        let _ = tx.unbounded_send(());
    })
    .ok();
    cx.spawn(async move |cx| {
        use futures::StreamExt as _;
        let _watch = watch;
        while rx.next().await.is_some() {
            if apply_shared_theme_once() {
                let _ = cx.update(|cx| cx.refresh_windows());
            }
        }
    })
    .detach();

    // 3. Start the Named Pipe search server for FoolMoon Launcher
    #[cfg(windows)]
    std::thread::Builder::new()
        .name("moonfiles-search-pipe".into())
        .spawn(serve_search_pipe)
        .ok();
}

#[cfg(windows)]
fn serve_search_pipe() {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, ERROR_PIPE_CONNECTED};
    use windows::Win32::Storage::FileSystem::{FlushFileBuffers, ReadFile, WriteFile, PIPE_ACCESS_DUPLEX};
    use windows::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE,
        PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
    };

    let wide: Vec<u16> = OsStr::new(SEARCH_PIPE).encode_wide().chain([0]).collect();
    loop {
        let pipe = unsafe {
            CreateNamedPipeW(
                PCWSTR(wide.as_ptr()),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                PIPE_UNLIMITED_INSTANCES,
                65536,
                4096,
                0,
                None,
            )
        };
        let Ok(pipe) = pipe else {
            std::thread::sleep(std::time::Duration::from_millis(500));
            continue;
        };
        let connected = unsafe { ConnectNamedPipe(pipe, None) };
        let ok = connected.is_ok() || connected.err().is_some_and(|e| e.code() == ERROR_PIPE_CONNECTED.to_hresult());
        if ok {
            let mut buf = [0u8; 2048];
            let mut read = 0u32;
            if unsafe { ReadFile(pipe, Some(&mut buf), Some(&mut read), None) }.is_ok() && read > 0 {
                let req = String::from_utf8_lossy(&buf[..read as usize]);
                let line = req.lines().next().unwrap_or("").trim();
                let (limit, query) = parse_request(line);
                let reply = if query.is_empty() {
                    b"[]\n".to_vec()
                } else {
                    let hits = run_search(query, limit);
                    let mut out = serde_json::to_vec(&hits).unwrap_or_else(|_| b"[]".to_vec());
                    out.push(b'\n');
                    out
                };
                let mut written = 0u32;
                let _ = unsafe { WriteFile(pipe, Some(&reply), Some(&mut written), None) };
                let _ = unsafe { FlushFileBuffers(pipe) };
            }
            let _ = unsafe { DisconnectNamedPipe(pipe) };
        }
        let _ = unsafe { CloseHandle(pipe) };
    }
}

fn parse_request(line: &str) -> (usize, &str) {
    if let Some((n, q)) = line.split_once('\t') {
        if let Ok(limit) = n.parse::<usize>() {
            return (limit.clamp(1, 60), q.trim());
        }
    }
    (20, line.trim())
}

fn run_search(query: &str, limit: usize) -> Vec<SearchHit> {
    let found = crate::quick_search::search_files(query, true);
    found
        .items
        .into_iter()
        .filter_map(|item| {
            let crate::quick_search::Target::Path { path, .. } = item.target else { return None };
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| item.title);
            let meta = std::fs::metadata(&path).ok();
            let dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
            let size = meta.as_ref().map(|m| if m.is_dir() { 0 } else { m.len() }).unwrap_or(0);
            let mtime = meta
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            Some(SearchHit { path: path.display().to_string(), name, dir, mtime, size })
        })
        .take(limit)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_and_pipe_request() {
        assert_eq!(parse_hex_rgb("#E5383B"), Some(0xE5383B));
        assert_eq!(parse_hex_rgb("bad"), None);
        assert_eq!(parse_request("12\tbudget 2026"), (12, "budget 2026"));
        assert_eq!(parse_request("readme"), (20, "readme"));
    }
}
