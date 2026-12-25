//! Ay Köprüsü, the PC side: what a paired phone tells this PC through Ferry (`rf_nearby::BridgeMsg`), handed to the family.
//!
//! * the battery: in the shared `phone.json`, where the dock and the notch read it;
//! * a notification: the newest twenty in `phone.json`, which the launcher's notch shows (held during a focus session) and answers:
//!   what the notch says back waits in `phone-out.json`, from where Ferry takes it to the phone (`ferry.rs`);
//! * copied text: this PC's clipboard (and what is copied here goes to the phone: [`follow_clipboard`]);
//! * a command of the remote control: the media keys, the volume, the slides, locking the PC; nothing else exists;
//! * a sentence for MoonAgent, and the answer to what it asks: kept in `phone.json` for FoolMoon, which does them; like the touchpad,
//!   only while Settings > Ferry allows it (the crate looks at that);
//! * how this PC looks goes to the phone, which wears the same colours ([`look`]);
//! * "PC'de indir": MoonGet downloads the address into the download folder; a page to go on with opens in the browser;
//! * the phone as a touchpad and keyboard, or the mouse and keyboard of a PC beside this one ([`remote`]), only while Settings > Ferry
//!   allows it.
//!
//! Only from a device the user paired (the crate refuses all others before anything reaches here), on this network, encrypted.

use std::sync::Mutex;

use gpui_kit::{App, ClipboardItem};
use rf_nearby::BridgeMsg;
use serde_json::{Value, json};

/// How many of the phone's notifications are kept for the notch.
pub const NOTES: usize = 20;

/// The text last taken from the phone: not sent back to it when the clipboard shows it here.
static FROM_PHONE: Mutex<String> = Mutex::new(String::new());

/// The apps whose icons are kept (`phone-icons.json`).
pub const ICONS: usize = 80;

/// The shared file with this word in it, from the device `peer`. Pure.
pub fn with_word(mut m: serde_json::Map<String, Value>, peer: &str, name: &str, msg: &BridgeMsg, now: u64) -> serde_json::Map<String, Value> {
    m.insert("name".into(), name.into());
    m.insert("at".into(), now.into());
    let mut notes: Vec<Value> = m.get("notes").and_then(Value::as_array).cloned().unwrap_or_default();
    let same = |n: &Value, key: &str| !key.is_empty() && n["key"] == key && n["peer"] == peer;
    match msg {
        BridgeMsg::Battery { percent, charging } => {
            let b = json!({ "percent": percent, "charging": charging, "at": now });
            let mut all = m.get("batteries").and_then(Value::as_object).cloned().unwrap_or_default();
            all.insert(peer.into(), b.clone());
            m.insert("batteries".into(), all.into());
            m.insert("battery".into(), b);
        }
        BridgeMsg::Notify { app, title, body, key, reply, actions, kind } => {
            // (a chat goes on in the same notification: the newest words take its place)
            notes.retain(|n| !same(n, key));
            notes.insert(0, json!({ "peer": peer, "phone": name, "key": key, "app": app, "title": title, "body": body, "reply": reply, "actions": actions, "kind": kind, "at": now }));
            notes.truncate(NOTES);
            m.insert("notes".into(), notes.into());
        }
        BridgeMsg::Gone { key } => {
            notes.retain(|n| !same(n, key));
            m.insert("notes".into(), notes.into());
        }
        BridgeMsg::Media { title, artist, playing, cover } => {
            let v = if title.is_empty() { Value::Null } else { json!({ "peer": peer, "title": title, "artist": artist, "playing": playing, "cover": cover, "at": now }) };
            m.insert("media".into(), v);
        }
        BridgeMsg::Say { .. } | BridgeMsg::Allow { .. } => {
            let mut said: Vec<Value> = m.get("said").and_then(Value::as_array).cloned().unwrap_or_default();
            // (two in one millisecond are still two)
            let at = said.first().and_then(|s| s["at"].as_u64()).map_or(now, |last| now.max(last + 1));
            said.insert(
                0,
                match msg {
                    BridgeMsg::Say { text } => json!({ "peer": peer, "phone": name, "at": at, "text": text }),
                    BridgeMsg::Allow { key, yes } => json!({ "peer": peer, "phone": name, "at": at, "key": key, "yes": yes }),
                    _ => return m,
                },
            );
            said.truncate(10);
            m.insert("said".into(), said.into());
        }
        _ => {}
    }
    m
}

/// The icons with this one in, the oldest gone when there are more than [`ICONS`]. Pure.
pub fn with_icon(mut m: serde_json::Map<String, Value>, pkg: &str, data: &str, now: u64) -> serde_json::Map<String, Value> {
    m.insert(pkg.into(), json!({ "data": data, "at": now }));
    while m.len() > ICONS {
        let Some(old) = m.iter().min_by_key(|(_, v)| v["at"].as_u64().unwrap_or(0)).map(|(k, _)| k.clone()) else { break };
        m.remove(&old);
    }
    m
}

/// FoolMoon's look as the shared `theme.json` has it, for the phone to wear. Pure.
pub fn look(theme: &Value) -> Option<BridgeMsg> {
    let t = &theme["tokens"];
    let colors: std::collections::BTreeMap<String, String> = rf_nearby::COLORS.iter().filter_map(|k| Some((k.to_string(), t[k].as_str()?.to_string()))).collect();
    let m = BridgeMsg::Look { light: t["light"].as_bool()?, colors };
    m.check().is_ok().then_some(m)
}

/// Something the notch (or FoolMoon's settings) asks of Ferry, from the shared `phone-out.json`.
#[derive(Clone, Debug, PartialEq)]
pub struct Wish {
    /// The answer in `phone.json` names it.
    pub id: String,
    /// The device it goes to; empty: every paired phone in reach.
    pub peer: String,
    pub what: Want,
    /// The word as it stands in the file: the launcher is asked whether it is its own.
    pub raw: Value,
}

impl Wish {
    /// Whether another program writing it could do harm: what only looks, or takes a permission back, needs no proof.
    pub fn needs_proof(&self) -> bool {
        match &self.what {
            Want::Do(w) => !matches!(w.as_str(), "refresh" | "off" | "remote_off" | "clips_off" | "phone_clips_off") && !w.starts_with("no:"),
            Want::Word(_) | Want::Files(_) => true,
        }
    }

    /// The launcher says it wrote this. Blocking.
    pub fn proven(&self) -> bool {
        #[cfg(windows)]
        {
            let Some(exe) = foolmoon_core::apps::find(foolmoon_core::apps::LAUNCHER).map(|a| std::path::PathBuf::from(a.exe)) else { return false };
            let ask = || foolmoon_core::pipe::ask_of(&foolmoon_core::pipe::said_name(), Some(&exe), &self.raw.to_string(), std::time::Duration::from_secs(3));
            // (once more: the pipe may be with somebody else this moment)
            ask().or_else(|_| ask()).is_ok_and(|a| a == "yes")
        }
        #[cfg(not(windows))]
        false
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Want {
    Word(BridgeMsg),
    Files(Vec<String>),
    /// "on", "everyone", "refresh", "pair", "forget": what the user presses on FoolMoon's device page.
    Do(String),
}

/// The wishes waiting in `file`, without those older than [`WISH_LIFE`] (MoonFiles was closed then: an answer an hour late is worse
/// than none) and without what makes no sense. Pure.
pub fn wishes(file: &serde_json::Map<String, Value>, now: u64) -> Vec<Wish> {
    let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    file.get("words")
        .and_then(Value::as_array)
        .map(|a| a.as_slice())
        .unwrap_or_default()
        .iter()
        .filter(|w| now.saturating_sub(w["at"].as_u64().unwrap_or(0)) < WISH_LIFE)
        .filter_map(|w| {
            let what = if let Some(m) = w.get("msg") {
                let m: BridgeMsg = serde_json::from_value(m.clone()).ok()?;
                m.check().ok()?;
                Want::Word(m)
            } else if let Some(f) = w.get("files").and_then(Value::as_array) {
                Want::Files(f.iter().filter_map(|p| p.as_str().map(String::from)).collect())
            } else {
                Want::Do(w.get("do")?.as_str()?.to_string())
            };
            Some(Wish { id: s(w, "id"), peer: s(w, "peer"), what, raw: w.clone() })
        })
        .collect()
}

/// Whether FoolMoon follows `phone.json` now, and shows on the notch what is asked there.
pub fn notch_listens() -> bool {
    std::fs::read(foolmoon_core::shared::path("phone-out.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| v["listens"].as_u64())
        .is_some_and(|p| rf_win::alive::alive(p as u32))
}

/// How long a wish is worth granting, ms.
const WISH_LIFE: u64 = 60_000;

/// How the notch's wishes went: the newest twenty, by their ids. Pure.
pub fn with_answer(mut m: serde_json::Map<String, Value>, id: &str, error: Option<&str>, now: u64) -> serde_json::Map<String, Value> {
    let mut list: Vec<Value> = m.get("answers").and_then(Value::as_array).cloned().unwrap_or_default();
    list.insert(0, json!({ "id": id, "ok": error.is_none(), "error": error, "at": now }));
    list.truncate(20);
    m.insert("answers".into(), list.into());
    m
}

/// Changes the shared `phone.json`, in the background and in order.
pub fn keep(change: impl FnOnce(serde_json::Map<String, Value>) -> serde_json::Map<String, Value> + Send + 'static) {
    keep_in("phone.json", change);
}

fn keep_in(file: &'static str, change: impl FnOnce(serde_json::Map<String, Value>) -> serde_json::Map<String, Value> + Send + 'static) {
    type Job = Box<dyn FnOnce() + Send>;
    static LINE: std::sync::LazyLock<std::sync::mpsc::Sender<Job>> = std::sync::LazyLock::new(|| {
        let (tx, rx) = std::sync::mpsc::channel::<Job>();
        let _ = std::thread::Builder::new().name("phone-file".into()).spawn(move || {
            for job in rx {
                job();
            }
        });
        tx
    });
    let _ = LINE.send(Box::new(move || {
        let _ = foolmoon_core::shared::update(&foolmoon_core::shared::path(file), |m| {
            let before = m.clone();
            *m = change(std::mem::take(m));
            *m != before
        });
    }));
}

/// What is left of a pixel and of a wheel's unit between two events (a slow finger moves by less than one).
static REST: Mutex<[f32; 4]> = Mutex::new([0.0; 4]);
/// The buttons a phone holds down (dragging): let go when it leaves.
static HELD: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// `v` and what was left over, as whole units; the rest stays in `rest`. Pure.
pub fn whole(v: f32, rest: &mut f32) -> i32 {
    let t = v + *rest;
    let w = t.trunc();
    *rest = t - w;
    w as i32
}

/// The touchpad and keyboard of the paired phone, or the mouse and keyboard of the PC beside this one, on the crate's own thread (the pointer must not wait for a window being drawn).
pub fn remote(peer: &str, e: rf_nearby::RemoteEvent) {
    use rf_nearby::RemoteEvent as E;
    use rf_win::remote_input as input;
    if !matches!(e, E::Enter { .. } | E::Exit) && !crate::beside::welcome(peer) {
        return;
    }
    match e {
        E::Move { x, y } => {
            let mut r = REST.lock().unwrap_or_else(|e| e.into_inner());
            let (dx, dy) = (whole(x, &mut r[0]), whole(y, &mut r[1]));
            drop(r);
            let dragging = !HELD.lock().unwrap_or_else(|e| e.into_inner()).is_empty();
            if crate::beside::moves(peer, (dx, dy), dragging) {
                input::move_by(dx, dy);
            } else {
                remote_over();
            }
        }
        E::Scroll { x, y } => {
            let mut r = REST.lock().unwrap_or_else(|e| e.into_inner());
            let (dx, dy) = (whole(x * 120.0, &mut r[2]), whole(y * 120.0, &mut r[3]));
            drop(r);
            input::wheel(dx, dy);
        }
        E::Click { button, times } => {
            for _ in 0..times {
                input::button(&button, true);
                input::button(&button, false);
            }
        }
        E::Hold { button, down } => {
            let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
            held.retain(|b| *b != button);
            input::button(&button, down);
            if down {
                held.push(button);
            }
        }
        E::Text { text } => input::text(&text),
        E::Key { key } => input::press(&key),
        E::Enter { side, at } => crate::beside::enter(peer, &side, at),
        E::Exit => remote_over(),
        E::Code { vk, scan, ext, down } => crate::beside::code(vk, scan, ext, down),
    }
}

/// The phone let go of the touchpad, or the other PC's pointer went home (or one of them left the network): no button and no key
/// stays pressed here.
pub fn remote_over() {
    crate::beside::let_go();
    for b in std::mem::take(&mut *HELD.lock().unwrap_or_else(|e| e.into_inner())) {
        rf_win::remote_input::button(&b, false);
    }
}

/// The keys a command of the remote control presses (virtual-key codes). Pure.
pub fn keys_of(command: &str) -> Option<u16> {
    Some(match command {
        "play_pause" => 0xB3,
        "next" => 0xB0,
        "previous" => 0xB1,
        "volume_up" => 0xAF,
        "volume_down" => 0xAE,
        "mute" => 0xAD,
        // a presentation goes on with Page Down and back with Page Up (PowerPoint, the browsers, the PDF viewers)
        "slide_next" => 0x22,
        "slide_previous" => 0x21,
        _ => return None,
    })
}

/// The most of a note that goes on one command line (Windows takes 32,767 characters, and quotes and line ends weigh double).
const NOTE_PIECE: usize = 12_000;

/// `text` in pieces of at most `most` characters, each ending at a line's or a word's end where there is one. Pure.
pub fn pieces(text: &str, most: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some((end, _)) = rest.char_indices().nth(most) {
        let cut = rest[..end].rfind('\n').or_else(|| rest[..end].rfind(' ')).filter(|c| *c > end / 2).unwrap_or(end);
        out.push(rest[..cut].to_string());
        rest = rest[cut..].trim_start_matches(['\n', ' ']);
    }
    if !rest.trim().is_empty() {
        out.push(rest.to_string());
    }
    out
}

/// Sends a note to MoonNotes through the launcher, a long one in pieces. Without a launcher that takes it, it is kept as a text file in
/// `folder`, so nothing that was said is lost. Blocking.
pub fn to_notes(from: &str, at: &str, text: &str, folder: &std::path::Path) {
    let exe = foolmoon_core::apps::find("launcher").map(|a| std::path::PathBuf::from(a.exe)).filter(|e| e.is_file());
    let taken = exe.is_some_and(|exe| {
        pieces(text, NOTE_PIECE).iter().all(|p| {
            // (one after another, so they stand in order)
            std::process::Command::new(&exe).args(["--note", from, at, p]).status().inspect_err(|e| log::warn!("MoonNotes: could not send a note: {e}")).is_ok_and(|s| s.success())
        })
    });
    if !taken {
        let _ = std::fs::create_dir_all(folder);
        let name = format!("{} {}", crate::t!("Not"), foolmoon_core::shared::now_ms());
        if let Err(e) = std::fs::write(folder.join(format!("{name}.txt")), text) {
            log::warn!("a note could not be kept: {e}");
        }
    }
}

/// Takes a word from the paired device `peer`, called `name` (on the UI thread).
pub fn take(peer: &str, name: &str, msg: BridgeMsg, cx: &mut App) {
    let now = foolmoon_core::shared::now_ms();
    match &msg {
        BridgeMsg::Battery { .. } | BridgeMsg::Notify { .. } | BridgeMsg::Gone { .. } | BridgeMsg::Media { .. } => {
            let (peer, name) = (peer.to_string(), name.to_string());
            // (its app may have just started again: it learns how this PC looks)
            if matches!(msg, BridgeMsg::Battery { .. }) {
                crate::ferry::tell_look(Some(std::slice::from_ref(&peer)), cx);
            }
            keep(move |m| with_word(m, &peer, &name, &msg, now));
        }
        BridgeMsg::Say { .. } | BridgeMsg::Allow { .. } => {
            if notch_listens() {
                let (peer, name) = (peer.to_string(), name.to_string());
                keep(move |m| with_word(m, &peer, &name, &msg, now));
            } else {
                // MoonAgent lives in FoolMoon: the phone need not wait for an answer that cannot come
                crate::ferry::say(peer, BridgeMsg::Tell { key: String::new(), title: crate::t!("FoolMoon bu bilgisayarda çalışmıyor").to_string(), body: String::new(), kind: "answer".into() }, cx);
            }
        }
        BridgeMsg::Icon { pkg, data } => {
            let (pkg, data) = (pkg.clone(), data.clone());
            keep_in("phone-icons.json", move |m| with_icon(m, &pkg, &data, now));
        }
        BridgeMsg::Open { url } => cx.open_url(url),
        // words to a phone: this is a PC
        BridgeMsg::Reply { .. } | BridgeMsg::Act { .. } | BridgeMsg::Dismiss { .. } | BridgeMsg::Ring { .. } | BridgeMsg::Player { .. } | BridgeMsg::Look { .. } | BridgeMsg::Tell { .. } | BridgeMsg::Here => {}
        BridgeMsg::Clip { text } => {
            *FROM_PHONE.lock().unwrap_or_else(|e| e.into_inner()) = text.clone();
            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        }
        BridgeMsg::Command { name } => press(name),
        // the other PC was put beside this one: this one learns where, unless its user has put another there
        BridgeMsg::Beside { side } => {
            let all = &cx.global::<crate::settings::Settings>().ferry_beside;
            if side.is_empty() || all.get(side).is_none_or(|d| d == peer) {
                let new = crate::beside::placed(all.clone(), peer, side);
                if new != *all {
                    crate::settings::update(cx, |s| s.ferry_beside = new);
                }
            }
        }
        BridgeMsg::Note { text } => {
            // into MoonNotes through the launcher, as "Send to MoonNotes" does, with the phone's name as the source
            let (text, name) = (text.clone(), name.to_string());
            let folder = crate::ferry::inbox_of(cx.global::<crate::settings::Settings>());
            std::thread::spawn(move || to_notes("phone", &name, &text, &folder));
        }
        BridgeMsg::Download { url } => {
            let dir = crate::moonget::download_folder(&crate::settings::Settings::load()).or_else(dirs_downloads);
            if let Some(dir) = dir {
                crate::moonget::download(url.clone(), dir, cx);
            }
        }
    }
}

fn dirs_downloads() -> Option<std::path::PathBuf> {
    std::env::var_os("USERPROFILE").map(|h| std::path::PathBuf::from(h).join("Downloads"))
}

/// The phone's own press of a key (the user's, on the phone): one `SendInput`, down and up together.
fn press(command: &str) {
    if command == "lock" {
        #[cfg(windows)]
        let _ = std::process::Command::new("rundll32.exe").args(["user32.dll,LockWorkStation"]).spawn();
        return;
    }
    if let Some(vk) = keys_of(command) {
        use rf_win::dock::triggers::{KeyStep, send};
        let _ = send(&[KeyStep { vk, up: false }, KeyStep { vk, up: true }]);
    }
}

/// Whether text copied here goes to the phone: not what just came from it, not nothing, not too much. Pure but for the memory of
/// the last text from the phone.
pub fn goes_to_phone(text: &str) -> bool {
    !text.trim().is_empty() && text.len() <= 64 << 10 && *FROM_PHONE.lock().unwrap_or_else(|e| e.into_inner()) != text
}

/// Whether the program that copied says it is nobody else's business, as password managers do: such text stays on this PC.
#[cfg(windows)]
fn secret() -> bool {
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW};
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows::core::w;
    unsafe {
        let there = |name| {
            let f = RegisterClipboardFormatW(name);
            (f != 0 && IsClipboardFormatAvailable(f).is_ok()).then_some(f)
        };
        if there(w!("ExcludeClipboardContentFromMonitorProcessing")).is_some() || there(w!("Clipboard Viewer Ignore")).is_some() {
            return true;
        }
        // these two hold a number: 0 is "no"
        let marks = [there(w!("CanUploadToCloudClipboard")), there(w!("CanIncludeInClipboardHistory"))];
        if marks == [None, None] {
            return false;
        }
        // (one that cannot be read is taken as "no")
        if OpenClipboard(None).is_err() {
            return true;
        }
        let no = marks.into_iter().flatten().any(|f| {
            let Ok(h) = GetClipboardData(f) else { return true };
            let h = HGLOBAL(h.0);
            let p = GlobalLock(h) as *const u8;
            let bytes = if p.is_null() { &[][..] } else { std::slice::from_raw_parts(p, GlobalSize(h)) };
            let no = says_no(bytes);
            let _ = GlobalUnlock(h);
            no
        });
        let _ = CloseClipboard();
        no
    }
}

/// The number behind such a mark: 0 is "keep it here", and so is anything that is no number. Pure.
fn says_no(mark: &[u8]) -> bool {
    mark.first_chunk::<4>().is_none_or(|b| u32::from_le_bytes(*b) == 0)
}

/// Watches the clipboard's change count (one cheap call a second, no window and no hook) and calls `copied` on the UI thread when
/// something new was copied here.
pub fn follow_clipboard(cx: &mut App, mut copied: impl FnMut(String, &mut App) + 'static) {
    #[cfg(windows)]
    cx.spawn(async move |cx| {
        use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;
        let mut last = unsafe { GetClipboardSequenceNumber() };
        loop {
            cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
            let now = unsafe { GetClipboardSequenceNumber() };
            if now == last {
                continue;
            }
            last = now;
            if secret() {
                continue;
            }
            cx.update(|cx| {
                if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text())
                    && goes_to_phone(&text)
                {
                    copied(text, cx);
                }
            });
        }
    })
    .detach();
    #[cfg(not(windows))]
    let _ = (cx, copied);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_note_is_sent_in_pieces_and_nothing_is_lost() {
        assert_eq!(pieces("kısa not", 100), ["kısa not"]);
        let long = "çok uzun bir satır\n".repeat(4000);
        let p = pieces(&long, 12_000);
        assert!(p.len() > 5 && p.iter().all(|p| p.chars().count() <= 12_000));
        assert_eq!(p.join("\n").trim_end(), long.trim_end());
        assert_eq!(pieces(&"x".repeat(25), 10).len(), 3, "one long word is cut");
    }

    #[test]
    fn what_opens_this_pc_needs_the_launchers_word() {
        let w = |w: Value| wishes(json!({ "words": [w] }).as_object().unwrap(), 10).remove(0).needs_proof();
        for yes in ["on", "everyone", "remote_on", "clips_on", "pair", "yes:pair-a", "beside:left"] {
            assert!(w(json!({ "at": 1, "do": yes })), "{yes}");
        }
        assert!(w(json!({ "at": 1, "files": ["C:/a"] })) && w(json!({ "at": 1, "msg": { "type": "ring", "on": true } })));
        for no in ["refresh", "remote_off", "no:pair-a", "off"] {
            assert!(!w(json!({ "at": 1, "do": no })), "{no}");
        }
    }

    #[test]
    fn what_a_password_manager_marks_stays_here() {
        assert!(says_no(&[0, 0, 0, 0]) && says_no(&[]) && says_no(&[1]));
        assert!(!says_no(&[1, 0, 0, 0]) && !says_no(&[0, 1, 0, 0, 9]));
    }

    #[test]
    fn the_battery_and_the_newest_notifications_are_kept_for_the_family() {
        let mut m = serde_json::Map::new();
        let note = |key: String, title: String| BridgeMsg::Notify { app: "WhatsApp".into(), title, body: String::new(), key, reply: true, actions: vec!["Okundu".into()], kind: "chat".into() };
        m = with_word(m, "p1", "Pixel", &BridgeMsg::Battery { percent: 41, charging: true }, 5);
        for n in 0..(NOTES + 3) {
            m = with_word(m, "p1", "Pixel", &note(format!("k{n}"), format!("t{n}")), 10 + n as u64);
        }
        assert_eq!(m["battery"], json!({ "percent": 41, "charging": true, "at": 5 }));
        let notes = m["notes"].as_array().unwrap();
        assert_eq!(notes.len(), NOTES);
        assert_eq!(notes[0]["title"], format!("t{}", NOTES + 2));
        assert_eq!(m["name"], "Pixel");
        // the same chat again: one entry, the newest words first
        let last = format!("k{}", NOTES + 1);
        m = with_word(m, "p1", "Pixel", &note(last.clone(), "yeni".into()), 99);
        let notes = m["notes"].as_array().unwrap();
        assert_eq!((notes.len(), notes[0]["title"].as_str()), (NOTES, Some("yeni")));
        // read on the phone: gone here; another phone's key of the same name stays
        m = with_word(m, "p2", "Tablet", &BridgeMsg::Gone { key: last.clone() }, 100);
        assert_eq!(m["notes"].as_array().unwrap().len(), NOTES);
        m = with_word(m, "p1", "Pixel", &BridgeMsg::Gone { key: last }, 100);
        assert_eq!(m["notes"].as_array().unwrap().len(), NOTES - 1);
        assert_eq!(m["batteries"]["p1"]["percent"], 41);
        // music: there while it is, gone with an empty title
        m = with_word(m, "p1", "Pixel", &BridgeMsg::Media { title: "Şarkı".into(), artist: "Biri".into(), playing: true, cover: "/9j/4AAQ".into() }, 101);
        assert_eq!((m["media"]["title"].as_str(), m["media"]["cover"].as_str()), (Some("Şarkı"), Some("/9j/4AAQ")));
        m = with_word(m, "p1", "Pixel", &BridgeMsg::Media { title: String::new(), artist: String::new(), playing: false, cover: String::new() }, 102);
        assert!(m["media"].is_null());
        // what is said to MoonAgent waits for FoolMoon, each once, the newest first
        m = with_word(m, "p1", "Pixel", &BridgeMsg::Say { text: "10 dakikalık sayaç kur".into() }, 200);
        m = with_word(m, "p1", "Pixel", &BridgeMsg::Allow { key: "moon-3".into(), yes: true }, 200);
        assert_eq!(m["said"], json!([{ "peer": "p1", "phone": "Pixel", "at": 201, "key": "moon-3", "yes": true }, { "peer": "p1", "phone": "Pixel", "at": 200, "text": "10 dakikalık sayaç kur" }]));
    }

    #[test]
    fn the_phone_wears_the_look_only_when_it_is_whole() {
        let t = json!({ "tokens": { "light": false, "accent": "#db3036", "ink1": "#ffffff", "hi": "#ffffffc9", "warn": 5 } });
        let Some(BridgeMsg::Look { light, colors }) = look(&t) else { panic!() };
        assert_eq!((light, colors.len(), colors["accent"].as_str()), (false, 2, "#db3036"));
        assert!(look(&json!({})).is_none() && look(&json!({ "tokens": { "light": true, "accent": "url(x)" } })).is_none());
    }

    #[test]
    fn the_notchs_wishes_are_taken_while_they_are_fresh_and_make_sense() {
        let f = json!({ "words": [
            { "id": "a", "peer": "p1", "at": 100_000, "msg": { "type": "reply", "key": "k", "text": "geliyorum" } },
            { "id": "old", "peer": "p1", "at": 10_000, "msg": { "type": "ring", "on": true } },
            { "id": "bad", "peer": "p1", "at": 100_000, "msg": { "type": "reply", "key": "", "text": "x" } },
            { "id": "f", "peer": "p2", "at": 100_000, "files": ["C:/a.txt"] },
            { "id": "d", "at": 100_000, "do": "on" },
        ] });
        let got = wishes(f.as_object().unwrap(), 110_000);
        assert_eq!(got.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(), ["a", "f", "d"]);
        assert_eq!(got[0].what, Want::Word(BridgeMsg::Reply { key: "k".into(), text: "geliyorum".into() }));
        assert_eq!(got[2], Wish { id: "d".into(), peer: String::new(), raw: got[2].raw.clone(), what: Want::Do("on".into()) });
        assert!(wishes(&serde_json::Map::new(), 0).is_empty());
        let m = with_answer(serde_json::Map::new(), "a", Some("did not answer"), 5);
        assert_eq!(m["answers"][0], json!({ "id": "a", "ok": false, "error": "did not answer", "at": 5 }));
    }

    #[test]
    fn a_slow_finger_still_moves_the_pointer_and_every_known_key_is_pressed() {
        let mut rest = 0.0;
        assert_eq!((0..10).map(|_| whole(0.4, &mut rest)).sum::<i32>(), 4);
        rest = 0.0;
        assert_eq!((0..10).map(|_| whole(-0.4, &mut rest)).sum::<i32>(), -4);
        for k in rf_nearby::REMOTE_KEYS {
            assert!(rf_win::remote_input::vk_of(k).is_some(), "{k}");
        }
    }

    #[test]
    fn the_oldest_icon_goes_when_there_are_too_many() {
        let mut m = serde_json::Map::new();
        for n in 0..(ICONS + 2) {
            m = with_icon(m, &format!("app{n}"), "iVBORw0KGgo", n as u64);
        }
        assert_eq!(m.len(), ICONS);
        assert!(!m.contains_key("app0") && m.contains_key("app5"));
    }

    #[test]
    fn only_the_remote_controls_keys_are_pressed_and_what_came_from_the_phone_does_not_go_back() {
        assert_eq!(keys_of("play_pause"), Some(0xB3));
        assert_eq!(keys_of("slide_next"), Some(0x22));
        assert_eq!(keys_of("shutdown"), None);
        assert_eq!(keys_of("lock"), None, "locking is not a key");
        *FROM_PHONE.lock().unwrap() = "from the phone".into();
        assert!(!goes_to_phone("from the phone"));
        assert!(goes_to_phone("copied here"));
        assert!(!goes_to_phone("   "));
    }
}

/// The link the PC's QR code carries for the phone's camera (`rf_nearby_mobile::pair_link` reads it). Pure.
pub fn pair_link(address: &str, id: &str, name: &str) -> String {
    let esc = |s: &str| {
        s.bytes()
            .map(|b| if b.is_ascii_alphanumeric() || b"-_.".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
            .collect::<String>()
    };
    format!("foolmoon://pair?a={}&id={}&n={}", esc(address), esc(id), esc(name))
}

/// This PC's address in the home network: the one the default route leaves by (a UDP "connect" only looks the route up; nothing is
/// sent).
pub fn lan_address() -> Option<std::net::IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_unspecified() && !ip.is_loopback()).then_some(ip)
}

/// The QR code of `text` as rows of dark (true) and light modules, with the quiet zone. Pure.
pub fn qr_rows(text: &str) -> Option<Vec<Vec<bool>>> {
    let code = qrcode::QrCode::new(text.as_bytes()).ok()?;
    let w = code.width();
    let colors = code.to_colors();
    let quiet = 2;
    let side = w + quiet * 2;
    Some(
        (0..side)
            .map(|y| {
                (0..side)
                    .map(|x| x >= quiet && y >= quiet && x < w + quiet && y < w + quiet && colors[(y - quiet) * w + (x - quiet)] == qrcode::Color::Dark)
                    .collect()
            })
            .collect(),
    )
}

/// The QR code drawn with plain boxes, `module` px each, black on white whatever the theme (cameras read that best).
pub fn qr_element(rows: &[Vec<bool>], module: f32) -> gpui_kit::AnyElement {
    use gpui_kit::{IntoElement, ParentElement, Styled, div, px, rgb};
    div()
        .bg(rgb(0xffffff))
        .rounded(px(10.0))
        .p(px(module))
        .children(rows.iter().map(|row| {
            div().flex().flex_row().children(row.iter().map(|&dark| div().w(px(module)).h(px(module)).when_dark(dark)))
        }))
        .into_any_element()
}

trait WhenDark {
    fn when_dark(self, dark: bool) -> Self;
}

impl WhenDark for gpui_kit::Div {
    fn when_dark(self, dark: bool) -> Self {
        use gpui_kit::{Styled, rgb};
        if dark { self.bg(rgb(0x000000)) } else { self }
    }
}

#[cfg(test)]
mod qr_tests {
    use super::*;

    #[test]
    fn the_qr_carries_an_escaped_link_and_is_square_with_its_quiet_zone() {
        let link = pair_link("192.168.1.20:51234", "abc-12", "Özer PC");
        assert_eq!(link, "foolmoon://pair?a=192.168.1.20%3A51234&id=abc-12&n=%C3%96zer%20PC");
        let rows = qr_rows(&link).unwrap();
        assert!(rows.iter().all(|r| r.len() == rows.len()));
        assert!(!rows[0].iter().any(|&d| d), "the quiet zone is light");
        assert!(rows[2][2], "a finder pattern's corner is dark");
    }
}
