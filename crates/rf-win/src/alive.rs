//! Whether a program still runs, by the number it left in a shared file.

/// Whether process `pid` runs now. A process of another user that may not be asked counts as gone.
#[cfg(windows)]
pub fn alive(pid: u32) -> bool {
    use windows::Win32::Foundation::{CloseHandle, WAIT_TIMEOUT};
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
    if pid == 0 {
        return false;
    }
    // SAFETY: the handle is closed here and used nowhere else
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else { return false };
        let runs = WaitForSingleObject(h, 0) == WAIT_TIMEOUT;
        let _ = CloseHandle(h);
        runs
    }
}

#[cfg(not(windows))]
pub fn alive(pid: u32) -> bool {
    pid != 0 && std::path::Path::new(&format!("/proc/{pid}")).exists()
}

#[cfg(test)]
mod tests {
    #[test]
    fn this_process_runs_and_a_made_up_one_does_not() {
        assert!(super::alive(std::process::id()));
        assert!(!super::alive(0) && !super::alive(u32::MAX - 4));
    }
}
