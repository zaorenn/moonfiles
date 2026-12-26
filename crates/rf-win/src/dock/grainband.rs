//! The picture at the top of the Start panel: a soft field of the accent colour coming out of black, with a fine grain. Pure: a size
//! and a colour in, pixels out (`rf-app/src/dock/start_band.rs` makes it once for a size and a colour and keeps it).
//!
//! The words stand at the left, white, so the left stays dark whatever the colour is.

/// The lightest the picture gets (white words over it have a contrast of 3 and more, as large ones need).
const LIGHTEST: f32 = 0.52;

/// A small, steady noise in 0..1 for a pixel (no table, no state: the same picture every time).
fn grain(x: u32, y: u32) -> f32 {
    let mut h = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    ((h ^ (h >> 15)) & 0xFFFF) as f32 / 65535.0
}

fn smooth(a: f32, b: f32, v: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The ramp of one colour: black, its deep shade, itself, and its light, for `t` in 0..1.
fn ramp(rgb: [f32; 3], t: f32) -> [f32; 3] {
    let at = |k: f32, white: f32| rgb.map(|c| (c * k) * (1.0 - white) + white);
    let stops = [(0.0, [0.027, 0.024, 0.027]), (0.38, at(0.30, 0.0)), (0.74, at(1.0, 0.0)), (1.0, at(1.0, 0.48))];
    let i = stops.iter().rposition(|s| t >= s.0).unwrap_or(0).min(stops.len() - 2);
    let ((a, ca), (b, cb)) = (stops[i], stops[i + 1]);
    let f = smooth(a, b, t);
    [0, 1, 2].map(|c| ca[c] + (cb[c] - ca[c]) * f)
}

/// How far the brightest channel stands over the darkest, 0 to 1: a grey has none.
fn chroma(rgb: u32) -> f32 {
    let c = [16, 8, 0].map(|s| (rgb >> s & 255) as f32 / 255.0);
    c.iter().fold(0.0f32, |a, &b| a.max(b)) - c.iter().fold(1.0f32, |a, &b| a.min(b))
}

/// The picture's colour: the accent, unless that is a grey and the panel it stands on has a hue of its own (`ground`), which is then
/// taken up to a colour's strength.
pub fn colour_of(accent: u32, ground: Option<u32>) -> u32 {
    let Some(ground) = ground.filter(|&g| chroma(accent) < 0.12 && chroma(g) >= 0.05) else { return accent };
    let c = [16, 8, 0].map(|s| (ground >> s & 255) as f32);
    let (low, high) = (c.iter().fold(255.0f32, |a, &b| a.min(b)), c.iter().fold(0.0f32, |a, &b| a.max(b)));
    c.iter().fold(0, |v, &x| v << 8 | (30.0 + (x - low) / (high - low) * 190.0) as u32)
}

/// `w` x `h` opaque BGRA pixels for the accent `rgb` (0xRRGGBB).
pub fn pixels(w: u32, h: u32, rgb: u32) -> Vec<u8> {
    let colour = [16, 8, 0].map(|s| ((rgb >> s) & 255) as f32 / 255.0);
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    let (fw, fh) = (w.max(1) as f32, h.max(1) as f32);
    for y in 0..h {
        for x in 0..w {
            let (u, v) = (x as f32 / fw, y as f32 / fh);
            // a slow wave runs through the field, so that its edge is no straight line
            let wave = 0.10 * (v * 4.2 + u * 5.0).sin() + 0.05 * (u * 11.0 - v * 3.0).sin();
            let far = (((u - 0.94) * 1.45).powi(2) + ((v - 0.98) * 0.62).powi(2)).sqrt();
            let mut t = 1.0 - smooth(0.02, 0.92, far + wave);
            t *= smooth(0.16, 0.62, u);
            // the grain is strongest in the half light and fades out of the black
            t = (t + (grain(x, y) - 0.5) * 0.20 * (t * (1.25 - t) * 2.2).clamp(0.0, 1.0)).clamp(0.0, 1.0);
            let mut c = ramp(colour, t);
            // the clock stands on the light end, white: no colour is as light there as it is itself
            let light = 0.30 * c[0] + 0.59 * c[1] + 0.11 * c[2];
            if light > LIGHTEST {
                c = c.map(|v| v * LIGHTEST / light);
            }
            for i in [2, 1, 0] {
                out.push((c[i].clamp(0.0, 1.0) * 255.0) as u8);
            }
            out.push(255);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_left_stays_dark_enough_for_white_words_whatever_the_colour() {
        for rgb in [0xDB3036, 0xFFFFFF, 0xF1C45B, 0x2F55B0, 0x000000] {
            let (w, h) = (200, 40);
            let px = pixels(w, h, rgb);
            assert_eq!(px.len(), (w * h * 4) as usize);
            for y in 0..h {
                for x in 0..w * 2 / 5 {
                    let i = ((y * w + x) * 4) as usize;
                    assert!(px[i..i + 3].iter().all(|&c| c < 118), "{rgb:06x} at {x},{y}: {:?}", &px[i..i + 3]);
                }
            }
        }
    }

    #[test]
    fn the_colour_is_there_at_the_right_and_the_picture_is_the_same_each_time() {
        let px = pixels(120, 40, 0x2040E0);
        let i = ((36 * 120 + 104) * 4) as usize;
        assert!(px[i] > px[i + 2] && px[i] > 120, "blue leads: {:?}", &px[i..i + 3]);
        assert_eq!(px, pixels(120, 40, 0x2040E0));
        assert!(pixels(0, 0, 1).is_empty());
    }

    #[test]
    fn no_colour_is_too_light_for_the_clock_and_a_grey_accent_takes_the_panels_hue() {
        let px = pixels(90, 30, 0xFFFFFF);
        assert!(px.chunks(4).all(|p| p[0] <= 134));
        assert_eq!(colour_of(0xDB3036, Some(0x0A102A)), 0xDB3036);
        assert_eq!(colour_of(0x888888, None), 0x888888);
        assert_eq!(colour_of(0x888888, Some(0x1C1C1E)), 0x888888, "the panel is a grey too");
        let c = colour_of(0x888888, Some(0x2A0A10));
        assert!(c >> 16 > 200 && c & 255 < 90, "{c:06x}");
    }
}
