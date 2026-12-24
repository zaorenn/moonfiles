//! MoonFiles' settings in FoolMoon's Settings (`foolmoon_core::prefs`): every row of the Settings page that has a control is put up
//! as it stands, and what is changed there is a wish that this process carries out with the page's own control. `settings.toml` keeps
//! its one writer, and a row added to the page is there too without a word more here.
//!
//! Only the main process does it. The pages are built once for it, off the screen, a moment after the settings last changed.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use foolmoon_core::prefs::{self, Item, Kind, Page, Range, Sheet};
use gpui_kit::{App, AppContext as _};
use serde_json::{Map, Value, json};

use crate::settings::Settings;
use crate::settings_nav::{self as nav, Sub};
use crate::settings_view::{self, Control, Knob};

const ID: &str = crate::installer::ID;
/// After a change; a slider's steps are one.
const SETTLE: Duration = Duration::from_millis(900);
/// After the start, when nothing else is waiting for this process any more.
const START: Duration = Duration::from_secs(8);

static ON: AtomicBool = AtomicBool::new(false);
static SERIAL: AtomicU64 = AtomicU64::new(0);

pub fn wish_name() -> String {
    prefs::wish_name(ID)
}

/// From now on this process puts them up and takes the wishes.
pub fn init(cx: &mut App) {
    ON.store(true, Ordering::Relaxed);
    // (one that was made while MoonFiles was not running waits for nothing)
    if !prefs::wishes(ID).is_empty() {
        later(Duration::from_millis(600), cx);
    } else if stamp().is_none_or(|s| marked().as_deref() != Some(&s)) || !foolmoon_core::shared::path(&prefs::sheet_name(ID)).is_file() {
        later(START, cx);
    }
}

/// What the sheet that is up was made from: this build, its language, the settings, and the day (a row may show what Windows has).
/// While that is the same the pages are not built again at the start. WHY: it takes 20 MB that the program keeps (2026-12-24).
fn stamp() -> Option<String> {
    use std::hash::{DefaultHasher, Hash as _, Hasher as _};
    let exe = std::env::current_exe().and_then(std::fs::metadata).ok()?;
    let day = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() / 86_400;
    let mut h = DefaultHasher::new();
    (exe.len(), exe.modified().ok(), env!("CARGO_PKG_VERSION"), crate::i18n::active().code(), day).hash(&mut h);
    crate::settings::path().and_then(|p| std::fs::read(p).ok()).hash(&mut h);
    Some(format!("{:016x}", h.finish()))
}

fn mark_file() -> Option<std::path::PathBuf> {
    crate::settings::local_data_dir().map(|d| d.join("sheet.mark"))
}

fn marked() -> Option<String> {
    std::fs::read_to_string(mark_file()?).ok()
}

/// The settings (or the words they are shown in) are others.
pub fn changed(cx: &mut App) {
    later(SETTLE, cx);
}

/// FoolMoon wrote a wish down.
pub fn wished(cx: &mut App) {
    if ON.load(Ordering::Relaxed) {
        take(cx);
    }
}

fn later(wait: Duration, cx: &mut App) {
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    let mine = SERIAL.fetch_add(1, Ordering::Relaxed) + 1;
    cx.spawn(async move |cx| {
        cx.background_executor().timer(wait).await;
        if SERIAL.load(Ordering::Relaxed) == mine {
            cx.update(take);
        }
    })
    .detach();
}

/// Carries out what is wished for, then puts the sheet up as it stands now, and only then strikes the wishes out.
fn take(cx: &mut App) {
    let seen = prefs::wishes(ID);
    if !seen.is_empty() {
        carry_out(&seen, cx);
    }
    let began = Instant::now();
    let (made_from, sheet) = (stamp(), sheet(cx));
    log::debug!("settings for FoolMoon: {} rows in {:?}", sheet.pages.iter().map(|p| p.items.len()).sum::<usize>(), began.elapsed());
    cx.background_executor()
        .spawn(async move {
            if let Err(e) = prefs::show(&sheet).and_then(|()| prefs::settle(ID, &seen)) {
                log::warn!("settings for FoolMoon: {e}");
                return;
            }
            // (a setting that is not written yet comes with a change of its own, and that one marks it again)
            if let (Some(file), Some(s)) = (mark_file(), made_from) {
                let _ = std::fs::write(file, s);
            }
        })
        .detach();
}

/// One row, as it is put up.
struct Row {
    sub: Sub,
    title: String,
    sub_title: Option<String>,
    key: String,
    control: Control,
}

thread_local! {
    /// What the hidden window's next drawing is for.
    static JOB: std::cell::RefCell<Option<Box<dyn FnOnce(&mut App)>>> = const { std::cell::RefCell::new(None) };
}

/// The window the pages are built in; it is never shown.
struct Backstage;

impl gpui_kit::Render for Backstage {
    fn render(&mut self, _: &mut gpui_kit::Window, cx: &mut gpui_kit::Context<Self>) -> impl gpui_kit::IntoElement {
        if let Some(job) = JOB.take() {
            job(cx);
        }
        gpui_kit::div()
    }
}

struct Stage(gpui_kit::WindowHandle<Backstage>);

impl gpui_kit::Global for Stage {}

fn stage(cx: &mut App) -> Option<gpui_kit::AnyWindowHandle> {
    use gpui_kit::{Bounds, WindowBounds, WindowKind, WindowOptions, point, px, size};
    if let Some(h) = cx.try_global::<Stage>().map(|s| s.0)
        && h.update(cx, |_, _, _| ()).is_ok()
    {
        return Some(h.into());
    }
    let opts = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(0.), px(0.)), size(px(8.), px(8.))))),
        titlebar: None,
        focus: false,
        show: false,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    };
    let h = cx.open_window_sync(opts, |_, cx| cx.new(|_| Backstage)).map_err(|e| log::warn!("settings for FoolMoon: no window to build them in: {e:#}")).ok()?;
    cx.set_global(Stage(h));
    Some(h.into())
}

/// The page's controls, built inside a drawing of the hidden window. WHY: GPUI keeps the memory of every element that is made outside
/// of one for as long as the program runs (2026-12-24: 5 GB after some fifty changes from FoolMoon).
fn controls(s: &Settings, cx: &mut App) -> Vec<(Sub, String, Option<String>, Control)> {
    let Some(stage) = stage(cx) else { return Vec::new() };
    let made = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let (out, s) = (made.clone(), s.clone());
    JOB.set(Some(Box::new(move |cx| *out.borrow_mut() = settings_view::controls(&s, cx))));
    if let Err(e) = cx.update_window(stage, |_, window, cx| window.draw(cx).clear(cx)) {
        log::warn!("settings for FoolMoon: {e:#}");
    }
    JOB.set(None);
    made.take()
}

fn rows(s: &Settings, cx: &mut App) -> Vec<Row> {
    let mut seen = HashSet::new();
    controls(s, cx)
        .into_iter()
        .map(|(sub, title, sub_title, control)| Row { sub, title, sub_title, key: format!("{}:{}", page_id(sub), control.key), control })
        // (a setting drawn twice is one)
        .filter(|r| seen.insert(r.key.clone()))
        .collect()
}

fn value_of(knob: &Knob) -> Value {
    match knob {
        Knob::Switch { on, .. } => json!(on),
        Knob::Picks { at, .. } => json!(at),
        Knob::Slider { value, .. } => json!(value),
    }
}

/// The rows as they come from the setup, for "back to the default": built from the settings nobody touched.
fn defaults(cx: &mut App) -> HashMap<String, Value> {
    // (the Dock's rows can only be turned while it is on: what they start as is read with it on)
    let docked = Settings { dock_enabled: true, ..Settings::default() };
    let mut all = HashMap::new();
    for s in [Settings::default(), docked] {
        for r in rows(&s, cx).into_iter().filter(|r| r.control.ours) {
            all.entry(r.key).or_insert(value_of(&r.control.knob));
        }
    }
    all
}

fn item(r: Row, defaults: &HashMap<String, Value>) -> Item {
    let value = value_of(&r.control.knob);
    let default = defaults.get(&r.key).cloned().unwrap_or_default();
    let words = [settings_view::search_words(&r.title), crate::i18n::english_of(&r.title).unwrap_or("")].join(" ").trim().to_string();
    let mut item = Item { key: r.key, title: r.title, sub: r.sub_title.unwrap_or_default(), value, default, words, ..Default::default() };
    match r.control.knob {
        Knob::Switch { .. } => {}
        Knob::Picks { labels, .. } => {
            item.kind = Kind::Choice;
            item.choices = labels.into_iter().enumerate().map(|(i, label)| prefs::Choice { value: json!(i), label }).collect();
        }
        // a slider whose steps have names of their own says them
        Knob::Slider { max, names, .. } => {
            item.kind = Kind::Slider;
            item.range = Some(Range { min: 0., max: max.into(), step: 1. });
            item.choices = names.into_iter().enumerate().map(|(i, label)| prefs::Choice { value: json!(i), label }).collect();
        }
    }
    item
}

/// A page's name, as `--settings=` takes it too.
fn page_id(sub: Sub) -> String {
    format!("{}/{}", nav::arg_of_cat(nav::cat_of(sub)), nav::arg_of(sub))
}

fn sheet(cx: &mut App) -> Sheet {
    let defaults = defaults(cx);
    let s = cx.global::<Settings>().clone();
    let mut pages: Vec<Page> = Vec::new();
    let mut of: HashMap<Sub, Vec<Item>> = HashMap::new();
    for r in rows(&s, cx) {
        of.entry(r.sub).or_default().push(item(r, &defaults));
    }
    for (cat, _, name) in nav::CATS {
        for info in nav::subs(cat) {
            let Some(items) = of.remove(&info.sub) else { continue };
            pages.push(Page {
                id: page_id(info.sub),
                title: crate::i18n::t(info.shown_name()).into(),
                part: crate::i18n::t(name).into(),
                open: format!("--settings={}", page_id(info.sub)),
                items,
            });
        }
    }
    Sheet { app: ID.into(), version: env!("CARGO_PKG_VERSION").into(), lang: crate::i18n::active().code().into(), pages }
}

/// Each wish through the row's own control. What no row takes is only struck out.
fn carry_out(wishes: &Map<String, Value>, cx: &mut App) {
    for (key, want) in wishes {
        // (built anew for each: a change may put other rows on the page)
        let s = cx.global::<Settings>().clone();
        let Some(row) = rows(&s, cx).into_iter().find(|r| r.key == *key) else {
            log::info!("settings from FoolMoon: {key} is not here");
            continue;
        };
        match (&row.control.knob, want) {
            (Knob::Switch { on, toggle }, Value::Bool(b)) => {
                if on != b {
                    toggle(cx);
                }
            }
            (Knob::Picks { at, labels, pick }, w) => {
                if let Some(i) = w.as_u64().map(|i| i as usize).filter(|i| *i < labels.len() && *at != Some(*i)) {
                    pick(i, cx);
                }
            }
            (Knob::Slider { max, apply, release, .. }, w) => {
                if let Some(v) = w.as_f64().filter(|v| (0.0..=f64::from(*max)).contains(v)) {
                    apply(v.round() as u8, cx);
                    if let Some(done) = release {
                        done(cx);
                    }
                }
            }
            _ => {}
        }
    }
}
