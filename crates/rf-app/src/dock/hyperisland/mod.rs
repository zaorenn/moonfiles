//! HyperIsland: a capsule that rises out of the middle island's top edge for a moment when something happens on the PC (the volume,
//! the brightness, the music, a headset, the charger, the keyboard language, a drive that may be pulled out), like the iPhone's
//! Dynamic Island. Design: notes/design/2026-12-13-hyperisland.md; the rules (what shows, how long, which form, what size) are
//! `rf_win::dock::hyperisland`.
//!
//! HOW IT IS SHOWN. The capsule is as wide as what it says (`rules::content_width`) and stands centred just above the middle
//! island, never over its icons. It grows out of a small pill on the island's top edge and changes size on a spring (another alert,
//! the expanded form, a longer song title): one window per Dock, as large as the largest capsule, whose glass is a SHAPE that moves
//! (as a growing panel's) and whose region is the capsule, so a click beside it goes to whatever lies below. (A first version grew
//! the whole middle island: the glass could never be narrower than the island, and a volume bar was lost in it.) In full screen
//! (the Dock hidden) the same capsule stands at the bottom of the monitor. The window is never activated in its compact form; a
//! click opens the expanded form, which takes the keyboard so that Escape puts it back.
//!
//! WHAT RUNS. Nothing while nothing is shown: one timer to the model's next deadline, frames only while the capsule moves.
//!
//! AS A NOTCH (`dock_notch`, "Tek parça"). The same capsule hangs from the middle of the main screen's top edge and stays: with
//! nothing to tell it says the time, the track that plays and what downloads. A click, or whatever else opens Start on that screen,
//! unfolds it into the Start panel, whose glass starts as the notch's rectangle and goes back into it ([`Unfold`]). Both windows
//! begin [`LIFT`] above the screen's edge, so that the glass's upper corners are off the screen and only the lower two are round.

pub(crate) mod sources;
mod view;

use std::time::Duration;

use gpui_kit::*;
use rf_win::dock::hyperisland::{self as rules, Activity, Form, Island};
use rf_win::dock::layout::Rect;
use rf_win::dock::panel as geo;

use super::backdrop;
use super::host::{self, Kind};

pub use view::HyperView;

/// What can happen to HyperIsland.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Something happened: it takes the compact place.
    Push(Activity),
    /// The double click: the next activity comes round (closed included).
    Cycle,
    /// The click: the compact activity opens.
    Expand,
    /// Escape or a click elsewhere: the expanded form is put back.
    Collapse,
    /// The playing track's cover came or changed: only drawn again.
    Cover,
}

struct Hyper {
    window: WindowHandle<HyperView>,
    hwnd: isize,
    model: Island,
    /// The window is on the screen (or on its way out).
    shown: bool,
    /// The closing motion is running: the window is hidden when it ends.
    closing: bool,
    timer: Option<Task<()>>,
    hide: Option<Task<()>>,
    /// The alerts' sources (dropped with HyperIsland: nothing is watched while it is off).
    _sources: Option<sources::Sources>,
    /// The window's rectangle (screen device px): the box the capsule moves in.
    frame: Rect,
    /// The capsule's motion (screen device px) and the scale of its monitor.
    motion: Motion,
    scale: f32,
    /// The monitor it stands on (another monitor: it rises anew there).
    mon: Option<host::MonId>,
    /// It stands as the notch.
    notch: bool,
}

impl Global for Hyper {}

fn hyper_mut(cx: &mut App) -> Option<&mut Hyper> {
    if cx.has_global::<Hyper>() { Some(cx.global_mut::<Hyper>()) } else { None }
}

/// The settings were read (at the Dock's start, and whenever the file is read again): HyperIsland starts or stops with its switch.
pub(crate) fn on_settings(cx: &mut App) {
    let want = cx.try_global::<crate::settings::Settings>().is_some_and(|s| s.dock_hyperisland || s.dock_notch);
    match (want, cx.has_global::<Hyper>()) {
        (true, false) => start(cx),
        (false, true) => stop(cx),
        _ => {}
    }
    // (the notch stands by itself, without waiting for news; at the Dock's start its islands are not laid out yet)
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_millis(300)).await;
        cx.update(refresh);
    })
    .detach();
}

/// How far above the screen's edge the notch's windows begin, and how round its lower corners are (logical px).
pub(crate) const LIFT: f32 = 24.0;
const NOTCH_RADIUS: f32 = 18.0;

/// The notch stands on the main screen now: its switch is on, and neither the launcher's own notch nor a full-screen program has the screen.
fn notch_here(cx: &App) -> bool {
    cx.try_global::<crate::settings::Settings>().is_some_and(|s| s.dock_notch) && !host::is_aside(host::MonId::HOME, cx) && !host::is_fullscreen_on(host::MonId::HOME, cx)
}

/// The Start panel asked for now comes out of the notch.
pub(crate) fn unfolds(cx: &App) -> bool {
    host::active(cx).is_home() && notch_here(cx)
}

fn home_monitor(cx: &App) -> Option<(f32, Rect)> {
    let mon = host::dock_monitors(cx).into_iter().find(|(m, _)| m.is_home())?.1.rect;
    Some((host::home_work(cx)?.0, mon))
}

/// Where the Start panel's window stands when it comes out of the notch (`panel`: its size, wherever it is).
pub(crate) fn unfolded_rect(panel: Rect, cx: &App) -> Option<Rect> {
    let (scale, mon) = home_monitor(cx).filter(|_| unfolds(cx))?;
    let left = (mon.left + mon.right) / 2 - panel.width() / 2;
    Some(Rect::new(left, mon.top - lift_px(scale), left + panel.width(), mon.top + panel.height()))
}

fn lift_px(scale: f32) -> i32 {
    (LIFT * scale).round() as i32
}

/// The Start panel coming out of the notch, or going back into it.
pub(crate) struct Unfold {
    /// Between the notch and the whole panel, screen device px.
    motion: Motion,
    /// Waiting since then for the panel's glass (as a growing panel does): until it runs, the notch below is what is seen.
    waiting: Option<u64>,
    /// The panel's window.
    window: Rect,
    scale: f32,
}

/// One frame of [`Unfold`], in the window's logical px.
#[derive(Clone, Copy)]
pub(crate) struct UnfoldFrame {
    pub rect: [f32; 4],
    pub radius: f32,
    /// How much of the panel's content is seen, 0 to 1.
    pub content: f32,
    pub moving: bool,
    /// Its glass is not there yet: nothing of the panel is drawn.
    pub waiting: bool,
}

impl Unfold {
    /// Out of the notch into the panel's `window`, or from where an earlier motion is.
    pub fn open(before: Option<Unfold>, window: Rect, cx: &App) -> Option<Unfold> {
        let (scale, mon) = home_monitor(cx).filter(|_| unfolds(cx))?;
        let now = backdrop::now_ms();
        let from = before.map_or_else(|| resting(mon, scale, cx), |u| u.at(now));
        let to = Rect::new(window.left, window.top + lift_px(scale), window.right, window.bottom);
        Some(Unfold { motion: Motion::calm(from, to, now), waiting: Some(now), window, scale })
    }

    /// The panel's glass was asked for: the motion begins with its first frame, or without it when none is coming.
    pub fn arm(&mut self, hwnd: isize) {
        let now = backdrop::now_ms();
        if self.waiting.is_some_and(|since| rf_win::dock::grow::arm_done(super::grow_host::engine(hwnd), now.saturating_sub(since))) {
            self.waiting = None;
            self.motion.start_ms = now;
        }
    }

    pub fn close(&mut self, cx: &App) {
        let now = backdrop::now_ms();
        let Some((scale, mon)) = home_monitor(cx) else { return };
        self.motion = Motion::calm(self.at(now), resting(mon, scale, cx), now);
        self.waiting = None;
    }

    fn at(&self, now: u64) -> Rect {
        if self.waiting.is_some() { self.motion.from } else { self.motion.at(now) }
    }

    pub fn frame(&self) -> UnfoldFrame {
        let now = backdrop::now_ms();
        let (r, s) = (self.at(now), self.scale.max(0.1));
        let whole = (self.window.height() as f32 / s - LIFT).max(1.0);
        let notch = rules::COMPACT_H;
        let grown = (r.height() as f32 / s - notch) / (whole - notch).max(1.0);
        UnfoldFrame {
            rect: [(r.left - self.window.left) as f32 / s, (r.top - self.window.top) as f32 / s, r.width() as f32 / s, r.height() as f32 / s],
            radius: NOTCH_RADIUS,
            content: ((grown - 0.35) / 0.55).clamp(0.0, 1.0),
            moving: self.waiting.is_some() || !self.motion.done(now),
            waiting: self.waiting.is_some(),
        }
    }

    /// The glass of this frame: its shape in the window's device px, and its radius.
    pub fn glass(&self, f: &UnfoldFrame) -> ([f32; 4], f32) {
        let s = self.scale;
        ([f.rect[0] * s, f.rect[1] * s, f.rect[2] * s, f.rect[3] * s], f.radius * s)
    }

    /// How long the panel's window has to stay while it goes back.
    pub fn close_ms() -> u64 {
        Motion::calm(Rect::default(), Rect::default(), 0).duration_ms()
    }
}

/// The notch where it is, or will be, at rest.
fn resting(mon: Rect, scale: f32, cx: &App) -> Rect {
    front(cx).map_or_else(|| rules::notch_rect(Form::Compact, rules::Kind::Standing, rules::MIN_W, mon, scale), |(form, a, _)| rules::notch_rect(form, a.kind(), rules::content_width(&a), mon, scale))
}

/// The glass's shape and the window's region become `shape` (device px in the window), from the message loop. With a `lift` (device px)
/// the glass goes on above the shape's top edge, which is the screen's: only its lower corners are round.
pub(crate) fn send_shape(hwnd: isize, shape: [f32; 4], radius: f32, lift: f32, dark: bool, cx: &App) {
    cx.spawn(async move |_| {
        let [x, y, w, h] = shape;
        rf_win::glass::set_options(hwnd, rf_win::glass::GlassOptions { dark, radius_px: Some(radius), cut_corners: true, shape: Some([x, y - lift, w, h + lift]), shadow: None });
        region(hwnd, shape, radius, lift);
    })
    .detach();
}

/// The window's region: `shape`, with square upper corners when it hangs from the screen's edge. Outside any update of the app.
pub(crate) fn region(hwnd: isize, [x, y, w, h]: [f32; 4], radius: f32, lift: f32) {
    let mut rc = windows::Win32::Foundation::RECT::default();
    let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::GetClientRect(windows::Win32::Foundation::HWND(hwnd as *mut _), &mut rc) };
    let upper = [x, y, w, (h - radius).max(0.0)];
    rf_win::dock::hit::set_region(hwnd, &rf_win::dock::hit::parts([x, y, w, h], radius, if lift > 0.0 { std::slice::from_ref(&upper) } else { &[] }, rc.right - rc.left, rc.bottom - rc.top));
}

/// What is shown: the form, the activity in front and the one before it. The notch always says something.
pub(crate) fn front(cx: &App) -> Option<(Form, Activity, Option<Activity>)> {
    let h = cx.try_global::<Hyper>()?;
    match h.model.form() {
        Form::Hidden => notch_here(cx).then(|| (Form::Compact, sources::standing(), None)),
        form => Some((form, h.model.compact()?.clone(), h.model.minimal().cloned())),
    }
}

/// How far above the capsule its glass begins now, logical px (0: it is not the notch).
pub(crate) fn lift(cx: &App) -> f32 {
    if cx.try_global::<Hyper>().is_some_and(|h| h.notch) { LIFT } else { 0.0 }
}

/// The window's size, logical px: the widest capsule (with its circle) and the tallest expanded form, so that it never resizes while
/// the capsule moves.
fn frame_size() -> (f32, f32) {
    let w = (rules::MAX_W + rules::GAP + rules::MINIMAL_D).max(rules::EXPANDED_W) + 8.0;
    let h = rules::expanded_height(rules::Kind::Music).max(rules::expanded_height(rules::Kind::Headset)) + 8.0;
    (w, h + LIFT)
}

/// Starts HyperIsland (its switch is on and it is not running).
fn start(cx: &mut App) {
    if cx.has_global::<Hyper>() {
        return;
    }
    let Some((scale, _)) = host::monitor_work(cx) else { return };
    let near = host::visible_glass_rect(Kind::Middle, cx).unwrap_or(Rect::new(0, 0, 1, 1));
    let Some(window) = super::popup_win::open_hidden(frame_size(), None, near, scale, |cx| apply(Event::Collapse, cx), |window, cx| HyperView::new(window, cx), cx) else {
        return;
    };
    let hwnd = window.read_with(cx, |v, _| v.hwnd()).unwrap_or(0);
    let none = Rect::new(0, 0, 0, 0);
    cx.set_global(Hyper {
        window,
        hwnd,
        model: Island::new(),
        shown: false,
        closing: false,
        timer: None,
        hide: None,
        _sources: None,
        frame: none,
        motion: Motion::instant(none, none),
        scale,
        mon: None,
        notch: false,
    });
    let started = sources::start(cx);
    if let Some(h) = hyper_mut(cx) {
        h._sources = Some(started);
    }
    log::info!("hyperisland: started");
}

/// Stops HyperIsland (the switch turned off, the Dock closing): the window goes.
fn stop(cx: &mut App) {
    if !cx.has_global::<Hyper>() {
        return;
    }
    let h = cx.remove_global::<Hyper>();
    let _ = h.window.update(cx, |_, window, _| window.remove_window());
    log::info!("hyperisland: stopped");
}

/// Previous, play / pause or next (the expanded music form).
pub(crate) fn transport(t: rf_win::sysstatus::media::Transport, cx: &App) {
    if let Some(s) = cx.try_global::<Hyper>().and_then(|h| h._sources.as_ref()) {
        s.transport(t);
    }
}

/// Whether a double click on the middle island's empty glass goes to HyperIsland: it has something, shown or closed by the user.
pub(crate) fn takes_double_click(cx: &App) -> bool {
    cx.try_global::<Hyper>().is_some_and(|h| h.model.has_live())
}

/// The activities and the form now, for the view.
pub(crate) fn model(cx: &App) -> Option<&Island> {
    cx.try_global::<Hyper>().map(|h| &h.model)
}

/// Where the capsule is now, in the window's logical px (x, y, w, h), whether it is still moving, and the window's scale.
pub(crate) fn capsule_now(cx: &App) -> Option<([f32; 4], bool, f32)> {
    let h = cx.try_global::<Hyper>().filter(|h| h.shown)?;
    let now = backdrop::now_ms();
    let r = h.motion.at(now);
    let s = h.scale.max(0.1);
    let x = (r.left - h.frame.left) as f32 / s;
    let y = (r.top - h.frame.top) as f32 / s;
    Some(([x, y, r.width() as f32 / s, r.height() as f32 / s], !h.motion.done(now), s))
}

/// What the island still says in a focus session: the answer to a key the user pressed, and what must not wait. Pure.
fn in_focus_too(a: &Activity) -> bool {
    matches!(a, Activity::Volume { .. } | Activity::Brightness { .. } | Activity::Language { .. } | Activity::SafeToRemove { .. } | Activity::Power { low: true, .. })
}

/// Something happened (from the sources, the islands, the view).
pub fn apply(event: Event, cx: &mut App) {
    let now = backdrop::now_ms();
    let Some(h) = hyper_mut(cx) else { return };
    match event {
        // in a focus session: only what the user did and what matters
        Event::Push(a) if crate::foolmoon_bridge::in_focus() && !in_focus_too(&a) => {}
        Event::Push(a) => h.model.push(a, now),
        Event::Cycle => h.model.cycle(now),
        Event::Expand => h.model.expand(),
        Event::Collapse => h.model.collapse(now),
        Event::Cover => {}
    }
    refresh(cx);
}

/// The small pill on the island's top edge (or the monitor's bottom) the capsule grows out of and shrinks back into.
fn seed_of(target: Rect, scale: f32, notch: bool) -> Rect {
    let w = (44.0 * scale).round() as i32;
    let cx = (target.left + target.right) / 2;
    if notch {
        return Rect::new(cx - w / 2, target.top, cx - w / 2 + w, target.top);
    }
    Rect::new(cx - w / 2, target.bottom, cx - w / 2 + w, target.bottom)
}

/// The notch took the main screen, or gave it back.
pub(super) fn on_aside(cx: &mut App) {
    refresh(cx);
}

/// Shows what the model says: rises, changes size, or shrinks back.
fn refresh(cx: &mut App) {
    let now = backdrop::now_ms();
    let Some(h) = hyper_mut(cx) else { return };
    h.model.tick(now);
    let (hwnd, shown, closing) = (h.hwnd, h.shown, h.closing);
    let Some((form, a, _)) = front(cx) else {
        if shown && !closing {
            close(cx);
        }
        schedule(cx);
        return;
    };
    let notch = notch_here(cx);
    // the monitor the user is looking at: the one of the window in front (unless a panel is open on another monitor's dock)
    let docks: Vec<(host::MonId, Rect)> = host::dock_monitors(cx).into_iter().map(|(m, info)| (m, info.rect)).collect();
    let rects: Vec<Rect> = docks.iter().map(|(_, r)| *r).collect();
    let primary = docks.iter().find(|(m, _)| m.is_home()).or(docks.first()).map(|(_, r)| *r).unwrap_or(Rect::new(0, 0, 1, 1));
    let target_mon = rules::target_monitor(rf_win::dock::fullscreen::foreground().map(|f| f.rect), &rects, primary);
    if !notch && let Some((mon, _)) = docks.iter().find(|(_, r)| *r == target_mon) {
        host::claim_active(*mon, cx);
    }
    let mon = if notch { host::MonId::HOME } else { host::active(cx) };
    // (the notch shows its own calls, music and timers there)
    if host::is_aside(mon, cx) {
        if shown && !closing {
            close(cx);
        }
        schedule(cx);
        return;
    }
    let full_screen = host::is_fullscreen_on(mon, cx);
    if full_screen && rf_win::dock::fullscreen::exclusive_d3d() {
        // (never over exclusive full screen: a game drawing straight to the screen would break or drop out of it; the times still run)
        schedule(cx);
        return;
    }
    let Some((scale, _)) = (if notch { host::home_work(cx) } else { host::monitor_work(cx) }) else { return };
    let anchor = if notch {
        primary
    } else if full_screen {
        docks.iter().find(|(m, _)| *m == mon).map_or(target_mon, |(_, r)| *r)
    } else {
        let Some(glass) = host::visible_glass_rect(Kind::Middle, cx) else { return };
        glass
    };
    let target = if notch { rules::notch_rect(form, a.kind(), rules::content_width(&a), anchor, scale) } else { rules::rect_sized(form, a.kind(), rules::content_width(&a), anchor, scale, full_screen) };
    // the window: centred on the capsule's place, as large as the largest capsule, standing on the same bottom edge
    let (fw, fh) = frame_size();
    let (fw, fh) = ((fw * scale).round() as i32, (fh * scale).round() as i32);
    let mid = (target.left + target.right) / 2;
    let top = if notch { target.top - lift_px(scale) } else { target.bottom - fh };
    let frame = Rect::new(mid - fw / 2, top, mid - fw / 2 + fw, top + fh);
    let animate = crate::settings::animations();
    let Some(h) = hyper_mut(cx) else { return };
    let moved = h.mon.is_some_and(|m| m != mon) || h.notch != notch;
    let rising = !shown || moved || closing;
    let from = if rising && !(closing && !moved) { seed_of(target, scale, notch) } else { h.motion.at(now) };
    // (the same place again, a share of a download that went on: the motion there is goes on)
    if rising || h.motion.to != target {
        h.motion = if animate { Motion::new(from, target, now) } else { Motion::instant(from, target) };
    }
    let place = h.frame != frame || !shown || moved;
    h.frame = frame;
    h.scale = scale;
    h.mon = Some(mon);
    h.notch = notch;
    h.closing = false;
    h.hide = None;
    h.shown = true;
    let window = h.window;
    if place {
        let first = !shown || moved;
        let dark = host::island_glass(Kind::Middle, cx).is_some_and(|i| i.borrow().dark());
        cx.spawn(async move |cx| {
            if first {
                rf_win::window::set_dark_mode(hwnd, dark);
                rf_win::dock::grow::set_frameless(hwnd, true);
            }
            geo::show_at(hwnd, frame);
            if first {
                cx.update(|cx| {
                    let _ = window.update(cx, |v, window, cx| v.on_shown(dark, window, cx));
                });
            }
        })
        .detach();
    }
    redraw(cx);
    schedule(cx);
}

/// The last activity is over (or the user closed it): the capsule shrinks back into its pill, then the window is hidden.
fn close(cx: &mut App) {
    let now = backdrop::now_ms();
    let animate = crate::settings::animations();
    let Some(h) = hyper_mut(cx) else { return };
    let from = h.motion.at(now);
    let seed = seed_of(from, h.scale, h.notch);
    h.motion = if animate { Motion::new(from, seed, now) } else { Motion::instant(from, seed) };
    h.closing = true;
    h.timer = None;
    let wait = h.motion.duration_ms();
    let task = cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_millis(wait + 20)).await;
        cx.update(hide_now);
    });
    if let Some(h) = hyper_mut(cx) {
        h.hide = Some(task);
    }
    redraw(cx);
}

fn hide_now(cx: &mut App) {
    let Some(h) = hyper_mut(cx) else { return };
    // (something came while it was shrinking: `refresh` turned it round and dropped this task; a late run changes nothing)
    if !h.closing {
        return;
    }
    h.shown = false;
    h.closing = false;
    h.hide = None;
    h.mon = None;
    let (hwnd, window) = (h.hwnd, h.window);
    // (a window call from the message loop, never inside an update of the app: hiding moves the window, and GPUI's own handling of
    // that move borrows the app; made here it found the app borrowed, seen in a try dock's log)
    cx.spawn(async move |_| geo::hide(hwnd)).detach();
    let _ = window.update(cx, |v, window, cx| v.on_hidden(window, cx));
}

/// One timer, to the model's next deadline (none while nothing will change by itself).
fn schedule(cx: &mut App) {
    let Some(h) = cx.try_global::<Hyper>() else { return };
    let news = h.model.next_deadline().map(|at| at.saturating_sub(backdrop::now_ms()) + 5);
    // (the notch says the time)
    let minute = notch_here(cx).then(|| u64::from(rf_win::dock::clock::ms_until_next_minute(&rf_win::dock::clock::local_time())) + 50);
    let Some(wait) = news.into_iter().chain(minute).min() else {
        if let Some(h) = hyper_mut(cx) {
            h.timer = None;
        }
        return;
    };
    let task = cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_millis(wait)).await;
        cx.update(|cx| {
            // (a MoonGet that went away says nothing any more)
            crate::foolmoon_bridge::downloads_again();
            refresh(cx);
        });
    });
    if let Some(h) = hyper_mut(cx) {
        h.timer = Some(task);
    }
}

/// The view draws again (every change of the model or the motion).
fn redraw(cx: &mut App) {
    if let Some(window) = cx.try_global::<Hyper>().map(|h| h.window) {
        let _ = window.update(cx, |_, _, cx| cx.notify());
    }
}

// ---------------------------------------------------------------- the capsule's motion

/// The capsule's rectangle on the spring (screen device px): the spring a grown panel's change of size moves on (`grow::RESIZE_MS`,
/// `grow::RESIZE_BOUNCE`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    from: Rect,
    to: Rect,
    start_ms: u64,
    instant: bool,
    bounce: f32,
}

impl Motion {
    pub fn new(from: Rect, to: Rect, start_ms: u64) -> Motion {
        Motion { from, to, start_ms, instant: false, bounce: rf_win::dock::grow::RESIZE_BOUNCE }
    }

    /// Without the bounce (a whole panel): never past its end. One step with "Animations" off.
    pub fn calm(from: Rect, to: Rect, start_ms: u64) -> Motion {
        Motion { from, to, start_ms, instant: !crate::settings::animations(), bounce: 0.0 }
    }

    /// With "Animations" off: one step.
    pub fn instant(from: Rect, to: Rect) -> Motion {
        Motion { from, to, start_ms: 0, instant: true, bounce: 0.0 }
    }

    /// How long the motion takes before it lands exactly (the spring is well within a pixel by then).
    pub fn duration_ms(&self) -> u64 {
        if self.instant { 0 } else { (rf_win::dock::grow::RESIZE_MS * 1.5) as u64 }
    }

    /// The motion has landed.
    pub fn done(&self, now_ms: u64) -> bool {
        now_ms.saturating_sub(self.start_ms) >= self.duration_ms()
    }

    pub fn at(&self, now_ms: u64) -> Rect {
        let t = now_ms.saturating_sub(self.start_ms);
        if self.instant || t >= self.duration_ms() {
            return self.to;
        }
        let spring = rf_win::dock::spring::Spring::new(rf_win::dock::grow::RESIZE_MS, self.bounce);
        let (left, _) = spring.at(1.0, 0.0, t as f32);
        let s = 1.0 - left;
        let mix = |a: i32, b: i32| (a as f32 + (b - a) as f32 * s).round() as i32;
        Rect::new(mix(self.from.left, self.to.left), mix(self.from.top, self.to.top), mix(self.from.right, self.to.right), mix(self.from.bottom, self.to.bottom))
    }
}

#[cfg(test)]
mod tests {
    use super::{Activity, Motion, in_focus_too};
    use rf_win::dock::layout::Rect;

    #[test]
    fn a_focus_session_hears_only_the_users_keys_and_what_must_not_wait() {
        assert!(in_focus_too(&Activity::Volume { level: 0.4, muted: false }));
        assert!(in_focus_too(&Activity::Power { plugged: false, percent: Some(9), low: true }));
        assert!(!in_focus_too(&Activity::Power { plugged: true, percent: Some(80), low: false }), "the charger is news for later");
        assert!(!in_focus_too(&Activity::Music { title: "t".into(), artist: "a".into(), app: "x".into(), playing: true }));
    }

    #[test]
    fn the_full_screen_form_moves_on_the_spring_and_lands_exactly() {
        let (from, to) = (Rect::new(1170, 1410, 1390, 1410), Rect::new(1170, 1374, 1390, 1410));
        let m = Motion::new(from, to, 0);
        assert_eq!(m.at(0), from);
        assert_eq!(m.at(m.duration_ms() + 1000), to);
        let mid = m.at(m.duration_ms() / 2);
        assert!(mid.top < from.top && mid.top >= to.top - 12, "on its way, a little past at most: {mid:?}");
    }

    #[test]
    fn with_animations_off_the_motion_is_one_step() {
        let m = Motion::instant(Rect::new(0, 0, 0, 0), Rect::new(0, 0, 220, 36));
        assert_eq!(m.at(0), Rect::new(0, 0, 220, 36));
    }
}
