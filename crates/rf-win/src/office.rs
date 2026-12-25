//! A word-processor document as a PDF that looks the way its author made it: printed by the word processor that is on the PC. Microsoft
//! Word when it is there, LibreOffice else (an ODT the other way round); with neither, the caller writes a plain PDF itself.
//!
//! The document is never opened itself: a copy in the temporary folder is, so that neither program leaves a lock file beside it. Macros
//! stay off, no window is shown, nothing is asked, and a program that does not answer is ended. Runs in the converter's helper process
//! (rf-app `convert_helper`): what is started here ends with it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, ensure};
use windows::Win32::System::Com::{CLSCTX_LOCAL_SERVER, CLSIDFromProgID, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, DISPATCH_FLAGS, DISPATCH_METHOD, DISPATCH_PROPERTYGET, DISPATCH_PROPERTYPUT, DISPPARAMS, IDispatch};
use windows::Win32::System::Variant::{VARIANT, VT_DISPATCH};
use windows::core::{BSTR, GUID, HSTRING, PCWSTR, w};

/// A document that takes longer than this is given up.
const PATIENCE: Duration = Duration::from_secs(240);

/// The Word this process started, to be ended when it hangs or the work is stopped (0: none).
static WORD: AtomicU32 = AtomicU32::new(0);

/// Ends what is still running for this process. (LibreOffice ends with the process by itself.)
pub fn stop() {
    let pid = WORD.swap(0, Ordering::SeqCst);
    if pid != 0 {
        use windows::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                let _ = TerminateProcess(h, 1);
                let _ = windows::Win32::Foundation::CloseHandle(h);
            }
        }
    }
}

/// `source` (DOCX or ODT) as the bytes of a PDF; `None` when no word processor on this PC could make it.
pub fn to_pdf(source: &Path) -> Option<Vec<u8>> {
    let dir = std::env::temp_dir().join(format!("moonfiles-office-{}", std::process::id()));
    let ext = rf_convert::ext_of(source);
    let made = (|| {
        std::fs::create_dir_all(&dir).ok()?;
        let copy = dir.join(format!("document.{ext}"));
        std::fs::copy(source, &copy).ok()?;
        let out = dir.join("document.pdf");
        let ways: [fn(&Path, &Path) -> Result<()>; 2] = if ext == "odt" { [libreoffice, word] } else { [word, libreoffice] };
        for way in ways {
            let _ = std::fs::remove_file(&out);
            match way(&copy, &out).and_then(|_| Ok(std::fs::read(&out)?)) {
                Ok(bytes) if bytes.starts_with(b"%PDF") => return Some(bytes),
                Ok(_) => log::warn!("the word processor wrote no PDF"),
                Err(e) => log::info!("word processor: {e:#}"),
            }
        }
        None
    })();
    // (LibreOffice lets go of its files a moment after it ends)
    for _ in 0..10 {
        if std::fs::remove_dir_all(&dir).is_ok() || !dir.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    made
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Microsoft Word, through its automation
// ---------------------------------------------------------------------------------------------------------------------------------

/// An object of another program, asked by the names of its parts.
struct Object(IDispatch);

impl Object {
    fn ask(&self, name: &str, how: DISPATCH_FLAGS, args: &[VARIANT]) -> Result<VARIANT> {
        const USER: u32 = 0x0400;
        let wide = HSTRING::from(name);
        let mut id = 0i32;
        unsafe { self.0.GetIDsOfNames(&GUID::zeroed(), &PCWSTR(wide.as_ptr()), 1, USER, &mut id) }.with_context(|| format!("no {name}"))?;
        // (the arguments go last first)
        let mut back: Vec<VARIANT> = args.iter().rev().cloned().collect();
        let mut put = -3i32;
        let mut params = DISPPARAMS { rgvarg: back.as_mut_ptr(), cArgs: back.len() as u32, ..Default::default() };
        if how == DISPATCH_PROPERTYPUT {
            params.rgdispidNamedArgs = &mut put;
            params.cNamedArgs = 1;
        }
        let mut out = VARIANT::default();
        unsafe { self.0.Invoke(id, &GUID::zeroed(), USER, how, &params, Some(&mut out), None, None) }.with_context(|| format!("{name} failed"))?;
        Ok(out)
    }

    fn call(&self, name: &str, args: &[VARIANT]) -> Result<VARIANT> {
        self.ask(name, DISPATCH_METHOD, args)
    }

    fn set(&self, name: &str, value: VARIANT) -> Result<()> {
        self.ask(name, DISPATCH_PROPERTYPUT, &[value]).map(|_| ())
    }

    fn get(&self, name: &str) -> Result<Object> {
        object(self.ask(name, DISPATCH_PROPERTYGET, &[])?)
    }
}

fn object(v: VARIANT) -> Result<Object> {
    unsafe {
        let inner = &v.Anonymous.Anonymous;
        ensure!(inner.vt == VT_DISPATCH, "not an object");
        inner.Anonymous.pdispVal.as_ref().map(|d| Object(d.clone())).ok_or_else(|| anyhow!("no object"))
    }
}

fn words_running() -> Vec<u32> {
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap, &mut e).is_ok();
        while more {
            let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
            if String::from_utf16_lossy(&e.szExeFile[..n]).eq_ignore_ascii_case("winword.exe") {
                out.push(e.th32ProcessID);
            }
            more = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = windows::Win32::Foundation::CloseHandle(snap);
    }
    out
}

fn word(source: &Path, out: &Path) -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let class = unsafe { CLSIDFromProgID(w!("Word.Application")) }.map_err(|_| anyhow!("no Microsoft Word on this PC"))?;
    let before = words_running();
    let app = Object(unsafe { CoCreateInstance(&class, None, CLSCTX_LOCAL_SERVER) }.context("Microsoft Word did not start")?);
    // (the one that was not there before is ours; when that cannot be told, none is ever ended)
    let new: Vec<u32> = words_running().into_iter().filter(|p| !before.contains(p)).collect();
    if let [pid] = new[..] {
        WORD.store(pid, Ordering::SeqCst);
    }
    static DONE: AtomicBool = AtomicBool::new(false);
    DONE.store(false, Ordering::SeqCst);
    std::thread::spawn(|| {
        let end = Instant::now() + PATIENCE;
        while Instant::now() < end {
            if DONE.load(Ordering::SeqCst) {
                return;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        stop();
    });
    let text = |p: &Path| VARIANT::from(BSTR::from(p.to_string_lossy().as_ref()));
    let made = (|| {
        app.set("Visible", VARIANT::from(false))?;
        app.set("DisplayAlerts", VARIANT::from(0i32))?;
        // macros off (msoAutomationSecurityForceDisable)
        app.set("AutomationSecurity", VARIANT::from(3i32))?;
        // the file; no question about its kind; read only; not among the recent ones; a password, so that a locked file fails and does
        // not ask (one that is not locked does not look at it)
        let args = [text(source), VARIANT::from(false), VARIANT::from(true), VARIANT::from(false), VARIANT::from(BSTR::from("-"))];
        let doc = object(app.get("Documents")?.call("Open", &args)?)?;
        // 17: PDF
        let made = doc.call("ExportAsFixedFormat", &[text(out), VARIANT::from(17i32)]);
        // 0: nothing is saved
        let _ = doc.call("Close", &[VARIANT::from(0i32)]);
        made.map(|_| ())
    })();
    let _ = app.call("Quit", &[VARIANT::from(0i32)]);
    DONE.store(true, Ordering::SeqCst);
    WORD.store(0, Ordering::SeqCst);
    made
}

// ---------------------------------------------------------------------------------------------------------------------------------
// LibreOffice, by its command line
// ---------------------------------------------------------------------------------------------------------------------------------

fn soffice() -> Option<PathBuf> {
    use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
    let told = crate::bench::reg_string(HKEY_LOCAL_MACHINE, r"SOFTWARE\LibreOffice\UNO\InstallPath", "").map(PathBuf::from);
    let usual = ["ProgramFiles", "ProgramFiles(x86)"].into_iter().filter_map(std::env::var_os).map(|p| PathBuf::from(p).join(r"LibreOffice\program"));
    told.into_iter().chain(usual).map(|d| d.join("soffice.exe")).find(|p| p.is_file())
}

fn libreoffice(source: &Path, out: &Path) -> Result<()> {
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;
    use windows::Win32::System::JobObjects::*;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let exe = soffice().ok_or_else(|| anyhow!("no LibreOffice on this PC"))?;
    let dir = out.parent().context("no folder")?;
    // a profile of its own: the user's LibreOffice may be open, and its settings (and macros) are not wanted here
    let profile = format!("file:///{}", dir.join("profile").to_string_lossy().replace('\\', "/").replace('%', "%25").replace(' ', "%20").replace('#', "%23"));
    let mut child = std::process::Command::new(exe)
        .arg(format!("-env:UserInstallation={profile}"))
        .args(["--headless", "--invisible", "--norestore", "--nologo", "--nodefault", "--convert-to", "pdf", "--outdir"])
        .arg(dir)
        .arg(source)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .context("LibreOffice did not start")?;
    // it and what it starts end with the job, and the job with this process
    let job = unsafe {
        let job = CreateJobObjectW(None, None)?;
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let _ = SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const info).cast(), size_of_val(&info) as u32);
        let _ = AssignProcessToJobObject(job, windows::Win32::Foundation::HANDLE(child.as_raw_handle()));
        job
    };
    let end = Instant::now() + PATIENCE;
    let ended = loop {
        match child.try_wait() {
            Ok(Some(_)) => break Ok(()),
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(50)),
            Ok(None) => break Err(anyhow!("LibreOffice did not answer")),
            Err(e) => break Err(e.into()),
        }
    };
    unsafe {
        let _ = windows::Win32::Foundation::CloseHandle(job);
    }
    let _ = child.wait();
    ended
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The way Word is asked, tried on an object every Windows has.
    #[test]
    fn objects_are_asked_by_name() {
        use windows::Win32::System::Com::CLSCTX_INPROC_SERVER;
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let class = unsafe { CLSIDFromProgID(w!("Scripting.Dictionary")) }.unwrap();
        let d = Object(unsafe { CoCreateInstance(&class, None, CLSCTX_INPROC_SERVER) }.unwrap());
        d.set("CompareMode", VARIANT::from(1i32)).unwrap();
        d.call("Add", &[VARIANT::from(BSTR::from("a")), VARIANT::from(7i32)]).unwrap();
        let v = d.ask("Item", DISPATCH_PROPERTYGET, &[VARIANT::from(BSTR::from("A"))]).unwrap();
        assert_eq!(i32::try_from(&v).unwrap(), 7);
        assert!(d.call("NoSuchThing", &[]).is_err());
    }
}
