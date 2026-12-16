//! FoolMoon Ecosystem Bridge for MoonFiles:
//! 1. Registers MoonFiles in `%APPDATA%\FoolMoon\shared\apps.json` so FoolMoon Launcher & Hub discover it.
//! 2. Watches `%APPDATA%\FoolMoon\shared\theme.json` and applies FoolMoon's full live Palette
//!    (Editorial Matte Paper, Blood Moon Matte Velvet, Nebula Matte/Frost, Forest, or Glass) to every
//!    MoonFiles window with zero restart.
//! 3. Serves a fast Windows Named Pipe (`\\.\pipe\FoolMoon.Files.Search`) so FoolMoon Launcher's
//!    Alt+Space search queries MoonFiles' multi-drive Rust index directly with zero duplicate indexing.

use gpui_kit::{App, Hsla, rgb};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{OnceLock, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

pub const SEARCH_PIPE: &str = r"\\.\pipe\FoolMoon.Files.Search";

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
struct SharedTheme {
    #[serde(default)]
    base: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    accent: String,
    #[serde(default)]
    tint: String,
    #[serde(default)]
    material: String,
    #[serde(default)]
    paper: String,
    #[serde(default)]
    opacity: f64,
    #[serde(default, rename = "fullGlass")]
    full_glass: Option<bool>,
    #[serde(default)]
    colors: BTreeMap<String, String>,
}

static ACTIVE_THEME: OnceLock<RwLock<Option<SharedTheme>>> = OnceLock::new();

fn active_theme() -> &'static RwLock<Option<SharedTheme>> {
    ACTIVE_THEME.get_or_init(|| RwLock::new(None))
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

fn hex(c: u32) -> Hsla {
    rgb(c).into()
}

fn hexa(c: u32, a: f32) -> Hsla {
    let mut h: Hsla = rgb(c).into();
    h.a = a;
    h
}

/// Mixes RGB `a` toward `b` by `t` (0.0..=1.0).
fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| {
        let (x, y) = (((a >> s) & 255) as f32, ((b >> s) & 255) as f32);
        ((x + (y - x) * t).round().clamp(0.0, 255.0) as u32) << s
    };
    ch(16) | ch(8) | ch(0)
}

fn is_light(c: u32) -> bool {
    let (r, g, b) = (((c >> 16) & 255) as f32, ((c >> 8) & 255) as f32, (c & 255) as f32);
    (0.299 * r + 0.587 * g + 0.114 * b) / 255.0 > 0.58
}

fn reload_shared_theme() -> bool {
    let p = shared_dir().join("theme.json");
    let next = std::fs::read(&p).ok().and_then(|b| {
        let slice = b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&b);
        serde_json::from_slice::<SharedTheme>(slice).ok()
    });
    let mut g = active_theme().write().unwrap_or_else(|e| e.into_inner());
    if *g == next {
        return false;
    }
    if let Some(t) = &next {
        let acc = if !t.accent.is_empty() {
            t.accent.as_str()
        } else {
            t.colors.get("acc").map(String::as_str).unwrap_or("")
        };
        if let Some(rgb) = parse_hex_rgb(acc) {
            rf_win::accent::set_override(Some(rgb));
        }
    }
    *g = next;
    true
}

/// Applies the live FoolMoon shared theme onto MoonFiles' GPUI Palette.
/// Uses comfortable, eye-friendly matte archival surfaces for Paper and calm layered matte/tinted
/// dark surfaces for Blood Moon, Nebula, Forest, and custom tints.
pub fn apply_palette(p: &mut crate::theme::Palette) {
    let guard = active_theme().read().unwrap_or_else(|e| e.into_inner());
    let Some(t) = guard.as_ref() else { return };

    let acc_hex = if !t.accent.is_empty() {
        t.accent.as_str()
    } else if let Some(c) = t.colors.get("acc") {
        c.as_str()
    } else if t.base == "new" {
        "#4C8DFF"
    } else {
        "#E5383B"
    };
    let acc = parse_hex_rgb(acc_hex).unwrap_or(0xE5383B);

    if t.material == "neumorph" {
        let raw = if !t.paper.is_empty() { t.paper.as_str() } else if !t.tint.is_empty() { t.tint.as_str() } else { "#E7EBF0" };
        let bg = parse_hex_rgb(raw).unwrap_or(0xE7EBF0);
        if is_light(bg) {
            let ink = 0x1B2028;
            p.dark = false;
            p.window_bg = hex(bg);
            p.titlebar_bg = hex(bg);
            p.sidebar_bg = hex(mix(bg, 0xA2AEBD, 0.08));
            p.content_bg = hex(bg);
            p.address_bg = hex(mix(bg, 0xFFFFFF, 0.42));
            p.toolbar_bg = hex(bg);
            p.card_bg = hex(mix(bg, 0xFFFFFF, 0.36));
            p.bar_bg = hex(mix(bg, 0xA2AEBD, 0.08));
            p.tile_bg = hex(mix(bg, 0xFFFFFF, 0.28));
            p.tile_hover = hex(mix(bg, 0xFFFFFF, 0.50));
            p.border = hexa(0x8D9BB0, 0.32);
            p.divider = hexa(0xFFFFFF, 0.70);
            p.text = hex(ink);
            p.text_secondary = hexa(ink, 0.70);
            p.text_tertiary = hexa(ink, 0.48);
            p.accent = hex(acc);
            p.accent_text = if is_light(acc) { hex(0x16191D) } else { hex(0xFAFBFD) };
            p.hover = hexa(ink, 0.045);
            p.pressed = hexa(ink, 0.09);
            p.selection = hexa(acc, 0.14);
            p.selection_border = hexa(acc, 0.48);
            p.tab_active = hex(mix(bg, 0xFFFFFF, 0.45));
            p.liquid = false;
            return;
        }
        let ink = 0xEEF1F6;
        p.dark = true;
        p.window_bg = hex(bg);
        p.titlebar_bg = hex(bg);
        p.sidebar_bg = hex(mix(bg, 0x000000, 0.14));
        p.content_bg = hex(bg);
        p.address_bg = hex(mix(bg, 0xFFFFFF, 0.045));
        p.toolbar_bg = hex(bg);
        p.card_bg = hex(mix(bg, 0xFFFFFF, 0.05));
        p.bar_bg = hex(mix(bg, 0x000000, 0.14));
        p.tile_bg = hex(mix(bg, 0xFFFFFF, 0.035));
        p.tile_hover = hex(mix(bg, 0xFFFFFF, 0.075));
        p.border = hexa(0xFFFFFF, 0.075);
        p.divider = hexa(0x000000, 0.35);
        p.text = hex(ink);
        p.text_secondary = hexa(ink, 0.68);
        p.text_tertiary = hexa(ink, 0.46);
        p.accent = hex(acc);
        p.accent_text = if is_light(acc) { hex(0x16191D) } else { hex(0xFAFBFD) };
        p.hover = hexa(0xFFFFFF, 0.05);
        p.pressed = hexa(0x000000, 0.24);
        p.selection = hexa(acc, 0.18);
        p.selection_border = hexa(acc, 0.52);
        p.tab_active = hex(mix(bg, 0xFFFFFF, 0.06));
        p.liquid = false;
        return;
    }

    if t.material == "paper" {
        let paper = parse_hex_rgb(&t.paper).unwrap_or(0xEFE8DA);
        let light = is_light(paper);
        if light {
            let sidebar = mix(paper, 0x000000, 0.045);
            let content = mix(paper, 0xFFFFFF, 0.32);
            let card = mix(paper, 0xFFFFFF, 0.55);
            let ink = 0x1D1916;
            p.dark = false;
            p.window_bg = hex(paper);
            p.titlebar_bg = hex(paper);
            p.sidebar_bg = hex(sidebar);
            p.content_bg = hex(content);
            p.address_bg = hex(card);
            p.toolbar_bg = hex(paper);
            p.card_bg = hex(card);
            p.bar_bg = hex(sidebar);
            p.tile_bg = hexa(ink, 0.045);
            p.tile_hover = hexa(ink, 0.085);
            p.border = hexa(ink, 0.12);
            p.divider = hexa(ink, 0.09);
            p.text = hex(ink);
            p.text_secondary = hexa(ink, 0.70);
            p.text_tertiary = hexa(ink, 0.48);
            p.accent = hex(acc);
            p.accent_text = if is_light(acc) { hex(0x181512) } else { hex(0xFAF7F2) };
            p.hover = hexa(ink, 0.055);
            p.pressed = hexa(ink, 0.095);
            p.selection = hexa(acc, 0.14);
            p.selection_border = hexa(acc, 0.48);
            p.tab_active = hex(content);
            p.liquid = false;
            return;
        }
    }

    // Calm matte dark surfaces derived from tint or base theme (Blood Moon velvet / Nebula / Forest / Matte)
    let base_tint = parse_hex_rgb(&t.tint)
        .or_else(|| t.colors.get("tint").and_then(|s| parse_hex_rgb(s)))
        .unwrap_or_else(|| if t.base == "blood" { 0x181013 } else { 0x14161D });

    let matte_bg = mix(base_tint, 0x0A0A0D, 0.18);
    let sidebar = mix(matte_bg, 0x000000, 0.14);
    let content = mix(matte_bg, 0xFFFFFF, 0.03);
    let card = mix(matte_bg, 0xFFFFFF, 0.085);
    let text = 0xF3F1F5;

    let is_glass = matches!(t.material.as_str(), "glass" | "frost");
    let full = t.full_glass.unwrap_or(true);
    let ga = if is_glass {
        let base_a = if t.opacity > 0.01 { t.opacity as f32 } else if t.material == "frost" { 0.60 } else { 0.42 };
        base_a.clamp(0.14, 0.96)
    } else {
        1.0
    };
    p.dark = true;
    p.window_bg = hexa(matte_bg, ga);
    p.titlebar_bg = hexa(matte_bg, ga);
    p.sidebar_bg = hexa(sidebar, if is_glass && full { (ga + 0.04).min(1.0) } else { 1.0 });
    p.content_bg = hexa(content, if is_glass && full { (ga + 0.06).min(1.0) } else { 1.0 });
    p.address_bg = hex(card);
    p.toolbar_bg = hex(matte_bg);
    p.card_bg = hex(card);
    p.bar_bg = hex(sidebar);
    p.tile_bg = hexa(0xFFFFFF, 0.045);
    p.tile_hover = hexa(0xFFFFFF, 0.08);
    p.border = hexa(acc, 0.16);
    p.divider = hexa(0xFFFFFF, 0.08);
    p.text = hexa(text, 0.95);
    p.text_secondary = hexa(text, 0.70);
    p.text_tertiary = hexa(text, 0.46);
    p.accent = hex(acc);
    p.accent_text = if is_light(acc) { hex(0x111114) } else { hex(0xFAF8FC) };
    p.hover = hexa(0xFFFFFF, 0.06);
    p.pressed = hexa(0xFFFFFF, 0.10);
    p.selection = hexa(acc, 0.18);
    p.selection_border = hexa(acc, 0.58);
    p.tab_active = hex(content);
    p.liquid = is_glass;
}

fn register_app() {
    let dir = shared_dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("apps.json");
    let mut map: serde_json::Map<String, serde_json::Value> = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let cur = std::env::current_exe().ok();
    let exe = cur.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
    let peek_exe = cur
        .as_ref()
        .map(|p| p.with_file_name(format!("peek{}", std::env::consts::EXE_SUFFIX)))
        .filter(|p| p.is_file())
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    map.insert(
        "moonfiles".into(),
        serde_json::json!({
            "name": "MoonFiles",
            "exe": exe,
            "peekExe": peek_exe,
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
    reload_shared_theme();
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
            if reload_shared_theme() {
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

    // 4. Smart working-set trimmer: returns cold startup pages (fonts, locale JSONs, init buffers)
    // to Windows after startup settles and periodically while idle.
    #[cfg(windows)]
    std::thread::Builder::new()
        .name("moonfiles-ram-trim".into())
        .spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(6));
            trim_working_set();
            loop {
                std::thread::sleep(std::time::Duration::from_secs(90));
                trim_working_set();
            }
        })
        .ok();
}

#[cfg(windows)]
fn trim_working_set() {
    use windows::Win32::System::Memory::{SetProcessWorkingSetSizeEx, SETPROCESSWORKINGSETSIZEEX_FLAGS};
    use windows::Win32::System::Threading::GetCurrentProcess;
    unsafe {
        let _ = SetProcessWorkingSetSizeEx(GetCurrentProcess(), usize::MAX, usize::MAX, SETPROCESSWORKINGSETSIZEEX_FLAGS(0));
    }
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
        if pipe.is_invalid() {
            std::thread::sleep(std::time::Duration::from_millis(500));
            continue;
        }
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
        assert!(is_light(0xEFE8DA));
        assert!(!is_light(0x181013));
    }
}
