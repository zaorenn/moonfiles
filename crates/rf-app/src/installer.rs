//! MoonFiles among the FoolMoon apps: which version this is, what Windows knows it by, and what it takes back when it is removed.
//!
//! It neither looks for updates nor installs them. The launcher does that for every app in one go, checks size, SHA-256 and signature,
//! and leaves a note in the shared list when a newer MoonFiles is out; that note is all that is read here. So a file manager that
//! stays open for days asks the internet nothing.

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const REPO: &str = "https://github.com/zaorenn/moonfiles";
/// This app's name in the shared list and in the words the apps say to each other.
pub const ID: &str = "moonfiles";
/// AppUserModelID of the installed app: its windows, its notifications and its shortcut go by it.
pub const APP_ID: &str = "FoolMoon.MoonFiles";

/// The id this copy's windows have on the taskbar: the portable copy's own, so that its windows neither group under the installed
/// copy's pinned button nor start the installed copy from it (discussion 1208). Notifications keep [`APP_ID`], which is the one
/// a shortcut is registered for.
pub fn window_app_id() -> &'static str {
    if rf_win::portable::data_dir().is_some() { "FoolMoon.MoonFiles.portable" } else { APP_ID }
}

/// First thing in `main`: the uninstaller starts the program with `--leave` and waits for it, so that everything MoonFiles changed in
/// Windows goes back while its program is still there to do it.
pub fn startup() {
    if std::env::args().nth(1).as_deref() == Some("--leave") {
        before_uninstall();
        std::process::exit(0);
    }
}

/// After an update the registrations that were on name this copy again: the installer keeps the program's place, so only what names
/// a file of one build (the Open/Save dialog's DLL) and the icon the user chose have to follow. Called once per version.
pub fn after_an_update() {
    let Ok(me) = std::env::current_exe().map(|e| rf_win::package::launch_path(&e)) else { return };
    if rf_win::default_fm::is_enabled(rf_win::default_fm::CLASSES) {
        let _ = rf_win::default_fm::enable(&me.display().to_string(), rf_win::default_fm::CLASSES);
    }
    if rf_win::dialogs::starts_with_windows() {
        let _ = rf_win::dialogs::set_start_with_windows(&me, true);
    }
    if rf_win::dialogs::starts_with_windows_as("Peek") {
        let _ = rf_win::dialogs::set_start_with_windows_as("Peek", &me.with_file_name("peek.exe"), &["--background"], true);
    }
    let _ = crate::dialog_registration(crate::DialogReg::Follow);
    if let Some(icon) = crate::settings::Settings::load().app_icon {
        rf_win::shell::ensure_com();
        rf_win::app_icon::apply(Some(&icon));
    }
}

/// Everything MoonFiles changed in Windows goes back (settings in %APPDATA% stay).
fn before_uninstall() {
    let classes = rf_win::default_fm::CLASSES;
    if rf_win::default_fm::is_enabled(classes) {
        let _ = rf_win::default_fm::disable(classes);
    }
    let _ = rf_win::dialog_reg::disable(rf_win::dialog_reg::CLASSES);
    // "MoonFiles as the Windows shell": the next sign-in starts Explorer again, and so does this session when we were its shell
    // (issue 1086: the value stayed and named a file the uninstall had deleted)
    if rf_win::shell_switch::undo_for_uninstall() {
        log::info!("uninstall: the Windows shell was given back to Explorer");
    }
    let none = Path::new("");
    let _ = rf_win::dialogs::set_start_with_windows_as("Peek", none, &[], false);
    let _ = rf_win::dialogs::set_start_with_windows(none, false);
    // Explorer's auto-hide, if the Dock turned it on, back to the user's own value
    if let Some(dir) = crate::settings::path().and_then(|p| p.parent().map(Path::to_path_buf)) {
        rf_win::taskbar_autohide::release(&dir);
    }
    // Peek holds its exe open
    rf_win::single_instance::send_to(&crate::look::ipc::app_name(), &crate::look::ipc::Msg::Quit.encode());
    std::thread::sleep(Duration::from_millis(500));
    // and so does a running dock (a process of its own that outlives MoonFiles' window)
    crate::dock::control::stop_for_update();
    #[cfg(windows)]
    let _ = foolmoon_core::apps::forget(ID);
}

/// The newer version the launcher found, with the moment it was first seen here.
static NEWER: Mutex<Option<(String, Instant)>> = Mutex::new(None);

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// Nothing newer that the launcher knows of.
    Idle,
    /// The launcher can install this version.
    Ready(String),
}

/// Reads the launcher's note again; true when it says something else than before.
pub fn read_note() -> bool {
    let now = match std::env::var("MOONFILES_FAKE_UPDATE") {
        Ok(v) => Some(v),
        #[cfg(windows)]
        Err(_) => foolmoon_core::apps::newer(ID, env!("CARGO_PKG_VERSION")),
        #[cfg(not(windows))]
        Err(_) => None,
    };
    let mut g = NEWER.lock().unwrap_or_else(|p| p.into_inner());
    if g.as_ref().map(|n| &n.0) == now.as_ref() {
        return false;
    }
    *g = now.map(|v| (v, Instant::now()));
    true
}

pub fn state() -> State {
    NEWER.lock().unwrap_or_else(|p| p.into_inner()).as_ref().map_or(State::Idle, |(v, _)| State::Ready(v.clone()))
}

pub fn ready_since() -> Option<Instant> {
    NEWER.lock().unwrap_or_else(|p| p.into_inner()).as_ref().map(|(_, at)| *at)
}

/// Opens FoolMoon on its Apps page, or the page where it can be had when it is not on this PC.
pub fn open_apps_page() {
    #[cfg(windows)]
    if foolmoon_core::apps::open_page() {
        return;
    }
    let _ = rf_win::shell::open(Path::new("https://github.com/zaorenn/foolmoon-launcher/releases"));
}

/// The app's full build stamp: "0.8.2 · 6861e6f · 2026.11.19 21:23" (the commit's time).
pub fn version_full() -> String {
    let built = env!("MOONFILES_BUILT").parse().unwrap_or(0);
    let when = chrono::DateTime::from_timestamp(built, 0).map(|t| build_stamp(&t.with_timezone(&chrono::Local))).unwrap_or_default();
    format!("{} · {} · {when}", version(), env!("MOONFILES_COMMIT"))
}

fn build_stamp<Tz: chrono::TimeZone>(when: &chrono::DateTime<Tz>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    when.format("%Y.%m.%d %H:%M").to_string()
}

pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// Counted at each start of the app (not for test copies or a dialog-only start). Nothing in Windows is changed by it: which program
/// opens folders is the user's choice, offered on Home and in Settings.
pub fn count_start(cx: &mut gpui_kit::App) {
    if std::env::var_os("MOONFILES_CONFIG_DIR").is_some() {
        return;
    }
    let now = chrono::Utc::now().timestamp_millis();
    let moved = cx.global::<crate::settings::Settings>().last_version != env!("CARGO_PKG_VERSION");
    crate::settings::update(cx, |s| {
        if s.first_start_ms == 0 {
            s.first_start_ms = now;
        }
        s.starts = s.starts.saturating_add(1);
        s.last_version = env!("CARGO_PKG_VERSION").into();
    });
    if moved {
        cx.background_executor().spawn(async { after_an_update() }).detach();
    }
}

#[cfg(test)]
mod tests {
    use super::build_stamp;

    #[test]
    fn the_build_stamp_reads_year_first() {
        let when = chrono::DateTime::from_timestamp(1_793_000_000, 0).unwrap();
        assert_eq!(build_stamp(&when), "2026.10.26 07:33");
    }
}
