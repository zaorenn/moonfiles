//! One mouse and keyboard for two PCs: this PC's side of it. The pointer is pushed over an edge at which another PC stands; that PC is
//! asked, and once it answers, everything the mouse and the keyboard do goes there and nothing of it happens here, until the pointer
//! comes back (or Ctrl+Alt+Backspace brings it home).
//!
//! The mouse hook is there only while a PC stands beside this one and is on; the keyboard's only while the pointer is away. Both live
//! on a thread that does nothing else, and only write down what they see, so the mouse of this PC is never held up.

use std::cell::RefCell;
use std::collections::HashSet;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    pub fn of(name: &str) -> Option<Side> {
        Some(match name {
            "left" => Side::Left,
            "right" => Side::Right,
            "top" => Side::Top,
            "bottom" => Side::Bottom,
            _ => return None,
        })
    }
    pub fn name(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Right => "right",
            Side::Top => "top",
            Side::Bottom => "bottom",
        }
    }
    /// Where one comes in there when one goes out here.
    pub fn opposite(self) -> Side {
        match self {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
            Side::Top => Side::Bottom,
            Side::Bottom => Side::Top,
        }
    }
}

/// One screen, in pixels of the desktop.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Desk {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Desk {
    pub fn has(&self, p: (i32, i32)) -> bool {
        (self.x..self.x + self.w).contains(&p.0) && (self.y..self.y + self.h).contains(&p.1)
    }
    /// How far `p` is over this side; 0 is the last pixel before it, less is inside. Pure.
    pub fn over(&self, side: Side, p: (i32, i32)) -> i32 {
        match side {
            Side::Left => self.x - p.0,
            Side::Right => p.0 - (self.x + self.w - 1),
            Side::Top => self.y - p.1,
            Side::Bottom => p.1 - (self.y + self.h - 1),
        }
    }
    /// How far along the side `p` is, from 0 to 1. Pure.
    pub fn along(&self, side: Side, p: (i32, i32)) -> f32 {
        let v = match side {
            Side::Left | Side::Right => (p.1 - self.y) as f32 / (self.h - 1).max(1) as f32,
            Side::Top | Side::Bottom => (p.0 - self.x) as f32 / (self.w - 1).max(1) as f32,
        };
        v.clamp(0.0, 1.0)
    }
    /// The pixel `at` of the way along the side, `inside` pixels away from it. Pure.
    pub fn point(&self, side: Side, at: f32, inside: i32) -> (i32, i32) {
        let at = at.clamp(0.0, 1.0);
        let (x, y) = (self.x + ((self.w - 1) as f32 * at).round() as i32, self.y + ((self.h - 1) as f32 * at).round() as i32);
        match side {
            Side::Left => (self.x + inside, y),
            Side::Right => (self.x + self.w - 1 - inside, y),
            Side::Top => (x, self.y + inside),
            Side::Bottom => (x, self.y + self.h - 1 - inside),
        }
    }
}

/// All screens. They may be of different sizes and stand anywhere, so an edge belongs to a screen and not to the desktop: it is open
/// where no other screen goes on behind it.
#[derive(Clone, Debug, Default)]
pub struct Screens(pub Vec<Desk>);

impl Screens {
    pub fn now() -> Screens {
        use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
        unsafe extern "system" fn one(_: HMONITOR, _: HDC, r: *mut RECT, to: LPARAM) -> windows::core::BOOL {
            // SAFETY: `to` is the list below, and Windows gives a rectangle with every screen.
            unsafe {
                let r = &*r;
                (*(to.0 as *mut Vec<Desk>)).push(Desk { x: r.left, y: r.top, w: (r.right - r.left).max(1), h: (r.bottom - r.top).max(1) });
            }
            true.into()
        }
        let mut v: Vec<Desk> = Vec::new();
        let _ = unsafe { EnumDisplayMonitors(None, None, Some(one), LPARAM(&raw mut v as isize)) };
        Screens(v)
    }
    /// The screen `from` is on, and how far `p` is over its edge at `side` (0: the last pixel before it), when nothing is behind that
    /// edge. Pure.
    pub fn over(&self, side: Side, from: (i32, i32), p: (i32, i32)) -> Option<(Desk, i32)> {
        let d = *self.0.iter().find(|d| d.has(from))?;
        let over = d.over(side, p);
        let beyond = d.point(side, d.along(side, p), -1);
        (over >= 0 && !self.0.iter().any(|o| o.has(beyond))).then_some((d, over))
    }
    /// Where a pointer comes in at `side`: `at` of the way along the outermost screens there. Pure.
    pub fn door(&self, side: Side, at: f32, inside: i32) -> Option<(i32, i32)> {
        let edge = |d: &Desk| match side {
            Side::Left => -d.x,
            Side::Right => d.x + d.w,
            Side::Top => -d.y,
            Side::Bottom => d.y + d.h,
        };
        let most = self.0.iter().map(edge).max()?;
        let outer: Vec<&Desk> = self.0.iter().filter(|d| edge(d) == most).collect();
        let (x0, y0) = (outer.iter().map(|d| d.x).min()?, outer.iter().map(|d| d.y).min()?);
        let (x1, y1) = (outer.iter().map(|d| d.x + d.w).max()?, outer.iter().map(|d| d.y + d.h).max()?);
        let p = Desk { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }.point(side, at, inside);
        // (between two of them there may be a gap: the nearer one)
        outer.iter().map(|d| (p.0.clamp(d.x, d.x + d.w - 1), p.1.clamp(d.y, d.y + d.h - 1))).min_by_key(|q| (q.0 - p.0).abs() + (q.1 - p.1).abs())
    }
}

/// Where the pointer is; `None` while the screen is locked or Windows asks something of its own.
pub fn pointer() -> Option<(i32, i32)> {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) }.ok().map(|_| (p.x, p.y))
}

/// Puts the pointer there; false when it does not go (see [`pointer`]).
pub fn put(x: i32, y: i32) -> bool {
    unsafe { SetCursorPos(x, y) }.is_ok() && pointer().is_some()
}

/// So many pixels have to be pushed over the edge: arriving there is not yet leaving.
pub const PUSH: i32 = 28;

/// How hard an edge is being pushed. Pure.
#[derive(Default)]
pub struct Push {
    side: Option<Side>,
    far: i32,
}
impl Push {
    /// The pointer is at `from` and wants to be at `p`; gives the side it broke through, and the screen it was on.
    pub fn moved(&mut self, screens: &Screens, sides: &[Side], from: (i32, i32), p: (i32, i32)) -> Option<(Side, Desk)> {
        let hit = sides.iter().filter_map(|&s| screens.over(s, from, p).map(|(d, o)| (s, d, o))).max_by_key(|h| h.2);
        let Some((side, desk, over)) = hit else {
            *self = Push::default();
            return None;
        };
        if self.side != Some(side) {
            *self = Push { side: Some(side), far: 0 };
        }
        // (a pointer that glides along the edge, or a Windows that says only where it stops, counts a little)
        self.far += over.clamp(0, PUSH);
        if self.far < PUSH {
            return None;
        }
        *self = Push::default();
        Some((side, desk))
    }
}

/// What the hooks saw, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    /// The edge gave way: may the pointer come in over there? ([`Cross::here`])
    Knock { side: Side, at: f32 },
    Move { x: i32, y: i32 },
    /// In notches, upwards and to the right.
    Wheel { x: f32, y: f32 },
    Button { name: &'static str, down: bool },
    Key { vk: u16, scan: u16, ext: bool, down: bool },
    /// It is home again without having been sent: the user pressed the keys for it, or it came away from the edge before the answer.
    Home,
}

struct State {
    sides: Vec<Side>,
    /// The screens as they were then.
    screens: (Screens, Instant),
    push: Push,
    /// Asked at this side of this screen, then.
    asked: Option<(Side, Desk, Instant)>,
    away: Option<(Side, Desk)>,
    /// Not again before then.
    rest: Instant,
    /// Mouse buttons down here: something is being dragged.
    buttons: i32,
    /// Keys that were down here when the pointer left: their "up" belongs to this PC too.
    held: HashSet<u16>,
    /// Keys pressed since.
    keys: HashSet<u16>,
    /// Moves not told yet, and when the last were told.
    moved: (i32, i32),
    told: Instant,
    /// Events another program makes count too (for the test, which has no hand to move a mouse).
    any: bool,
    tell: Box<dyn Fn(News)>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// A mouse may say a thousand times a second where it goes; so often is enough for the other screen.
const EVERY: Duration = Duration::from_millis(4);

const HERE: u32 = WM_APP + 1;
const HOME: u32 = WM_APP + 2;
const KEYS_OFF: u32 = WM_APP + 3;

/// The hooks, for as long as this lives.
pub struct Cross {
    thread: u32,
    join: Option<std::thread::JoinHandle<()>>,
}

impl Cross {
    /// Watches these sides; `tell` is called on the hooks' thread and must be quick.
    pub fn start(sides: Vec<Side>, tell: impl Fn(News) + Send + 'static) -> Option<Cross> {
        Self::begin(sides, false, tell)
    }
    fn begin(sides: Vec<Side>, any: bool, tell: impl Fn(News) + Send + 'static) -> Option<Cross> {
        let (tx, rx) = std::sync::mpsc::channel();
        let join = std::thread::Builder::new()
            .name("beside-hooks".into())
            .spawn(move || {
                let now = Instant::now();
                STATE.set(Some(State { sides, screens: (Screens::now(), now), push: Push::default(), asked: None, away: None, rest: now, buttons: 0, held: HashSet::new(), keys: HashSet::new(), moved: (0, 0), told: now, any, tell: Box::new(tell) }));
                run(&tx);
                STATE.set(None);
            })
            .ok()?;
        match rx.recv_timeout(Duration::from_secs(3)) {
            Ok(thread) if thread != 0 => Some(Cross { thread, join: Some(join) }),
            _ => None,
        }
    }
    fn post(&self, m: u32, w: usize) {
        let _ = unsafe { PostThreadMessageW(self.thread, m, WPARAM(w), LPARAM(0)) };
    }
    /// The other PC said yes: from now on it has the mouse and the keyboard.
    pub fn here(&self) {
        self.post(HERE, 0);
    }
    /// The pointer is back, `at` of the way along the side it left over; without it, where it was.
    pub fn home(&self, at: Option<f32>) {
        self.post(HOME, at.map_or(0, |a| 1 + (a.clamp(0.0, 1.0) * 10_000.0) as usize));
    }
}

impl Drop for Cross {
    fn drop(&mut self) {
        self.post(WM_QUIT, 0);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

fn run(ready: &std::sync::mpsc::Sender<u32>) {
    unsafe {
        let mut m = MSG::default();
        // (makes the queue, so nothing posted to it is lost)
        let _ = PeekMessageW(&mut m, None, WM_USER, WM_USER, PM_NOREMOVE);
        let Ok(mouse) = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), None, 0) else {
            let _ = ready.send(0);
            return;
        };
        let mut keys: Option<HHOOK> = None;
        let _ = ready.send(GetCurrentThreadId());
        'all: loop {
            // moves that are still to be told are told soon
            let wait = STATE.with_borrow(|s| s.as_ref().is_some_and(|s| s.moved != (0, 0)));
            MsgWaitForMultipleObjectsEx(None, if wait { EVERY.as_millis() as u32 } else { u32::MAX }, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                match m.message {
                    WM_QUIT => break 'all,
                    HERE => {
                        if come() && keys.is_none() {
                            keys = SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_proc), None, 0).ok();
                        }
                    }
                    HOME => {
                        let at = (m.wParam.0 > 0).then(|| (m.wParam.0 - 1) as f32 / 10_000.0);
                        back(at);
                        if let Some(k) = keys.take() {
                            let _ = UnhookWindowsHookEx(k);
                        }
                    }
                    KEYS_OFF => {
                        if let Some(k) = keys.take() {
                            let _ = UnhookWindowsHookEx(k);
                        }
                    }
                    _ => {}
                }
            }
            flush(false);
        }
        if let Some(k) = keys {
            let _ = UnhookWindowsHookEx(k);
        }
        let _ = UnhookWindowsHookEx(mouse);
    }
}

/// The keys that change what others do: the other PC has to know that they are down when the pointer comes.
fn is_modifier(vk: u16) -> bool {
    matches!(vk, 0xA0..=0xA5 | 0x5B | 0x5C)
}
/// The one of a pair that has an "extended" code.
fn is_right(vk: u16) -> bool {
    matches!(vk, 0xA3 | 0xA5 | 0x5B | 0x5C)
}

/// The answer came. Goes if the pointer is still where it asked.
fn come() -> bool {
    STATE.with_borrow_mut(|s| {
        let Some(s) = s.as_mut() else { return false };
        let Some((side, desk, when)) = s.asked.take() else { return false };
        let mut p = POINT::default();
        let _ = unsafe { GetCursorPos(&mut p) };
        if when.elapsed() > Duration::from_secs(3) || desk.over(side, (p.x, p.y)) < -40 || s.buttons > 0 {
            (s.tell)(News::Home);
            return false;
        }
        s.away = Some((side, desk));
        s.keys.clear();
        // (0x10 to 0x12 only repeat what the left and right ones say; below 8 are the mouse's buttons)
        s.held = (8u16..0xFF).filter(|vk| !(0x10..=0x12).contains(vk) && unsafe { GetAsyncKeyState(i32::from(*vk)) } < 0).collect();
        for vk in s.held.iter().copied().filter(|vk| is_modifier(*vk)) {
            (s.tell)(News::Key { vk, scan: 0, ext: is_right(vk), down: true });
        }
        true
    })
}

fn back(at: Option<f32>) {
    STATE.with_borrow_mut(|s| {
        let Some(s) = s.as_mut() else { return };
        s.asked = None;
        let Some((side, desk)) = s.away.take() else { return };
        s.rest = Instant::now() + Duration::from_millis(250);
        s.moved = (0, 0);
        s.held.clear();
        if let Some(at) = at {
            let (x, y) = desk.point(side, at, 3);
            let _ = unsafe { SetCursorPos(x, y) };
        }
    });
}

/// Tells the moves that were gathered.
fn flush(now: bool) {
    STATE.with_borrow_mut(|s| {
        let Some(s) = s.as_mut() else { return };
        if s.moved != (0, 0) && (now || s.told.elapsed() >= EVERY) {
            let (x, y) = std::mem::take(&mut s.moved);
            s.told = Instant::now();
            (s.tell)(News::Move { x, y });
        }
    });
}

/// Whether the pointer is free to leave: not in a game that keeps it, and to be seen.
fn free(desk: &Desk) -> bool {
    unsafe {
        let (mut r, d) = (RECT::default(), desk);
        let mut c = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
        let shown = GetCursorInfo(&mut c).is_err() || c.flags == CURSOR_SHOWING;
        let kept = GetClipCursor(&mut r).is_ok() && (r.right - r.left < d.w || r.bottom - r.top < d.h);
        shown && !kept
    }
}

unsafe extern "system" fn mouse_proc(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    let next = || unsafe { CallNextHookEx(None, code, w, l) };
    if code < 0 {
        return next();
    }
    // SAFETY: for a WH_MOUSE_LL hook with code >= 0, lparam points to a MSLLHOOKSTRUCT.
    let e = unsafe { &*(l.0 as *const MSLLHOOKSTRUCT) };
    let m = w.0 as u32;
    let high = (e.mouseData >> 16) as u16;
    let button = match m {
        WM_LBUTTONDOWN | WM_LBUTTONUP => Some(("left", m == WM_LBUTTONDOWN)),
        WM_RBUTTONDOWN | WM_RBUTTONUP => Some(("right", m == WM_RBUTTONDOWN)),
        WM_MBUTTONDOWN | WM_MBUTTONUP => Some(("middle", m == WM_MBUTTONDOWN)),
        WM_XBUTTONDOWN | WM_XBUTTONUP => Some((if high == 1 { "x1" } else { "x2" }, m == WM_XBUTTONDOWN)),
        _ => None,
    };
    let taken = STATE.with(|s| {
        let Ok(mut s) = s.try_borrow_mut() else { return false };
        let Some(s) = s.as_mut() else { return false };
        // what a program (or a phone's touchpad) moves stays here
        if e.flags & LLMHF_INJECTED != 0 && !s.any {
            return false;
        }
        if s.away.is_none() {
            if let Some((_, down)) = button {
                s.buttons = (s.buttons + if down { 1 } else { -1 }).max(0);
            }
            let now = Instant::now();
            if m == WM_MOUSEMOVE && s.buttons == 0 && now >= s.rest {
                if now.duration_since(s.screens.1) > Duration::from_secs(2) {
                    s.screens = (Screens::now(), now);
                }
                let mut from = POINT::default();
                let _ = unsafe { GetCursorPos(&mut from) };
                let p = (e.pt.x, e.pt.y);
                if let Some((side, desk)) = s.push.moved(&s.screens.0, &s.sides, (from.x, from.y), p)
                    && free(&desk)
                {
                    // (one question at a time: a PC that does not answer is not asked again at once)
                    s.rest = now + Duration::from_millis(400);
                    s.asked = Some((side, desk, now));
                    (s.tell)(News::Knock { side, at: desk.along(side, p) });
                }
            }
            return false;
        }
        match m {
            WM_MOUSEMOVE => {
                // the pointer itself stays where it was: how far it wanted to go is what counts
                let mut p = POINT::default();
                if unsafe { GetCursorPos(&mut p) }.is_ok() {
                    s.moved.0 += e.pt.x - p.x;
                    s.moved.1 += e.pt.y - p.y;
                }
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                let n = f32::from(high as i16) / WHEEL_DELTA as f32;
                (s.tell)(if m == WM_MOUSEWHEEL { News::Wheel { x: 0.0, y: n } } else { News::Wheel { x: n, y: 0.0 } });
            }
            _ => {}
        }
        true
    });
    if !taken {
        return next();
    }
    if let Some((name, down)) = button {
        // (it is pressed where the pointer is by then)
        flush(true);
        STATE.with_borrow(|s| {
            if let Some(s) = s {
                (s.tell)(News::Button { name, down });
            }
        });
    } else if m == WM_MOUSEMOVE {
        flush(false);
    }
    LRESULT(1)
}

unsafe extern "system" fn key_proc(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    let next = || unsafe { CallNextHookEx(None, code, w, l) };
    if code < 0 {
        return next();
    }
    // SAFETY: for a WH_KEYBOARD_LL hook with code >= 0, lparam points to a KBDLLHOOKSTRUCT.
    let e = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
    let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
    let taken = STATE.with(|s| {
        let Ok(mut s) = s.try_borrow_mut() else { return false };
        let Some(s) = s.as_mut() else { return false };
        if s.away.is_none() || (e.flags.contains(LLKHF_INJECTED) && !s.any) {
            return false;
        }
        let vk = e.vkCode as u16;
        if down {
            s.keys.insert(vk);
        } else {
            s.keys.remove(&vk);
        }
        // Ctrl+Alt+Backspace: home, whatever the other PC does
        let holds = |a: u16, b: u16| [a, b].iter().any(|k| s.keys.contains(k) || s.held.contains(k));
        if down && vk == 0x08 && holds(0xA2, 0xA3) && holds(0xA4, 0xA5) {
            s.away = None;
            s.moved = (0, 0);
            s.rest = Instant::now() + Duration::from_millis(600);
            (s.tell)(News::Home);
            let _ = unsafe { PostThreadMessageW(GetCurrentThreadId(), KEYS_OFF, WPARAM(0), LPARAM(0)) };
            return true;
        }
        (s.tell)(News::Key { vk, scan: (e.scanCode & 0xFF) as u16, ext: e.flags.contains(LLKHF_EXTENDED), down });
        // it was pressed here, so it is let go here too
        !(!down && s.held.remove(&vk))
    });
    if taken { LRESULT(1) } else { next() }
}

#[cfg(test)]
mod tests {
    use super::*;

    const D: Desk = Desk { x: 0, y: 0, w: 2560, h: 1440 };
    /// A smaller one to the right of it, a little lower.
    const E: Desk = Desk { x: 2560, y: 200, w: 1920, h: 1080 };

    #[test]
    fn a_point_on_an_edge_is_found_again_from_its_place_along_it() {
        for side in [Side::Left, Side::Right, Side::Top, Side::Bottom] {
            assert_eq!(Side::of(side.name()), Some(side));
            assert_eq!(side.opposite().opposite(), side);
            for at in [0.0, 0.25, 1.0] {
                let p = D.point(side, at, 0);
                assert_eq!(D.over(side, p), 0);
                assert!((D.along(side, p) - at).abs() < 0.001);
                assert_eq!(D.over(side, D.point(side, at, 3)), -3);
            }
        }
    }

    #[test]
    fn an_edge_gives_way_only_when_it_is_pushed() {
        let (sides, one) = ([Side::Right], Screens(vec![D]));
        let mut p = Push::default();
        // arriving at it, and gliding along it
        for y in 0..200 {
            assert_eq!(p.moved(&one, &sides, (2559, y), (2559, y)), None);
        }
        // pushed a little, then away: it starts again
        assert_eq!(p.moved(&one, &sides, (2559, 5), (2559 + PUSH - 1, 5)), None);
        assert_eq!(p.moved(&one, &sides, (2559, 5), (2500, 5)), None);
        assert_eq!(p.moved(&one, &sides, (2500, 5), (2559 + PUSH - 1, 5)), None);
        assert_eq!(p.moved(&one, &sides, (2559, 5), (2562, 5)), Some((Side::Right, D)));
        // no PC stands on the left
        assert_eq!(p.moved(&one, &sides, (0, 5), (-3000, 5)), None);
        // over a corner, the side it is pushed over the most
        assert_eq!(p.moved(&one, &[Side::Right, Side::Top], (2559, 0), (2570, -90)), Some((Side::Top, D)));
    }

    #[test]
    fn an_edge_with_a_screen_behind_it_leads_to_that_screen() {
        let two = Screens(vec![D, E]);
        // from the large one onto the small one, but above it there is nothing
        assert_eq!(two.over(Side::Right, (2559, 600), (2600, 600)), None);
        assert_eq!(two.over(Side::Right, (2559, 50), (2600, 50)), Some((D, 41)));
        assert_eq!(two.over(Side::Right, (4479, 600), (4500, 600)), Some((E, 21)));
        // the small one's own bottom, well above the desktop's
        assert_eq!(two.over(Side::Bottom, (3000, 1279), (3000, 1290)), Some((E, 11)));
        // a pointer coming in from the right lands on the small one, at its height
        assert_eq!(two.door(Side::Right, 0.0, 2), Some((4477, 200)));
        assert_eq!(two.door(Side::Right, 1.0, 2), Some((4477, 1279)));
        assert_eq!(two.door(Side::Left, 0.5, 0), Some((0, 720)));
        // two at the same edge with a gap between them: the nearer one
        let gap = Screens(vec![Desk { x: 0, y: 0, w: 100, h: 100 }, Desk { x: 0, y: 200, w: 100, h: 100 }]);
        assert_eq!(gap.door(Side::Left, 0.4, 1), Some((1, 99)));
        assert_eq!(gap.door(Side::Left, 0.6, 1), Some((1, 200)));
        assert_eq!(Screens::default().door(Side::Left, 0.6, 1), None);
    }

    /// The real hooks, with a mouse and a keyboard made of `SendInput`: takes the pointer for a second. `cargo test -p rf-win --lib
    /// the_pointer_leaves -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn the_pointer_leaves_and_comes_home() {
        use windows::Win32::UI::Input::KeyboardAndMouse::{INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput, VIRTUAL_KEY};
        let mouse = |dx, dy, data: i32, f| INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dy, mouseData: data as u32, dwFlags: f, ..Default::default() } } };
        let key = |vk: u16, up: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() }, ..Default::default() } } };
        let send = |v: &[INPUT]| {
            unsafe { SendInput(v, size_of::<INPUT>() as i32) };
            std::thread::sleep(Duration::from_millis(12));
        };
        let at = || {
            let mut p = POINT::default();
            let _ = unsafe { GetCursorPos(&mut p) };
            (p.x, p.y)
        };
        let was = at();
        let (tx, rx) = std::sync::mpsc::channel();
        let c = Cross::begin(vec![Side::Right], true, move |n| {
            let _ = tx.send(n);
        })
        .unwrap();
        let all = Screens::now();
        let (x, y) = all.door(Side::Right, 0.4, 0).unwrap();
        let d = *all.0.iter().find(|d| d.has((x, y))).unwrap();
        let _ = unsafe { SetCursorPos(x, y) };
        for _ in 0..12 {
            send(&[mouse(12, 0, 0, MOUSEEVENTF_MOVE)]);
        }
        let first = rx.recv_timeout(Duration::from_secs(1));
        println!("{first:?} at {:?} of {d:?}", at());
        assert!(matches!(first, Ok(News::Knock { side: Side::Right, at }) if (at - 0.4).abs() < 0.02));
        c.here();
        std::thread::sleep(Duration::from_millis(60));
        let edge = at();
        // now nothing of it happens here
        for _ in 0..10 {
            send(&[mouse(10, 4, 0, MOUSEEVENTF_MOVE)]);
        }
        assert_eq!(at(), edge, "the pointer stays while it is away");
        let seen: Vec<News> = rx.try_iter().collect();
        println!("{seen:?}");
        let far = seen.iter().fold((0, 0), |a, n| if let News::Move { x, y } = n { (a.0 + x, a.1 + y) } else { a });
        assert!(far.0 > 20 && far.1 > 5, "{far:?}");
        // (only now that it is sure that nothing gets through; F24 is a key no program listens to)
        send(&[key(0x87, false), key(0x87, true)]);
        send(&[mouse(0, 0, 120, MOUSEEVENTF_WHEEL)]);
        send(&[mouse(0, 0, 0, MOUSEEVENTF_LEFTDOWN), mouse(0, 0, 0, MOUSEEVENTF_LEFTUP)]);
        let seen: Vec<News> = rx.try_iter().collect();
        println!("{seen:?}");
        assert!(seen.contains(&News::Wheel { x: 0.0, y: 1.0 }));
        assert!(seen.contains(&News::Button { name: "left", down: true }) && seen.contains(&News::Button { name: "left", down: false }));
        assert!(seen.iter().any(|n| matches!(n, News::Key { vk: 0x87, down: true, .. })));
        // back, lower down
        c.home(Some(0.8));
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(at(), d.point(Side::Right, 0.8, 3));
        send(&[mouse(-40, 0, 0, MOUSEEVENTF_MOVE)]);
        assert!(at().0 < d.x + d.w - 10, "it moves here again");
        // away once more, and home by the keys
        std::thread::sleep(Duration::from_millis(500));
        let _ = rx.try_iter().count();
        let _ = unsafe { SetCursorPos(x, y) };
        for _ in 0..12 {
            send(&[mouse(12, 0, 0, MOUSEEVENTF_MOVE)]);
        }
        assert!(matches!(rx.recv_timeout(Duration::from_secs(1)), Ok(News::Knock { .. })));
        c.here();
        std::thread::sleep(Duration::from_millis(60));
        send(&[key(0x87, false), key(0x87, true)]);
        assert!(rx.try_iter().any(|n| matches!(n, News::Key { vk: 0x87, .. })), "the keys are taken");
        send(&[key(0xA2, false), key(0xA4, false), key(0x08, false), key(0x08, true), key(0xA4, true), key(0xA2, true)]);
        std::thread::sleep(Duration::from_millis(60));
        assert!(rx.try_iter().any(|n| n == News::Home));
        drop(c);
        let _ = unsafe { SetCursorPos(was.0, was.1) };
    }
}
