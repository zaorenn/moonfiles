//! Ay Köprüsü, the PC side: what a paired phone tells this PC through Ferry (`rf_nearby::BridgeMsg`), handed to the family.
//!
//! * the battery: in the shared `phone.json`, where the dock and the notch read it;
//! * a notification: the newest twenty in `phone.json`, which the launcher's notch shows (held during a focus session);
//! * copied text: this PC's clipboard (and what is copied here goes to the phone: [`follow_clipboard`]);
//! * a command of the remote control: the media keys, the volume, the slides, locking the PC; nothing else exists;
//! * "PC'de indir": MoonGet downloads the address into the download folder.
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

/// The shared file with this word in it. Pure.
pub fn with_word(mut m: serde_json::Map<String, Value>, name: &str, msg: &BridgeMsg, now: u64) -> serde_json::Map<String, Value> {
    m.insert("name".into(), name.into());
    m.insert("at".into(), now.into());
    match msg {
        BridgeMsg::Battery { percent, charging } => {
            m.insert("battery".into(), json!({ "percent": percent, "charging": charging, "at": now }));
        }
        BridgeMsg::Notify { app, title, body } => {
            let mut notes: Vec<Value> = m.get("notes").and_then(Value::as_array).cloned().unwrap_or_default();
            notes.insert(0, json!({ "app": app, "title": title, "body": body, "at": now }));
            notes.truncate(NOTES);
            m.insert("notes".into(), notes.into());
        }
        _ => {}
    }
    m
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

/// Takes a word from the paired phone `name` (on the UI thread).
pub fn take(name: &str, msg: BridgeMsg, cx: &mut App) {
    match &msg {
        BridgeMsg::Battery { .. } | BridgeMsg::Notify { .. } => {
            let now = foolmoon_core::shared::now_ms();
            let name = name.to_string();
            std::thread::spawn(move || {
                let _ = foolmoon_core::shared::update(&foolmoon_core::shared::path("phone.json"), |m| {
                    *m = with_word(std::mem::take(m), &name, &msg, now);
                    true
                });
            });
        }
        BridgeMsg::Clip { text } => {
            *FROM_PHONE.lock().unwrap_or_else(|e| e.into_inner()) = text.clone();
            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        }
        BridgeMsg::Command { name } => press(name),
        BridgeMsg::Note { text } => {
            // into MoonNotes through the launcher, as "Send to MoonNotes" does, with the phone's name as the source
            let (text, name) = (text.clone(), name.to_string());
            std::thread::spawn(move || {
                let Some(exe) = foolmoon_core::apps::find("launcher").map(|a| std::path::PathBuf::from(a.exe)).filter(|e| e.is_file()) else { return };
                if let Err(e) = std::process::Command::new(&exe).args(["--note", "phone", &name, &text]).spawn() {
                    log::warn!("MoonNotes: could not send the phone's note: {e}");
                }
            });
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
    fn the_battery_and_the_newest_notifications_are_kept_for_the_family() {
        let mut m = serde_json::Map::new();
        m = with_word(m, "Pixel", &BridgeMsg::Battery { percent: 41, charging: true }, 5);
        for n in 0..(NOTES + 3) {
            m = with_word(m, "Pixel", &BridgeMsg::Notify { app: "WhatsApp".into(), title: format!("t{n}"), body: String::new() }, 10 + n as u64);
        }
        assert_eq!(m["battery"], json!({ "percent": 41, "charging": true, "at": 5 }));
        let notes = m["notes"].as_array().unwrap();
        assert_eq!(notes.len(), NOTES);
        assert_eq!(notes[0]["title"], format!("t{}", NOTES + 2));
        assert_eq!(m["name"], "Pixel");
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
