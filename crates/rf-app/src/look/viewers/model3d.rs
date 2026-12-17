//! Peek's 3D models. Reading and painting are the shared core's (`foolmoon_core::mesh`): every triangle, on all processor cores, with
//! no graphics card and nothing running between two pictures. Here the model is turned: drag, the wheel, the arrow keys.

use std::sync::Arc;

use foolmoon_core::Color;
use foolmoon_core::mesh::{self, Mesh, View};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::look::viewer::{Prepared, Probe, Viewer};
use crate::t;
use crate::theme::Palette;

#[derive(Default)]
pub struct Model3dViewer {
    view: Option<Entity<ModelView>>,
}

impl Viewer for Model3dViewer {
    fn name(&self) -> &'static str {
        "model3d"
    }
    fn priority(&self) -> i32 {
        2
    }
    fn can_handle(&self, f: &Probe) -> bool {
        f.is_file() && mesh::KINDS.contains(&f.ext.as_str())
    }
    fn prepare(&mut self, f: &Probe, cx: &mut App) -> Prepared {
        self.cleanup();
        let path = f.path.clone();
        self.view = Some(cx.new(|cx| ModelView::new(path, cx)));
        let mut p = Prepared::new((820., 620.), super::file_name(&f.path));
        p.drag_by_body = false;
        p
    }
    fn render(&mut self, _window: &mut Window, _cx: &mut App) -> AnyElement {
        self.view.as_ref().map_or_else(|| div().into_any_element(), |v| v.clone().into_any_element())
    }
    fn on_key(&mut self, key: &str, _mods: &Modifiers, _window: &mut Window, cx: &mut App) -> bool {
        let Some(v) = &self.view else { return false };
        v.update(cx, |v, cx| {
            let Some(next) = keyed(v.at, key) else { return false };
            v.look_from(next, cx);
            true
        })
    }
    fn cleanup(&mut self) {
        self.view = None;
    }
}

/// Where a key turns the model. Pure.
fn keyed(v: View, key: &str) -> Option<View> {
    Some(match key {
        "left" => turned(v, -0.2, 0.),
        "right" => turned(v, 0.2, 0.),
        "up" => turned(v, 0., 0.2),
        "down" => turned(v, 0., -0.2),
        "+" | "=" | "add" => nearer(v, 1.),
        "-" | "subtract" => nearer(v, -1.),
        "r" | "R" | "0" => View::default(),
        _ => return None,
    })
}

fn turned(v: View, round: f32, over: f32) -> View {
    View { yaw: (v.yaw + round) % std::f32::consts::TAU, pitch: (v.pitch + over).clamp(-1.5, 1.5), ..v }
}

fn nearer(v: View, notches: f32) -> View {
    View { zoom: (v.zoom * 1.15f32.powf(notches)).clamp(0.4, 12.), ..v }
}

struct ModelView {
    /// Being read (`None`), unreadable (`Some(None)`) or here.
    mesh: Option<Option<Arc<Mesh>>>,
    at: View,
    /// The pane in pixels of the screen, and the stone the model is cut from.
    size: (usize, usize),
    color: Color,
    picture: Option<Arc<RenderImage>>,
    /// One picture is painted at a time; when it is done and something changed meanwhile, the next one follows.
    painting: bool,
    stale: bool,
    grabbed: Option<(Point<Pixels>, View)>,
    _read: Task<()>,
}

impl ModelView {
    fn new(path: std::path::PathBuf, cx: &mut Context<Self>) -> Self {
        let read = cx.spawn(async move |this, cx| {
            let m = cx.background_executor().spawn(async move { mesh::load(&path).map(Arc::new) }).await;
            let _ = this.update(cx, |v, cx| {
                v.mesh = Some(m);
                v.paint(cx);
                cx.notify();
            });
        });
        Self { mesh: None, at: View::default(), size: (0, 0), color: Color(0xB8B8_BCFF), picture: None, painting: false, stale: false, grabbed: None, _read: read }
    }

    fn look_from(&mut self, at: View, cx: &mut Context<Self>) {
        if self.at != at {
            self.at = at;
            self.paint(cx);
        }
    }

    fn paint(&mut self, cx: &mut Context<Self>) {
        let Some(Some(m)) = &self.mesh else { return };
        if self.painting {
            self.stale = true;
            return;
        }
        let ((w, h), at, color, m) = (self.size, self.at, self.color, m.clone());
        if w == 0 || h == 0 {
            return;
        }
        (self.painting, self.stale) = (true, false);
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_executor()
                .spawn(async move {
                    let mut px = m.render(w, h, at, color);
                    // (GPUI's pictures are blue first)
                    px.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
                    image::RgbaImage::from_raw(w as u32, h as u32, px).map(|i| Arc::new(RenderImage::new(vec![image::Frame::new(i)])))
                })
                .await;
            let _ = this.update(cx, |v, cx| {
                v.painting = false;
                if let Some(old) = std::mem::replace(&mut v.picture, done) {
                    cx.defer(move |cx| cx.drop_image(old, None));
                }
                if v.stale {
                    v.paint(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for ModelView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        // a pale stone in the dark, a darker one in the light: the model stands out of the page either way
        let color = if p.dark { Color(0xC9C6_C3FF) } else { Color(0x8F8B_88FF) };
        if self.color != color {
            self.color = color;
            self.paint(cx);
        }
        let (me, scale) = (cx.entity().downgrade(), window.scale_factor());
        let measure = canvas(
            move |b, window, cx| {
                let size = ((f32::from(b.size.width) * scale).round() as usize, (f32::from(b.size.height) * scale).round() as usize);
                let me = me.clone();
                // (the entity is being drawn now: told right after)
                window.defer(cx, move |_, cx| {
                    let _ = me.update(cx, |v, cx| {
                        if v.size != size {
                            v.size = size;
                            v.paint(cx);
                        }
                    });
                });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let words = |s: SharedString| div().size_full().flex().items_center().justify_center().text_sm().text_color(p.text_secondary).child(s);
        let facts = match &self.mesh {
            Some(Some(m)) => {
                let [w, h, d] = m.size.map(length);
                format!("{} {} · {w} × {h} × {d}", grouped(m.faces.len()), t!("üçgen"))
            }
            _ => String::new(),
        };
        v_flex()
            .size_full()
            .child(
                div()
                    .id("look-model")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .cursor(if self.grabbed.is_some() { CursorStyle::ClosedHand } else { CursorStyle::OpenHand })
                    .child(measure)
                    .map(|d| match (&self.mesh, &self.picture) {
                        (Some(None), _) => d.child(words(t!("Bu model okunamadı").into())),
                        (_, Some(i)) => d.child(img(i.clone()).absolute().size_full().object_fit(ObjectFit::Contain)),
                        _ => d.child(words(t!("Okunuyor…").into())),
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|v, ev: &MouseDownEvent, _, cx| {
                            if ev.click_count == 2 {
                                v.look_from(View::default(), cx);
                            }
                            v.grabbed = Some((ev.position, v.at));
                            cx.notify();
                        }),
                    )
                    .on_mouse_move(cx.listener(|v, ev: &MouseMoveEvent, _, cx| {
                        let Some((from, at)) = v.grabbed else { return };
                        if ev.pressed_button != Some(MouseButton::Left) {
                            v.grabbed = None;
                            return cx.notify();
                        }
                        let d = ev.position - from;
                        v.look_from(turned(at, f32::from(d.x) * 0.009, f32::from(d.y) * 0.009), cx);
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|v, _: &MouseUpEvent, _, cx| {
                            v.grabbed = None;
                            cx.notify();
                        }),
                    )
                    .on_scroll(cx.listener(|v, ev: &ScrollEvent, _, cx| {
                        let notches = match ev.delta {
                            ScrollDelta::Pixels(p) => f32::from(p.y) / 100.,
                            ScrollDelta::Lines(l) => l.y / 3.,
                        };
                        v.look_from(nearer(v.at, notches), cx);
                    })),
            )
            .child(
                h_flex()
                    .flex_shrink_0()
                    .h(px(36.))
                    .px_4()
                    .justify_between()
                    .text_xs()
                    .text_color(p.text_secondary)
                    .child(facts)
                    .child(t!("Sürükleyerek döndür · Tekerlekle yaklaş · R: baştan")),
            )
    }
}

/// "12 400" the way large numbers are easiest to read: in threes, with a thin space.
fn grouped(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('\u{202F}');
        }
        out.push(c);
    }
    out
}

/// One side of the model, as exact as it is worth saying.
fn length(v: f32) -> String {
    match v.abs() {
        a if a >= 100. => format!("{v:.0}"),
        a if a >= 1. => format!("{v:.1}"),
        _ => format!("{v:.3}"),
    }
}

#[cfg(test)]
mod tests {
    use super::{View, grouped, keyed, length, nearer, turned};

    #[test]
    fn a_model_is_turned_and_brought_back() {
        let v = View::default();
        let t = turned(v, 0.2, 9.);
        assert!((t.yaw - v.yaw - 0.2).abs() < 1e-5 && t.pitch == 1.5, "never over its head: {t:?}");
        assert!(nearer(v, 1.).zoom > 1. && nearer(v, -90.).zoom == 0.4 && nearer(v, 90.).zoom == 12.);
        assert_eq!(keyed(t, "r"), Some(v));
        assert_eq!(keyed(v, "x"), None);
    }

    #[test]
    fn numbers_are_easy_to_read() {
        assert_eq!(grouped(1_234_567), "1\u{202F}234\u{202F}567");
        assert_eq!(grouped(999), "999");
        assert_eq!([length(1234.56), length(12.34), length(0.0123)], ["1235", "12.3", "0.012"]);
    }
}
