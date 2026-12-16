#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Cursor, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

const MAGIC: &[u8; 8] = b"FMSETUP1";
const UI_HTML: &str = include_str!("../ui/setup.html");

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    id: String,
    name: String,
    version: String,
    tagline: String,
    exe: String,
    dir: String,
    #[serde(default)]
    repo: String,
    #[serde(default)]
    shortcut_option: String,
    #[serde(default)]
    shortcut_label: String,
    #[serde(default)]
    shortcut_desc: String,
    #[serde(default)]
    pipe: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct InstallState {
    phase: String, // idle | installing | done | error
    progress: u8,
    message: String,
    install_dir: String,
    error: Option<String>,
}

struct Payload {
    manifest: Manifest,
    zip_bytes: Vec<u8>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn hidden_cmd(exe: &str, args: &[&str]) -> Command {
    let mut c = Command::new(exe);
    c.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

fn read_embedded_payload() -> Result<Payload, String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut f = File::open(&me).map_err(|e| e.to_string())?;
    let len = f.metadata().map_err(|e| e.to_string())?.len();
    if len < 20 {
        return Err("Kurulum paketi eksik (trailer yok).".into());
    }
    f.seek(SeekFrom::End(-20)).map_err(|e| e.to_string())?;
    let mut trailer = [0u8; 20];
    f.read_exact(&mut trailer).map_err(|e| e.to_string())?;
    if &trailer[12..20] != MAGIC {
        return Err("Bu dosya tek başına kurulum taslağıdır; paketlenmiş bir *-setup.exe çalıştırın.".into());
    }
    let m_len = u32::from_le_bytes([trailer[0], trailer[1], trailer[2], trailer[3]]) as u64;
    let z_len = u64::from_le_bytes([
        trailer[4], trailer[5], trailer[6], trailer[7],
        trailer[8], trailer[9], trailer[10], trailer[11],
    ]);
    let start = len
        .checked_sub(20 + m_len + z_len)
        .ok_or("Geçersiz kurulum paketi boyutu.")?;
    f.seek(SeekFrom::Start(start)).map_err(|e| e.to_string())?;
    let mut m_buf = vec![0u8; m_len as usize];
    f.read_exact(&mut m_buf).map_err(|e| e.to_string())?;
    let manifest: Manifest = serde_json::from_slice(&m_buf).map_err(|e| e.to_string())?;
    let mut zip_bytes = vec![0u8; z_len as usize];
    f.read_exact(&mut zip_bytes).map_err(|e| e.to_string())?;
    Ok(Payload { manifest, zip_bytes })
}

fn default_install_dir(m: &Manifest) -> PathBuf {
    let local = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    if m.dir.eq_ignore_ascii_case("FoolMoon") {
        local.join("FoolMoon")
    } else {
        local.join("FoolMoon").join(&m.dir)
    }
}

fn shared_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("FoolMoon")
        .join("shared")
}

fn create_shortcut(lnk_path: &Path, target_exe: &Path, desc: &str) {
    if let Some(p) = lnk_path.parent() {
        let _ = fs::create_dir_all(p);
    }
    let esc = |s: &str| s.replace('\'', "''");
    let script = format!(
        "$ws=New-Object -ComObject WScript.Shell;$s=$ws.CreateShortcut('{}');$s.TargetPath='{}';$s.WorkingDirectory='{}';$s.Description='{}';$s.Save()",
        esc(&lnk_path.display().to_string()),
        esc(&target_exe.display().to_string()),
        esc(&target_exe.parent().unwrap_or(Path::new(".")).display().to_string()),
        esc(desc)
    );
    let _ = hidden_cmd("powershell", &["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script]).status();
}

fn register_add_remove(m: &Manifest, dest: &Path, exe: &Path, uninstall_cmd: &Path) {
    let key = format!(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\FoolMoon.{}", m.id);
    let pairs = [
        ("DisplayName", m.name.as_str()),
        ("DisplayVersion", m.version.as_str()),
        ("Publisher", "FoolMoon"),
        ("InstallLocation", &dest.display().to_string()),
        ("DisplayIcon", &exe.display().to_string()),
        ("UninstallString", &format!("cmd /c \"{}\"", uninstall_cmd.display())),
    ];
    for (k, v) in pairs {
        let _ = hidden_cmd("reg", &["add", &key, "/v", k, "/t", "REG_SZ", "/d", v, "/f"]).status();
    }
}

fn register_shared_app(m: &Manifest, dest: &Path, exe: &Path) {
    let dir = shared_dir();
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("apps.json");
    let mut map: serde_json::Map<String, Value> = fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&b)).ok())
        .unwrap_or_default();
    let mut obj = serde_json::Map::new();
    obj.insert("name".into(), json!(m.name));
    obj.insert("exe".into(), json!(exe.display().to_string()));
    obj.insert("version".into(), json!(m.version));
    obj.insert("updatedAt".into(), json!(now_ms()));
    if !m.pipe.is_empty() {
        obj.insert("pipe".into(), json!(m.pipe));
    }
    let peek = dest.join("peek.exe");
    if peek.is_file() {
        obj.insert("peekExe".into(), json!(peek.display().to_string()));
    }
    map.insert(m.id.clone(), Value::Object(obj));
    if let Ok(bytes) = serde_json::to_vec_pretty(&map) {
        let _ = fs::write(&path, bytes);
    }
}

fn apply_system_option(opt: &str, enabled: bool) {
    if opt.is_empty() || opt == "none" {
        return;
    }
    let dir = shared_dir();
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("system.json");
    let mut map: serde_json::Map<String, Value> = fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&b)).ok())
        .unwrap_or_default();
    map.insert(opt.to_string(), json!(enabled));
    if let Ok(bytes) = serde_json::to_vec_pretty(&map) {
        let _ = fs::write(&path, bytes);
    }
}

fn perform_install(
    payload: &Payload,
    desktop: bool,
    start_menu: bool,
    enable_sys: bool,
    state: Option<&Arc<Mutex<InstallState>>>,
) -> Result<PathBuf, String> {
    let set = |phase: &str, progress: u8, msg: &str| {
        if let Some(st) = state {
            if let Ok(mut g) = st.lock() {
                g.phase = phase.into();
                g.progress = progress;
                g.message = msg.into();
            }
        }
    };
    let m = &payload.manifest;
    let dest = default_install_dir(m);
    set("installing", 12, "Çalışan kopyalar kapatılıyor…");
    let _ = hidden_cmd("taskkill", &["/IM", &m.exe, "/F"]).status();
    if m.id == "moonfiles" {
        let _ = hidden_cmd("taskkill", &["/IM", "peek.exe", "/F"]).status();
    }
    std::thread::sleep(std::time::Duration::from_millis(300));

    fs::create_dir_all(&dest).map_err(|e| format!("Klasör oluşturulamadı: {e}"))?;
    set("installing", 25, "Dosyalar çıkarılıyor…");

    let mut archive = zip::ZipArchive::new(Cursor::new(&payload.zip_bytes))
        .map_err(|e| format!("Arşiv açılamadı: {e}"))?;
    let total = archive.len().max(1);
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = entry.enclosed_name() else {
            continue;
        };
        let out_path = dest.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&out_path).map_err(|e| e.to_string())?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let mut out = File::create(&out_path)
                .map_err(|e| format!("{} yazılamadı: {e}", out_path.display()))?;
            io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
        }
        let pct = 25 + ((i + 1) * 55 / total) as u8;
        set("installing", pct.min(80), "Dosyalar çıkarılıyor…");
    }

    let exe = dest.join(&m.exe);
    set("installing", 88, "Kısayollar ve sistem kaydı oluşturuluyor…");
    let uninstall_cmd = dest.join("uninstall.cmd");
    let sm_lnk = std::env::var_os("APPDATA")
        .map(|a| PathBuf::from(a).join(r"Microsoft\Windows\Start Menu\Programs\FoolMoon").join(format!("{}.lnk", m.name)));
    let dt_lnk = std::env::var_os("USERPROFILE")
        .map(|u| PathBuf::from(u).join("Desktop").join(format!("{}.lnk", m.name)));

    let uninst_body = format!(
        "@echo off\r\ntaskkill /F /IM \"{}\" >nul 2>&1\r\nreg delete \"HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\FoolMoon.{}\" /f >nul 2>&1\r\n{}\r\n{}\r\nrmdir /S /Q \"{}\"\r\n",
        m.exe,
        m.id,
        sm_lnk.as_ref().map(|p| format!("del /F /Q \"{}\" >nul 2>&1", p.display())).unwrap_or_default(),
        dt_lnk.as_ref().map(|p| format!("del /F /Q \"{}\" >nul 2>&1", p.display())).unwrap_or_default(),
        dest.display()
    );
    let _ = fs::write(&uninstall_cmd, uninst_body);
    register_add_remove(m, &dest, &exe, &uninstall_cmd);
    register_shared_app(m, &dest, &exe);
    if !m.shortcut_option.is_empty() && m.shortcut_option != "none" {
        apply_system_option(&m.shortcut_option, enable_sys);
    }
    if start_menu {
        if let Some(lnk) = &sm_lnk {
            create_shortcut(lnk, &exe, &m.tagline);
        }
    }
    if desktop {
        if let Some(lnk) = &dt_lnk {
            create_shortcut(lnk, &exe, &m.tagline);
        }
    }
    if m.id == "moonbrowser" && exe.is_file() {
        let _ = hidden_cmd(&exe.display().to_string(), &["sync"]).status();
    }

    set("done", 100, "Kurulum tamamlandı");
    Ok(exe)
}

fn respond(stream: &mut TcpStream, status: &str, ct: &str, body: &[u8]) {
    let hdr = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(hdr.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn open_window(url: &str) {
    let cands = [
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
    ];
    let prof = std::env::temp_dir().join("foolmoon-setup-shell");
    for edge in cands {
        if Path::new(edge).is_file() {
            let _ = Command::new(edge)
                .arg(format!("--app={url}"))
                .arg("--window-size=680,560")
                .arg(format!("--user-data-dir={}", prof.display()))
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            return;
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let silent = args.iter().any(|a| a.eq_ignore_ascii_case("/S") || a == "--silent");
    let relaunch = args.iter().any(|a| a.eq_ignore_ascii_case("/R"));
    let preview = args.iter().any(|a| a == "--preview");
    let port: u16 = args
        .windows(2)
        .find(|w| w[0] == "--port")
        .and_then(|w| w[1].parse().ok())
        .unwrap_or(0);

    let payload = if preview {
        Arc::new(Payload {
            manifest: Manifest {
                id: "moonhub".into(),
                name: "MoonHub".into(),
                version: "0.1.0".into(),
                tagline: "FoolMoon Ekosistemi — Modüler Mağaza & Kontrol Merkezi".into(),
                exe: "moonhub.exe".into(),
                dir: "MoonHub".into(),
                repo: "zaorenn/moonhub".into(),
                shortcut_option: "taskMgrReplace".into(),
                shortcut_label: "Ctrl+Shift+Esc ile MoonTask'i aç".into(),
                shortcut_desc: "Diğer tüm Windows kısayolları korunur, istediğin zaman kapatabilirsin.".into(),
                pipe: String::new(),
            },
            zip_bytes: Vec::new(),
        })
    } else {
        match read_embedded_payload() {
            Ok(p) => Arc::new(p),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    };

    if silent {
        match perform_install(&payload, false, true, false, None) {
            Ok(exe) => {
                if relaunch {
                    let _ = Command::new(exe).spawn();
                }
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    }

    let state = Arc::new(Mutex::new(InstallState {
        phase: "idle".into(),
        progress: 0,
        message: "Hazır".into(),
        install_dir: default_install_dir(&payload.manifest).display().to_string(),
        error: None,
    }));

    let listener = TcpListener::bind(("127.0.0.1", port)).expect("bind setup port");
    let actual = listener.local_addr().unwrap().port();
    let url = format!("http://127.0.0.1:{actual}");
    if !preview {
        open_window(&url);
    } else {
        println!("{url}");
    }

    for mut stream in listener.incoming().flatten() {
        let p = payload.clone();
        let st = state.clone();
        std::thread::spawn(move || {
            let Ok(cl) = stream.try_clone() else { return };
            let mut r = BufReader::new(cl);
            let mut line = String::new();
            if r.read_line(&mut line).unwrap_or(0) == 0 { return; }
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() < 2 { return; }
            let (method, path) = (parts[0], parts[1].split('?').next().unwrap_or("/"));
            let mut clen = 0usize;
            loop {
                let mut l = String::new();
                if r.read_line(&mut l).unwrap_or(0) == 0 || l == "\r\n" || l == "\n" { break; }
                if let Some((k, v)) = l.split_once(':') {
                    if k.eq_ignore_ascii_case("content-length") {
                        clen = v.trim().parse().unwrap_or(0);
                    }
                }
            }
            let mut body = vec![0u8; clen.min(64 * 1024)];
            if !body.is_empty() { let _ = r.read_exact(&mut body); }

            match (method, path) {
                ("GET", "/") => respond(&mut stream, "200 OK", "text/html; charset=utf-8", UI_HTML.as_bytes()),
                ("GET", "/api/info") => {
                    let cur = st.lock().unwrap().clone();
                    let out = serde_json::to_vec(&json!({ "manifest": p.manifest, "state": cur })).unwrap_or_default();
                    respond(&mut stream, "200 OK", "application/json; charset=utf-8", &out);
                }
                ("POST", "/api/install") => {
                    let v: Value = serde_json::from_slice(&body).unwrap_or_default();
                    let desktop = v["desktop"].as_bool().unwrap_or(true);
                    let start_menu = v["startMenu"].as_bool().unwrap_or(true);
                    let sys = v["systemOption"].as_bool().unwrap_or(false);
                    let p2 = p.clone();
                    let st2 = st.clone();
                    std::thread::spawn(move || {
                        if let Err(e) = perform_install(&p2, desktop, start_menu, sys, Some(&st2)) {
                            if let Ok(mut g) = st2.lock() {
                                g.phase = "error".into();
                                g.error = Some(e.clone());
                                g.message = e;
                            }
                        }
                    });
                    respond(&mut stream, "200 OK", "application/json", br#"{"ok":true}"#);
                }
                ("POST", "/api/launch") => {
                    let exe = default_install_dir(&p.manifest).join(&p.manifest.exe);
                    if exe.is_file() {
                        let _ = Command::new(exe).spawn();
                    }
                    respond(&mut stream, "200 OK", "application/json", br#"{"ok":true}"#);
                    std::thread::spawn(|| {
                        std::thread::sleep(std::time::Duration::from_millis(300));
                        std::process::exit(0);
                    });
                }
                ("POST", "/api/quit") => {
                    respond(&mut stream, "200 OK", "application/json", br#"{"ok":true}"#);
                    std::thread::spawn(|| {
                        std::thread::sleep(std::time::Duration::from_millis(150));
                        std::process::exit(0);
                    });
                }
                _ => respond(&mut stream, "404 Not Found", "text/plain", b"Not Found"),
            }
        });
    }
}
