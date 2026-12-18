//! The programs MoonFiles works together with: MoonGet (downloads), MoonTask (what runs) and MoonTerm (the terminal). Each is an app
//! of its own that the launcher installs; here they are only found, through the list the FoolMoon apps keep together.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Debug, PartialEq)]
pub struct Installed {
    pub version: String,
    pub exe: PathBuf,
}

/// Counts up whenever the list changes, so that a window can tell that what it remembered about an app may be old.
pub static CHANGES: AtomicU64 = AtomicU64::new(0);

/// What [`installed`] answered, kept until the list changes: menus ask for it every time they open.
static SEEN: std::sync::Mutex<Option<Vec<(String, Installed)>>> = std::sync::Mutex::new(None);

pub fn forget() {
    *SEEN.lock().unwrap_or_else(|p| p.into_inner()) = None;
    CHANGES.fetch_add(1, Ordering::Relaxed);
}

#[cfg(windows)]
fn read() -> Vec<(String, Installed)> {
    foolmoon_core::apps::all().into_iter().map(|(id, a)| (id, Installed { version: a.version, exe: a.exe.into() })).collect()
}
#[cfg(not(windows))]
fn read() -> Vec<(String, Installed)> {
    Vec::new()
}

pub fn installed(id: &str) -> Option<Installed> {
    let id = id.to_ascii_lowercase();
    let mut seen = SEEN.lock().unwrap_or_else(|p| p.into_inner());
    seen.get_or_insert_with(read).iter().find(|(i, _)| *i == id).map(|(_, a)| a.clone()).or_else(|| in_its_folder(&id))
}

/// An app the FoolMoon installer put in its usual folder (`%LOCALAPPDATA%\FoolMoon\<Name>`) that has not run yet: an app enters
/// the shared list when it first runs, and MoonGet only runs once MoonFiles has found it, so without this it was never found
/// and no download started.
fn in_its_folder(id: &str) -> Option<Installed> {
    let (dir, exe) = match id {
        "moonget" => ("MoonGet", "moonget.exe"),
        "moonterm" => ("MoonTerm", "moonterm.exe"),
        "moontask" => ("MoonTask", "moontask.exe"),
        _ => return None,
    };
    let exe = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("FoolMoon").join(dir).join(exe);
    exe.is_file().then(|| Installed { version: String::new(), exe })
}

/// The program of an app that is here.
pub fn program(id: &str) -> Option<PathBuf> {
    installed(id).map(|a| a.exe).filter(|p| p.is_file())
}
