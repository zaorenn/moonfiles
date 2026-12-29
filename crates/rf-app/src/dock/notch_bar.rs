//! FoolMoon's notch as the main screen's taskbar. While it is one (Settings of the launcher), the dock of that screen stands aside: its
//! islands are hidden and nothing of them is drawn, and Start, the control centre and the notifications still open above their places.
//!
//! On the dock's pipe: `notch <pid>` (the launcher with that process id takes the main screen; the dock comes back when it ends, however
//! it ends), `notch off`, `controls` and `notifications` (the two panels), and `{"tray":{"key","id","kind","rect"}}` (a click on a
//! program's icon the launcher draws).
//!
//! The other way, on the launcher's pipe: `{"hello":true}` when a dock starts, so that one started later stands aside too, and
//! `{"icons":[{"key","id","tip","png","hidden"}]}` whenever the notification area changed. Nothing is written to disk.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use futures::StreamExt;
use gpui_kit::*;
use rf_win::dock::layout::Rect;
use rf_win::dock::tray_order::StableId;
use rf_win::dock::tray_strip::ClickKind;

use super::host;
use super::tray_source::{self, Bitmap, IconKey, Subscription, TrayClick, TrayIcon};

/// Programs change their icons in bursts (a syncing cloud turns its arrows): one message for each burst.
const GATHER: Duration = Duration::from_millis(250);

#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Aside(Option<u32>),
    Click { key: IconKey, click: TrayClick, rect: Rect },
}

/// What a line on the pipe asks of this module; `None`: it is not for it. Pure.
pub fn parse(line: &str) -> Option<Ask> {
    let line = line.trim();
    if let Some(who) = line.strip_prefix("notch ") {
        return match who.trim() {
            "off" => Some(Ask::Aside(None)),
            pid => pid.parse().ok().filter(|p| *p != 0).map(|p| Ask::Aside(Some(p))),
        };
    }
    if !line.starts_with("{\"tray\"") {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(line).ok()?;
    let t = v.get("tray")?;
    let kind = match t["kind"].as_str()? {
        "left" => ClickKind::Left,
        "double" => ClickKind::LeftDouble,
        "right" => ClickKind::Right,
        "middle" => ClickKind::Middle,
        _ => return None,
    };
    let at = |i: usize| t["rect"].get(i)?.as_i64().and_then(|v| i32::try_from(v).ok());
    let rect = Rect::new(at(0)?, at(1)?, at(2)?, at(3)?);
    let middle = (rect.left + rect.width() / 2, rect.top + rect.height() / 2);
    let click = TrayClick { kind, id: StableId::from_stored(t["id"].as_str()?)?, at: middle };
    Some(Ask::Click { key: t["key"].as_str()?.parse().ok()?, click, rect })
}

/// Counts who has the screen: the end of a launcher that gave it back, or was followed by another, changes nothing.
static TURN: AtomicU64 = AtomicU64::new(0);
static ICONS: Mutex<Option<Subscription>> = Mutex::new(None);

pub fn on_ask(ask: Ask, cx: &mut App) {
    match ask {
        Ask::Aside(who) => aside(who, cx),
        Ask::Click { key, click, rect } => {
            // (the program puts its menu where its icon is)
            tray_source::report_icon_rects(&[(key, rect)]);
            let at = host::cursor_px().unwrap_or(click.at);
            tray_source::deliver_click(key, TrayClick { at, ..click });
        }
    }
}

fn aside(who: Option<u32>, cx: &mut App) {
    let turn = TURN.fetch_add(1, Ordering::SeqCst) + 1;
    host::set_aside(who.is_some(), cx);
    let Some(pid) = who else {
        *ICONS.lock().unwrap_or_else(|p| p.into_inner()) = None;
        return;
    };
    let (gone, end) = futures::channel::oneshot::channel::<()>();
    let waits = std::thread::Builder::new().name("rf-notch-bar".into()).spawn(move || {
        rf_win::single_instance::wait_for_process(pid);
        let _ = gone.send(());
    });
    // (no thread: `gone` is dropped, and the dock comes back at once rather than never)
    if let Err(e) = waits {
        log::warn!("notch bar: {e}");
    }
    cx.spawn(async move |cx| {
        let _ = end.await;
        if TURN.load(Ordering::SeqCst) == turn {
            cx.update(|cx| aside(None, cx));
        }
    })
    .detach();
    tell_icons(turn, cx);
}

/// Says which icons there are, now and at every change, until the notch gives the screen back.
fn tell_icons(turn: u64, cx: &mut App) {
    let (tx, mut rx) = futures::channel::mpsc::unbounded::<()>();
    let _ = tx.unbounded_send(());
    let tx = Mutex::new(tx);
    *ICONS.lock().unwrap_or_else(|p| p.into_inner()) = tray_source::subscribe(move || {
        if let Ok(tx) = tx.lock() {
            let _ = tx.unbounded_send(());
        }
    });
    cx.spawn(async move |cx| {
        let mut pictures = HashMap::new();
        let mut last = String::new();
        while rx.next().await.is_some() {
            cx.background_executor().timer(GATHER).await;
            while rx.try_recv().is_ok() {}
            if TURN.load(Ordering::SeqCst) != turn {
                break;
            }
            // (the order file is still being read just after the start)
            let mut icons = None;
            for _ in 0..20 {
                icons = cx.update(|cx| super::tray_strip::arranged(cx));
                if icons.is_some() {
                    break;
                }
                cx.background_executor().timer(GATHER).await;
            }
            let icons = icons.unwrap_or_default();
            let (line, made) = cx.background_spawn(async move { let mut made = pictures;
                let line = say(&icons, &mut made);
                (line, made) }).await;
            pictures = made;
            if line != last {
                last = line.clone();
                cx.background_spawn(async move { rf_win::single_instance::send_to_launcher(&line) }).await;
            }
        }
    })
    .detach();
}

/// The message with the icons. A picture is made again only when the icon's generation changed.
fn say(icons: &[(TrayIcon, bool)], made: &mut HashMap<IconKey, (u64, String)>) -> String {
    made.retain(|k, _| icons.iter().any(|(i, _)| i.key == *k));
    let list: Vec<_> = icons
        .iter()
        .map(|(i, hidden)| {
            let had = made.get(&i.key).filter(|(g, _)| *g == i.generation).map(|(_, p)| p.clone());
            let png = had.unwrap_or_else(|| {
                let p = i.picture.as_ref().and_then(png).unwrap_or_default();
                made.insert(i.key, (i.generation, p.clone()));
                p
            });
            serde_json::json!({ "key": i.key.to_string(), "id": i.id.as_str(), "tip": i.tip, "png": png, "hidden": hidden })
        })
        .collect();
    serde_json::json!({ "icons": list }).to_string()
}

fn png(b: &Arc<Bitmap>) -> Option<String> {
    use image::ImageEncoder as _;
    if !b.is_whole() {
        return None;
    }
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out).write_image(&b.rgba, b.width, b.height, image::ExtendedColorType::Rgba8).ok()?;
    Some(crate::moonget::base64(&out))
}

/// A dock that has just started says so: the notch may have had the screen before it.
pub fn hello() {
    let _ = std::thread::Builder::new().name("rf-notch-hello".into()).spawn(|| rf_win::single_instance::send_to_launcher("{\"hello\":true}"));
}

#[cfg(test)]
mod tests {
    // (by name: the toolkit has a `test` of its own)
    use super::{Arc, Ask, Bitmap, ClickKind, HashMap, Rect, StableId, TrayIcon, parse, say};

    #[test]
    fn the_notch_asks_for_the_screen_and_gives_it_back() {
        assert_eq!(parse("notch 4711\r"), Some(Ask::Aside(Some(4711))));
        assert_eq!(parse("notch off"), Some(Ask::Aside(None)));
        for bad in ["notch", "notch ", "notch 0", "notch -1", "notch x", "stop", "", "{\"tray\"", "{\"tray\":{}}"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_click_names_its_icon_and_where_it_is() {
        let said = r#"{"tray":{"key":"18446744073709551615","id":"exe:c:\\a.exe|3","kind":"right","rect":[100,200,124,226]}}"#;
        let Some(Ask::Click { key, click, rect }) = parse(said) else { panic!("not a click") };
        assert_eq!((key, click.kind, click.at), (u64::MAX, ClickKind::Right, (112, 213)));
        assert_eq!(rect, Rect::new(100, 200, 124, 226));
        assert_eq!(parse(&said.replace("right", "hover")), None);
    }

    #[test]
    fn a_picture_is_made_once_for_each_generation() {
        let icon = |g| TrayIcon { key: 5, id: StableId::from_program(r"C:\a.exe", 1), tip: "a".into(), picture: Some(Arc::new(Bitmap { width: 1, height: 1, rgba: vec![255, 0, 0, 255] })), generation: g };
        let mut made = HashMap::new();
        let first = say(&[(icon(1), false)], &mut made);
        assert!(first.contains("iVBORw0KGgo"), "{first}");
        made.insert(5, (1, "kept".into()));
        assert!(say(&[(icon(1), true)], &mut made).contains("kept"));
        assert!(!say(&[(icon(2), true)], &mut made).contains("kept"));
        say(&[], &mut made);
        assert!(made.is_empty());
    }
}
