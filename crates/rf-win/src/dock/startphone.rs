//! The phone in the Start panel: what Windows' own Phone Link says about the phone it is connected to. Phone Link writes a card for the
//! Start menu of Windows (its "companion", an Adaptive Card in a file of its own folder) and keeps it fresh while the phone is there: the
//! phone's name and picture, whether it is connected, its battery, the ways into messages, calls, photos and sending a file, and what came
//! last. [`parse`] reads that card (pure), [`read`] the file, for a worker thread.
//!
//! ONLY READ. Nothing is written there, nothing of it is kept, logged or passed on: it is the user's phone. The card is another program's
//! file, so nothing in it is trusted: its size, its depth and its pictures are bounded, and only addresses of Phone Link itself (`ms-phone:`)
//! are ever opened. A card that cannot be read, or says nothing we know, still leaves the one thing that always works: opening Phone Link.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::Value;

/// Phone Link itself.
pub const OPEN: &str = "ms-phone:startup?ref=StartMenu";
/// What came last: this many are shown.
pub const LATEST: usize = 3;
const MAX_FILE: u64 = 4 * 1024 * 1024;
const MAX_DEPTH: usize = 40;
const MAX_WORDS: usize = 160;

/// A way into Phone Link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Messages,
    Calls,
    Photos,
    Send,
}

const WAYS: [(Way, &str); 4] = [(Way::Messages, "messages"), (Way::Calls, "calling"), (Way::Photos, "photos"), (Way::Send, "filetransfer")];

/// Something that came to the phone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Late {
    pub from: String,
    pub when: String,
    /// What it says, where the card has it.
    pub says: String,
    /// The app's picture, as the file it is.
    pub picture: Vec<u8>,
    pub uri: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Phone {
    pub name: String,
    /// How it is connected, in Windows' words.
    pub link: String,
    pub battery: Option<u8>,
    /// The phone's own background.
    pub picture: Vec<u8>,
    pub ways: Vec<(Way, String)>,
    pub latest: Vec<Late>,
}

/// The card's file, where Phone Link keeps it.
pub fn file() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join(r"Packages\Microsoft.YourPhone_8wekyb3d8bbwe\LocalState\StartMenu\StartMenuCompanion.json"))
}

static THERE: AtomicBool = AtomicBool::new(false);

/// Whether there is a card, as of the last [`look`].
pub fn there() -> bool {
    THERE.load(Ordering::Relaxed)
}

/// Looks whether there is a card (one question to the disk; asked when the panel is about to open).
pub fn look() -> bool {
    let is = file().is_some_and(|f| f.is_file());
    THERE.store(is, Ordering::Relaxed);
    is
}

/// The card, read. `None`: no file, or not a card.
pub fn read() -> Option<Phone> {
    let f = file()?;
    if std::fs::metadata(&f).ok()?.len() > MAX_FILE {
        return None;
    }
    parse(&std::fs::read_to_string(f).ok()?)
}

/// Whether an address of the card may be opened: Phone Link's own, and nothing in it that has no place in an address.
pub fn ours(uri: &str) -> bool {
    uri.starts_with("ms-phone:") && uri.len() < 2048 && uri.bytes().all(|b| b.is_ascii_graphic() && !matches!(b, b'"' | b'\'' | b'<' | b'>' | b'`' | b'\\' | b'^' | b'|'))
}

pub fn parse(text: &str) -> Option<Phone> {
    let card: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let body = card.get("body")?.as_array()?;
    let mut p = Phone::default();
    for v in body {
        match kind(v) {
            // the phone's name stands by itself under its picture
            "TextBlock" if p.name.is_empty() => p.name = words(v, "text"),
            // the row of small signs: how it is connected, and the battery
            "ColumnSet" if !p.name.is_empty() && p.link.is_empty() => {
                walk(v, 0, &mut |n| {
                    if kind(n) == "Image" && p.link.is_empty() {
                        p.link = words(n, "tooltip");
                    }
                    if kind(n) == "TextBlock" && p.battery.is_none() {
                        p.battery = percent(&words(n, "text"));
                    }
                });
            }
            _ => {}
        }
        if kind(v) == "ColumnSet" && p.picture.is_empty() && p.name.is_empty() {
            walk(v, 0, &mut |n| {
                if p.picture.is_empty() && kind(n) == "Image" {
                    p.picture = picture(n);
                }
            });
        }
        walk(v, 0, &mut |n| {
            let Some(uri) = n.get("selectAction").and_then(|a| a.get("url")).and_then(Value::as_str).filter(|u| ours(u)) else { return };
            let page = uri["ms-phone:".len()..].split(['?', '/']).next().unwrap_or_default();
            if let Some((way, _)) = WAYS.iter().find(|(_, name)| *name == page)
                && n.get("preview").is_none()
            {
                if !p.ways.iter().any(|(w, _)| w == way) {
                    p.ways.push((*way, uri.into()));
                }
                return;
            }
            if n.get("preview").is_some() && p.latest.len() < LATEST {
                let mut l = Late { uri: uri.into(), ..Late::default() };
                walk(n, 0, &mut |c| match kind(c) {
                    "Image" if l.picture.is_empty() => l.picture = picture(c),
                    "TextBlock" if l.from.is_empty() => l.from = words(c, "text"),
                    "TextBlock" if l.when.is_empty() => l.when = words(c, "text"),
                    _ => {}
                });
                walk(&n["preview"], 0, &mut |c| {
                    if l.says.is_empty() && kind(c) == "TextBlock" && c.get("wrap").and_then(Value::as_bool) == Some(true) {
                        l.says = words(c, "text");
                    }
                });
                if !l.from.is_empty() {
                    p.latest.push(l);
                }
            }
        });
    }
    p.ways.sort_by_key(|(w, _)| *w as u8);
    (!p.name.is_empty() || !p.ways.is_empty()).then_some(p)
}

fn kind(v: &Value) -> &str {
    v.get("type").and_then(Value::as_str).unwrap_or_default()
}

/// One line of the card, held to a sane length.
fn words(v: &Value, key: &str) -> String {
    let s = v.get(key).and_then(Value::as_str).unwrap_or_default();
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars().filter(|c| !c.is_control()).take(MAX_WORDS).collect()
}

/// `f` on `v` and on all that stands in it (not in its `preview`, a card of its own).
fn walk<'a>(v: &'a Value, depth: usize, f: &mut dyn FnMut(&'a Value)) {
    if depth > MAX_DEPTH {
        return;
    }
    f(v);
    for key in ["items", "columns", "images", "body"] {
        for c in v.get(key).and_then(Value::as_array).into_iter().flatten() {
            walk(c, depth + 1, f);
        }
    }
}

fn percent(s: &str) -> Option<u8> {
    let digits: String = s.chars().filter(char::is_ascii_digit).collect();
    if !s.contains('%') { None } else { digits.parse::<u8>().ok().filter(|n| *n <= 100) }
}

/// The bytes of a picture that stands in the card itself; one that would have to be fetched is left out.
fn picture(v: &Value) -> Vec<u8> {
    let url = v.get("url").and_then(Value::as_str).unwrap_or_default();
    url.strip_prefix("data:image/").and_then(|r| r.split_once(";base64,")).and_then(|(_, b)| base64(b)).unwrap_or_default()
}

fn base64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    for b in s.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// A picture of the card as BGRA pixels of at most `side`, or `None` when it is none (or too big to be one of these).
pub fn pixels(bytes: &[u8], side: u32) -> Option<(u32, u32, Vec<u8>)> {
    let r = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let (w, h) = r.into_dimensions().ok()?;
    if w == 0 || h == 0 || w > 2048 || h > 2048 {
        return None;
    }
    let img = image::load_from_memory(bytes).ok()?;
    let img = if w > side || h > side { img.resize(side, side, image::imageops::FilterType::Triangle) } else { img };
    let mut buf = img.to_rgba8();
    for p in buf.pixels_mut() {
        p.0.swap(0, 2);
    }
    Some((buf.width(), buf.height(), buf.into_raw()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const DOT: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==";

    fn text(s: &str) -> Value {
        json!({ "type": "TextBlock", "text": s })
    }

    fn dot() -> Value {
        json!({ "type": "Image", "url": format!("data:image/png;base64,{DOT}"), "tooltip": "" })
    }

    fn row(label: &str, uri: &str) -> Value {
        json!({ "type": "ColumnSet", "columns": [{ "type": "Column", "items": [dot()] }, { "type": "Column", "items": [text(label)] }], "selectAction": { "type": "Action.OpenUrl", "url": uri } })
    }

    fn late(from: &str, says: &str) -> Value {
        let mut r = row(from, "ms-phone:remoting?deviceid=1&notificationId=2");
        r["columns"][1]["items"] = json!([text(from), text("2 minutes ago")]);
        r["preview"] = json!({ "type": "AdaptiveCard", "body": [{ "type": "TextBlock", "text": says, "wrap": true }] });
        r
    }

    fn card() -> Value {
        json!({ "type": "AdaptiveCard", "body": [
            { "type": "ColumnSet", "columns": [{ "type": "Column", "items": [{ "type": "ImageSet", "images": [dot(), dot()] }], "selectAction": { "type": "Action.OpenUrl", "url": "ms-phone:remoting?deviceid=1" } }] },
            { "type": "Container" },
            text("My  phone"),
            { "type": "ColumnSet", "columns": [
                { "type": "Column", "items": [{ "type": "Image", "url": "data:image/png;base64,", "tooltip": "Connected" }] },
                { "type": "Column", "items": [{ "type": "Container", "items": [text("%82")] }] }] },
            { "type": "Container", "items": [
                row("Messages", "ms-phone:messages?ref=StartMenu"), row("Send files", "ms-phone:filetransfer?ref=StartMenu"),
                row("Calls", "ms-phone:calling?ref=StartMenu"), row("Photos", "ms-phone:photos?ref=StartMenu"),
                row("Elsewhere", "https://example.com/"), text("Recent"),
                late("One", "Hello"), late("Two", ""), late("Three", ""), late("Four", "")] }] })
    }

    #[test]
    fn the_card_says_the_phone_its_battery_the_ways_in_and_what_came_last() {
        let p = parse(&format!("\u{feff}{}", card())).unwrap();
        assert_eq!((p.name.as_str(), p.link.as_str(), p.battery), ("My phone", "Connected", Some(82)));
        assert_eq!(p.ways.iter().map(|(w, _)| *w).collect::<Vec<_>>(), [Way::Messages, Way::Calls, Way::Photos, Way::Send], "in our order, whatever the card's is");
        assert_eq!(p.latest.len(), LATEST);
        assert_eq!((p.latest[0].from.as_str(), p.latest[0].when.as_str(), p.latest[0].says.as_str()), ("One", "2 minutes ago", "Hello"));
        assert!(!p.picture.is_empty() && !p.latest[0].picture.is_empty());
        assert_eq!(pixels(&p.picture, 64).map(|(w, h, b)| (w, h, b.len())), Some((1, 1, 4)));
    }

    #[test]
    fn only_phone_links_own_addresses_are_opened() {
        assert!(ours("ms-phone:messages?a=1&b=%20x"));
        for bad in ["https://example.com", "file:///c:/x.exe", "ms-phone", "ms-phone:a b", "ms-phone:\"x", "ms-settings:privacy", " ms-phone:x", "ms-phone:x\ny", ""] {
            assert!(!ours(bad), "{bad}");
        }
        assert!(ours(OPEN));
    }

    #[test]
    fn a_card_that_is_none_or_says_other_things_breaks_nothing() {
        for bad in ["", "{", "[]", "{}", "null", r#"{"body":{}}"#, r#"{"body":[]}"#, r#"{"body":[1,null,"x",{"type":3}]}"#] {
            assert_eq!(parse(bad), None, "{bad}");
        }
        // only a name: that is still a phone
        let p = parse(&json!({ "body": [text("Phone"), { "type": "ColumnSet", "columns": [{ "type": "Column", "items": [text("full")] }] }] }).to_string()).unwrap();
        assert_eq!((p.battery, p.ways.len(), p.latest.len()), (None, 0, 0));
        assert_eq!(percent("%820"), None);
        assert_eq!(percent("7 %"), Some(7));
        assert_eq!(base64("a*b"), None);
        assert_eq!(base64("TWFu").as_deref(), Some(&b"Man"[..]));
        assert_eq!(pixels(b"no picture", 64), None);
        // nested without end
        let mut deep = text("x");
        for _ in 0..60 {
            deep = json!({ "type": "Container", "items": [deep] });
        }
        assert_eq!(parse(&json!({ "body": [deep] }).to_string()), None);
    }

    /// The card of this PC, where there is one: says only which parts were found, never what they say.
    #[test]
    #[ignore = "reads the card of the phone connected to this PC"]
    fn the_card_of_this_pc_is_understood() {
        let p = read().expect("a card");
        println!("name {} link {} battery {} picture {:?} ways {} latest {}", !p.name.is_empty(), !p.link.is_empty(), p.battery.is_some(), pixels(&p.picture, 256).map(|x| (x.0, x.1)), p.ways.len(), p.latest.len());
        for l in &p.latest {
            println!("from {} when {} says {} picture {:?}", !l.from.is_empty(), !l.when.is_empty(), !l.says.is_empty(), pixels(&l.picture, 256).map(|x| (x.0, x.1)));
        }
    }
}
