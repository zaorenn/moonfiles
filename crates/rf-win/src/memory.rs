//! The process's own memory.

/// Gives the pages of this process that are not in use right now back to Windows (they come back from the standby list when touched
/// again). For a helper that waits idle between jobs, such as Peek between previews: Task Manager showed it holding what the
/// last preview used (issue 440).
pub fn trim_working_set() {
    use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
    // (both sizes usize::MAX: "remove as many pages as possible", as documented)
    let _ = unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
}

/// Gives back what the heaps keep of memory that was freed. Windows holds on to it for the next time it is asked for, so a program
/// stayed as large as the most it ever used. Nothing that is in use moves or is lost.
pub fn give_back_freed() {
    use windows::Win32::System::Memory::{HeapOptimizeResources, HeapSetInformation};
    use windows::Win32::System::SystemServices::{HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION, HEAP_OPTIMIZE_RESOURCES_INFORMATION};
    let ask = HEAP_OPTIMIZE_RESOURCES_INFORMATION { Version: HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION, Flags: 0 };
    if let Err(e) = unsafe { HeapSetInformation(None, HeapOptimizeResources, Some(&ask as *const _ as _), size_of_val(&ask)) } {
        log::debug!("memory: the heaps gave nothing back: {e}");
    }
}

/// The same a little later, once for everything that asks meanwhile: a panel that opens and closes several times pays for it once.
pub fn give_back_freed_soon() {
    use std::sync::atomic::{AtomicBool, Ordering};
    static ASKED: AtomicBool = AtomicBool::new(false);
    if ASKED.swap(true, Ordering::AcqRel) {
        return;
    }
    let started = std::thread::Builder::new().name("rf-give-back".into()).stack_size(64 * 1024).spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(10));
        ASKED.store(false, Ordering::Release);
        give_back_freed();
    });
    if started.is_err() {
        ASKED.store(false, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn what_is_in_use_is_kept_when_the_rest_is_given_back() {
        let mut held: Vec<Vec<u8>> = (0..20_000usize).map(|i| vec![i as u8; 200]).collect();
        let mut i = 0;
        held.retain(|_| {
            i += 1;
            i % 100 == 1
        });
        super::give_back_freed();
        assert!(held.iter().enumerate().all(|(k, v)| v.len() == 200 && v.iter().all(|b| *b == (k * 100) as u8)));
    }
}
