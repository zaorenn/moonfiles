//! The wire protocol (also written down in docs/nearby-protocol.md). One QUIC connection per transfer or pairing. The connecting side
//! opens one bidirectional "control" stream and speaks first; messages on it are frames: a 4-byte big-endian length and that many
//! bytes of JSON. File bytes go on unidirectional streams, one per file, each starting with a `FileHeader` frame.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const PROTOCOL: u32 = 1;
/// The largest frame accepted (an offer of a great many files is the biggest one).
const MAX_FRAME: usize = 64 << 20;
/// The largest hello of a device that is not paired (an offer of some twenty thousand files): with the few connections that may be
/// waiting at once, a stranger cannot make more than this many times that be kept.
pub const MAX_STRANGER: usize = 4 << 20;
/// The largest hello of a paired one.
pub const MAX_KNOWN: usize = MAX_FRAME;
/// How much of a frame is read (and set aside) at a time.
const READ_STEP: usize = 64 << 10;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Hello {
    pub proto: u32,
    /// The sender's device id; checked against the certificate it proved.
    pub id: String,
    pub name: String,
    pub os: String,
    pub purpose: Purpose,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Purpose {
    Send { items: Vec<Item> },
    /// Pairing as it was before [`Purpose::Meet`]; not taken any more.
    Pair,
    /// Pairing: the seal of the asking side's secret (`transfer::agree`).
    Meet { seal: String },
    /// A speed test: no file, no question; see `transfer::speed_serve`.
    Speed,
    /// Ay Köprüsü: one short word between paired devices (a phone and its PC); only from a trusted device, never asked. See
    /// `transfer::bridge_serve`.
    Bridge { msg: BridgeMsg },
    /// The phone as this PC's touchpad and keyboard: after the answer, [`RemoteEvent`] frames on the control stream until it ends.
    /// Only from a trusted device, and only while this device's user allows it (`Nearby::set_remote`).
    Remote,
}

/// The remote control's commands: what a paired phone may ask its PC to do. Nothing else is ever run.
pub const COMMANDS: [&str; 9] = ["play_pause", "next", "previous", "volume_up", "volume_down", "mute", "slide_next", "slide_previous", "lock"];

/// What a PC may ask of its paired phone's music.
pub const PLAYER: [&str; 3] = ["play_pause", "next", "previous"];
/// What a notification is, when it is more than a line of text.
const KINDS: [&str; 3] = ["", "chat", "call"];
/// What a word of [`BridgeMsg::Tell`] is about.
pub const NEWS: [&str; 7] = ["", "timer", "download", "agent", "call", "ask", "answer"];
/// The colours of a look that go to the phone, as FoolMoon's shared theme calls them.
pub const COLORS: [&str; 14] = ["canvas", "stone", "raise", "sunk", "float", "ink1", "ink2", "ink3", "line", "rim", "accent", "accentInk", "onAccent", "ok"];
/// Buttons of a notification that are passed on.
pub const MAX_ACTIONS: usize = 4;

/// What paired devices tell each other (Ay Köprüsü).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum BridgeMsg {
    /// Copied on one device: the other's clipboard takes it.
    Clip { text: String },
    /// The phone's battery, for the PC's dock.
    Battery { percent: u8, charging: bool },
    /// A notification that came to the phone, for the PC's notch.
    Notify {
        app: String,
        title: String,
        body: String,
        /// What the phone knows it by: an answer, a button or "seen" names it. Empty from an older app: it can only be read.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        key: String,
        /// It takes a written answer ([`BridgeMsg::Reply`]).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        reply: bool,
        /// Its buttons' words, in order ([`BridgeMsg::Act`]).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        actions: Vec<String>,
        /// "chat", "call" (it rings until [`BridgeMsg::Gone`]) or empty.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        kind: String,
    },
    /// An app's icon, told once before its first notification: a small PNG or WebP in base64. `pkg` is the app's own name, which
    /// is also the second part of its notifications' keys (`0|com.whatsapp|…`).
    Icon { pkg: String, data: String },
    /// The notification went away on the device it came to: read there, or taken back.
    Gone { key: String },
    /// What the phone plays, or to the phone: what the PC plays; an empty title: nothing.
    Media {
        title: String,
        artist: String,
        playing: bool,
        /// Its cover, a small JPEG in base64; empty from an older app and for a song without one.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        cover: String,
    },
    /// To the phone: writes this answer to the notification.
    Reply { key: String, text: String },
    /// To the phone: presses the notification's button.
    Act { key: String, index: u8 },
    /// To the phone: the notification was seen here; it goes there too.
    Dismiss { key: String },
    /// To the phone: rings it aloud so it can be found (or stops).
    Ring { on: bool },
    /// To the phone: one of [`PLAYER`] for what it plays.
    Player { name: String },
    /// A page to go on with on the other device.
    Open { url: String },
    /// "I am here, at the address this came from": for a network that does not pass the announcements on.
    Here,
    /// One of [`COMMANDS`].
    Command { name: String },
    /// "PC'de indir": the PC downloads it (MoonGet) instead of the phone.
    Download { url: String },
    /// A quick note written on the phone: it goes into MoonNotes on the PC.
    Note { text: String },
    /// Between PCs: "I stand at this side of you" (one of [`SIDES`]; empty: at none any more), so the pointer finds its way in both
    /// directions after one of them was told.
    Beside { side: String },
    /// To the phone: how this PC looks now, for the phone to wear the same: colours ("#rrggbb", "#rrggbbaa") by [`COLORS`].
    Look { light: bool, colors: BTreeMap<String, String> },
    /// To the phone: something there that its user may be waiting for ([`NEWS`]). "ask" waits for [`BridgeMsg::Allow`] until
    /// [`BridgeMsg::Gone`] names its key.
    Tell { key: String, title: String, body: String, kind: String },
    /// From the phone: said to MoonAgent on the PC. Like the touchpad, only where the PC's user allows it.
    Say { text: String },
    /// From the phone: the answer to a [`BridgeMsg::Tell`] that asks. Allowed as [`BridgeMsg::Say`] is.
    Allow { key: String, yes: bool },
}

impl BridgeMsg {
    /// Whether it makes this device do things, as its touchpad and keyboard do: taken only while the user allows that.
    pub fn steers(&self) -> bool {
        matches!(self, BridgeMsg::Say { .. } | BridgeMsg::Allow { .. })
    }

    /// Whether it may be taken: sizes kept small, only the known commands, only web addresses. Pure.
    pub fn check(&self) -> Result<(), &'static str> {
        match self {
            BridgeMsg::Clip { text } | BridgeMsg::Note { text } if text.trim().is_empty() || text.len() > 64 << 10 => Err("the text is empty or too long"),
            BridgeMsg::Battery { percent, .. } if *percent > 100 => Err("no such battery level"),
            BridgeMsg::Notify { app, title, body, key, actions, kind, .. }
                if app.len() > 100
                    || title.len() > 400
                    || body.len() > 4000
                    || (title.is_empty() && body.is_empty())
                    || key.len() > MAX_KEY
                    || actions.len() > MAX_ACTIONS
                    || actions.iter().any(|a| a.trim().is_empty() || a.len() > 80)
                    || !KINDS.contains(&kind.as_str()) =>
            {
                Err("the notification is empty or too long")
            }
            BridgeMsg::Icon { pkg, data } if !is_package(pkg) || data.len() > 24 << 10 || !(data.starts_with("iVBORw0KGgo") || data.starts_with("UklGR")) || !is_base64(data) => {
                Err("not an icon")
            }
            BridgeMsg::Gone { key } | BridgeMsg::Dismiss { key } | BridgeMsg::Act { key, .. } | BridgeMsg::Reply { key, .. } if key.is_empty() || key.len() > MAX_KEY => Err("which notification?"),
            BridgeMsg::Act { index, .. } if usize::from(*index) >= MAX_ACTIONS => Err("no such button"),
            BridgeMsg::Reply { text, .. } if text.trim().is_empty() || text.len() > 8 << 10 => Err("the answer is empty or too long"),
            BridgeMsg::Media { title, artist, .. } if title.len() > 400 || artist.len() > 400 => Err("the song's name is too long"),
            BridgeMsg::Media { cover, .. } if !cover.is_empty() && (cover.len() > 48 << 10 || !cover.starts_with("/9j/") || !is_base64(cover)) => Err("not a cover"),
            BridgeMsg::Look { colors, .. } if colors.iter().any(|(k, v)| !COLORS.contains(&k.as_str()) || !is_color(v)) => Err("not a look"),
            BridgeMsg::Tell { key, title, body, kind } if key.len() > MAX_KEY || title.trim().is_empty() || title.len() > 400 || body.len() > 4000 || !NEWS.contains(&kind.as_str()) => Err("the news is empty or too long"),
            BridgeMsg::Say { text } if text.trim().is_empty() || text.len() > 4000 => Err("the text is empty or too long"),
            BridgeMsg::Allow { key, .. } if key.is_empty() || key.len() > MAX_KEY => Err("which question?"),
            BridgeMsg::Command { name } if !COMMANDS.contains(&name.as_str()) => Err("unknown command"),
            BridgeMsg::Beside { side } if !side.is_empty() && !SIDES.contains(&side.as_str()) => Err("no such side"),
            BridgeMsg::Player { name } if !PLAYER.contains(&name.as_str()) => Err("unknown command"),
            BridgeMsg::Download { url } | BridgeMsg::Open { url } => {
                let l = url.to_ascii_lowercase();
                if url.len() > 4096 || !(l.starts_with("https://") || l.starts_with("http://")) || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
                    Err("not a web address")
                } else {
                    Ok(())
                }
            }
            _ => Ok(()),
        }
    }
}

fn is_base64(s: &str) -> bool {
    s.bytes().all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b))
}

/// "#db3036" or "#db303624".
fn is_color(s: &str) -> bool {
    s.strip_prefix('#').is_some_and(|h| matches!(h.len(), 6 | 8) && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn is_package(s: &str) -> bool {
    !s.is_empty() && s.len() <= 200 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

/// Android's own names for a notification are long (package, tag, user).
const MAX_KEY: usize = 512;

/// The buttons and keys a remote may press.
pub const REMOTE_KEYS: [&str; 15] = ["enter", "backspace", "escape", "tab", "space", "left", "right", "up", "down", "home", "end", "page_up", "page_down", "delete", "win"];
/// ("x1", "x2": the two at a mouse's side.)
pub const REMOTE_BUTTONS: [&str; 5] = ["left", "right", "middle", "x1", "x2"];
/// The sides of a desktop another one can stand at.
pub const SIDES: [&str; 4] = ["left", "right", "top", "bottom"];

/// What a phone's touchpad and keyboard say, or those of the PC beside this one, one frame each.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "e", rename_all = "lowercase")]
pub enum RemoteEvent {
    /// The pointer goes this far, in the PC's pixels.
    Move { x: f32, y: f32 },
    /// The wheel, in notches (parts of one too); `y` upwards.
    Scroll { x: f32, y: f32 },
    /// One of [`REMOTE_BUTTONS`], `times` clicks.
    Click { button: String, times: u8 },
    /// Holds or lets go of a button (dragging).
    Hold { button: String, down: bool },
    /// Written text.
    Text { text: String },
    /// One of [`REMOTE_KEYS`].
    Key { key: String },
    /// The pointer of the PC beside this one wants to come in at `side` of this desktop, `at` (0 to 1) of the way along it. Answered
    /// with [`RemoteWord::Here`].
    Enter { side: String, at: f32 },
    /// It went home without being sent (the keys for it were pressed there): nothing it held stays pressed.
    Exit,
    /// A key of that PC's keyboard as Windows knows it, pressed or let go.
    Code { vk: u16, scan: u16, #[serde(default)] ext: bool, down: bool },
}

/// What the controlled device says back over the same connection.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "w", rename_all = "lowercase")]
pub enum RemoteWord {
    /// The pointer that asked to come in is in: from now on the mouse and the keyboard are this device's.
    Here,
    /// It was pushed out over the side it came in at, `at` (0 to 1) of the way along it.
    Leave { at: f32 },
}

impl RemoteWord {
    pub fn ok(&self) -> bool {
        match self {
            RemoteWord::Here => true,
            RemoteWord::Leave { at } => (0.0..=1.0).contains(at),
        }
    }
}

impl RemoteEvent {
    /// Whether it may be done: finite, small, known. Pure.
    pub fn ok(&self) -> bool {
        let small = |v: f32| v.is_finite() && v.abs() <= 4000.0;
        match self {
            RemoteEvent::Move { x, y } => small(*x) && small(*y),
            RemoteEvent::Scroll { x, y } => small(*x) && small(*y) && x.abs() <= 50.0 && y.abs() <= 50.0,
            RemoteEvent::Click { button, times } => REMOTE_BUTTONS.contains(&button.as_str()) && (1..=3).contains(times),
            RemoteEvent::Hold { button, .. } => REMOTE_BUTTONS.contains(&button.as_str()),
            RemoteEvent::Text { text } => !text.is_empty() && text.len() <= 4096,
            RemoteEvent::Key { key } => REMOTE_KEYS.contains(&key.as_str()),
            RemoteEvent::Enter { side, at } => SIDES.contains(&side.as_str()) && (0.0..=1.0).contains(at),
            RemoteEvent::Exit => true,
            // (0xFF is no key, 0xE7 is written text in disguise)
            RemoteEvent::Code { vk, scan, .. } => (0x08..0xFF).contains(vk) && *vk != 0xE7 && *scan <= 0xFF,
        }
    }
}

/// One entry of an offer: a file, a folder that must exist even when empty, or a symbolic link. `path` is relative, with `/` between
/// its parts, in Unicode NFC (macOS hands out NFD; Windows and Linux expect NFC).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Item {
    pub path: String,
    pub size: u64,
    #[serde(default)]
    pub dir: bool,
    /// Unix permission bits (an app bundle's executables need theirs); none from Windows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<u32>,
    /// Last change, milliseconds since 1970-01-01 UTC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mtime: Option<i64>,
    /// A symbolic link: its target, as it is (relative inside a bundle). No bytes are sent for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

impl Item {
    /// A regular file: the only kind whose bytes travel.
    pub fn is_file(&self) -> bool {
        !self.dir && self.link.is_none()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Answer {
    pub accept: bool,
    #[serde(default)]
    pub reason: Option<String>,
    /// For each item of the offer, how many bytes the receiver already has (a transfer that broke off goes on from there).
    #[serde(default)]
    pub resume: Vec<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileHeader {
    pub index: u32,
    pub offset: u64,
}

/// After the last file's stream: the BLAKE3 of every item (empty for folders), for the receiver to check before it keeps them.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Done {
    pub hashes: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Outcome {
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
}

/// A speed test: what the receiving side counted on one direction's stream, after the warm-up.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SpeedReport {
    pub bytes: u64,
    pub micros: u64,
}

/// The asked side's answer to [`Purpose::Meet`], and then each side's secret, the asking one's first.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PairSeal {
    pub seal: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PairSecret {
    pub secret: [u8; 32],
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PairConfirm {
    pub ok: bool,
    /// What it is called and what it runs (a device paired by its address was not seen announcing them).
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub os: String,
}

pub async fn write_frame<T: Serialize>(send: &mut quinn::SendStream, value: &T) -> anyhow::Result<()> {
    let bytes = serde_json::to_vec(value)?;
    send.write_all(&(bytes.len() as u32).to_be_bytes()).await?;
    send.write_all(&bytes).await?;
    Ok(())
}

pub async fn read_frame<T: for<'de> Deserialize<'de>>(recv: &mut quinn::RecvStream) -> anyhow::Result<T> {
    read_frame_within(recv, MAX_FRAME).await
}

/// [`read_frame`], for frames that are never larger than `most`.
pub async fn read_frame_within<T: for<'de> Deserialize<'de>>(recv: &mut quinn::RecvStream, most: usize) -> anyhow::Result<T> {
    let mut len = [0u8; 4];
    recv.read_exact(&mut len).await?;
    let len = u32::from_be_bytes(len) as usize;
    anyhow::ensure!(len <= most, "a frame of {len} bytes is too large");
    // The memory grows with what actually arrives, not with what the peer announced: a peer that announced 64 MiB and sent nothing
    // made the whole 64 MiB be set aside before any trust was checked (a private security report).
    let mut buf = Vec::with_capacity(len.min(READ_STEP));
    while buf.len() < len {
        let want = (len - buf.len()).min(READ_STEP);
        match recv.read_chunk(want, true).await? {
            Some(chunk) => buf.extend_from_slice(&chunk.bytes),
            None => anyhow::bail!("the stream ended inside a frame"),
        }
    }
    Ok(serde_json::from_slice(&buf)?)
}

/// A relative path from a peer, as its parts; `None` for anything that could leave the destination folder: an absolute path, an empty
/// part, `.`, `..`, a control character. What a part may not be called on this platform is fixed afterwards ([`local_name`]).
pub fn safe_parts(path: &str) -> Option<Vec<&str>> {
    if path.is_empty() || path.starts_with('/') {
        return None;
    }
    let parts: Vec<&str> = path.split('/').collect();
    let bad = |p: &&str| p.is_empty() || *p == "." || *p == ".." || p.chars().any(char::is_control);
    if parts.iter().any(bad) { None } else { Some(parts) }
}

/// A name from a peer as this platform can store it. On Windows: `<>:"|?*\` become `_`, trailing dots and spaces go, and a reserved
/// device name (CON, NUL, COM1...) gets a leading `_`. Elsewhere a name is kept as it is (`/` and NUL can't occur: [`safe_parts`]).
pub fn local_name(part: &str) -> String {
    if cfg!(windows) {
        let mut s: String = part.chars().map(|c| if "<>:\"|?*\\".contains(c) { '_' } else { c }).collect();
        while s.ends_with('.') || s.ends_with(' ') {
            s.pop();
        }
        if s.is_empty() {
            s.push('_');
        }
        let base = s.split('.').next().unwrap_or_default().to_ascii_uppercase();
        let reserved = matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || (base.len() == 4 && (base.starts_with("COM") || base.starts_with("LPT")) && base.as_bytes()[3].is_ascii_digit());
        if reserved { format!("_{s}") } else { s }
    } else {
        part.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bridge_word_is_taken_only_when_small_known_and_safe() {
        assert!(BridgeMsg::Clip { text: "hi".into() }.check().is_ok());
        assert!(BridgeMsg::Clip { text: String::new() }.check().is_err());
        assert!(BridgeMsg::Note { text: "süt al".into() }.check().is_ok());
        assert!(BridgeMsg::Note { text: "  \n".into() }.check().is_err());
        assert!(BridgeMsg::Battery { percent: 101, charging: false }.check().is_err());
        assert!(BridgeMsg::Command { name: "play_pause".into() }.check().is_ok());
        assert!(BridgeMsg::Command { name: "cmd.exe /c del".into() }.check().is_err());
        assert!(BridgeMsg::Download { url: "https://a.test/x.iso".into() }.check().is_ok());
        assert!(BridgeMsg::Download { url: "file:///C:/Windows".into() }.check().is_err());
        assert!(BridgeMsg::Download { url: "https://a.test/x y".into() }.check().is_err());
        let note = |kind: &str, actions: Vec<String>| BridgeMsg::Notify { app: "WhatsApp".into(), title: "Ada".into(), body: "geliyor musun?".into(), key: "0|com.whatsapp|1".into(), reply: true, actions, kind: kind.into() };
        assert!(note("chat", vec!["Okundu".into()]).check().is_ok());
        assert!(note("alarm", vec![]).check().is_err());
        assert!(note("", vec!["a".into(); MAX_ACTIONS + 1]).check().is_err());
        assert!(BridgeMsg::Reply { key: "k".into(), text: "geliyorum".into() }.check().is_ok());
        assert!(BridgeMsg::Reply { key: String::new(), text: "geliyorum".into() }.check().is_err());
        assert!(BridgeMsg::Reply { key: "k".into(), text: " ".into() }.check().is_err());
        assert!(BridgeMsg::Act { key: "k".into(), index: 9 }.check().is_err());
        assert!(BridgeMsg::Player { name: "lock".into() }.check().is_err());
        assert!(BridgeMsg::Open { url: "javascript:alert(1)".into() }.check().is_err());
        assert!(BridgeMsg::Icon { pkg: "com.whatsapp".into(), data: "iVBORw0KGgoAAAA=".into() }.check().is_ok());
        assert!(BridgeMsg::Icon { pkg: "com.whatsapp".into(), data: "PHN2Zz4=".into() }.check().is_err(), "a picture that could carry a script");
        // a look is colours by the names both sides know, a cover is a JPEG
        let look = |k: &str, v: &str| BridgeMsg::Look { light: true, colors: [(k.to_string(), v.to_string())].into() };
        assert!(look("accent", "#db3036").check().is_ok() && look("line", "#201c1b1a").check().is_ok());
        assert!(look("accent", "red").check().is_err() && look("script", "#db3036").check().is_err() && look("accent", "#db303").check().is_err());
        let song = |cover: &str| BridgeMsg::Media { title: "Şarkı".into(), artist: String::new(), playing: true, cover: cover.into() };
        assert!(song("").check().is_ok() && song("/9j/4AAQ").check().is_ok() && song("iVBORw0KGgo").check().is_err() && song("/9j/<b>").check().is_err());
        // (an older app says nothing of a cover)
        assert_eq!(serde_json::from_str::<BridgeMsg>(r#"{"type":"media","title":"Şarkı","artist":"","playing":true}"#).unwrap(), song(""));
        let tell = |kind: &str, title: &str| BridgeMsg::Tell { key: "k".into(), title: title.into(), body: String::new(), kind: kind.into() };
        assert!(tell("ask", "Dosya silinsin mi?").check().is_ok() && tell("evil", "x").check().is_err() && tell("", " ").check().is_err());
        assert!(BridgeMsg::Say { text: "10 dakikalık sayaç kur".into() }.steers() && BridgeMsg::Allow { key: "k".into(), yes: true }.steers() && !tell("", "x").steers());
        assert!(BridgeMsg::Icon { pkg: "../x".into(), data: "iVBORw0KGgoAAAA=".into() }.check().is_err());
        // an older app's notification still reads, and is only read
        let old: BridgeMsg = serde_json::from_str(r#"{"type":"notify","app":"SMS","title":"Kod","body":"1234"}"#).unwrap();
        assert_eq!(old, BridgeMsg::Notify { app: "SMS".into(), title: "Kod".into(), body: "1234".into(), key: String::new(), reply: false, actions: vec![], kind: String::new() });
        assert_eq!(serde_json::to_string(&old).unwrap(), r#"{"type":"notify","app":"SMS","title":"Kod","body":"1234"}"#);
        let wire = serde_json::to_string(&Purpose::Bridge { msg: BridgeMsg::Battery { percent: 80, charging: true } }).unwrap();
        assert_eq!(wire, r#"{"kind":"bridge","msg":{"type":"battery","percent":80,"charging":true}}"#);
    }

    #[test]
    fn a_remote_only_moves_clicks_and_types() {
        assert!(RemoteEvent::Move { x: 3.5, y: -2.0 }.ok());
        assert!(!RemoteEvent::Move { x: f32::NAN, y: 0.0 }.ok());
        assert!(!RemoteEvent::Scroll { x: 0.0, y: 900.0 }.ok());
        assert!(RemoteEvent::Click { button: "left".into(), times: 2 }.ok());
        assert!(!RemoteEvent::Click { button: "left".into(), times: 200 }.ok());
        assert!(!RemoteEvent::Key { key: "f13".into() }.ok());
        assert!(!RemoteEvent::Text { text: "x".repeat(5000) }.ok());
        assert_eq!(serde_json::from_str::<RemoteEvent>(r#"{"e":"key","key":"enter"}"#).unwrap(), RemoteEvent::Key { key: "enter".into() });
    }

    #[test]
    fn paths_that_could_leave_the_folder_are_refused() {
        assert_eq!(safe_parts("a/b.txt"), Some(vec!["a", "b.txt"]));
        for bad in ["", "/etc/passwd", "../x", "a/../../x", "a/./b", "a//b", "a\u{0}b"] {
            assert_eq!(safe_parts(bad), None, "{bad:?}");
        }
    }

    #[test]
    #[cfg(windows)]
    fn names_windows_cannot_store_are_fixed() {
        assert_eq!(local_name("a:b?.txt"), "a_b_.txt");
        assert_eq!(local_name("back\\slash"), "back_slash");
        assert_eq!(local_name("trailing. . "), "trailing");
        assert_eq!(local_name("CON"), "_CON");
        assert_eq!(local_name("nul.txt"), "_nul.txt");
        assert_eq!(local_name("COM1.log"), "_COM1.log");
        assert_eq!(local_name("COMPUTER.txt"), "COMPUTER.txt");
        assert_eq!(local_name("..."), "_");
    }

    #[test]
    fn messages_keep_their_shape_on_the_wire() {
        let h = Hello { proto: 1, id: "x".into(), name: "n".into(), os: "windows".into(), purpose: Purpose::Send { items: vec![Item { path: "a".into(), size: 3, ..Default::default() }] } };
        let json = serde_json::to_string(&h).unwrap();
        assert!(json.contains("\"kind\":\"send\""), "{json}");
        assert_eq!(serde_json::from_str::<Hello>(&json).unwrap(), h);
    }
}
