//! One mouse and keyboard for the paired PCs. The user says at which side of this PC another one stands; the pointer pushed over that
//! edge comes in on the other PC, and the keyboard goes with it, until it is pushed back over the same edge or Ctrl+Alt+Backspace
//! brings it home.
//!
//! Here is the talk between the hooks (`rf_win::cross`) and Ferry's encrypted connection, for both ends. The other PC decides: it
//! answers only a paired device, and only while its user allows that ("remote control" in Settings > Ferry).

use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use rf_nearby::{Nearby, RemoteEvent, RemoteWord};
use rf_win::cross::{Cross, News, Push, Screens, Side};
use rf_win::remote_input as input;
use serde_json::json;

/// A PC beside this one.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub side: Side,
    pub id: String,
    pub name: String,
}

/// The places as the settings keep them (side: device), with a device moved to `side`, or taken away with no side. Pure.
pub fn placed(mut all: BTreeMap<String, String>, id: &str, side: &str) -> BTreeMap<String, String> {
    all.retain(|_, d| d != id);
    if let Some(s) = Side::of(side) {
        all.insert(s.name().into(), id.into());
    }
    all
}

/// The side a device stands at; empty for none. Pure.
pub fn side_of<'a>(all: &'a BTreeMap<String, String>, id: &str) -> &'a str {
    all.iter().find(|(s, d)| *d == id && Side::of(s).is_some()).map_or("", |(s, _)| s.as_str())
}

struct Watch {
    cross: Cross,
    places: Vec<Place>,
}

/// The hooks, while a PC beside this one is there.
static WATCH: Mutex<Option<Watch>> = Mutex::new(None);
/// Ferry's engine while it runs.
static NEARBY: Mutex<Option<Arc<Nearby>>> = Mutex::new(None);
/// The PC that was asked for or has the pointer now.
static AWAY: Mutex<Option<String>> = Mutex::new(None);
/// A PC that said no, or was not reached: not asked again before then.
static QUIET: Mutex<Option<(String, Instant)>> = Mutex::new(None);
/// The pointer of another PC that is here now.
static GUEST: Mutex<Option<Guest>> = Mutex::new(None);
/// Keys that PC holds down here.
static KEYS: Mutex<Option<HashSet<(u16, u16, bool)>>> = Mutex::new(None);

const REST: Duration = Duration::from_secs(4);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Takes the engine and the PCs that stand beside this one and are here now: starts, changes or ends the hooks.
pub fn sync(nearby: Option<Arc<Nearby>>, places: Vec<Place>) {
    let mut w = lock(&WATCH);
    let same = match (&*lock(&NEARBY), &nearby) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    };
    if same && w.as_ref().map_or(&[][..], |w| &w.places) == places {
        return;
    }
    // (the hooks' thread ends here, and never waits for a lock that is held now)
    *w = None;
    let was = std::mem::replace(&mut *lock(&NEARBY), nearby.clone());
    if let Some(id) = lock(&AWAY).take() {
        if let Some(n) = was {
            n.remote_close(&id);
        }
        tell(None);
    }
    let Some(n) = nearby.filter(|_| !places.is_empty()) else { return };
    let (sides, list) = (places.iter().map(|p| p.side).collect(), places.clone());
    match Cross::start(sides, move |news| told(&n, &list, news)) {
        Some(cross) => *w = Some(Watch { cross, places }),
        None => log::warn!("beside: the mouse cannot be followed"),
    }
}

/// What the hooks saw, on their thread.
fn told(n: &Nearby, places: &[Place], news: News) {
    let send = |e: RemoteEvent| {
        let to = lock(&AWAY).clone();
        if let Some(id) = to {
            let _ = n.remote(id, e);
        }
    };
    match news {
        News::Knock { side, at } => {
            let Some(p) = places.iter().find(|p| p.side == side) else { return };
            if lock(&QUIET).as_ref().is_some_and(|(id, until)| *id == p.id && Instant::now() < *until) {
                return;
            }
            let before = lock(&AWAY).replace(p.id.clone());
            // (still asking: the pointer is let in when that one answers)
            if before.as_deref() == Some(p.id.as_str()) {
                return;
            }
            if let Some(b) = before {
                n.remote_close(&b);
            }
            if n.remote(p.id.clone(), RemoteEvent::Enter { side: side.opposite().name().into(), at }).is_err() {
                *lock(&AWAY) = None;
            }
        }
        News::Home => {
            let was = lock(&AWAY).take();
            if let Some(id) = was {
                let _ = n.remote(id.clone(), RemoteEvent::Exit);
                n.remote_close(&id);
            }
            tell(None);
        }
        News::Move { x, y } => send(RemoteEvent::Move { x: x as f32, y: y as f32 }),
        News::Wheel { x, y } => send(RemoteEvent::Scroll { x, y }),
        News::Button { name, down } => send(RemoteEvent::Hold { button: name.into(), down }),
        News::Key { vk, scan, ext, down } => send(RemoteEvent::Code { vk, scan, ext, down }),
    }
}

/// What the PC that has the pointer says back.
pub fn word(peer: &str, word: RemoteWord) {
    if lock(&AWAY).as_deref() != Some(peer) {
        return;
    }
    match word {
        RemoteWord::Here => {
            let w = lock(&WATCH);
            if let Some(w) = &*w {
                w.cross.here();
                tell(w.places.iter().find(|p| p.id == peer).map(|p| json!({ "id": p.id, "name": p.name, "side": p.side.name(), "state": "there" })));
            }
        }
        RemoteWord::Leave { at } => {
            *lock(&AWAY) = None;
            if let Some(w) = &*lock(&WATCH) {
                w.cross.home(Some(at));
            }
            if let Some(n) = lock(&NEARBY).clone() {
                n.remote_close(peer);
            }
            tell(None);
        }
    }
}

/// The connection of a remote control ended: the pointer comes home if it was there, and a guest from there is gone.
pub fn over(peer: &str, error: Option<&str>) {
    if lock(&GUEST).as_ref().is_some_and(|g| g.peer == peer) {
        *lock(&GUEST) = None;
    }
    {
        let mut away = lock(&AWAY);
        if away.as_deref() != Some(peer) {
            return;
        }
        *away = None;
    }
    *lock(&QUIET) = Some((peer.into(), Instant::now() + REST));
    let place = lock(&WATCH).as_ref().and_then(|w| {
        w.cross.home(None);
        w.places.iter().find(|p| p.id == peer).cloned()
    });
    // why it did not let the pointer in, for the notch: its user has to allow it there
    let refused = error.is_some_and(|e| e.contains("remote control is off"));
    tell(place.map(|p| json!({ "id": p.id, "name": p.name, "side": p.side.name(), "state": if refused { "off" } else { "lost" }, "at": foolmoon_core::shared::now_ms() })));
}

/// Where the pointer is, for the family (`beside` in `phone.json`).
fn tell(v: Option<serde_json::Value>) {
    crate::phone::keep(move |mut m| {
        match v {
            Some(v) => m.insert("beside".into(), v),
            None => m.remove("beside"),
        };
        m
    });
}

/// The pointer of the PC `peer` while it is here.
struct Guest {
    peer: String,
    side: Side,
    screens: Screens,
    push: Push,
    /// It was sent home; the rest that still comes is not done.
    left: bool,
}

/// What becomes of a guest's move.
#[derive(Debug, PartialEq)]
enum Next {
    Move,
    Leave(f32),
}

impl Guest {
    /// The pointer is at `from` and goes `d` further. With a button down it stays, so nothing is dropped by the way. Pure.
    fn moved(&mut self, from: (i32, i32), d: (i32, i32), dragging: bool) -> Next {
        let p = (from.0 + d.0, from.1 + d.1);
        if dragging {
            self.push = Push::default();
            return Next::Move;
        }
        match self.push.moved(&self.screens, &[self.side], from, p) {
            Some((side, desk)) => Next::Leave(desk.along(side, p)),
            None => Next::Move,
        }
    }
}

fn say(peer: &str, w: RemoteWord) {
    if let Some(n) = lock(&NEARBY).clone() {
        n.remote_say(peer, w);
    }
}

/// Another PC's pointer wants to come in here (it is paired, and this PC allows it: the engine has seen to that).
pub fn enter(peer: &str, side: &str, at: f32) {
    let Some(side) = Side::of(side) else { return };
    let screens = Screens::now();
    let there = screens.door(side, at, 2).is_some_and(|(x, y)| rf_win::cross::put(x, y));
    // (a lock screen, or a question of Windows' own: nothing of another PC gets in there)
    if !there {
        return say(peer, RemoteWord::Leave { at });
    }
    *lock(&GUEST) = Some(Guest { peer: peer.into(), side, screens, push: Push::default(), left: false });
    say(peer, RemoteWord::Here);
}

/// Whether what `peer` does is still done here (not after it was sent home). `None` when it is no guest: a phone's touchpad.
pub fn welcome(peer: &str) -> bool {
    lock(&GUEST).as_ref().is_none_or(|g| g.peer != peer || !g.left)
}

/// A guest's pointer moves; false when it leaves instead.
pub fn moves(peer: &str, d: (i32, i32), dragging: bool) -> bool {
    let mut g = lock(&GUEST);
    let Some(g) = g.as_mut().filter(|g| g.peer == peer) else { return true };
    let next = match rf_win::cross::pointer() {
        Some(from) => g.moved(from, d, dragging),
        // (the screen was locked while it was here)
        None => Next::Leave(0.5),
    };
    match next {
        Next::Move => true,
        Next::Leave(at) => {
            g.left = true;
            say(peer, RemoteWord::Leave { at });
            false
        }
    }
}

/// A key of the other PC, pressed or let go here.
pub fn code(vk: u16, scan: u16, ext: bool, down: bool) {
    let mut k = lock(&KEYS);
    let held = k.get_or_insert_default();
    if down {
        held.insert((vk, scan, ext));
    } else {
        held.retain(|h| h.0 != vk);
    }
    input::code(vk, scan, ext, down);
}

/// Nothing it held stays pressed.
pub fn let_go() {
    for (vk, scan, ext) in lock(&KEYS).take().unwrap_or_default() {
        input::code(vk, scan, ext, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rf_win::cross::{Desk, PUSH};

    #[test]
    fn a_pc_stands_at_one_side_and_a_side_has_one_pc() {
        let a = placed(BTreeMap::new(), "a", "left");
        let a = placed(a, "b", "right");
        assert_eq!((side_of(&a, "a"), side_of(&a, "b"), side_of(&a, "c")), ("left", "right", ""));
        // b goes where a was
        let a = placed(a, "b", "left");
        assert_eq!((side_of(&a, "a"), side_of(&a, "b")), ("", "left"));
        assert!(placed(a.clone(), "b", "").is_empty());
        assert!(placed(a, "b", "behind").is_empty());
    }

    #[test]
    fn a_guest_goes_home_over_the_edge_it_came_in_at_and_only_there() {
        let d = Desk { x: 0, y: 0, w: 1920, h: 1080 };
        let mut g = Guest { peer: "p".into(), side: Side::Left, screens: Screens(vec![d]), push: Push::default(), left: false };
        // the other edges only stop it
        assert_eq!(g.moved((1919, 500), (300, 0), false), Next::Move);
        assert_eq!(g.moved((900, 0), (0, -300), false), Next::Move);
        // a nudge at its own edge does not send it away, nor does a drag
        assert_eq!(g.moved((0, 540), (-4, 0), false), Next::Move);
        assert_eq!(g.moved((0, 540), (-300, 0), true), Next::Move);
        assert_eq!(g.moved((0, 540), (-(PUSH / 2), 0), false), Next::Move);
        let Next::Leave(at) = g.moved((0, 540), (-PUSH, 0), false) else { panic!("it stayed") };
        assert!((at - 0.5).abs() < 0.01);
    }
}
