//! Opens moonfiles_core.dll, which lies beside the program, and calls the way in.

use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
use windows::core::{HSTRING, PCSTR};

const BODY: &str = "moonfiles_core.dll";

/// Runs `way` (a NUL-terminated name) out of the library. Only the program's own folder and Windows' are looked in, by the full path,
/// so nothing put into the folder it happens to be started from is loaded.
pub fn open(way: &'static [u8]) {
    debug_assert_eq!(way.last(), Some(&0));
    let found = std::env::current_exe().map(|e| e.with_file_name(BODY)).map_err(|e| e.to_string()).and_then(|dll| unsafe {
        let lib = LoadLibraryExW(&HSTRING::from(dll.as_os_str()), None, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32).map_err(|e| e.message())?;
        GetProcAddress(lib, PCSTR(way.as_ptr())).ok_or_else(|| "?".to_string())
    });
    match found {
        Ok(go) => unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, extern "C" fn()>(go)() },
        Err(why) => unsafe {
            let text = format!("{BODY}: {why}\n\nMoonFiles bütün değil; FoolMoon'un Uygulamalar sayfasından yeniden kur.\nMoonFiles is not whole; install it again from FoolMoon's Apps page.");
            MessageBoxW(None, &HSTRING::from(text), &HSTRING::from("MoonFiles"), MB_OK | MB_ICONERROR);
            std::process::exit(1);
        },
    }
}
