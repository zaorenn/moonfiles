//! The converter's heavier work in a process of its own: `moonfiles.exe --convert-helper <verb> <file> <bytes>`. A file made to fit a
//! size (`fit`), a PDF into Word (`docx`), a word-processor document into PDF (`pdf`), a picture into a drawing (`svg`). The work is
//! `rf_win::fit`; this file is both ends of the talk.
//!
//! WHY ITS OWN PROCESS. These read files of any origin with decoders, a PDF reader and other programs, the release profile aborts on a
//! panic, and a large file takes memory that is given back only when a process ends.
//!
//! THE TALK, one line at a time on stdout: `F <path>` the new file (to be removed when the work does not end well), `P <0-1000>`,
//! `N <text>` a note, then `OK <path>`, `SAME` (it fits as it is) or `E <why>`. The helper ends itself, and what it started, when its
//! stdin closes: that is how it is stopped, and it happens by itself when the file manager is gone.

use std::ffi::{OsStr, OsString};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use rf_win::fit;

use crate::t;

pub const ARG: &str = "--convert-helper";

/// Longer than the word processor is waited for (`rf_win::office`): a helper that says nothing for this long hangs.
const SILENCE: Duration = Duration::from_secs(600);

pub fn is_arg(first: Option<&OsStr>) -> bool {
    first == Some(OsStr::new(ARG))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verb {
    Fit,
    Docx,
    Pdf,
    Svg,
}

impl Verb {
    const ALL: [(Verb, &'static str); 4] = [(Verb::Fit, "fit"), (Verb::Docx, "docx"), (Verb::Pdf, "pdf"), (Verb::Svg, "svg")];

    fn word(self) -> &'static str {
        Self::ALL.iter().find(|(v, _)| *v == self).map_or("", |(_, w)| w)
    }
}

/// What came of it: the new file (`None`: the file fits as it is) and what could not be kept.
#[derive(Debug, Default)]
pub struct Made {
    pub file: Option<PathBuf>,
    pub notes: Vec<String>,
}

/// What the helper says in a code, in the user's language.
fn words(said: &str) -> String {
    match said {
        fit::TOO_SMALL => t!("bu boyuta sığmıyor, daha büyük bir boyut seç").to_string(),
        fit::MOVING => t!("hareketli resimler küçültülemiyor").to_string(),
        fit::PHOTO => t!("fotoğraf gibi duruyor, çizimi afiş gibi oldu").to_string(),
        fit::PLAIN => t!("Word ya da LibreOffice bulunamadı, sade bir PDF yapıldı").to_string(),
        other => match other.strip_prefix(rf_convert::fit::LEAST) {
            Some(size) => t!("en az {size} olabiliyor, daha büyük bir boyut seç").replace("{size}", size),
            None => other.to_string(),
        },
    }
}

// ---------------------------------------------------------------------------------------------------------------------------------
// the file manager's side
// ---------------------------------------------------------------------------------------------------------------------------------

/// Has `verb` done to `source` by a helper process. `cancel` stops it; nothing half-made is left then or when it fails.
pub fn ask(verb: Verb, source: &Path, max: u64, cancel: &AtomicBool, progress: &dyn Fn(u32)) -> anyhow::Result<Made> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut child = Command::new(std::env::current_exe()?)
        .arg(ARG)
        .arg(verb.word())
        .arg(source)
        .arg(max.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()?;
    let stdin = child.stdin.take();
    let stdout = child.stdout.take().ok_or_else(|| anyhow::anyhow!("no pipe to the converter"))?;
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::Builder::new().name("rf-convert-reader".into()).spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    })?;
    let mut half: Option<PathBuf> = None;
    let mut made = Made::default();
    let mut heard = Instant::now();
    let outcome = loop {
        if cancel.load(Ordering::Relaxed) {
            break Err(anyhow::anyhow!("cancelled"));
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(line) => {
                heard = Instant::now();
                let (kind, rest) = line.split_once(' ').unwrap_or((line.as_str(), ""));
                match kind {
                    "F" => half = Some(PathBuf::from(rest)),
                    "P" => progress(rest.parse::<u32>().unwrap_or(0).min(1000)),
                    "N" => made.notes.push(words(rest)),
                    "OK" => {
                        made.file = Some(PathBuf::from(rest));
                        break Ok(());
                    }
                    "SAME" => break Ok(()),
                    "E" => break Err(anyhow::anyhow!("{}", words(rest))),
                    _ => {}
                }
            }
            Err(RecvTimeoutError::Timeout) if heard.elapsed() > SILENCE => break Err(anyhow::anyhow!("{}", t!("Dönüştürücü yanıt vermedi ve sonlandırıldı"))),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break Err(anyhow::anyhow!("{}", t!("Dönüştürücü beklenmedik biçimde kapandı"))),
        }
    };
    // (its stdin closed, it puts its things away and ends; one that does not is ended)
    drop(stdin);
    let end = Instant::now() + Duration::from_secs(4);
    while matches!(child.try_wait(), Ok(None)) {
        if Instant::now() > end {
            let _ = child.kill();
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = child.wait();
    if outcome.is_err() && let Some(p) = half {
        let _ = std::fs::remove_file(p);
    }
    outcome.map(|()| made)
}

// ---------------------------------------------------------------------------------------------------------------------------------
// the helper's side
// ---------------------------------------------------------------------------------------------------------------------------------

/// The file being written, for the thread that sees the file manager go.
static HALF: Mutex<Option<PathBuf>> = Mutex::new(None);

struct Lines {
    last: i32,
}

fn say(line: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{}", line.replace(['\r', '\n'], " "));
    let _ = out.flush();
}

impl rf_win::convert_video::Reporter for Lines {
    fn progress(&mut self, done: f64) -> bool {
        let permille = (done.clamp(0.0, 1.0) * 1000.0) as i32;
        if permille != self.last {
            self.last = permille;
            say(&format!("P {permille}"));
        }
        true
    }

    fn note(&mut self, what: &str) {
        say(&format!("N {what}"));
    }
}

impl fit::Teller for Lines {
    fn file(&mut self, path: &Path) {
        *HALF.lock().unwrap() = Some(path.to_path_buf());
        say(&format!("F {}", path.display()));
    }
}

fn read_args(args: &[OsString]) -> Option<(Verb, PathBuf, u64)> {
    let [verb, source, max] = args else { return None };
    let verb = Verb::ALL.iter().find(|(_, w)| OsStr::new(w) == verb).map(|(v, _)| *v)?;
    let max: u64 = max.to_str()?.parse().ok()?;
    let source = PathBuf::from(source);
    let text = source.to_string_lossy().into_owned();
    let ext = rf_convert::ext_of(&source);
    let kind = match verb {
        Verb::Fit => max >= 10_000 && rf_convert::fit::kind_of(&ext).is_some(),
        Verb::Docx => ext == "pdf",
        Verb::Pdf => matches!(ext.as_str(), "docx" | "odt"),
        Verb::Svg => rf_convert::is_picture(&ext),
    };
    (kind && source.is_absolute() && !text.starts_with(r"\\.\") && !text.starts_with(r"\\?\GLOBALROOT") && source.is_file()).then_some((verb, source, max))
}

/// Runs the helper on the arguments after its flag; the exit code of the process.
pub fn run(args: &[OsString]) -> i32 {
    let Some((verb, source, max)) = read_args(args) else {
        say("E the converter was not asked for a file it takes");
        return 2;
    };
    std::thread::spawn(|| {
        let mut rest = Vec::new();
        let _ = std::io::stdin().read_to_end(&mut rest);
        rf_win::office::stop();
        if let Some(p) = HALF.lock().unwrap().take() {
            // (the encoder may hold the file for a moment, or for good: the file manager removes it then)
            let _ = std::fs::remove_file(p);
        }
        let _ = std::fs::remove_dir_all(std::env::temp_dir().join(format!("moonfiles-office-{}", std::process::id())));
        std::process::exit(3);
    });
    unsafe {
        use windows::Win32::System::Threading::{BELOW_NORMAL_PRIORITY_CLASS, GetCurrentProcess, SetPriorityClass};
        let _ = SetPriorityClass(GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS);
    }
    // (a stack of its own size: documents nest)
    let done = std::thread::Builder::new().stack_size(64 * 1024 * 1024).spawn(move || {
        let mut lines = Lines { last: -1 };
        match verb {
            Verb::Fit => fit::file(&source, max, &mut lines),
            Verb::Docx => fit::pdf_to_docx(&source, &mut lines).map(Some),
            Verb::Pdf => fit::document_to_pdf(&source, &mut lines).map(Some),
            Verb::Svg => fit::picture_to_svg(&source, &mut lines).map(Some),
        }
    });
    let result = done.map_err(anyhow::Error::from).and_then(|h| h.join().unwrap_or_else(|_| Err(anyhow::anyhow!("the file could not be read"))));
    let half = HALF.lock().unwrap().take();
    match result {
        Ok(Some(path)) => {
            say(&format!("OK {}", path.display()));
            0
        }
        Ok(None) => {
            say("SAME");
            0
        }
        Err(e) => {
            if let Some(p) = half {
                let _ = std::fs::remove_file(p);
            }
            // (a code is said alone, whatever led to it)
            let code = e.chain().map(|c| c.to_string()).find(|c| c.starts_with('!'));
            say(&format!("E {}", code.unwrap_or_else(|| format!("{e:#}"))));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_helper_does_only_what_it_was_made_for() {
        let dir = std::env::temp_dir().join(format!("rf-convert-helper-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |n: &str| {
            let p = dir.join(n);
            std::fs::write(&p, b"x").unwrap();
            p
        };
        let (pdf, txt, mp4) = (file("a.pdf"), file("a.txt"), file("a.mp4"));
        let args = |v: &str, p: &Path, m: &str| read_args(&[v.into(), p.into(), m.into()]);
        assert_eq!(args("docx", &pdf, "0"), Some((Verb::Docx, pdf.clone(), 0)));
        assert_eq!(args("fit", &mp4, "16777216").map(|a| a.0), Some(Verb::Fit));
        assert_eq!(args("fit", &txt, "16777216"), None);
        assert_eq!(args("fit", &mp4, "5"), None, "a size nothing fits");
        assert_eq!(args("pdf", &pdf, "0"), None);
        assert_eq!(args("eat", &pdf, "0"), None);
        assert_eq!(args("docx", Path::new("a.pdf"), "0"), None, "not a full path");
        assert_eq!(args("docx", &dir.join("missing.pdf"), "0"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
