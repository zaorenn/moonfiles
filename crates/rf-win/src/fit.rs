//! Files made to fit a size (the numbers are `rf_convert::fit`): decoded, encoded and measured here until the promise is kept. Also the
//! two conversions that need Windows' eyes: a picture into a drawing, and a PDF into Word with its pictures cut out of the drawn page.
//! Runs in the converter's helper process (rf-app `convert_helper`): a decoder that crashes ends that process only.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use rf_convert::fit::{self, Kind};
use rf_convert::{AudioFormat, AudioOptions, Picture, PictureFormat, PictureOptions, VideoJob, VideoOptions, VideoTarget};

use crate::convert_video::{Reporter, Stopped};

/// Said in place of an error in words, so that the window can say it in its own language.
pub const TOO_SMALL: &str = "!small";
pub const MOVING: &str = "!moving";
/// The same for what a conversion could not keep.
pub const PHOTO: &str = "!photo";
pub const PLAIN: &str = "!plain";

/// What the helper process hears while the work goes on.
pub trait Teller: Reporter {
    /// The new file, as soon as it exists: it is removed when the work does not end well.
    fn file(&mut self, path: &Path);
}

fn dir_of(source: &Path) -> Result<&Path> {
    source.parent().with_context(|| format!("{} has no folder", source.display()))
}

/// `clip.mkv` for 16 MB is `clip-16MB.mp4`.
fn name(source: &Path, max: u64, ext: &str) -> String {
    let stem = source.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
    format!("{stem}-{}.{ext}", fit::size_name(max).replace(' ', ""))
}

/// `source` in a new file beside it of at most `max` bytes; `None` when it is not larger than that as it is.
pub fn file(source: &Path, max: u64, tell: &mut dyn Teller) -> Result<Option<PathBuf>> {
    let ext = rf_convert::ext_of(source);
    let kind = fit::kind_of(&ext).context("this kind of file cannot be made smaller")?;
    let size = std::fs::metadata(source).with_context(|| source.display().to_string())?.len();
    // (a video no phone plays is made one that it does, though it is small enough)
    if size <= max && (kind != Kind::Video || matches!(ext.as_str(), "mp4" | "m4v" | "mov" | "3gp")) {
        return Ok(None);
    }
    match kind {
        Kind::Video => video(source, max, tell),
        Kind::Audio => audio(source, max, tell),
        Kind::Picture => picture(source, max, tell),
        Kind::Pdf => pdf(source, max, tell),
    }
    .map(Some)
}

/// The share of the bar a try gets: the first nearly all of it, the ones after it what is left.
struct Part<'a> {
    tell: &'a mut dyn Teller,
    from: f64,
    to: f64,
}

impl Reporter for Part<'_> {
    fn progress(&mut self, done: f64) -> bool {
        self.tell.progress(self.from + (self.to - self.from) * done)
    }

    fn note(&mut self, what: &str) {
        if self.from == 0.0 {
            self.tell.note(what);
        }
    }
}

fn video(source: &Path, max: u64, tell: &mut dyn Teller) -> Result<PathBuf> {
    let p = crate::convert_video::probe(source)?;
    ensure!(p.width > 0, "this file has no picture");
    ensure!(p.secs > 0.0, "the length of this video is not known");
    let mut tight = 1.0;
    ensure!(fit::plan(max, p.secs, p.width, p.height, p.fps, p.sound, tight).is_some(), TOO_SMALL);
    let dest = rf_convert::video::reserve_new(dir_of(source)?, &name(source, max, "mp4"))?;
    tell.file(&dest);
    for turn in 0..5 {
        let plan = fit::plan(max, p.secs, p.width, p.height, p.fps, p.sound, tight).context(TOO_SMALL)?;
        let job = VideoJob { source: source.into(), dest: dest.clone(), target: VideoTarget::Mp4H264, options: VideoOptions { plan: Some(plan), ..VideoOptions::default() } };
        let from = [0.0, 0.8, 0.9, 0.95, 0.98][turn];
        let to = [0.8, 0.9, 0.95, 0.98, 1.0][turn];
        crate::convert_video::run(&job, &mut Part { tell, from, to })?;
        let size = std::fs::metadata(&dest)?.len();
        if size <= max {
            return Ok(dest);
        }
        log::info!("fit: {size} bytes of {max} at {plan:?}");
        tight *= (max as f64 / size as f64).min(0.95) * 0.97;
    }
    anyhow::bail!(TOO_SMALL)
}

/// The channels and sample rate a sound of so few kilobits is written with; `None`: as the source has them.
pub(crate) fn sound_shape(kbps: u32) -> (Option<u16>, Option<u32>) {
    ((kbps < 96).then_some(1), (kbps < 48).then_some(24_000))
}

fn audio(source: &Path, max: u64, tell: &mut dyn Teller) -> Result<PathBuf> {
    let secs = crate::convert_video::probe(source).map(|p| p.secs).unwrap_or(0.0);
    let first = if secs > 0.0 { fit::sound_kbps(max, secs).context(TOO_SMALL)? } else { 192 };
    // (MP3 where Windows can write it: everything plays it; and 320 is a step only it has)
    let format = if crate::convert_video::encoders().mp3 { AudioFormat::Mp3 } else { AudioFormat::M4a };
    for kbps in fit::SOUND_STEPS.into_iter().filter(|k| *k <= first) {
        let (channels, sample_rate) = sound_shape(kbps);
        let told = RefCell::new(&mut *tell);
        let stop = std::cell::Cell::new(false);
        let options = AudioOptions { bitrate_kbps: kbps, channels, sample_rate, ..AudioOptions::default() };
        let made = crate::convert_audio::convert_file(source, format, &options, &|p| told.borrow_mut().file(p), &mut |p| if !told.borrow_mut().progress(p as f64) { stop.set(true) }, &|| stop.get())?;
        let made = made.ok_or(Stopped)?;
        if std::fs::metadata(&made)?.len() <= max {
            let dest = rf_convert::video::reserve_new(dir_of(source)?, &name(source, max, format.ext()))?;
            std::fs::rename(&made, &dest)?;
            return Ok(dest);
        }
        std::fs::remove_file(&made)?;
    }
    anyhow::bail!(TOO_SMALL)
}

fn pixels(source: &Path, still: bool) -> Result<(u32, u32, Vec<u8>)> {
    crate::shell::ensure_com();
    let raw = rf_convert::is_camera_raw(&rf_convert::ext_of(source));
    let decoded = if raw { crate::look::decode::decode_raw_whole(source)? } else { crate::look::decode::decode_whole(source)? };
    ensure!(!still || decoded.frames.len() < 2, MOVING);
    let (frame, _) = decoded.frames.into_iter().next().context("the picture has no frame")?;
    Ok((frame.width, frame.height, turned(frame.data)))
}

/// BGRA, as the decoders give it, as RGBA.
fn turned(mut data: Vec<u8>) -> Vec<u8> {
    for px in data.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    data
}

fn picture(source: &Path, max: u64, tell: &mut dyn Teller) -> Result<PathBuf> {
    let (width, height, rgba) = pixels(source, true)?;
    let (bytes, format) = fit::picture(Picture { width, height, rgba: &rgba }, max, None).context(TOO_SMALL)?;
    let dest = rf_convert::write_new(dir_of(source)?, &name(source, max, format.ext()), &bytes)?;
    tell.file(&dest);
    Ok(dest)
}

fn pdf(source: &Path, max: u64, tell: &mut dyn Teller) -> Result<PathBuf> {
    let bytes = std::fs::read(source)?;
    let told = RefCell::new(&mut *tell);
    let made = fit::pdf(&bytes, max, &|p| told.borrow_mut().progress(p as f64))?.ok_or(Stopped)?;
    drop(told);
    let dest = rf_convert::write_new(dir_of(source)?, &name(source, max, "pdf"), &made)?;
    tell.file(&dest);
    Ok(dest)
}

/// The picture `source` as a drawing beside it.
pub fn picture_to_svg(source: &Path, tell: &mut dyn Teller) -> Result<PathBuf> {
    let (width, height, rgba) = pixels(source, false)?;
    let made = rf_convert::trace::trace(Picture { width, height, rgba: &rgba })?;
    if made.photo {
        tell.note(PHOTO);
    }
    Ok(rf_convert::write_new(dir_of(source)?, &rf_convert::target_name(source, "svg"), made.svg.as_bytes())?)
}

/// The PDF `source` as a Word document beside it.
pub fn pdf_to_docx(source: &Path, tell: &mut dyn Teller) -> Result<PathBuf> {
    let bytes = std::fs::read(source).with_context(|| source.display().to_string())?;
    let title = source.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    // the pages as Windows draws them, for what is no text; the last one is kept, a page is asked for part by part
    let pages = crate::look::pdf::Pdf::open(source, None).ok();
    let last: RefCell<Option<(u32, u32, crate::thumbs::Bgra)>> = RefCell::new(None);
    let draw = |page: u32, [l, t, r, b]: [f32; 4], wide: u32| -> Option<Vec<u8>> {
        let pages = pages.as_ref()?;
        let (w, h) = pages.page_size(page).ok()?;
        // (points; the page's size is told in 96ths of an inch)
        let (w, h) = (w * 0.75, h * 0.75);
        if r - l < 1.0 || b - t < 1.0 {
            return None;
        }
        let want = ((wide as f32 * w / (r - l)).round() as u32).clamp(400, 4000);
        let mut last = last.borrow_mut();
        if !last.as_ref().is_some_and(|(p, had, _)| *p == page && *had >= want) {
            *last = Some((page, want, pages.render(page, want).ok()?));
        }
        let img = &last.as_ref()?.2;
        let (kx, ky) = (img.width as f32 / w, img.height as f32 / h);
        let at = |v: f32, k: f32, most: u32| ((v * k).round().max(0.0) as u32).min(most);
        let (x0, x1, y0, y1) = (at(l, kx, img.width), at(r, kx, img.width), at(t, ky, img.height), at(b, ky, img.height));
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let mut rgba = Vec::with_capacity(((x1 - x0) * (y1 - y0) * 4) as usize);
        for y in y0..y1 {
            let row = y as usize * img.width as usize * 4;
            rgba.extend_from_slice(img.data.get(row + x0 as usize * 4..row + x1 as usize * 4)?);
        }
        let rgba = turned(rgba);
        rf_convert::encode_picture(Picture { width: x1 - x0, height: y1 - y0, rgba: &rgba }, PictureFormat::Png, &PictureOptions::default()).ok()
    };
    let told = RefCell::new(&mut *tell);
    let made = rf_convert::pdf_docx::pdf_to_docx(&bytes, &title, Some(&draw), &|done, all| told.borrow_mut().progress(done as f64 / all.max(1) as f64))?;
    drop(told);
    let (docx, notes) = made.ok_or(Stopped)?;
    notes.iter().for_each(|n| tell.note(n));
    Ok(rf_convert::write_new(dir_of(source)?, &rf_convert::target_name(source, "docx"), &docx)?)
}

/// The word-processor document `source` as a PDF beside it: by the word processor on this PC, else by our own plain writer.
pub fn document_to_pdf(source: &Path, tell: &mut dyn Teller) -> Result<PathBuf> {
    if let Some(bytes) = crate::office::to_pdf(source) {
        return Ok(rf_convert::write_new(dir_of(source)?, &rf_convert::target_name(source, "pdf"), &bytes)?);
    }
    let made = rf_convert::convert_document_file(source, rf_convert::DocFormat::Pdf)?;
    tell.note(PLAIN);
    made.notes.iter().for_each(|n| tell.note(n));
    made.files.into_iter().next().context("no file was made")
}
