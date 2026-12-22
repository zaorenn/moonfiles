//! Our own window switcher (shell plan increment G1), the app's side: a centred glass panel with one card per window, a live picture
//! through DWM on each card, opened by a command or by a function the shell host calls. The model, the rules, the chord, the layout
//! and the activation sequence are `rf_win::switcher` (pure where they can be, tested there); this module makes the window.
//!
//! HOW IT IS OPENED IN THIS TRACK. Only `MoonFiles --switcher-preview` (see [`open_preview`]): the switcher is shown once, as if
//! the chord had been pressed, and stays until a window is chosen (Enter, a click), Escape, Alt+F4, or the window loses the
//! foreground (a click outside it, or a foreground that stays somebody else's, also put it away: `rf_win::switcher::watch`).
//! Tab / Shift+Tab step, the arrows move over the grid. NO global hotkey and NO keyboard hook is registered by anything
//! that runs here. The shell host, later, calls [`open`] when its chord fires and feeds the chord's effects to [`apply_effect`]
//! (the chord and the hook are `rf_win::switcher::{chord, hook}`).
//!
//! WHAT EXISTS WHEN. Alt+Tab has to be there at the press, and making the window was most of the wait (35 ms to make it, 75 ms until
//! its first picture, of 135 to 155 ms in all). So a host whose Alt+Tab is ours keeps the window ([`keep_ready`]): it is made once,
//! ahead of the first press, and between two openings it is hidden and empty: no thumbnails, no glass, no timer, no frame drawn.
//! [`open`] lists the windows, gives the hidden window its size and its cards and shows it; [`close`] hides it at once and empties
//! it. Without `keep_ready` (the preview) the window is made and removed each time. A few dozen small icon bitmaps are kept as well
//! (`view::forget_icons` lets go of them). Every opening is logged at info level, a slow one as a warning.
//!
//! WHERE IT OPENS. On the monitor under the pointer, centred in its work area, sized by `rf_win::switcher::layout` for the number of
//! windows (up to about 12 at full size, more scale the cards down). It takes the foreground (the click or the chord that opened
//! it was ours), so choosing a window can bring that window forward by the ordinary rules; Escape and losing the foreground give
//! the window that was in front before its place back.

pub mod keys;
mod view;

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::*;
use rf_win::dock::panel as geo;
use rf_win::switcher::activate::{self, Outcome, Win32Ops};
use rf_win::switcher::chord::{Effect, Scope};
use rf_win::switcher::hook;
use rf_win::switcher::layout;
use rf_win::switcher::layout::Layout;
use rf_win::switcher::session::Session;
use rf_win::switcher::{ComRoute, Options};

use view::Opening;
pub use view::{SwitcherView, forget_icons};

/// The command-line argument that shows the switcher once.
pub const ARG: &str = "--switcher-preview";

/// What the switcher is asked to open with.
#[derive(Clone)]
pub struct OpenRequest {
    pub scope: Scope,
    /// Shift+Tab opened it: start on the oldest window instead of the previous one.
    pub backwards: bool,
    /// The keys come from the host's keyboard hook ([`apply_effect`]), so the switcher's window is not expected to be the one in
    /// front: only a click outside puts it away on its own (the host ends it on Alt's release, Escape and so on). False for a
    /// switcher opened by a command, which also goes when the foreground stays somebody else's.
    pub hooked: bool,
    /// Called once, after the switcher has closed for ANY reason (a card chosen, Escape, a click, the foreground lost), so that a
    /// host can tell its chord (`Chord::closed_elsewhere`): otherwise its chord would stay open and go on swallowing Tab, the
    /// arrows, Enter and Escape for a switcher that is gone.
    pub on_closed: Option<Rc<dyn Fn(Closing, &mut App)>>,
}

impl Default for OpenRequest {
    fn default() -> Self {
        OpenRequest { scope: Scope::AllWindows, backwards: false, hooked: false, on_closed: None }
    }
}

/// Why the switcher closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closing {
    /// A window was chosen: it is brought to the front.
    Chosen(isize),
    /// Escape, Alt+F4: the window that was in front gets its place back.
    Cancelled,
    /// Another window took the foreground: the foreground is left alone.
    LostForeground,
}

struct Active {
    handle: WindowHandle<SwitcherView>,
    on_closed: Option<Rc<dyn Fn(Closing, &mut App)>>,
}
impl Global for Active {}

/// The window kept for the next opening (see [`keep_ready`]).
#[derive(Default)]
struct Ready {
    /// Alt+Tab is ours: a window is kept.
    on: bool,
    made: Option<Made>,
    /// The wait before it is made ahead.
    _soon: Option<Task<()>>,
}
impl Global for Ready {}

#[derive(Clone, Copy)]
struct Made {
    handle: WindowHandle<SwitcherView>,
    /// Hidden and empty: the next opening may have it. Not while an opening uses it, or while it still holds the foreground for the
    /// window that was chosen (an opening in that moment makes a window of its own).
    free: bool,
}

/// How long after the keyboard layer starts the window is made: the host has its bar and its panels to make first.
const MAKE_AHEAD: Duration = Duration::from_secs(3);
/// An opening the hand waited longer than this for is written down as a warning (a log at its normal level has those).
const SLOW: Duration = Duration::from_millis(70);

/// Whether a window is kept ready between two openings. Cheap when nothing changed.
pub fn keep_ready(on: bool, cx: &mut App) {
    if cx.try_global::<Ready>().map_or(false, |r| r.on) == on {
        return;
    }
    if on {
        let soon = cx.spawn(async move |cx| {
            cx.background_executor().timer(MAKE_AHEAD).await;
            cx.update(make_ahead);
        });
        cx.set_global(Ready { on, made: cx.try_global::<Ready>().and_then(|r| r.made), _soon: Some(soon) });
        return;
    }
    let made = cx.remove_global::<Ready>().made;
    // (one that is open is removed when it closes)
    if let Some(m) = made.filter(|m| m.free) {
        let _ = m.handle.update(cx, |_, window, _| window.remove_window());
    }
    forget_icons();
}

/// Makes the kept window now and asks for the icons of the programs that run, so that not even the first press waits for them.
fn make_ahead(cx: &mut App) {
    if !cx.try_global::<Ready>().is_some_and(|r| r.on && r.made.is_none()) {
        return;
    }
    let Some(mon) = rf_win::switcher::monitor_at_cursor() else { return };
    let started = Instant::now();
    let Some(handle) = make_window(&layout::plan(8, mon.work, mon.scale()), mon.handle, cx) else { return };
    cx.global_mut::<Ready>().made = Some(Made { handle, free: true });
    log::info!("switcher: its window is ready (made in {:?})", started.elapsed());
    let listed = cx.background_spawn(async move { rf_win::switcher::list(ComRoute::ShellThread, Options::default()) });
    cx.spawn(async move |cx| {
        let listing = listed.await;
        let _ = cx.update(|cx| {
            handle.update(cx, |v, _, cx| {
                let session = Session::open_from(listing.items, Scope::AllWindows, false, listing.front_listed);
                let plan = layout::plan(session.items().len(), mon.work, mon.scale());
                v.warm(session, plan, cx);
            })
        });
    })
    .detach();
}

/// The switcher's window, hidden, with nothing in it yet.
fn make_window(plan: &Layout, monitor: isize, cx: &mut App) -> Option<WindowHandle<SwitcherView>> {
    let display = DisplayId::new(monitor as u64);
    let (w, h) = plan.window_logical();
    let bounds = Bounds::centered(Some(display), size(px(w), px(h)), cx);
    let opts = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        display_id: Some(display),
        titlebar: None,
        focus: false,
        show: false,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        // (opened by the hook it is never the active window, and those are drawn 30 times a second at most: each Tab waited for it)
        inactive_frame_interval: None,
        ..Default::default()
    };
    match cx.open_window_sync(opts, move |window, cx| cx.new(|cx| SwitcherView::new(window, cx))) {
        Ok(h) => Some(h),
        Err(e) => {
            log::error!("switcher: cannot make the window: {e:#}");
            None
        }
    }
}

/// Empties a hidden window. GPUI keeps the last drawn frame and the shaped text of the last two (the titles of the user's windows)
/// until the next draws, and a hidden window asks for none: two empty draws replace both.
fn scrub(handle: WindowHandle<SwitcherView>, cx: &mut App) {
    let _ = handle.update(cx, |v, _, cx| v.rest(cx));
    for _ in 0..2 {
        let _ = cx.update_window(handle.into(), |_, window, cx| window.draw(cx).clear(cx));
    }
}

/// Whether the switcher is open.
pub fn is_open(cx: &App) -> bool {
    cx.has_global::<Active>()
}

/// `--switcher-preview`: the switcher once, as if the chord had been pressed. False when no window could be made (the caller then
/// ends the process: a preview without a window would stay in memory with nothing to see and nothing to click).
pub fn open_preview(cx: &mut App) -> bool {
    open(OpenRequest::default(), cx)
}

/// How often `--switcher-preview` opens and closes the switcher by itself, the way the keyboard hook does, before the program ends:
/// for measuring what a press costs once the program runs ("switcher: opened in ..." in the log).
pub const ENV_ROUNDS: &str = "MOONFILES_SWITCHER_ROUNDS";

/// `--switcher-preview` of a program started for it. False when there is nothing to show (the caller ends the process).
pub fn run_preview(cx: &mut App) -> bool {
    let rounds = std::env::var(ENV_ROUNDS).ok().and_then(|v| v.trim().parse::<u32>().ok()).unwrap_or(0).min(20);
    if rounds == 0 {
        return open_preview(cx);
    }
    keep_ready(true, cx);
    cx.spawn(async move |cx| {
        let wait = |ms| cx.background_executor().timer(Duration::from_millis(ms));
        cx.update(make_ahead);
        wait(1500).await;
        for _ in 0..rounds {
            if !cx.update(|cx| open(OpenRequest { hooked: true, ..Default::default() }, cx)) {
                break;
            }
            wait(250).await;
            cx.update(|cx| close(Closing::Cancelled, cx));
            wait(250).await;
        }
        cx.update(|cx| cx.quit());
    })
    .detach();
    true
}

/// Opens the switcher (does nothing when it is open). The windows are listed now, the panel is made on the monitor under the
/// pointer and shown, and the pictures are registered once it is on the screen. False when it could not be opened (no monitor
/// under the pointer, the window could not be made); true when it is open, already or now.
pub fn open(req: OpenRequest, cx: &mut App) -> bool {
    if is_open(cx) {
        return true;
    }
    let started = Instant::now();
    let waited = if req.hooked { hook::since_tab() } else { Duration::ZERO };
    let Some(mon) = rf_win::switcher::monitor_at_cursor() else {
        log::warn!("switcher: no monitor under the pointer");
        return false;
    };
    let listing = rf_win::switcher::list(ComRoute::ShellThread, Options::default());
    let listed_at = started.elapsed();
    let previous = rf_win::dock::foreground_root();
    let mut session = Session::open_from(listing.items, req.scope, req.backwards, listing.front_listed);
    let plan = layout::plan(session.items().len(), mon.work, mon.scale());
    session.fit(&plan);
    let dark = crate::settings::effective_dark();
    let hooked = req.hooked;

    let mut opening = Some(Opening { session, layout: plan, work: mon.work, previous, dark, hooked });
    let mut begin = |handle: WindowHandle<SwitcherView>, cx: &mut App| {
        handle
            .update(cx, |v, _, cx| {
                if let Some(o) = opening.take() {
                    v.begin(o, cx);
                }
                v.hwnd()
            })
            .ok()
    };
    // the kept window, or one made now: the first press of a program that has just started, or a press while the last one still ends
    let kept = cx.try_global::<Ready>().and_then(|r| r.made).filter(|m| m.free).map(|m| m.handle);
    let (handle, hwnd, was_ready) = match kept.and_then(|h| begin(h, cx).map(|id| (h, id))) {
        Some((h, id)) => (h, id, true),
        None => {
            let Some(h) = make_window(&plan, mon.handle, cx) else { return false };
            let Some(id) = begin(h, cx) else { return false };
            (h, id, false)
        }
    };
    if let Some(r) = cx.try_global::<Ready>().map(|r| (r.on, r.made.is_none())) {
        // (a window made now is kept from here on when none is, or when the kept one is gone)
        if was_ready || (r.0 && (r.1 || kept.is_some())) {
            cx.global_mut::<Ready>().made = Some(Made { handle, free: false });
        }
    }
    let created_at = started.elapsed();
    cx.set_global(Active { handle, on_closed: req.on_closed });
    let counts = listing.counts;
    let took = listing.took;
    // (showing, ordering and focusing a window send it messages: from a task, with nothing borrowed, like the dock's panels)
    cx.spawn(async move |cx| {
        // (a quick tap: the choice came before the window did, and it is not shown any more)
        if cx.update(|cx| handle.update(cx, |v, _, _| v.is_closing()).unwrap_or(true)) {
            return;
        }
        rf_win::window::set_dark_mode(hwnd, dark);
        rf_win::switcher::mark_shell_window(hwnd);
        // The size first, while nobody sees it: the first picture is drawn while the window is being shown, for the size the toolkit
        // knows then, and what it is told about a move from inside a task reaches it only after the task.
        geo::place_hidden(hwnd, plan.window);
        let _ = cx.update(|cx| cx.update_window(handle.into(), |_, window, cx| window.bounds_changed(cx)));
        geo::show_at(hwnd, plan.window);
        // On a monitor whose scale differs from the window's creation DPI, the first move can trigger a DPI resize (issue 282).
        // Call a second time only if the actual physical rect still differs from `plan.window`.
        let want = [plan.window.left, plan.window.top, plan.window.right, plan.window.bottom];
        if rf_win::window::rect_of(hwnd) != Some(want) {
            geo::show_at(hwnd, plan.window);
        }
        if !hooked {
            // (the quiet kind: no tap of the Alt key into the program that is in front)
            rf_win::window::bring_to_front_quietly(hwnd);
        }
        let shown_at = started.elapsed();
        let (cards, live) = cx.update(|cx| handle.update(cx, |v, window, cx| {
            v.on_shown(window, cx);
            v.counts()
        })
        .unwrap_or((0, 0)));
        let all = started.elapsed();
        log::log!(
            if all + waited > SLOW { log::Level::Warn } else { log::Level::Info },
            "switcher: opened in {:?}{}, the key {:?} before that: listing {:?} (facts {:?}, desktops {:?}, items {:?}; {} windows seen, {} listed, {} minimized, {} suspended, {} on other desktops), window made at {:?}, shown at {:?}, pictures and glass done at {:?}; {cards} cards, {live} live pictures",
            all,
            if was_ready { "" } else { " (its window was not ready)" },
            waited,
            listed_at,
            took.facts,
            took.desktops,
            took.items,
            counts.windows_seen,
            counts.listed,
            counts.minimized,
            counts.suspended,
            counts.on_other_desktop,
            created_at,
            shown_at,
            started.elapsed(),
        );
    })
    .detach();
    true
}

/// An effect of the chord, from the shell host's keyboard feed (the keys never reach the switcher's window then: the hook swallowed
/// them). Does nothing when the switcher is closed.
pub fn apply_effect(effect: Effect, cx: &mut App) {
    let Some(active) = cx.try_global::<Active>().map(|a| a.handle) else { return };
    let _ = active.update(cx, |v, _, cx| v.apply(effect, cx));
}

/// Closes the switcher: it is off the screen at once, a chosen window is brought to the front, and the window is emptied and kept for
/// the next opening, or removed; then the request's `on_closed` is called. Does nothing when it is closed.
pub fn close(how: Closing, cx: &mut App) {
    let Some((handle, on_closed)) = cx.try_global::<Active>().map(|a| (a.handle, a.on_closed.clone())) else { return };
    // from here on the switcher counts as closed: a second close, a key or a click does nothing
    cx.remove_global::<Active>();
    let ids = handle
        .update(cx, |v, window, cx| {
            v.stop();
            if crate::fluent_menu::is_open_for(window.window_handle().window_id(), cx) {
                crate::fluent_menu::close(window, cx);
            }
            (v.hwnd(), v.previous(), v.hooked())
        })
        .ok();
    cx.spawn(async move |cx| {
        let (hwnd, previous, hooked) = ids.unwrap_or_default();
        // Opened by the hook the switcher is not the window in front, and hiding it takes nothing from anybody. Opened by a command it
        // is: hidden now, Windows would bring some window forward before the chosen one, and this program would lose the right to
        // bring that one. So it is only taken off the screen, and keeps the foreground until it has been handed on.
        let holds_front = hwnd != 0 && rf_win::dock::foreground_root() == hwnd;
        if holds_front {
            rf_win::window::set_cloaked(hwnd, true);
        } else {
            geo::hide(hwnd);
            cx.update(|cx| put_away(handle, cx));
        }
        // (a minimised window has to restore and a cloaked one to show itself: off the interface thread)
        let outcome = match how {
            Closing::Chosen(chosen) => Some(cx.background_spawn(async move { activate::activate(&mut Win32Ops, chosen) }).await),
            _ => None,
        };
        if how == Closing::Cancelled {
            // Escape: the window that was in front is in front again (a click elsewhere or another program's window is left alone)
            let fg = rf_win::dock::foreground_root();
            if let Some(target) = geo::restore_to(previous, fg, hwnd, geo::exists(previous)) {
                geo::give_back(target);
            }
        }
        if holds_front {
            geo::hide(hwnd);
            rf_win::window::set_cloaked(hwnd, false);
            cx.update(|cx| put_away(handle, cx));
        }
        if let Some(took) = (hooked && outcome == Some(Outcome::Done)).then(hook::since_alt_up).flatten() {
            log::log!(if took > SLOW * 2 { log::Level::Warn } else { log::Level::Info }, "switcher: the chosen window is in front {took:?} after Alt was let go");
        }
        match outcome {
            Some(Outcome::Done) | None => {}
            Some(Outcome::Gone) => log::debug!("switcher: the chosen window is gone"),
            Some(Outcome::Flashed) => log::info!("switcher: the chosen window would not come forward; its button flashes"),
        }
        if let Some(f) = on_closed {
            cx.update(|cx| f(how, cx));
        }
    })
    .detach();
}

/// The hidden window of an opening that is over: emptied and free for the next one when it is the kept window, removed otherwise.
fn put_away(handle: WindowHandle<SwitcherView>, cx: &mut App) {
    let is_kept = cx.try_global::<Ready>().is_some_and(|r| r.on && r.made.is_some_and(|m| m.handle == handle));
    if is_kept {
        scrub(handle, cx);
        cx.global_mut::<Ready>().made = Some(Made { handle, free: true });
    } else {
        let _ = handle.update(cx, |v, window, cx| {
            v.teardown(cx);
            window.remove_window();
        });
    }
}
