//! Glass that stays with its window while the window is dragged.
//!
//! WHY. The engine used to look where its windows are, once a turn. A window that is dragged was therefore on the screen at its new place
//! before the glass was drawn for it: the picture in the glass went along with the window and jumped back a moment later. Read from the
//! screen (`examples/glass_drag_check.rs`) it was 30 ms behind in one picture of ten and 48 ms at worst.
//!
//! HOW. Windows says where a window is about to go (`WM_WINDOWPOSCHANGING`) and waits for the answer. A hook on the window's own thread
//! hears it, has the engine draw the glass for that place, and lets the window go there once the graphics card is done with it (well
//! under a millisecond as a rule): both are in the same composition. Waiting for a composition as well was measured and is worse: the
//! window then goes at half the rate, and the glass can be a picture ahead.
//!
//! The hook is for one thread of this process, does nothing for any other message, and never waits longer than [`PATIENCE`].

use std::collections::BTreeMap;
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::{
    CWPSTRUCT, CallNextHookEx, GetWindowRect, GetWindowThreadProcessId, HHOOK, IsIconic, IsWindowVisible, SWP_HIDEWINDOW, SWP_NOMOVE, SWP_NOSIZE, SetWindowsHookExW, UnhookWindowsHookEx, WH_CALLWNDPROC, WINDOWPOS,
    WM_WINDOWPOSCHANGING,
};

use super::{Cmd, GlassState};

/// The longest a window waits for its glass before it goes without it (a graphics card that is busy with something else).
const PATIENCE: Duration = Duration::from_millis(12);
/// Farther than this at once is no drag: a window that is minimised is put at -32000.
const FAR: i32 = 8000;

/// The threads that are listened to, with the windows of each. Owned by the engine thread: a hook lives as long as the thread that set it.
#[derive(Default)]
pub(super) struct Follow {
    threads: BTreeMap<u32, (HHOOK, Vec<isize>)>,
}

impl Follow {
    pub(super) fn attach(&mut self, hwnd: isize) {
        if cfg!(test) || self.threads.values().any(|(_, w)| w.contains(&hwnd)) {
            return;
        }
        let mut pid = 0;
        // SAFETY: a query about a window, and a hook for a thread of this very process
        unsafe {
            let tid = GetWindowThreadProcessId(HWND(hwnd as *mut _), Some(&mut pid));
            if tid == 0 || pid != GetCurrentProcessId() {
                return;
            }
            if let Some((_, w)) = self.threads.get_mut(&tid) {
                w.push(hwnd);
                return;
            }
            match SetWindowsHookExW(WH_CALLWNDPROC, Some(heard), None, tid) {
                Ok(h) => {
                    self.threads.insert(tid, (h, vec![hwnd]));
                }
                // (it is then found where it is by looking, as before)
                Err(e) => log::info!("glass: the moves of window {hwnd:#x} are not heard: {e}"),
            }
        }
    }

    /// Lets go of the threads that have none of the windows any more that `has` knows.
    pub(super) fn keep(&mut self, has: impl Fn(isize) -> bool) {
        self.threads.retain(|_, (h, w)| {
            w.retain(|&x| has(x));
            if w.is_empty() {
                // SAFETY: a hook this struct set
                let _ = unsafe { UnhookWindowsHookEx(*h) };
            }
            !w.is_empty()
        });
    }
}

impl Drop for Follow {
    fn drop(&mut self) {
        for (h, _) in self.threads.values() {
            // SAFETY: a hook this struct set
            let _ = unsafe { UnhookWindowsHookEx(*h) };
        }
    }
}

/// How far a window goes: `None` when it stays, is sized as well (its glass is then made anew at the new size), or is put away.
fn step(now: RECT, to: &WINDOWPOS) -> Option<(i32, i32)> {
    if to.flags.contains(SWP_NOMOVE) || to.flags.contains(SWP_HIDEWINDOW) || (!to.flags.contains(SWP_NOSIZE) && (to.cx, to.cy) != (now.right - now.left, now.bottom - now.top)) {
        return None;
    }
    let (dx, dy) = (to.x - now.left, to.y - now.top);
    ((dx, dy) != (0, 0) && dx.abs() < FAR && dy.abs() < FAR).then_some((dx, dy))
}

unsafe extern "system" fn heard(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 && l.0 != 0 {
        let m = &*(l.0 as *const CWPSTRUCT);
        if m.message == WM_WINDOWPOSCHANGING && m.lParam.0 != 0 {
            going(m.hwnd, &*(m.lParam.0 as *const WINDOWPOS));
        }
    }
    CallNextHookEx(None, code, w, l)
}

unsafe fn going(h: HWND, to: &WINDOWPOS) {
    let hwnd = h.0 as isize;
    if super::state(hwnd) != GlassState::Running || !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
        return;
    }
    let mut now = RECT::default();
    if GetWindowRect(h, &mut now).is_err() {
        return;
    }
    let Some((dx, dy)) = step(now, to) else { return };
    let (done, wait) = crossbeam_channel::bounded(1);
    if super::send_if_running(Cmd::Moving { hwnd, dx, dy, done }) {
        let _ = wait.recv_timeout(PATIENCE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::SET_WINDOW_POS_FLAGS;

    #[test]
    fn only_a_window_that_goes_somewhere_as_it_is_takes_its_glass_along() {
        let now = RECT { left: 100, top: 50, right: 500, bottom: 350 };
        let to = |x, y, cx, cy, flags| WINDOWPOS { x, y, cx, cy, flags, ..Default::default() };
        let none = SET_WINDOW_POS_FLAGS(0);
        assert_eq!(step(now, &to(110, 45, 0, 0, SWP_NOSIZE)), Some((10, -5)));
        assert_eq!(step(now, &to(110, 45, 400, 300, none)), Some((10, -5)), "the size it has is no new size");
        assert_eq!(step(now, &to(100, 50, 400, 300, none)), None, "it stays");
        assert_eq!(step(now, &to(110, 45, 0, 0, SWP_NOMOVE)), None);
        assert_eq!(step(now, &to(90, 50, 410, 300, none)), None, "sized by its left edge");
        assert_eq!(step(now, &to(-32000, -32000, 0, 0, SWP_NOSIZE)), None, "minimised");
        assert_eq!(step(now, &to(110, 45, 0, 0, SWP_NOSIZE | SWP_HIDEWINDOW)), None);
    }
}
