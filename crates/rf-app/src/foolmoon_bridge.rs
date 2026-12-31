//! MoonFiles among the FoolMoon apps. What is shared lives in `crates/foolmoon-core`; here it meets GPUI.
//!
//! * The look chosen in the launcher: its colours are the window's palette ([`palette`]), its light the shadows under cards and
//!   buttons (`relief`). It is worked out once when it changes and then only copied.
//! * The launcher's file search, answered from the index MoonFiles keeps anyway.
//! * "show" and "quit", which the launcher and the installers say, and the list of apps that are here.
//!
//! Everything waits inside Windows until something happens; nothing looks every so often.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

use foolmoon_core::theme::{Material, Shade};
use foolmoon_core::{Color, Look, Theme, shared};
use gpui_kit::{App, BoxShadow, Hsla, hsla, px, rgb};
use serde::Serialize;

use crate::settings::{BackdropPref, ThemePref};
use crate::theme::Palette;

pub const SEARCH_PIPE: &str = r"\\.\pipe\FoolMoon.Files.Search";

/// The launcher's look as this app wears it.
struct Worn {
    name: String,
    look: Look,
    palette: Palette,
}

static WORN: RwLock<Option<Arc<Worn>>> = RwLock::new(None);
/// Settings › FoolMoon › "Follow FoolMoon's look".
static FOLLOW: AtomicBool = AtomicBool::new(true);

/// A focus session runs in the launcher (the shared `system.json`, flag `focus`): the dock's bell keeps its count to itself and
/// its island says only what the user did (the volume, the brightness, the keyboard) and what matters (a low battery, a drive that
/// may be pulled out). Kept here, so a render asks a boolean and not the disk.
static FOCUS: AtomicBool = AtomicBool::new(false);
/// The kind of focus session (foolmoon_core::focus::Mode as 1 + its place; 0 for none).
static FOCUS_KIND: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
/// MoonGet is downloading (the shared downloads.json, `active`).
static DOWNLOADING: AtomicBool = AtomicBool::new(false);
/// The share done of all of it, 0 to 100 (255: not known).
static DOWNLOADED: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(255);

/// The file manager itself (not the dock, an Open/Save window or Peek): only it tells the family which folder is open.
static MAIN: AtomicBool = AtomicBool::new(false);

/// Ay Akışı: the folder open in the file manager, for the notch's "go on with it" (foolmoon_core::handoff).
pub fn tell_folder(path: &std::path::Path) {
    if !MAIN.load(Ordering::Relaxed) {
        return;
    }
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string());
    let at = path.display().to_string();
    foolmoon_core::handoff::tell(crate::installer::ID, &name, &at, vec![at.clone()]);
    foolmoon_core::recent::note(crate::installer::ID, "folder", &name, &at, vec![at.clone()]);
}

pub fn in_focus() -> bool {
    FOCUS.load(Ordering::Relaxed)
}

/// Akıllı Odak: the kind of focus session running, if one is.
pub fn focus_kind() -> Option<foolmoon_core::focus::Mode> {
    match FOCUS_KIND.load(Ordering::Relaxed) {
        0 => None,
        k => foolmoon_core::focus::Mode::ALL.get(k as usize - 1).copied(),
    }
}

/// Whether MoonGet is downloading now.
pub fn downloading() -> bool {
    DOWNLOADING.load(Ordering::Relaxed)
}

/// The share done of what MoonGet downloads, when it is known.
pub fn download_percent() -> Option<u8> {
    Some(DOWNLOADED.load(Ordering::Relaxed)).filter(|p| *p <= 100)
}

/// Looks again whether a download that was running still is.
pub fn downloads_again() {
    if downloading() {
        read_downloads();
    }
}

fn percent_of(d: &serde_json::Value) -> Option<u8> {
    let n = |k: &str| d.get(k).and_then(serde_json::Value::as_u64);
    let (done, total) = (n("done")?, n("total").filter(|t| *t > 0)?);
    Some((u128::from(done) * 100 / u128::from(total)).min(100) as u8)
}

/// Reads the session again; whether it changed.
fn read_focus() -> bool {
    let kind = foolmoon_core::focus::mode();
    let code = kind.map_or(0, |m| 1 + foolmoon_core::focus::Mode::ALL.iter().position(|k| *k == m).unwrap_or(0) as u8);
    let on = kind.is_some();
    let was = FOCUS_KIND.swap(code, Ordering::Relaxed);
    FOCUS.swap(on, Ordering::Relaxed) != on || was != code
}

/// Reads the downloads again; whether MoonGet started or stopped downloading. A MoonGet gone quiet for a minute is not.
fn read_downloads() -> bool {
    let d = shared::read::<serde_json::Value>(&shared::path("downloads.json"));
    let fresh = d.as_ref().and_then(|v| v.get("at")).and_then(serde_json::Value::as_u64).is_some_and(|at| shared::now_ms().saturating_sub(at) < 60_000);
    let now = fresh && d.as_ref().and_then(|v| v.get("active")).and_then(serde_json::Value::as_u64).unwrap_or(0) > 0;
    DOWNLOADED.store(d.as_ref().and_then(percent_of).unwrap_or(255), Ordering::Relaxed);
    DOWNLOADING.swap(now, Ordering::Relaxed) != now
}

pub fn follow(on: bool) {
    FOLLOW.store(on, Ordering::Relaxed);
}

/// The look worn now; `None` when there is none, or the user chose MoonFiles' own.
fn worn() -> Option<Arc<Worn>> {
    if !FOLLOW.load(Ordering::Relaxed) {
        return None;
    }
    WORN.read().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn theme_name() -> Option<String> {
    WORN.read().unwrap_or_else(|e| e.into_inner()).as_ref().map(|w| w.name.clone())
}

/// Light or dark, as the look is.
pub fn mode() -> Option<ThemePref> {
    worn().map(|w| if w.look.tokens.light { ThemePref::Light } else { ThemePref::Dark })
}

/// What is behind the window: nothing for a solid stone, Windows' own materials for a clear one. They are drawn by Windows' compositor
/// and cost this process nothing; MoonGlass, which copies and bends the screen, stays a choice of its own.
pub fn backdrop(own: BackdropPref) -> Option<BackdropPref> {
    let w = worn()?;
    Some(match w.look.finish.clear {
        c if c < 0.02 => BackdropPref::Solid,
        _ if w.look.material.liquid() => BackdropPref::Glass,
        _ if own == BackdropPref::Glass && matches!(w.look.material, Material::Glass | Material::Frost) => BackdropPref::Glass,
        c if c > 0.15 => BackdropPref::Acrylic,
        _ => BackdropPref::Mica,
    })
}

/// The launcher's liquid glass, for every glass of this process (the dock's islands, windows, menus): cut from the same numbers.
pub fn wear_glass() {
    let worn = worn().filter(|w| w.look.material.liquid() && w.look.finish.clear > 0.02);
    crate::dock::look::set_worn(worn.as_ref().map(|w| w.palette.dark));
    let own = worn.map(|w| {
        let g = w.look.glass;
        let c = |shift: u32| ((g.tint.0 >> shift) & 255) as f32 / 255.;
        rf_win::glass::Material { sigma: g.sigma as f32, saturate: g.saturate as f32, gain: g.gain as f32, lift: g.lift as f32, tint: [c(24), c(16), c(8)], density: g.density as f32, refract: g.refract as f32, fringe: g.fringe as f32, reflect: g.reflect as f32, angle: g.angle as f32, round: (w.look.finish.radius * 1.5).clamp(8., 24.) as f32 }
    });
    rf_win::glass::set_material(None, own);
}

/// The palette of the look, when it is a light (or a dark) one as asked.
pub fn palette(dark: bool) -> Option<Palette> {
    worn().filter(|w| w.palette.dark == dark).map(|w| w.palette)
}

/// The accent, for what asks Windows' accent colour (the Dock, MoonGlass, the folders' tint).
pub fn accent() -> Option<u32> {
    worn().map(|w| w.look.tokens.accent.rgb())
}

/// The stone itself, with nothing to see through it.
pub fn ground(dark: bool) -> Option<Hsla> {
    worn().filter(|w| w.palette.dark == dark).map(|w| Hsla { a: 1., ..color(w.look.tokens.canvas) })
}

/// The light inside the look, the colour it is laid on and how strong its specks are, while the look is grain (grain.rs draws them).
pub fn grain(dark: bool) -> Option<(foolmoon_core::theme::Wash, Color, f64)> {
    let w = worn().filter(|w| w.palette.dark == dark)?;
    Some((w.look.wash?, w.look.tokens.canvas, w.look.finish.grain))
}

/// Raised out of the stone: 1 for a button, 2 for a card, 3 for something that floats just over the page; with the stone's colour there.
/// `None` when `p` is not the worn look's, or is liquid glass: draw a hairline.
pub fn raised(p: &Palette, level: u8) -> Option<(Hsla, Vec<BoxShadow>)> {
    let w = worn_by(p)?;
    let r = &w.look.relief;
    let by = match level {
        0 | 1 => &r.raise1,
        2 => &r.raise2,
        _ => &r.raise3,
    };
    Some((solid(w.look.tokens.raise), shades(by)))
}

/// Pressed into the stone: 1 for a groove (a track, a field), 2 for a button held down.
pub fn sunk(p: &Palette, level: u8) -> Option<(Hsla, Vec<BoxShadow>)> {
    let w = worn_by(p)?;
    Some((solid(w.look.tokens.sunk), shades(if level < 2 { &w.look.relief.sink1 } else { &w.look.relief.sink2 })))
}

/// Menus, dialogs and cards over the page.
pub fn floating(p: &Palette) -> Option<Vec<BoxShadow>> {
    worn_by(p).map(|w| shades(&w.look.relief.float))
}

fn worn_by(p: &Palette) -> Option<Arc<Worn>> {
    worn().filter(|w| !p.liquid && w.palette.dark == p.dark)
}

fn solid(c: Color) -> Hsla {
    Hsla { a: 1., ..color(c) }
}

fn shades(s: &[Shade]) -> Vec<BoxShadow> {
    s.iter()
        .map(|s| {
            let b = BoxShadow::new(px(s.x as f32), px(s.y as f32), color(s.color)).blur_radius(px(s.blur as f32));
            if s.inset { b.inset() } else { b }
        })
        .collect()
}

fn color(c: Color) -> Hsla {
    let mut h: Hsla = rgb(c.rgb()).into();
    h.a = c.alpha();
    h
}

/// A look as MoonFiles' palette. The words come checked from the core: each can be read on every ground it stands on.
fn palette_of(look: &Look) -> Palette {
    let t = &look.tokens;
    let clear = look.finish.clear as f32;
    let dark = !t.light;
    let none = hsla(0., 0., 0., 0.);
    let veil = |c: Color, a: f32| Hsla { a, ..color(c) };
    // the window's ground carries the material; what lies on it is clear, or a step of the same stone
    let ground = veil(t.canvas, 1. - clear);
    // grain's light is in the window's ground (grain.rs): what lies on it is smoked glass, dark enough to read on
    let lit = look.wash.is_some();
    Palette {
        dark,
        window_bg: ground,
        titlebar_bg: none,
        sidebar_bg: none,
        content_bg: veil(t.stone, if lit { 0.5 } else if clear > 0.02 { (1. - clear).min(0.72) } else { 1. }),
        address_bg: veil(t.sunk, if lit { 0.7 } else if clear > 0.02 { 0.55 } else { 1. }),
        toolbar_bg: none,
        card_bg: color(t.float),
        bar_bg: none,
        tile_bg: veil(t.raise, if lit || clear > 0.02 { 0.72 } else { 1. }),
        tile_hover: color(t.raise.toward(t.ink1, 0.05)),
        border: color(t.line),
        divider: color(t.line),
        text: color(t.ink1),
        text_secondary: color(t.ink2),
        text_tertiary: color(t.ink3),
        accent: color(t.accent),
        accent_ink: color(t.accent_ink),
        accent_text: color(t.on_accent),
        hover: veil(t.ink1, if dark { 0.055 } else { 0.05 }),
        pressed: veil(t.ink1, if dark { 0.1 } else { 0.09 }),
        selection: color(t.accent_soft),
        selection_border: veil(t.accent, 0.55),
        tab_active: veil(t.raise, if lit || clear > 0.02 { 0.8 } else { 1. }),
        danger: color(t.bad),
        liquid: false,
    }
}

/// Reads the look again; true when it is another one.
fn read_look() -> bool {
    let next = Theme::load().map(|t| {
        let look = t.choice.resolve();
        Worn { name: t.name, palette: palette_of(&look), look }
    });
    let mut g = WORN.write().unwrap_or_else(|e| e.into_inner());
    if g.as_ref().map(|w| (&w.name, &w.look)) == next.as_ref().map(|w| (&w.name, &w.look)) {
        return false;
    }
    *g = next.map(Arc::new);
    true
}

/// Reads the look before the settings are applied and the first window is made, so that none opens in other colours first.
pub fn start() {
    read_look();
}

enum News {
    /// MoonFiles' settings file was written (by this process as well).
    Settings,
    Look,
    Apps,
    System,
    Shelf,
    Downloads,
    Wishes,
    Show,
    Quit,
}

/// Joins the other apps. `main`: the file manager itself, not one of its side processes (the dock, an Open/Save window, Peek), which
/// only wear the look.
pub fn init(main: bool, cx: &mut App) {
    let (tx, mut rx) = futures::channel::mpsc::unbounded::<News>();
    let said = tx.clone();
    read_focus();
    read_downloads();
    let wishes = crate::settings_sheet::wish_name();
    let wished = wishes.clone();
    let watch = shared::watch(&["theme.json", "apps.json", "system.json", "shelf.json", "downloads.json", &wishes], move |name| {
        let _ = said.unbounded_send(match name {
            n if n == wished => News::Wishes,
            "theme.json" => News::Look,
            "downloads.json" => News::Downloads,
            "system.json" => News::System,
            "shelf.json" => News::Shelf,
            _ => News::Apps,
        });
    });
    // the bar's settings are the launcher's too, and both write MoonFiles' own file: this process took no notice of what the launcher
    // had changed, showed the old values, and started a bar again that had been switched off there
    let said = tx.clone();
    let own = main.then(crate::settings::path).flatten().and_then(|p| p.parent().map(std::path::Path::to_path_buf));
    let settings = own.map(|dir| shared::watch_in(&dir, &["settings.toml"], move |_| drop(said.unbounded_send(News::Settings))));
    crate::installer::read_note();
    MAIN.store(main, Ordering::Relaxed);
    crate::settings::calm(foolmoon_core::Theme::calm());
    if main {
        // (a copy that is tried out does it in a shared folder of its own)
        if !apart() || std::env::var_os("FOOLMOON_SHARED").is_some() {
            crate::settings_sheet::init(cx);
        }
        join(tx);
    } else {
        hear_quit(tx);
    }
    cx.spawn(async move |cx| {
        use futures::StreamExt as _;
        let _watch = (watch, settings);
        while let Some(news) = rx.next().await {
            let _ = cx.update(|cx| match news {
                News::Look => {
                    crate::settings::calm(foolmoon_core::Theme::calm());
                    cx.set_reduce_motion(!crate::settings::animations());
                    if read_look() {
                        crate::settings::look_changed(cx);
                        crate::dock::look_worn(cx);
                    }
                    // (Ferry runs in the file manager itself only: elsewhere nothing is sent)
                    crate::ferry::tell_look(None, cx);
                }
                News::Settings => {
                    crate::settings::follow_others(cx);
                    crate::settings_sheet::changed(cx);
                }
                News::Wishes => crate::settings_sheet::wished(cx),
                News::Apps => {
                    crate::addons::forget();
                    if crate::installer::read_note() {
                        cx.refresh_windows();
                    }
                }
                News::System => {
                    if read_focus() {
                        cx.refresh_windows();
                    }
                }
                News::Downloads => {
                    if read_downloads() {
                        cx.refresh_windows();
                    }
                    // (the notch's moon fills; elsewhere nothing hears it)
                    crate::dock::hyperisland::apply(crate::dock::hyperisland::Event::Cover, cx);
                }
                News::Shelf => {
                    crate::shelf_view::changed();
                    cx.refresh_windows();
                }
                News::Show => crate::workspace::route_ipc(String::new(), cx),
                // Peek ends its own way (its pending saves first): quit_all is the file manager's, and with Peek's "stays alone" set
                // it closed nothing, so an install found Peek still running and had to set it aside
                News::Quit if crate::background::PEEK_PROCESS.load(Ordering::Relaxed) => crate::look::app::quit_now(cx),
                News::Quit => crate::background::quit_all(cx),
            });
        }
    })
    .detach();
}

/// A copy that is tried out beside the real one.
fn apart() -> bool {
    std::env::var_os("MOONFILES_JOIN").is_none() && ["MOONFILES_MULTI_INSTANCE", "MOONFILES_INSTANCE", "MOONFILES_CONFIG_DIR"].iter().any(|v| std::env::var_os(v).is_some())
}

#[cfg(not(windows))]
fn join(_: futures::channel::mpsc::UnboundedSender<News>) {}

/// The Dock and Peek run without the main program, and an installer or the launcher's update asks MoonFiles to close with "quit"
/// before it replaces the files. Only the main program heard it: with the Dock alone running an update could never close it
/// (MoonFiles' files stayed in use and the install gave up), so the Dock and Peek hear it too. The shell guard starts the Dock
/// again, from the new files.
#[cfg(windows)]
fn hear_quit(tx: futures::channel::mpsc::UnboundedSender<News>) {
    if ["MOONFILES_MULTI_INSTANCE", "MOONFILES_INSTANCE", "MOONFILES_CONFIG_DIR"].iter().any(|v| std::env::var_os(v).is_some()) {
        return;
    }
    let _ = foolmoon_core::call::on(crate::installer::ID, "quit", move || drop(tx.unbounded_send(News::Quit)));
}
#[cfg(not(windows))]
fn hear_quit(_: futures::channel::mpsc::UnboundedSender<News>) {}

#[cfg(windows)]
fn join(tx: futures::channel::mpsc::UnboundedSender<News>) {
    use crate::installer::ID;
    use foolmoon_core::{apps, call, pipe};
    // a copy that is tried out beside the real one takes nobody's place (MOONFILES_JOIN: unless just that is tried)
    if apart() {
        return;
    }
    let _ = std::thread::Builder::new().name("foolmoon-join".into()).spawn(move || {
        if let Err(e) = apps::register(ID, "MoonFiles", env!("CARGO_PKG_VERSION"), SEARCH_PIPE) {
            log::warn!("the shared list of apps: {e}");
        }
        let (a, b) = (tx.clone(), tx);
        let _ = call::on(ID, "show", move || drop(a.unbounded_send(News::Show)));
        let _ = call::on(ID, "quit", move || drop(b.unbounded_send(News::Quit)));
        // (one thread that sleeps in Windows until somebody asks)
        match pipe::serve(SEARCH_PIPE, 1, answer) {
            Ok(server) => *SERVER.lock().unwrap_or_else(|e| e.into_inner()) = Some(server),
            Err(e) => log::warn!("the launcher's file search is not answered: {e}"),
        }
    });
}

/// Answers as long as it is kept.
#[cfg(windows)]
static SERVER: std::sync::Mutex<Option<foolmoon_core::pipe::Server>> = std::sync::Mutex::new(None);

#[derive(Serialize)]
struct Hit {
    path: String,
    name: String,
    dir: bool,
    mtime: u64,
    size: u64,
}

/// "`limit` tab `query`" as the launcher asks it, or the query alone.
fn question(line: &str) -> (usize, &str) {
    match line.split_once('\t').and_then(|(n, q)| Some((n.trim().parse::<usize>().ok()?, q))) {
        Some((limit, q)) => (limit.clamp(1, 60), q.trim()),
        None => (20, line.trim()),
    }
}

#[cfg(windows)]
fn answer(line: &str) -> String {
    let (limit, query) = question(line);
    if query.is_empty() {
        return "[]".into();
    }
    let hits: Vec<Hit> = crate::quick_search::search_files(query, true)
        .items
        .into_iter()
        .filter_map(|item| {
            let crate::quick_search::Target::Path { path, .. } = item.target else { return None };
            let meta = std::fs::metadata(&path).ok();
            let secs = |t: std::time::SystemTime| t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            Some(Hit {
                name: path.file_name().map_or(item.title.to_string(), |n| n.to_string_lossy().into_owned()),
                dir: meta.as_ref().is_some_and(|m| m.is_dir()),
                size: meta.as_ref().filter(|m| m.is_file()).map_or(0, |m| m.len()),
                mtime: meta.and_then(|m| m.modified().ok()).map_or(0, secs),
                path: path.display().to_string(),
            })
        })
        .take(limit)
        .collect();
    serde_json::to_string(&hits).unwrap_or_else(|_| "[]".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use foolmoon_core::Choice;

    #[test]
    fn the_launcher_asks_with_or_without_a_limit() {
        assert_eq!(question("12\tbudget 2026"), (12, "budget 2026"));
        assert_eq!(question("readme"), (20, "readme"));
        assert_eq!(question("900\tx"), (60, "x"));
        assert_eq!(question("a\tb"), (20, "a\tb"));
    }

    /// Words on what they stand on, in every material: the palette hands over what the core worked out and loses none of it.
    #[test]
    fn every_material_can_be_read() {
        fn light(c: gpui_kit::Rgba) -> f32 {
            let l = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
            0.2126 * l(c.r) + 0.7152 * l(c.g) + 0.0722 * l(c.b)
        }
        let on = |ink: Hsla, ground: Hsla| {
            let g: gpui_kit::Rgba = Hsla { a: 1., ..ground }.into();
            let (a, b) = (light(g.blend(ink.into())), light(g));
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        };
        for material in Material::ALL {
            let p = palette_of(&Choice { material, ..Default::default() }.resolve());
            for (what, ink, want) in [("text", p.text, 7.), ("second", p.text_secondary, 4.5), ("third", p.text_tertiary, 4.5), ("accent", p.accent_ink, 4.5), ("danger", p.danger, 4.4)] {
                for ground in [p.window_bg, p.content_bg, p.card_bg, p.tile_bg] {
                    assert!(on(ink, ground) >= want, "{material:?}: {what} {:.2}", on(ink, ground));
                }
            }
            assert!(on(p.accent_text, p.accent) >= 4.4, "{material:?}: on the accent");
        }
    }

    #[test]
    fn a_solid_stone_needs_nothing_behind_it() {
        let look = Choice { material: Material::Ceramic, ..Default::default() }.resolve();
        let p = palette_of(&look);
        assert_eq!((p.window_bg.a, p.content_bg.a, p.dark), (1., 1., false));
        let glass = palette_of(&Choice { material: Material::Glass, ..Default::default() }.resolve());
        assert!(glass.window_bg.a < 0.8 && glass.dark);
    }
}
