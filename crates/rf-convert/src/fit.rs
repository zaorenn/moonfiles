//! Files made small enough for somewhere: "16 MB, for WhatsApp". The size is a promise, the rest is as good as fits: a photograph loses
//! what the eye misses least, a video gets the bits its length allows and the size those bits can fill, a PDF gets lighter pictures.

use anyhow::Context as _;
use lopdf::{Document as Pdf, Object};

use crate::{Picture, PictureFormat, PictureOptions};

pub const MB: u64 = 1024 * 1024;

/// "16 MB", "2.5 MB", "300 KB".
pub fn size_name(bytes: u64) -> String {
    let mb = bytes as f64 / MB as f64;
    if mb < 0.995 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else if (mb - mb.round()).abs() < 0.05 {
        format!("{mb:.0} MB")
    } else {
        format!("{mb:.1} MB")
    }
}

/// Said, with the size after it, for a PDF that cannot be made that small (the window says it in its own language).
pub const LEAST: &str = "!least ";

/// What can be made to fit a size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Picture,
    Video,
    Audio,
    Pdf,
}

pub fn kind_of(ext: &str) -> Option<Kind> {
    if ext == "pdf" {
        Some(Kind::Pdf)
    } else if crate::is_video(ext) {
        Some(Kind::Video)
    } else if crate::is_audio(ext) {
        Some(Kind::Audio)
    } else if crate::is_picture(ext) && !matches!(ext, "svg" | "svgz") {
        Some(Kind::Picture)
    } else {
        None
    }
}

/// How a video is made so that it fits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    pub video_bps: u32,
    pub short_side: Option<u32>,
    /// The pictures a second, when they are halved.
    pub fps: Option<f64>,
    /// Windows' own encoder in place of the graphics card's, which does not always keep to the bits it was given.
    pub software: bool,
}

/// AAC as Windows writes it takes 96 kbit/s at the least.
pub const SOUND_BPS: f64 = 96_000.0;
/// Bits for each picture point below which H.264 falls apart into blocks.
const ENOUGH: f64 = 0.042;
/// The least that still shows something.
const LEAST_BPS: f64 = 70_000.0;

/// The plan for a video of `secs` seconds and `w` x `h` points in `max` bytes; `None` when it is too long for that.
/// `tight` is 1 at first and smaller when an encoder took more than it was given.
pub fn plan(max: u64, secs: f64, w: u32, h: u32, fps: f64, sound: bool, tight: f64) -> Option<Plan> {
    if secs <= 0.0 || max == 0 {
        return None;
    }
    // (the container and its index take a little)
    let all = (max as f64 * 0.975 - 20_000.0) * 8.0 / secs * tight;
    let room = all - if sound { SOUND_BPS + 2_000.0 } else { 0.0 };
    if room < LEAST_BPS {
        return None;
    }
    let short = w.min(h);
    let sizes = std::iter::once(None).chain([1440, 1080, 720, 540, 480, 360, 240].into_iter().filter(|s| *s < short).map(Some));
    let slow = if fps > 31.0 { (fps / 2.0).max(24.0) } else { fps };
    let mut best = None;
    for side in sizes {
        let (a, b) = crate::video::fit_short_side(w, h, side);
        for f in [fps, slow] {
            best = Some(Plan { video_bps: room.min(crate::video::video_bitrate(a, b, f, crate::VideoQuality::High, false) as f64 * 1.3) as u32, short_side: side, fps: (f != fps).then_some(f), software: tight < 0.9 });
            if room / (a as f64 * b as f64 * f) >= ENOUGH {
                return best;
            }
        }
    }
    best
}

/// The kilobits a second a sound may be brought to, the best first. Under 96 it is one channel, enough for speech and long recordings.
pub const SOUND_STEPS: [u32; 10] = [320, 256, 192, 160, 128, 96, 64, 48, 32, 24];

/// The kilobits a second a sound of `secs` seconds may have in `max` bytes, out of the usual steps; `None` when even the lowest is too much.
pub fn sound_kbps(max: u64, secs: f64) -> Option<u32> {
    let room = (max as f64 * 0.97 - 8_000.0) * 8.0 / secs.max(0.1) / 1000.0;
    SOUND_STEPS.into_iter().find(|k| *k as f64 <= room)
}

/// A picture as a JPEG (WebP when it is see-through) of no more than `max` bytes: at its own size while that looks well, then smaller.
pub fn picture(p: Picture<'_>, max: u64, exif: Option<&[u8]>) -> anyhow::Result<(Vec<u8>, PictureFormat)> {
    let clear = p.rgba.chunks_exact(4).any(|c| c[3] < 250);
    let format = if clear { PictureFormat::Webp } else { PictureFormat::Jpeg };
    let long = p.width.max(p.height);
    let mut side = long;
    loop {
        let at = |q: u8| crate::encode_picture_with(p, format, &PictureOptions { quality: q, max_side: Some(side), ..PictureOptions::default() }, exif);
        let low = at(60)?;
        if low.len() as u64 <= max {
            // the best that fits, between what is enough and what is as good as the original
            let (mut good, mut lo, mut hi) = (low, 60u8, 96u8);
            while hi - lo > 2 {
                let q = (lo + hi) / 2;
                let made = at(q)?;
                if made.len() as u64 <= max {
                    (good, lo) = (made, q);
                } else {
                    hi = q;
                }
            }
            return Ok((good, format));
        }
        anyhow::ensure!(side > 64, "the picture does not fit into {} bytes", max);
        let by = (max as f64 / low.len() as f64).sqrt() * 0.97;
        side = ((side as f64 * by.clamp(0.3, 0.92)) as u32).max(64);
    }
}

/// The steps a PDF's pictures go down, as the longest side and the quality.
const STEPS: [(u32, u8); 7] = [(3000, 85), (2200, 80), (1700, 72), (1300, 65), (1000, 58), (750, 50), (500, 42)];

/// A PDF whose pictures are lighter until the whole is no more than `max` bytes. The text and the drawings are not touched.
/// `go_on` is asked between the steps; `None` when it said no.
pub fn pdf(bytes: &[u8], max: u64, go_on: &dyn Fn(f32) -> bool) -> anyhow::Result<Option<Vec<u8>>> {
    let mut doc = Pdf::load_mem(bytes).context("the PDF could not be read")?;
    anyhow::ensure!(!doc.is_encrypted() && !doc.was_encrypted(), "the PDF is locked with a password");
    doc.prune_objects();
    let save = |d: &mut Pdf| -> anyhow::Result<Vec<u8>> {
        let mut out = Vec::new();
        d.compress();
        d.save_to(&mut out)?;
        Ok(out)
    };
    let first = save(&mut doc.clone())?;
    let mut smallest = first.len() as u64;
    if smallest <= max {
        return Ok(Some(first));
    }
    for (n, (side, quality)) in STEPS.into_iter().enumerate() {
        if !go_on(n as f32 / STEPS.len() as f32) {
            return Ok(None);
        }
        // (always from the original: a picture made light twice is worse than one made light once)
        let mut d = doc.clone();
        for o in d.objects.values_mut() {
            if let Object::Stream(s) = o {
                lighter(&doc, s, side, quality);
            }
        }
        let out = save(&mut d)?;
        smallest = smallest.min(out.len() as u64);
        if out.len() as u64 <= max {
            return Ok(Some(out));
        }
    }
    anyhow::bail!("{LEAST}{}", size_name(smallest))
}

/// Makes the picture `s` lighter when it is one of a plain kind; anything odd stays as it is.
fn lighter(doc: &Pdf, s: &mut lopdf::Stream, side: u32, quality: u8) {
    let get = |k: &[u8]| s.dict.get(k).ok().and_then(|o| doc.dereference(o).ok()).map(|(_, o)| o);
    let name = |o: Option<&Object>| o.and_then(|o| o.as_name().ok()).map(<[u8]>::to_vec);
    if name(get(b"Subtype")).as_deref() != Some(b"Image") || s.dict.has(b"Decode") || s.dict.has(b"Mask") || s.content.len() < 12_000 {
        return;
    }
    let filter = match get(b"Filter") {
        Some(Object::Array(a)) if a.len() == 1 => name(a.first()),
        Some(Object::Array(_)) => return,
        o => name(o),
    };
    let num = |k: &[u8]| get(k).and_then(|o| o.as_i64().ok()).unwrap_or(0) as u32;
    let (w, h) = (num(b"Width"), num(b"Height"));
    if w == 0 || h == 0 || w as u64 * h as u64 > 120_000_000 {
        return;
    }
    // how many numbers a point has
    let parts = match get(b"ColorSpace") {
        Some(Object::Name(n)) if n == b"DeviceRGB" || n == b"CalRGB" => 3,
        Some(Object::Name(n)) if n == b"DeviceGray" || n == b"CalGray" => 1,
        Some(Object::Array(a)) => match (name(a.first()).as_deref(), a.get(1).and_then(|o| doc.dereference(o).ok()).map(|(_, o)| o)) {
            (Some(b"ICCBased"), Some(Object::Stream(p))) => p.dict.get(b"N").and_then(|o| o.as_i64()).unwrap_or(0),
            (Some(b"CalRGB"), _) => 3,
            (Some(b"CalGray"), _) => 1,
            _ => return,
        },
        _ => return,
    };
    if !matches!(parts, 1 | 3) {
        return;
    }
    let img = match filter.as_deref() {
        Some(b"DCTDecode") => {
            let Ok(img) = image::load_from_memory_with_format(&s.content, image::ImageFormat::Jpeg) else { return };
            // (a JPEG of four inks is left alone)
            if img.color().channel_count() as i64 != parts {
                return;
            }
            img
        }
        Some(b"FlateDecode") if num(b"BitsPerComponent") == 8 => {
            let Ok(raw) = s.get_plain_content() else { return };
            let made = if parts == 3 { image::RgbImage::from_raw(w, h, raw).map(image::DynamicImage::ImageRgb8) } else { image::GrayImage::from_raw(w, h, raw).map(image::DynamicImage::ImageLuma8) };
            let Some(img) = made else { return };
            img
        }
        _ => return,
    };
    // (a mask in another size is stretched to the picture by whoever shows it)
    let img = if img.width().max(img.height()) > side { img.resize(side, side, image::imageops::FilterType::CatmullRom) } else { img };
    let mut out = Vec::new();
    let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality);
    if img.write_with_encoder(enc).is_err() || out.len() >= s.content.len() {
        return;
    }
    s.dict.set("Width", img.width() as i64);
    s.dict.set("Height", img.height() as i64);
    s.dict.set("BitsPerComponent", 8);
    s.dict.set("Filter", Object::Name(b"DCTDecode".to_vec()));
    s.dict.remove(b"DecodeParms");
    s.set_content(out);
    s.allows_compression = false;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_video_gets_the_size_its_bits_can_fill() {
        // half a minute of full HD in 16 MB: as it is
        let p = plan(16 * MB, 30.0, 1920, 1080, 30.0, true, 1.0).unwrap();
        assert_eq!((p.short_side, p.fps), (None, None));
        // five minutes: smaller, and never more than there is room for
        let p = plan(16 * MB, 300.0, 1920, 1080, 60.0, true, 1.0).unwrap();
        assert!(p.short_side.is_some_and(|s| s <= 540), "{p:?}");
        assert!((p.video_bps as f64 + SOUND_BPS) * 300.0 / 8.0 < 16.0 * MB as f64);
        // upright, the short side is the width
        assert!(plan(16 * MB, 300.0, 1080, 1920, 30.0, true, 1.0).unwrap().short_side.is_some());
        // three hours do not fit
        assert_eq!(plan(16 * MB, 10_800.0, 1920, 1080, 30.0, true, 1.0), None);
        // a second try asks for less
        let q = plan(16 * MB, 300.0, 1920, 1080, 60.0, true, 0.9).unwrap();
        assert!(q.video_bps < p.video_bps + 1_000_000);
        // a short clip is not blown up to the size it may have
        assert!(plan(200 * MB, 10.0, 640, 360, 30.0, false, 1.0).unwrap().video_bps < 2_000_000);
    }

    #[test]
    fn sizes_are_named_as_people_say_them() {
        assert_eq!([16 * MB, MB * 5 / 2, 300 * 1024, MB].map(size_name), ["16 MB", "2.5 MB", "300 KB", "1 MB"]);
    }

    #[test]
    fn a_sound_gets_the_best_step_that_fits() {
        assert_eq!(sound_kbps(16 * MB, 60.0), Some(320));
        assert_eq!(sound_kbps(16 * MB, 1200.0), Some(96));
        assert_eq!(sound_kbps(5 * MB, 1500.0), Some(24));
        assert_eq!(sound_kbps(16 * MB, 36_000.0), None);
    }

    fn noise(w: u32, h: u32) -> Vec<u8> {
        let mut s = 7u32;
        (0..w * h).flat_map(|i| { s = s.wrapping_mul(1_103_515_245).wrapping_add(12_345); let v = (s >> 18) as u8 & 63; let x = (i % w * 191 / w) as u8; [x + v, 90 + v, 191 - x + v, 255] }).collect()
    }

    #[test]
    fn a_picture_keeps_the_promise_and_uses_the_room() {
        let (w, h) = (900, 700);
        let rgba = noise(w, h);
        let p = Picture { width: w, height: h, rgba: &rgba };
        for max in [30_000u64, 120_000, 260_000] {
            let (b, f) = picture(p, max, None).unwrap();
            assert_eq!(f, PictureFormat::Jpeg);
            assert!(b.len() as u64 <= max && b.len() as u64 > max / 3, "{} of {max}", b.len());
        }
    }

    #[test]
    fn a_pdf_of_pictures_gets_lighter_until_it_fits() {
        let mut pdf = crate::PicturePdf::new();
        for _ in 0..2 {
            pdf.add(&noise(1500, 1100), 1500, 1100, false, 95).unwrap();
        }
        let bytes = pdf.finish("x");
        let max = bytes.len() as u64 / 4;
        let out = super::pdf(&bytes, max, &|_| true).unwrap().unwrap();
        assert!(out.len() as u64 <= max, "{} of {max}", out.len());
        let back = Pdf::load_mem(&out).unwrap();
        assert_eq!(back.get_pages().len(), 2);
        assert!(super::pdf(&bytes, 2_000, &|_| true).is_err(), "and says when it cannot");
        assert!(super::pdf(&bytes, max, &|_| false).unwrap().is_none());
    }
}
