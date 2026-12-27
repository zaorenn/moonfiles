//! The phone at the Start panel's right: its picture, name, connection and battery, the ways into its messages, calls and photos, sending
//! it a file, and what came last. All of it is Windows' own Phone Link (`rf_win::dock::startphone` reads the card it keeps for the Start
//! menu of Windows); a press opens that page of Phone Link. A child module of `start.rs`.
//!
//! WHAT IT COSTS. The card is read when the panel opens, on a worker thread, and again when Phone Link rewrites it while the panel is
//! open (Windows tells: nothing here looks on a timer). Hidden, nothing runs and nothing of the phone is kept.

use std::sync::Arc;

use futures::StreamExt as _;
use gpui_kit::RenderImage;
use rf_win::dock::startphone::{self, Way};

use super::*;

/// The phone's own background is drawn this big in the little phone (inside its edge).
const FACE: (f32, f32) = (34.0, 62.0);
const EDGE: f32 = 2.0;

#[derive(Default)]
pub(super) struct PhonePart {
    at: Option<Shown>,
    /// The first reading of this opening is done.
    read: bool,
    _follow: Option<Task<()>>,
}

struct Shown {
    phone: startphone::Phone,
    face: Option<Arc<RenderImage>>,
    faces: Vec<Option<Arc<RenderImage>>>,
}

fn image_of(p: Option<(u32, u32, Vec<u8>)>) -> Option<Arc<RenderImage>> {
    p.and_then(|(w, h, b)| image::RgbaImage::from_raw(w, h, b)).map(|b| Arc::new(RenderImage::new(vec![image::Frame::new(b)])))
}

fn read() -> Option<Shown> {
    let phone = startphone::read()?;
    let face = image_of(startphone::pixels(&phone.picture, 256));
    let faces = phone.latest.iter().map(|l| image_of(startphone::pixels(&l.picture, 96))).collect();
    Some(Shown { phone, face, faces })
}

fn way_look(w: Way) -> (L, &'static str) {
    match w {
        Way::Messages => (L::MessageSquare, t!("Mesajlar")),
        Way::Calls => (L::Phone, t!("Aramalar")),
        Way::Photos => (L::Images, t!("Fotoğraflar")),
        Way::Send => (L::Send, t!("Dosya gönder")),
    }
}

fn battery_look(percent: u8) -> L {
    match percent {
        0..=10 => L::BatteryWarning,
        11..=35 => L::BatteryLow,
        36..=70 => L::BatteryMedium,
        _ => L::BatteryFull,
    }
}

impl StartView {
    /// The panel opened: the card is read, and again each time Phone Link writes it, until the panel is hidden.
    pub(super) fn phone_open(&mut self, cx: &mut Context<Self>) {
        self.phone = PhonePart::default();
        if !page::shape().phone {
            return;
        }
        let (tx, mut changed) = futures::channel::mpsc::unbounded::<()>();
        self.phone._follow = Some(cx.spawn(async move |this, cx| {
            // (put away with the task)
            let _watch = cx
                .background_spawn(async move {
                    let dir = startphone::file()?.parent()?.to_path_buf();
                    rf_win::watch::watch_dir(&dir, Duration::from_millis(300), move || drop(tx.unbounded_send(()))).ok()
                })
                .await;
            loop {
                let shown = cx.background_spawn(async { read() }).await;
                let on = this.update(cx, |me, cx| {
                    // (a card caught half written: what was there stays)
                    if shown.is_some() || !me.phone.read {
                        me.phone.at = shown;
                    }
                    me.phone.read = true;
                    cx.notify();
                });
                if on.is_err() || changed.next().await.is_none() {
                    return;
                }
                while changed.try_recv().is_ok() {}
            }
        }));
    }

    pub(super) fn phone_hidden(&mut self) {
        self.phone = PhonePart::default();
    }

    fn open_phone(&mut self, uri: &str, cx: &mut Context<Self>) {
        if self.live() && startphone::ours(uri) {
            Self::open_in_shell(PathBuf::from(uri));
            self.finish(cx);
        }
    }

    pub(super) fn phone_column(&self, pal: Palette, cx: &mut Context<Self>) -> AnyElement {
        let (hover, pressed) = (pal.hover_fill().hsla(), pal.pressed_fill().hsla());
        let (text, secondary) = (pal.text().hsla(), pal.text_secondary().hsla());
        let r = px(row_radius());
        // a line of the column: what it does, and the page of Phone Link it opens
        let line = |id: ElementId, uri: String, h: f32| {
            h_flex()
                .id(id)
                .w_full()
                .h(px(h))
                .flex_shrink_0()
                .px(px(10.))
                .gap(px(12.))
                .items_center()
                .rounded(r)
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .active(move |s| s.bg(pressed))
                .on_click(cx.listener(move |this, _, _, cx| this.open_phone(&uri, cx)))
        };
        let col = v_flex().relative().w(px(page::PHONE_W)).max_h_full().overflow_hidden().flex_shrink_0().children(crate::dock::grow_view::card(pal, 0.0, 0.0));
        let Some(Shown { phone, face, faces }) = &self.phone.at else {
            // (not read yet: nothing, its place is kept. Read, and no phone in it: the way to connect one)
            return col
                .when(self.phone.read, |d| {
                    d.child(
                        line("phone-link".into(), startphone::OPEN.into(), ROW_H)
                            .child(Icon::new(L::Smartphone).size(px(18.)).flex_shrink_0().text_color(secondary))
                            .child(div().flex_1().min_w_0().truncate().text_sm().child(t!("Telefonu bağla"))),
                    )
                })
                .into_any_element();
        };
        let little = div()
            .flex_shrink_0()
            .w(px(FACE.0 + 2.0 * EDGE))
            .h(px(FACE.1 + 2.0 * EDGE))
            .rounded(px(8.))
            .border(px(EDGE))
            .border_color(text.opacity(0.75))
            .bg(text.opacity(0.12))
            .overflow_hidden()
            .children(face.clone().map(|f| gpui_kit::img(f).w(px(FACE.0)).h(px(FACE.1)).object_fit(ObjectFit::Cover).rounded(px(6.))));
        let name: SharedString = if phone.name.is_empty() { t!("Telefon").into() } else { phone.name.clone().into() };
        let head = line("phone-head".into(), startphone::OPEN.into(), 84.0).child(little).child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(div().text_size(px(14.)).line_height(px(18.)).font_weight(FontWeight::SEMIBOLD).line_clamp(2).child(name))
                .when(!phone.link.is_empty(), |d| d.child(div().text_size(px(12.)).text_color(secondary).truncate().child(phone.link.clone())))
                .children(phone.battery.map(|b| h_flex().gap(px(5.)).items_center().text_size(px(12.)).text_color(secondary).child(Icon::new(battery_look(b)).size(px(15.))).child(format!("%{b}")))),
        );
        let mut col = col.child(head);
        for (way, uri) in &phone.ways {
            let (icon, label) = way_look(*way);
            col = col.child(
                line(("phone-way", *way as usize).into(), uri.clone(), ROW_H)
                    .text_sm()
                    .child(Icon::new(icon).size(px(18.)).flex_shrink_0().text_color(secondary))
                    .child(div().flex_1().min_w_0().truncate().child(label)),
            );
        }
        if !phone.latest.is_empty() {
            col = col.child(div().px(px(10.)).mt(px(14.)).h(px(page::HEAD_H)).flex_shrink_0().flex().items_center().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(t!("Son gelenler")));
        }
        for (i, (l, pic)) in phone.latest.iter().zip(faces).enumerate() {
            let says: SharedString = l.says.clone().into();
            col = col.child(
                line(("phone-late", i).into(), l.uri.clone(), page::REC_ROW_H)
                    .when(!says.is_empty(), |d| d.tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(says.clone()).build(w, cx)))
                    .child(div().size(px(30.)).flex_shrink_0().rounded(px(8.)).overflow_hidden().children(pic.clone().map(|p| gpui_kit::img(p).size(px(30.)).rounded(px(8.)))))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_size(px(13.)).truncate().child(l.from.clone()))
                            .child(div().text_size(px(12.)).text_color(secondary).truncate().child(l.when.clone())),
                    ),
            );
        }
        col.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{L, Way, battery_look, way_look};

    #[test]
    fn every_way_has_a_name_with_an_english_pair() {
        for w in [Way::Messages, Way::Calls, Way::Photos, Way::Send] {
            let n = way_look(w).1;
            assert!(crate::i18n_en::EN.iter().any(|(k, v)| *k == n || *v == n), "{n}");
        }
        assert_eq!((battery_look(3), battery_look(50), battery_look(100)), (L::BatteryWarning, L::BatteryMedium, L::BatteryFull));
    }
}
