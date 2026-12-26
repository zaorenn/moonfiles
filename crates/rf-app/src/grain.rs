//! The ground of a window while FoolMoon's look is grain: folded silk lit from one side, and the specks of film over it
//! (`foolmoon_core::paint::silk`, `specks`). Two small pictures, made once for a look and kept by the graphics card; nothing is drawn
//! again that the window did not draw anyway. Any other look has a plain ground, and this adds nothing to it.

use std::sync::{Arc, Mutex};

use foolmoon_core::paint::{self, Pic};
use foolmoon_core::theme::Wash;
use foolmoon_core::Color;
use gpui_kit::{App, Bounds, Corners, IntoElement, Pixels, RenderImage, Styled as _, Window, canvas, point, px, size};

const SILK: (i32, i32) = (640, 400);
const TILE: i32 = 256;

#[derive(Clone, PartialEq)]
struct Of {
    wash: Wash,
    ground: Color,
    grain: f64,
}
struct Made {
    of: Of,
    silk: Arc<RenderImage>,
    specks: Arc<RenderImage>,
}
static MADE: Mutex<Option<Made>> = Mutex::new(None);

/// GPUI keeps the bytes of a pixel as B, G, R, A: what 0xAARRGGBB is in memory.
fn image_of(p: &Pic) -> Option<Arc<RenderImage>> {
    let bytes = p.px.iter().flat_map(|c| c.to_le_bytes()).collect();
    let buf = image::RgbaImage::from_raw(p.w as u32, p.h as u32, bytes)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buf)])))
}

/// The pictures of `of`; those of the look before it are taken off the graphics card.
fn pictures(of: &Of, window: &mut Window, cx: &mut App) -> Option<(Arc<RenderImage>, Arc<RenderImage>)> {
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    if made.as_ref().is_none_or(|m| m.of != *of) {
        let (silk, specks) = (image_of(&paint::silk(&of.wash, of.ground, SILK.0, SILK.1))?, image_of(&paint::specks(of.grain, TILE))?);
        if let Some(old) = made.replace(Made { of: of.clone(), silk, specks }) {
            cx.drop_image(old.silk, Some(window));
            cx.drop_image(old.specks, Some(window));
        }
    }
    made.as_ref().map(|m| (m.silk.clone(), m.specks.clone()))
}

/// Where the silk lies so that it covers `b` in its own shape, held at the side the light is on.
fn cover(b: Bounds<Pixels>, at: (f64, f64)) -> Bounds<Pixels> {
    let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
    let k = (w / SILK.0 as f32).max(h / SILK.1 as f32);
    let (sw, sh) = (SILK.0 as f32 * k, SILK.1 as f32 * k);
    let hold = |v: f64| v.clamp(0., 1.) as f32;
    Bounds { origin: point(b.origin.x + px((w - sw) * hold(at.0)), b.origin.y + px((h - sh) * hold(at.1))), size: size(px(sw), px(sh)) }
}

/// The first child of a window's root (which is `relative`), under everything else. `None` for any look but grain.
pub fn ground(dark: bool) -> Option<impl IntoElement> {
    let (wash, ground, grain) = crate::foolmoon_bridge::grain(dark)?;
    let of = Of { grain: grain * wash.film, wash, ground };
    let paint = move |b: Bounds<Pixels>, _: (), window: &mut Window, cx: &mut App| {
        let Some((silk, specks)) = pictures(&of, window, cx) else { return };
        let _ = window.paint_image(b, cover(b, of.wash.at), Corners::default(), silk, 0, false);
        // the specks at the screen's own pixels, tile beside tile
        let side = px(TILE as f32 / window.scale_factor());
        let (nx, ny) = ((b.size.width / side).ceil() as i32, (b.size.height / side).ceil() as i32);
        for y in 0..ny {
            for x in 0..nx {
                let tile = Bounds { origin: point(b.origin.x + side * x as f32, b.origin.y + side * y as f32), size: size(side, side) };
                let _ = window.paint_image(tile.intersect(&b), tile, Corners::default(), specks.clone(), 0, false);
            }
        }
    };
    Some(canvas(|_, _, _| (), paint).absolute().inset_0().size_full())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_silk_covers_the_window_whatever_its_shape() {
        for (w, h) in [(1400., 900.), (300., 1200.), (1600., 60.)] {
            for at in [(0.98, 0.98), (-0.18, 0.5), (0.5, 1.18)] {
                let b = Bounds { origin: point(px(10.), px(20.)), size: size(px(w), px(h)) };
                let c = cover(b, at);
                assert!(c.left() <= b.left() + px(0.1) && c.top() <= b.top() + px(0.1) && c.right() >= b.right() - px(0.1) && c.bottom() >= b.bottom() - px(0.1), "{w}x{h} {at:?}: {c:?}");
            }
        }
    }
}
