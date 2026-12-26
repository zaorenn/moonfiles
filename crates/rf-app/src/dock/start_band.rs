//! The picture at the top of the Start panel's home page: a greeting with the user's name, the day, and the time, on a grainy field of
//! the accent colour (`rf_win::dock::grainband`). A child module of `start.rs`.
//!
//! WHAT IT COSTS. The pixels are made once for an accent and a size, on a worker thread, and kept (about 1 MB at 100 %). While the panel
//! is open one timer waits for the next full minute; closed, nothing runs.

use std::sync::Arc;

use gpui_kit::RenderImage;
use rf_win::dock::{clock, grainband};

use super::*;

/// The words over the picture are white whatever the theme is: the picture is dark under them.
const WORDS: u32 = 0xFFFFFF;

#[derive(Default)]
pub(super) struct Band {
    /// The accent and the size the picture was made for (or is being made for).
    key: (u32, u32, u32),
    picture: Option<Arc<RenderImage>>,
    /// What the clock says now, and the day.
    time: SharedString,
    day: SharedString,
    hour: u8,
    _tick: Option<Task<()>>,
}

/// What is said at this hour.
pub(super) fn greeting(hour: u8) -> &'static str {
    match hour {
        5..=11 => t!("Günaydın"),
        12..=17 => t!("İyi günler"),
        18..=22 => t!("İyi akşamlar"),
        _ => t!("İyi geceler"),
    }
}

impl StartView {
    /// The panel opened: the time is read, and again at every full minute until it is hidden.
    pub(super) fn band_open(&mut self, cx: &mut Context<Self>) {
        if !page::shape().band {
            return;
        }
        crate::brand::add_fonts_once(cx);
        self.band_now();
        self.band._tick = Some(cx.spawn(async move |this, cx| {
            loop {
                let wait = u64::from(clock::ms_until_next_minute(&clock::local_time())) + 50;
                cx.background_executor().timer(Duration::from_millis(wait)).await;
                let on = this.update(cx, |me, cx| {
                    me.band_now();
                    cx.notify();
                });
                if on.is_err() {
                    break;
                }
            }
        }));
    }

    pub(super) fn band_hidden(&mut self) {
        self.band._tick = None;
    }

    fn band_now(&mut self) {
        let lines = clock::system_lines(false);
        self.band.day = clock::long_date().unwrap_or(lines.date).into();
        self.band.time = lines.time.into();
        self.band.hour = clock::local_time().hour;
    }

    /// The picture for this width, asked for when there is none yet (the plain dark field stands in for it for a moment).
    fn band_picture(&mut self, w: f32, scale: f32, cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
        let accent = cx.try_global::<crate::dock::look::Env>().map_or(0xDB3036, |e| grainband::colour_of(e.accent, crate::dock::look::panel_ground(e.dark)));
        let px_of = |v: f32| (v * scale.clamp(1.0, 2.0)).round() as u32;
        let key = (accent, px_of(w), px_of(page::BAND_H));
        if self.band.key != key {
            self.band.key = key;
            let work = cx.background_spawn(async move { grainband::pixels(key.1, key.2, key.0) });
            cx.spawn(async move |this, cx| {
                let bytes = work.await;
                let _ = this.update(cx, |me, cx| {
                    if me.band.key == key {
                        me.band.picture = image::RgbaImage::from_raw(key.1, key.2, bytes).map(|b| Arc::new(RenderImage::new(vec![image::Frame::new(b)])));
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        self.band.picture.clone()
    }

    /// `w`: how wide the page is.
    pub(super) fn render_band(&mut self, w: f32, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let picture = self.band_picture(w, window.scale_factor(), cx);
        let white: Hsla = gpui_kit::rgb(WORDS).into();
        let hello: SharedString = if self.user.is_empty() { greeting(self.band.hour).into() } else { format!("{}, {}", greeting(self.band.hour), self.user.split_whitespace().next().unwrap_or_default()).into() };
        let dress = rf_win::dock::panelstyle::now();
        let radius = px(dress.panel_corner().unwrap_or_else(rf_win::dock::layout::radius).clamp(2.0, 18.0));
        // (a panel that is only a list is narrow)
        let (big, small) = if w < 420.0 { (30.0, 18.0) } else { (46.0, 24.0) };
        div()
            .relative()
            .flex_shrink_0()
            .w(px(w))
            .h(px(page::BAND_H))
            .mb(px(page::BAND_GAP))
            .rounded(radius)
            .bg(gpui_kit::rgb(0x070607))
            .children(picture.map(|p| gpui_kit::img(p).absolute().inset_0().w(px(w)).h(px(page::BAND_H)).rounded(radius)))
            .child(
                h_flex()
                    .absolute()
                    .inset_0()
                    .px(px(18.))
                    .pb(px(14.))
                    .gap(px(16.))
                    .items_end()
                    .font_family(crate::brand::HEAD)
                    .text_color(white)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_size(px(small)).line_height(px(small + 4.0)).font_weight(FontWeight::SEMIBOLD).truncate().child(hello))
                            .child(div().font_family(crate::brand::BODY).text_size(px(13.)).line_height(px(18.)).text_color(white.opacity(0.78)).truncate().child(self.band.day.clone())),
                    )
                    .child(div().flex_shrink_0().text_size(px(big)).line_height(px(big)).font_weight(FontWeight::SEMIBOLD).child(self.band.time.clone())),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_hour_has_a_greeting_with_an_english_pair() {
        for h in 0..24 {
            let g = super::greeting(h);
            assert!(crate::i18n_en::EN.iter().any(|(k, v)| *k == g || *v == g), "{h}: {g}");
        }
    }
}
