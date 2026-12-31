//! Earlier versions of files: in the folders the user chose, every file that changed is copied aside once it is at rest, so an
//! older state can be looked at and brought back. Windows has this only where shadow copies are on, which they seldom are.
//!
//! In the data folder: `versions\folders.json` (what is kept), `versions\index\<key>.json` (one file's states, oldest first) and
//! `versions\objects\ab\<hash>` (the contents, each once however often it occurs). A state is found by its hash, and what is
//! brought back is checked against it. With no folder chosen there is no watcher and no thread.
//!
//! Kept: every state of the last day, one an hour for a week, one a day for 90 days, and always the latest. Never more than
//! [`MOST_BYTES`] in all: the oldest go first.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::tree_watch::{TreeWatch, watch_tree};

pub const MOST_BYTES: u64 = 2 << 30;
/// A file larger than this is not kept.
pub const LARGEST: u64 = 50 << 20;
/// A folder with more files than this is not taken: it is a place, not somebody's work.
pub const MOST_FILES: usize = 20_000;
const SETTLE: Duration = Duration::from_secs(3);
const DAY: i64 = 24 * 3600 * 1000;
/// Folders that are made by programs, and made again by them.
const NOT_WORK: &[&str] = &["node_modules", "target", ".git", ".svn", ".hg", "$recycle.bin", "system volume information", "__pycache__", ".venv", ".cache"];

/// One state of a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    /// When the file was changed to it (ms since 1970).
    pub at: i64,
    /// When it was copied aside. (0 in what an earlier version kept.)
    #[serde(default)]
    pub kept: i64,
    pub size: u64,
    pub hash: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Index {
    path: PathBuf,
    list: Vec<Version>,
    /// Since when the file is gone, or in no kept folder any more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    gone: Option<i64>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// A drive, Windows' own folders, or one already inside a kept one.
    Place,
    /// Too many files, or more than a quarter of the room there is for all.
    Big,
    Failed(String),
}

/// The store in one folder.
#[derive(Clone, Debug)]
pub struct Store(PathBuf);

fn key(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

fn inside(p: &str, dir: &str) -> bool {
    p == dir || p.strip_prefix(dir).is_some_and(|r| r.starts_with('\\'))
}

fn ms(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// Whether a file is of the kind that is kept: not a program's scratch file, not in a folder that is made by a tool.
fn wanted(p: &Path) -> bool {
    let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let scratch = name.is_empty() || name.starts_with("~$") || name.starts_with('~') || name.starts_with(".~") || [".tmp", ".temp", ".swp", ".crdownload", ".part", ".hdpart", ".lock"].iter().any(|e| name.ends_with(e));
    !scratch && !p.components().any(|c| NOT_WORK.contains(&c.as_os_str().to_string_lossy().to_lowercase().as_str()))
}

/// The size and change time of an ordinary file on this disk; None for a folder, a link, or one that is only in the cloud (reading
/// it would fetch it).
fn plain(p: &Path) -> Option<(u64, i64)> {
    use std::os::windows::fs::MetadataExt;
    const REPARSE: u32 = 0x400;
    const OFFLINE: u32 = 0x1000 | 0x40000 | 0x400000;
    let m = std::fs::symlink_metadata(p).ok()?;
    let a = m.file_attributes();
    // (a file OneDrive has here is a reparse point too, but it is not a symlink and is not away)
    let away = a & OFFLINE != 0 || (a & REPARSE != 0 && m.file_type().is_symlink());
    (m.is_file() && !away).then(|| (m.len(), ms(m.modified().unwrap_or(UNIX_EPOCH))))
}

fn write_whole(to: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = to.with_extension(format!("{}.new", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, to).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// Reads a file to its end in small pieces, so that a large one needs no more memory than a small one, and writes it to `to` when that is
/// given. Its hash and its size.
fn pour(from: &Path, to: Option<&Path>) -> std::io::Result<(String, u64)> {
    let mut from = std::fs::File::open(from)?;
    let mut to = to.map(std::fs::File::create).transpose()?;
    let (mut hash, mut size, mut buf) = (blake3::Hasher::new(), 0, vec![0u8; 64 << 10]);
    loop {
        let n = match from.read(&mut buf) {
            Ok(0) => break,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            n => n?,
        };
        hash.update(&buf[..n]);
        size += n as u64;
        if let Some(t) = &mut to {
            t.write_all(&buf[..n])?;
        }
    }
    Ok((hash.finalize().to_hex().to_string(), size))
}

/// Until when the file was in state `i`: that is its age, not when the file was changed to it. A document of last year that is written over
/// today was as it was until today, and that state is the one somebody may want back tomorrow.
fn until(list: &[Version], i: usize) -> i64 {
    list.get(i + 1).map_or(i64::MAX, |v| if v.kept > 0 { v.kept } else { v.at })
}

/// What stays of a file's states (oldest first): thinner the older they are, the latest always.
pub fn thin(list: &[Version], now: i64) -> Vec<Version> {
    let mut seen = HashSet::new();
    let mut out: Vec<Version> = list
        .iter()
        .enumerate()
        .rev()
        .filter(|(i, _)| {
            if i + 1 == list.len() {
                return true;
            }
            let at = until(list, *i);
            let slot = match now - at {
                a if a <= DAY => return true,
                a if a <= 7 * DAY => (1, at / (3600 * 1000)),
                a if a <= 90 * DAY => (2, at / DAY),
                _ => return false,
            };
            seen.insert(slot)
        })
        .map(|(_, v)| v.clone())
        .collect();
    out.reverse();
    out
}

impl Store {
    pub fn at(dir: &Path) -> Store {
        Store(dir.join("versions"))
    }
    fn index_file(&self, p: &Path) -> PathBuf {
        self.0.join("index").join(format!("{}.json", &blake3::hash(key(p).as_bytes()).to_hex()[..32]))
    }
    fn object(&self, hash: &str) -> PathBuf {
        self.0.join("objects").join(hash.get(..2).unwrap_or("__")).join(hash)
    }
    fn index(&self, p: &Path) -> Index {
        self.index_there(p).unwrap_or_default()
    }
    /// An error: there is one, but it cannot be read now. It must not be taken for an empty one and written over.
    fn index_there(&self, p: &Path) -> std::io::Result<Index> {
        let f = self.index_file(p);
        let new = || Index { path: p.to_path_buf(), ..Index::default() };
        match std::fs::read(&f) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(new()),
            Err(e) => Err(e),
            Ok(b) => serde_json::from_slice(&b).or_else(|_| {
                // damaged: beside, where `sweep` sees it and lets the contents be
                std::fs::rename(&f, f.with_extension("broken"))?;
                Ok(new())
            }),
        }
    }
    fn keep_index(&self, i: &Index) -> std::io::Result<()> {
        write_whole(&self.index_file(&i.path), &serde_json::to_vec(i)?)
    }

    pub fn folders(&self) -> Vec<PathBuf> {
        std::fs::read(self.0.join("folders.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    /// The chosen folder this path is in (or is).
    pub fn covered(&self, p: &Path) -> Option<PathBuf> {
        let k = key(p);
        self.folders().into_iter().find(|f| inside(&k, &key(f)))
    }

    /// Starts keeping a folder; every file in it is copied aside once, as it is now.
    pub fn add(&self, dir: &Path) -> Result<(), Refused> {
        let k = key(dir);
        let own = |v: &str| std::env::var_os(v).is_some_and(|d| inside(&k, &key(Path::new(&d))));
        let home = std::env::var_os("USERPROFILE").is_some_and(|d| inside(&key(Path::new(&d)), &k));
        if dir.parent().is_none() || !dir.is_dir() || home || own("SystemRoot") || own("ProgramFiles") || own("ProgramFiles(x86)") || own("ProgramData") || inside(&key(&self.0), &k) || self.covered(dir).is_some() {
            return Err(Refused::Place);
        }
        let mut files = vec![];
        let mut bytes = 0;
        if !walk(dir, &mut |p, size| {
            bytes += size;
            files.push(p.to_path_buf());
            files.len() <= MOST_FILES && bytes <= MOST_BYTES / 4
        }) {
            return Err(Refused::Big);
        }
        for f in &files {
            // (one that is in use now is kept at its next change)
            let _ = self.note(f);
        }
        let mut l = self.folders();
        l.retain(|f| !inside(&key(f), &k));
        l.push(dir.to_path_buf());
        self.keep_folders(&l).map_err(|e| Refused::Failed(e.to_string()))
    }
    /// Stops keeping a folder. What was kept until now stays, and goes with its age.
    pub fn leave(&self, dir: &Path) -> std::io::Result<()> {
        let mut l = self.folders();
        l.retain(|f| key(f) != key(dir));
        self.keep_folders(&l)
    }
    fn keep_folders(&self, l: &[PathBuf]) -> std::io::Result<()> {
        write_whole(&self.0.join("folders.json"), &serde_json::to_vec_pretty(l)?)
    }

    /// Keeps a file's present state, when it is a new one. An error means: in use, look again.
    pub fn note(&self, p: &Path) -> std::io::Result<bool> {
        if !wanted(p) || inside(&key(p), &key(&self.0)) {
            return Ok(false);
        }
        let Some((size, at)) = plain(p).filter(|(s, _)| *s <= LARGEST) else { return Ok(false) };
        let mut i = self.index_there(p)?;
        if i.list.last().is_some_and(|v| v.size == size && v.at == at) {
            return Ok(false);
        }
        let (hash, read) = pour(p, None)?;
        // changed again while it was read: the next look has it whole
        if read != size || plain(p) != Some((size, at)) {
            return Err(std::io::ErrorKind::WouldBlock.into());
        }
        if let Some(v) = i.list.last_mut().filter(|v| v.hash == hash) {
            v.at = at;
            self.keep_index(&i)?;
            return Ok(false);
        }
        let o = self.object(&hash);
        if !o.is_file() {
            self.take_in(p, &o, &hash)?;
        }
        i.path = p.to_path_buf();
        let now = ms(SystemTime::now());
        i.gone = None;
        i.list.push(Version { at, kept: now, size, hash });
        i.list = thin(&i.list, now);
        self.keep_index(&i)?;
        Ok(true)
    }

    /// Copies a file's content to `o`, whole or not at all: what is there has the hash it is named after.
    fn take_in(&self, p: &Path, o: &Path, hash: &str) -> std::io::Result<()> {
        // (beside the others, where `sweep` finds what a crash leaves)
        let tmp = self.0.join("objects").join("__").join(format!("{hash}.{}.{:?}", std::process::id(), std::thread::current().id()));
        for d in [&tmp, o].iter().filter_map(|f| f.parent()) {
            std::fs::create_dir_all(d)?;
        }
        let r = pour(p, Some(&tmp)).and_then(|(h, _)| if h == hash { std::fs::rename(&tmp, o) } else { Err(std::io::ErrorKind::WouldBlock.into()) });
        r.inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
    }

    /// The files under `dir` that are gone, each with the last state it had, the latest first. One that only has another name or
    /// another place now is not gone.
    pub fn lost(&self, dir: &Path) -> Vec<(PathBuf, Version)> {
        let k = key(dir);
        let (mut gone, mut here) = (vec![], HashSet::new());
        for e in std::fs::read_dir(self.0.join("index")).into_iter().flatten().flatten() {
            let Some(mut i) = std::fs::read(e.path()).ok().and_then(|b| serde_json::from_slice::<Index>(&b).ok()) else { continue };
            let Some(last) = i.list.pop() else { continue };
            // (what cannot be asked, on a drive that is not plugged in, is not gone)
            match i.path.try_exists() {
                Ok(true) => drop(here.insert(last.hash)),
                Ok(false) if inside(&key(&i.path), &k) && i.path.ancestors().last().is_some_and(Path::exists) && self.object(&last.hash).is_file() => gone.push((i.path, last)),
                _ => {}
            }
        }
        gone.retain(|(_, v)| !here.contains(&v.hash));
        gone.sort_by(|a, b| b.1.at.cmp(&a.1.at).then_with(|| a.0.cmp(&b.0)));
        gone
    }

    /// Brings gone files back to where they were; how many came, and what went wrong with the first that did not.
    pub fn bring_back(&self, lost: &[(PathBuf, Version)]) -> (usize, Option<String>) {
        let mut wrong = None;
        let n = lost.iter().filter(|(p, v)| self.restore(p, v).map_err(|e| wrong.get_or_insert_with(|| format!("{}: {e}", p.display())).len()).is_ok()).count();
        (n, wrong)
    }

    /// A file's earlier states, the latest first, without the one it is in now.
    pub fn earlier(&self, p: &Path) -> Vec<Version> {
        let mut l = self.index(p).list;
        if let (Some(now), Some(v)) = (plain(p), l.last())
            && now == (v.size, v.at)
        {
            l.pop();
        }
        l.reverse();
        l
    }

    /// Where a state's content is, looked at from beginning to end: a damaged one is never put anywhere.
    fn sound(&self, v: &Version) -> std::io::Result<PathBuf> {
        let o = self.object(&v.hash);
        if pour(&o, None)?.0 == v.hash { Ok(o) } else { Err(std::io::ErrorKind::InvalidData.into()) }
    }
    #[cfg(test)]
    fn bytes(&self, v: &Version) -> std::io::Result<Vec<u8>> {
        std::fs::read(self.sound(v)?)
    }

    /// Brings a state back. What the file is now is kept first, so this can be taken back as well.
    pub fn restore(&self, p: &Path, v: &Version) -> std::io::Result<()> {
        let o = self.sound(v)?;
        match plain(p) {
            Some((s, _)) if s > LARGEST => return Err(std::io::ErrorKind::FileTooLarge.into()),
            Some(_) => drop(self.note(p)?),
            // something is there that cannot be kept first (only in the cloud, a link, a folder): it is not written over
            None if p.symlink_metadata().is_ok() => return Err(std::io::ErrorKind::AlreadyExists.into()),
            None => {
                if let Some(d) = p.parent() {
                    std::fs::create_dir_all(d)?;
                }
            }
        }
        // into the file that is there, so its rights and everything else about it stay
        pour(&o, Some(p))?;
        let _ = self.note(p);
        Ok(())
    }

    /// A copy of a state to look at, read-only so that nobody works on it by mistake.
    pub fn copy_out(&self, p: &Path, v: &Version, label: &str) -> std::io::Result<PathBuf> {
        let o = self.sound(v)?;
        let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
        let label: String = label.chars().map(|c| if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '.' } else { c }).collect();
        let to = std::env::temp_dir().join("MoonFiles").join(&v.hash[..12]).join(format!("{stem} ({label}){ext}"));
        if to.is_file() {
            return Ok(to);
        }
        let part = to.with_extension(format!("{}.new", std::process::id()));
        if let Some(d) = to.parent() {
            std::fs::create_dir_all(d)?;
        }
        pour(&o, Some(&part)).and_then(|_| std::fs::rename(&part, &to)).inspect_err(|_| {
            let _ = std::fs::remove_file(&part);
        })?;
        let mut a = std::fs::metadata(&to)?.permissions();
        a.set_readonly(true);
        std::fs::set_permissions(&to, a)?;
        Ok(to)
    }

    /// Thins every file's states, holds the whole to `most` bytes (the oldest states go first, a file's latest never) and takes
    /// away what no file has any more.
    pub fn sweep(&self, now: i64, most: u64) {
        let Ok(dir) = std::fs::read_dir(self.0.join("index")) else { return };
        let mut all: Vec<(Index, bool)> = vec![];
        let folders: Vec<String> = self.folders().iter().map(|f| key(f)).collect();
        // one that does not read may name any of the contents: none of them goes until it reads, or is a month old
        let mut unsure = false;
        for e in dir {
            let Ok(e) = e else {
                unsure = true;
                continue;
            };
            let Some(mut i) = std::fs::read(e.path()).ok().and_then(|b| serde_json::from_slice::<Index>(&b).ok()) else {
                let old = e.metadata().and_then(|m| m.modified()).is_ok_and(|t| now - ms(t) > 30 * DAY);
                if !old || e.path().extension().is_none_or(|x| x != "broken") || std::fs::remove_file(e.path()).is_err() {
                    unsure = true;
                }
                continue;
            };
            // a file gone for 90 days, or that long in no kept folder, is forgotten. (A drive that is not plugged in is not a file that is gone.)
            let root = i.path.ancestors().last().is_some_and(Path::exists);
            let away = !folders.iter().any(|f| inside(&key(&i.path), f)) || (root && !i.path.exists());
            let was = i.gone;
            i.gone = away.then(|| was.unwrap_or(now));
            if i.gone.is_some_and(|g| now - g > 90 * DAY) || i.list.is_empty() {
                let _ = std::fs::remove_file(e.path());
                continue;
            }
            let list = thin(&i.list, now);
            let changed = list.len() != i.list.len() || i.gone != was;
            all.push((Index { list, ..i }, changed));
        }
        let mut uses: HashMap<String, (u64, u32)> = HashMap::new();
        for v in all.iter().flat_map(|(i, _)| &i.list) {
            uses.entry(v.hash.clone()).or_insert((v.size, 0)).1 += 1;
        }
        let mut total: u64 = uses.values().map(|u| u.0).sum();
        if total > most {
            let mut old: Vec<(i64, usize, i64, String)> =
                all.iter().enumerate().flat_map(|(n, (i, _))| i.list[..i.list.len().saturating_sub(1)].iter().enumerate().map(move |(k, v)| (until(&i.list, k), n, v.at, v.hash.clone()))).collect();
            old.sort();
            for (_, n, at, hash) in old {
                if total <= most {
                    break;
                }
                let (i, changed) = &mut all[n];
                i.list.retain(|v| !(v.at == at && v.hash == hash));
                *changed = true;
                if let Some(u) = uses.get_mut(&hash) {
                    u.1 -= 1;
                    if u.1 == 0 {
                        total -= u.0;
                    }
                }
            }
        }
        for (i, _) in all.iter().filter(|(_, c)| *c) {
            unsure |= self.keep_index(i).is_err();
        }
        if unsure {
            return;
        }
        for d in std::fs::read_dir(self.0.join("objects")).into_iter().flatten().flatten() {
            for o in std::fs::read_dir(d.path()).into_iter().flatten().flatten() {
                let name = o.file_name().to_string_lossy().into_owned();
                // (one written a moment ago may belong to an index that is not written yet)
                let fresh = o.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e < Duration::from_secs(60)));
                if uses.get(&name).is_none_or(|u| u.1 == 0) && !fresh {
                    let _ = std::fs::remove_file(o.path());
                }
            }
        }
    }
}

/// Every file to keep under `dir`, until `f` says stop; false when it did.
fn walk(dir: &Path, f: &mut dyn FnMut(&Path, u64) -> bool) -> bool {
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            let Ok(t) = e.file_type() else { continue };
            if !wanted(&p) || t.is_symlink() {
                continue;
            }
            if t.is_dir() {
                todo.push(p);
            } else if let Some((size, _)) = plain(&p).filter(|(s, _)| *s <= LARGEST)
                && !f(&p, size)
            {
                return false;
            }
        }
    }
    true
}

/* ---------- the watch ---------- */

enum Job {
    Look(Vec<PathBuf>),
    All(PathBuf),
    End,
}

struct Running {
    folders: Vec<PathBuf>,
    _watches: Vec<TreeWatch>,
    tx: Sender<Job>,
}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

/// Follows the folders chosen now: called at the start and whenever they changed.
pub fn follow(store: &Store) {
    let want: Vec<PathBuf> = store.folders().into_iter().filter(|f| f.is_dir()).collect();
    let mut r = RUNNING.lock();
    if r.as_ref().map(|r| &r.folders).is_some_and(|f| *f == want) || (r.is_none() && want.is_empty()) {
        return;
    }
    if let Some(old) = r.take() {
        let _ = old.tx.send(Job::End);
    }
    if want.is_empty() {
        return;
    }
    let (tx, rx) = channel();
    let mut watches = vec![];
    for f in &want {
        let (t, dir) = (Mutex::new(tx.clone()), f.clone());
        match watch_tree(f, SETTLE, move |c| {
            let _ = t.lock().send(if c.rescan { Job::All(dir.clone()) } else { Job::Look(c.paths) });
        }) {
            Ok(w) => watches.push(w),
            Err(e) => log::warn!("versions: cannot watch {}: {e:#}", f.display()),
        }
        // what changed while nobody looked
        let _ = tx.send(Job::All(f.clone()));
    }
    let s = store.clone();
    let _ = std::thread::Builder::new().name("rf-versions".into()).spawn(move || work(&s, &rx));
    *r = Some(Running { folders: want, _watches: watches, tx });
}

fn work(s: &Store, rx: &Receiver<Job>) {
    const AGAIN: Duration = Duration::from_secs(5);
    const TRIES: u8 = 24;
    s.sweep(ms(SystemTime::now()), MOST_BYTES);
    let mut swept = Instant::now();
    // files that were in use
    let mut later: HashMap<PathBuf, u8> = HashMap::new();
    loop {
        let job = if later.is_empty() { rx.recv().map_err(|_| RecvTimeoutError::Disconnected) } else { rx.recv_timeout(AGAIN) };
        let mut look = |p: &Path, tries: u8, later: &mut HashMap<PathBuf, u8>| {
            if s.note(p).is_err() && tries < TRIES && p.is_file() {
                later.insert(p.to_path_buf(), tries + 1);
            }
        };
        match job {
            Ok(Job::Look(l)) => l.iter().for_each(|p| look(p, 0, &mut later)),
            Ok(Job::All(d)) => {
                walk(&d, &mut |p, _| {
                    look(p, 0, &mut later);
                    true
                });
            }
            Err(RecvTimeoutError::Timeout) => std::mem::take(&mut later).into_iter().for_each(|(p, n)| look(&p, n, &mut later)),
            Ok(Job::End) | Err(RecvTimeoutError::Disconnected) => return,
        }
        if swept.elapsed() > Duration::from_secs(6 * 3600) {
            swept = Instant::now();
            s.sweep(ms(SystemTime::now()), MOST_BYTES);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(name: &str) -> (PathBuf, Store) {
        let d = std::env::temp_dir().join(format!("mf-versions-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("work")).unwrap();
        (d.join("work"), Store::at(&d.join("data")))
    }
    fn put(p: &Path, text: &str, at: i64) {
        std::fs::write(p, text).unwrap();
        std::fs::File::options().write(true).open(p).unwrap().set_modified(UNIX_EPOCH + Duration::from_millis(at as u64)).unwrap();
    }

    #[test]
    fn an_earlier_state_comes_back_and_that_can_be_taken_back_too() {
        let (w, s) = place("back");
        let f = w.join("Rapor.txt");
        let now = ms(SystemTime::now());
        put(&f, "bir", now - 9000);
        s.add(&w).unwrap();
        assert!(s.earlier(&f).is_empty(), "as it is now is no earlier state");
        put(&f, "iki", now - 6000);
        assert!(s.note(&f).unwrap());
        put(&f, "üç", now - 3000);
        s.note(&f).unwrap();
        assert!(!s.note(&f).unwrap(), "nothing new");
        let l = s.earlier(&f);
        assert_eq!(l.iter().map(|v| s.bytes(v).unwrap()).collect::<Vec<_>>(), [b"iki".to_vec(), b"bir".to_vec()]);
        // changed since the last look, and brought back all the same: that state is not lost
        put(&f, "dört", now - 1000);
        s.restore(&f, &l[1]).unwrap();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "bir");
        assert_eq!(s.bytes(&s.earlier(&f)[0]).unwrap(), "dört".as_bytes());
        // the same whatever its case
        assert_eq!(s.earlier(&w.join("RAPOR.TXT")).len(), s.earlier(&f).len());
        // a deleted file comes back as well
        std::fs::remove_file(&f).unwrap();
        s.restore(&f, &s.earlier(&f)[0].clone()).unwrap();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "bir");
        let c = s.copy_out(&f, &l[0], "24.12.2026 11:20").unwrap();
        assert!(c.ends_with("Rapor (24.12.2026 11.20).txt") && c.metadata().unwrap().permissions().readonly());
        let _ = std::fs::remove_dir_all(w.parent().unwrap());
    }

    #[test]
    fn deleted_files_come_back_with_their_folder_and_moved_ones_are_not_called_lost() {
        let (w, s) = place("lost");
        let sub = w.join("2026").join("Mart");
        std::fs::create_dir_all(&sub).unwrap();
        let now = ms(SystemTime::now());
        put(&sub.join("fatura.txt"), "100 TL", now - 9000);
        put(&w.join("taslak.txt"), "yarım", now - 8000);
        put(&w.join("kalan.txt"), "burada", now - 7000);
        s.add(&w).unwrap();
        assert!(s.lost(&w).is_empty());
        std::fs::remove_dir_all(w.join("2026")).unwrap();
        std::fs::rename(w.join("taslak.txt"), w.join("son.txt")).unwrap();
        s.note(&w.join("son.txt")).unwrap();
        let l = s.lost(&w);
        assert_eq!(l.iter().map(|x| x.0.clone()).collect::<Vec<_>>(), [sub.join("fatura.txt")]);
        assert_eq!(s.lost(&w.join("2026")).len(), 1, "a folder in it that is gone as well");
        assert!(s.lost(&w.join("baska")).is_empty());
        // one of them cannot come: the other does all the same
        let bad = (w.join("x.txt"), Version { hash: "00".repeat(32), ..l[0].1.clone() });
        let (n, wrong) = s.bring_back(&[bad, l[0].clone()]);
        assert!(n == 1 && wrong.unwrap().contains("x.txt") && !w.join("x.txt").exists());
        assert_eq!(std::fs::read_to_string(sub.join("fatura.txt")).unwrap(), "100 TL");
        assert!(s.lost(&w).is_empty());
        // a folder where the file was is not written over
        std::fs::remove_file(sub.join("fatura.txt")).unwrap();
        std::fs::create_dir(sub.join("fatura.txt")).unwrap();
        assert!(s.restore(&l[0].0, &l[0].1).is_err());
        let _ = std::fs::remove_dir_all(w.parent().unwrap());
    }

    /// How long the look for deleted files takes with a full folder: cargo test --release … how_long -- --ignored --nocapture
    #[test]
    #[ignore = "a measure"]
    fn how_long_the_look_takes_with_many_files() {
        let (w, s) = place("many");
        for i in 0..5000 {
            std::fs::write(w.join(format!("{i}.txt")), i.to_string()).unwrap();
        }
        let t = Instant::now();
        s.add(&w).unwrap();
        let taken = t.elapsed();
        (0..50).for_each(|i| std::fs::remove_file(w.join(format!("{i}.txt"))).unwrap());
        let t = Instant::now();
        assert_eq!(s.lost(&w).len(), 50);
        println!("5000 files: taken in {taken:?}, looked through in {:?}", t.elapsed());
        let _ = std::fs::remove_dir_all(w.parent().unwrap());
    }

    #[test]
    fn a_damaged_copy_is_never_put_back() {
        let (w, s) = place("bad");
        let f = w.join("a.txt");
        put(&f, "one", 1_000_000);
        s.note(&f).unwrap();
        put(&f, "two", 2_000_000);
        s.note(&f).unwrap();
        let v = s.index(&f).list[0].clone();
        std::fs::write(s.object(&v.hash), "zzz").unwrap();
        assert!(s.restore(&f, &v).is_err());
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "two");
        let _ = std::fs::remove_dir_all(w.parent().unwrap());
    }

    #[test]
    fn scratch_files_tools_folders_and_places_are_left_out() {
        let (w, s) = place("out");
        for n in ["~$Rapor.docx", "x.tmp", "film.part"] {
            assert!(!wanted(&w.join(n)), "{n}");
        }
        assert!(!wanted(&w.join("node_modules").join("a.js")) && wanted(&w.join("a.js")));
        for p in ["C:\\", &std::env::var("USERPROFILE").unwrap(), &std::env::var("SystemRoot").unwrap()] {
            assert_eq!(s.add(Path::new(p)), Err(Refused::Place), "{p}");
        }
        s.add(&w).unwrap();
        let sub = w.join("alt");
        std::fs::create_dir_all(&sub).unwrap();
        assert_eq!(s.add(&sub), Err(Refused::Place), "it is kept already");
        assert_eq!(s.covered(&sub.join("x.txt")), Some(w.clone()));
        assert_eq!(s.covered(&w.with_file_name("work2")), None);
        s.leave(&w).unwrap();
        assert_eq!(s.covered(&w), None);
        let _ = std::fs::remove_dir_all(w.parent().unwrap());
    }

    #[test]
    fn states_get_thinner_with_age_and_the_latest_stays() {
        let now = 1_000 * DAY + 5 * 3600 * 1000;
        let v = |at| Version { at, kept: at, size: 1, hash: at.to_string() };
        let hour = 3600 * 1000;
        let mut l = vec![v(now - 200 * DAY)];
        l.extend((0..4).map(|i| v(now - 30 * DAY + i * 60_000)));
        l.extend((0..4).map(|i| v(now - 3 * DAY + i * 60_000)));
        l.push(v(now - 3 * DAY + 2 * hour));
        l.extend((0..5).map(|i| v(now - hour + i)));
        // (a state's day is the day it was written over)
        let t = thin(&l, now);
        assert_eq!(t.len(), 1 + 1 + 1 + 1 + 5);
        assert_eq!(t[0].at, now - 30 * DAY + 2 * 60_000, "the last of that day");
        assert_eq!(thin(&[v(now - 500 * DAY)], now).len(), 1);
        // a document of long ago, written over now: as it was until now is there
        let l = [v(now - 100 * DAY), v(now)];
        assert_eq!(thin(&l, now), l);
        assert_eq!(thin(&l, now + 91 * DAY).len(), 1);
    }

    #[test]
    fn what_an_unreadable_index_names_stays_and_what_nobody_keeps_goes_in_time() {
        let (w, s) = place("index");
        let now = ms(SystemTime::now());
        let (a, b) = (w.join("a.txt"), w.join("b.txt"));
        put(&a, "a", now - 200 * DAY);
        put(&b, "b", now - 200 * DAY);
        s.add(&w).unwrap();
        put(&a, "a2", now);
        s.note(&a).unwrap();
        assert_eq!(s.earlier(&a).len(), 1);
        let count = || std::fs::read_dir(s.0.join("objects")).unwrap().flatten().flat_map(|d| std::fs::read_dir(d.path()).unwrap().flatten()).count();
        for d in std::fs::read_dir(s.0.join("objects")).unwrap().flatten() {
            for o in std::fs::read_dir(d.path()).unwrap().flatten() {
                std::fs::File::options().write(true).open(o.path()).unwrap().set_modified(SystemTime::now() - Duration::from_secs(300)).unwrap();
            }
        }
        std::fs::write(s.index_file(&a), "{ half").unwrap();
        s.sweep(now, MOST_BYTES);
        assert_eq!(count(), 3);
        // the next change makes a new index, and the damaged one still guards what it named
        put(&a, "a3", now + 5);
        s.note(&a).unwrap();
        s.sweep(now, MOST_BYTES);
        assert_eq!(count(), 4);
        // left: it goes, though not at once
        s.leave(&w).unwrap();
        s.sweep(now, MOST_BYTES);
        assert_eq!(s.index(&b).list.len(), 1);
        s.sweep(now + 91 * DAY, MOST_BYTES);
        assert!(!s.index_file(&b).exists());
        let _ = std::fs::remove_dir_all(w.parent().unwrap());
    }

    #[test]
    fn the_whole_stays_within_its_room() {
        let (w, s) = place("room");
        let now = ms(SystemTime::now());
        for i in 0..6 {
            put(&w.join("a.bin"), &i.to_string().repeat(1000), now - 60_000 + i * 1000);
            s.note(&w.join("a.bin")).unwrap();
        }
        s.sweep(now, 3500);
        let l = s.index(&w.join("a.bin")).list;
        assert_eq!(l.len(), 3);
        assert_eq!(s.bytes(&l[2]).unwrap()[0], b'5');
        let _ = std::fs::remove_dir_all(w.parent().unwrap());
    }

    #[test]
    fn a_change_is_kept_by_itself_also_when_a_program_saves_by_renaming() {
        let (w, s) = place("watch");
        let f = w.join("not.txt");
        std::fs::write(&f, "ilk").unwrap();
        s.add(&w).unwrap();
        follow(&s);
        std::thread::sleep(Duration::from_millis(400));
        std::fs::write(w.join("not.new"), "ikinci").unwrap();
        std::fs::rename(w.join("not.new"), &f).unwrap();
        let t = Instant::now();
        while s.earlier(&f).is_empty() && t.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(200));
        }
        let l = s.earlier(&f);
        assert_eq!(l.len(), 1);
        assert_eq!(s.bytes(&l[0]).unwrap(), b"ilk");
        s.leave(&w).unwrap();
        follow(&s);
        assert!(RUNNING.lock().is_none());
        let _ = std::fs::remove_dir_all(w.parent().unwrap());
    }
}
