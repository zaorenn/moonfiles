//! How full Explorer is. Windows gives a program at most 10,000 GDI objects and 10,000 windows and menus; at that limit it can make no
//! window any more. On the user's PC (2026-12-25) an Explorer that had run for two days was there: every call to it waited, the PC
//! beeped and froze, and Win+R ended it. It does not mend itself, so it is noticed while there is still room, and started again.

/// From here on the user is told (Windows' own limit is 10,000).
pub const FULL_AT: u32 = 8_000;
/// Growth worth a line in the log: what tells afterwards how fast it went.
const LOG_STEP: u32 = 1_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Load {
    pub pid: u32,
    /// Pictures, brushes, fonts.
    pub gdi: u32,
    /// Windows, menus, icons.
    pub user: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Say {
    Nothing,
    /// A thousand more than at the last line.
    Log,
    /// Nearly full: said once for one Explorer.
    Full,
}

/// Remembers what was said about the Explorer that runs.
#[derive(Debug, Default)]
pub struct Watch {
    pid: u32,
    logged: u32,
    told: bool,
}

impl Watch {
    pub fn feed(&mut self, l: Load) -> Say {
        let most = l.gdi.max(l.user);
        if l.pid != self.pid {
            *self = Watch { pid: l.pid, logged: most, told: false };
        }
        if most >= FULL_AT && !self.told {
            self.told = true;
            self.logged = most;
            return Say::Full;
        }
        if most >= self.logged.saturating_add(LOG_STEP) {
            self.logged = most;
            return Say::Log;
        }
        Say::Nothing
    }
}

/// The Explorer that is the shell, and its process. `None`: another program is the shell, or none.
fn shell_explorer() -> Option<(windows::Win32::Foundation::HWND, u32)> {
    use windows::Win32::UI::WindowsAndMessaging::GetShellWindow;
    // SAFETY: a plain query.
    let h = unsafe { GetShellWindow() };
    if h.0.is_null() {
        return None;
    }
    let o = super::mode::owner_of(h.0 as isize);
    o.program.eq_ignore_ascii_case("explorer.exe").then_some((h, o.pid))
}

/// Whether Explorer is the shell and does not answer its messages (Windows' own judgement: five seconds). Cheap: asks nobody.
pub fn hung() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetShellWindow, IsHungAppWindow};
    // SAFETY: plain queries.
    unsafe {
        let h = GetShellWindow();
        !h.0.is_null() && IsHungAppWindow(h).as_bool()
    }
}

pub fn look() -> Option<Load> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{GR_GDIOBJECTS, GR_USEROBJECTS, GetGuiResources, OpenProcess, PROCESS_QUERY_INFORMATION};
    let (_, pid) = shell_explorer()?;
    // SAFETY: a query-only handle, opened and closed here.
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_INFORMATION, false, pid).ok()?;
        let l = Load { pid, gdi: GetGuiResources(p, GR_GDIOBJECTS), user: GetGuiResources(p, GR_USEROBJECTS) };
        let _ = CloseHandle(p);
        Some(l)
    }
}

/// Ends the Explorer `pid` and starts it again through Windows' Restart Manager, as an installer does: its open folders come back.
/// Blocks for seconds; call it on a thread of its own.
pub fn restart(pid: u32) -> Result<(), String> {
    use windows::Win32::Foundation::{CloseHandle, FILETIME};
    use windows::Win32::System::RestartManager::{CCH_RM_SESSION_KEY, RM_UNIQUE_PROCESS, RmEndSession, RmForceShutdown, RmRegisterResources, RmRestart, RmShutdown, RmStartSession};
    use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows::core::PWSTR;
    if shell_explorer().is_none_or(|(_, now)| now != pid) {
        return Err("another Explorer runs by now".into());
    }
    let mut start = FILETIME::default();
    // SAFETY: handles and the session are opened and closed here; the buffers live for the calls.
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).map_err(|e| e.to_string())?;
        let (mut a, mut b, mut c) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        let times = GetProcessTimes(p, &mut start, &mut a, &mut b, &mut c);
        let _ = CloseHandle(p);
        times.map_err(|e| e.to_string())?;
        let mut session = 0u32;
        let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
        RmStartSession(&mut session, None, PWSTR(key.as_mut_ptr())).ok().map_err(|e| e.to_string())?;
        let one = [RM_UNIQUE_PROCESS { dwProcessId: pid, ProcessStartTime: start }];
        let done = RmRegisterResources(session, None, Some(&one), None)
            .ok()
            .and_then(|()| RmShutdown(session, RmForceShutdown.0 as u32, None).ok())
            .and_then(|()| RmRestart(session, None, None).ok())
            .map_err(|e| e.to_string());
        let _ = RmEndSession(session);
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(pid: u32, gdi: u32, user: u32) -> Load {
        Load { pid, gdi, user }
    }

    #[test]
    fn it_is_said_once_that_explorer_is_nearly_full_and_again_for_the_next_one() {
        let mut w = Watch::default();
        assert_eq!(w.feed(at(1, 700, 900)), Say::Nothing);
        assert_eq!(w.feed(at(1, 1_500, 1_950)), Say::Log);
        assert_eq!(w.feed(at(1, 1_600, 2_000)), Say::Nothing);
        assert_eq!(w.feed(at(1, 8_000, 2_000)), Say::Full);
        assert_eq!(w.feed(at(1, 8_100, 2_000)), Say::Nothing);
        assert_eq!(w.feed(at(1, 9_100, 2_000)), Say::Log);
        assert_eq!(w.feed(at(2, 600, 700)), Say::Nothing, "a new Explorer");
        assert_eq!(w.feed(at(2, 600, 8_200)), Say::Full, "windows and menus count as well");
    }
}
