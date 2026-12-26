//! What is playing, at the left island's right end: the cover, the title over the artist, and the buttons for play / pause and next.
//! A child module of `left.rs`; the widths and what gives way on a narrow display are in `plan.rs`.
//!
//! WHAT RUNS. One thread of `rf_win::sysstatus::media`, which waits for Windows' own events, while the setting `dock_media` is on.
//! The island is drawn again only when the song, its cover or its state changes; the place in the track is not followed here.
//! With nothing playing there is no trace of it and the island is as wide as it was.

use futures::StreamExt as _;
use futures::channel::mpsc::unbounded;
use rf_win::sysstatus::media::{self, Media, MediaSession, Transport};

use super::*;
use crate::dock::plan::MediaRoom;

#[derive(Default)]
pub(super) struct Playing {
    /// The follower; none while the setting is off.
    follow: Option<(Media, Task<()>)>,
    song: Option<MediaSession>,
    cover: Option<(u64, std::sync::Arc<RenderImage>)>,
    /// How much of it the display has room for.
    pub room: MediaRoom,
}

impl LeftIsland {
    /// The setting as it is now: starts following, or stops and forgets.
    pub fn set_media(&mut self, on: bool, cx: &mut Context<Self>) {
        if on == self.playing.follow.is_some() || !self.mon.is_home() {
            return;
        }
        if !on {
            self.playing = Playing::default();
            self.report_width(cx);
            cx.notify();
            return;
        }
        let (tx, mut rx) = unbounded::<Option<MediaSession>>();
        let last = std::sync::Mutex::new(None::<MediaSession>);
        let media = media::subscribe(move |snap| {
            // (a song with no name is a program that only opened its sound; the timeline's own news is none here)
            let now = snap.session.clone().filter(|s| !s.title.trim().is_empty());
            let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
            if *last != now {
                last.clone_from(&now);
                let _ = tx.unbounded_send(now);
            }
        });
        let pump = cx.spawn(async move |this, cx| {
            while let Some(song) = rx.next().await {
                let alive = this.update(cx, |me, cx| me.song_changed(song, cx));
                if alive.is_err() {
                    break;
                }
            }
        });
        self.playing.follow = Some((media, pump));
    }

    fn song_changed(&mut self, song: Option<MediaSession>, cx: &mut Context<Self>) {
        let art = song.as_ref().and_then(|s| s.artwork.as_ref());
        let had = self.playing.cover.as_ref().map(|c| c.0);
        if art.map(|a| a.id) != had {
            self.playing.cover = art.and_then(|a| Some((a.id, crate::dock::control_centre::art_image(a)?)));
        }
        self.playing.song = song;
        self.report_width(cx);
        cx.notify();
    }

    /// What it takes of the island now (dock units, its gap included).
    pub(super) fn media_width(&self) -> f32 {
        if self.playing.song.is_some() { plan::media_width(self.playing.room) } else { 0.0 }
    }

    /// Its box in the lying island, after a row `base` wide that holds it at its end.
    pub(super) fn media_box(&self, base: f32) -> Option<[f32; 4]> {
        let w = self.media_width() - plan::WEATHER_GAP;
        (w > 0.0).then(|| [base - plan::SIDE_PAD - w, (rf_win::dock::layout::SIDE_HEIGHT - plan::MEDIA_COVER) / 2.0, w, plan::MEDIA_COVER])
    }

    /// The display's room was worked out again: true when more or less of it is shown now.
    pub(super) fn sync_media_room(&mut self, cx: &App) -> bool {
        if self.playing.song.is_none() {
            return false;
        }
        let Some((display, right, middle)) = crate::dock::host::weather_room(cx) else { return false };
        let temp = self.weather.map(|o| o.text());
        let room = plan::media_room(display, right, middle, plan::left_width_lines(temp.as_deref(), None) + pins_extra(self.pins_n));
        std::mem::replace(&mut self.playing.room, room) != room
    }

    fn transport(&self, t: Transport) {
        if let Some((media, _)) = &self.playing.follow {
            media.transport(t);
        }
    }

    /// The song, or nothing. `hidden`: the Start panel's field stands over this part of the island.
    pub(super) fn render_media(&self, pal: super::super::look::Palette, k: f32, vertical: bool, alpha: f32, hidden: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let song = self.playing.song.as_ref()?;
        let full = !vertical && self.playing.room == MediaRoom::Full;
        let (hover, plate, secondary) = (pal.hover_fill().hsla(), pal.press_plate().hsla(), pal.text_secondary().hsla());
        let mon = self.mon;
        let side = px(plan::MEDIA_COVER * k);
        let cover = div()
            .id("dock-media-cover")
            .size(side)
            .flex_shrink_0()
            .rounded(px(7. * k))
            .bg(pal.field_fill().hsla())
            .flex()
            .items_center()
            .justify_center()
            .map(|d| match &self.playing.cover {
                Some((_, img)) => d.child(gpui_kit::img(img.clone()).size(side).rounded(px(7. * k)).when(!song.playing, |i| i.opacity(0.55))),
                None => d.child(Icon::new(L::Music).size(px(16. * k)).text_color(secondary)),
            });
        let button = |id: &'static str, icon: L, t: Transport, cx: &mut Context<Self>| {
            div()
                .id(id)
                .size(px(plan::MEDIA_BUTTON * k))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .active(move |s| s.bg(plate))
                .child(Icon::new(icon).size(px(14. * k)).text_color(pal.text().hsla()))
                .on_click(cx.listener(move |me, _, _, _| me.transport(t)))
        };
        let toggle = if song.playing { L::Pause } else { L::Play };
        let mut row = h_flex()
            .when(!vertical, |d| d.ml(px(plan::WEATHER_GAP * k)))
            .when(vertical, |d| d.mt(px(plan::WEATHER_GAP * k)))
            .flex_shrink_0()
            .items_center()
            .opacity(alpha);
        if !full {
            // (the cover alone is the button)
            return Some(row.child(cover.when(!hidden, |d| d.cursor_pointer().on_click(cx.listener(|me, _, _, _| me.transport(Transport::PlayPause))))).into_any_element());
        }
        let line = |size: f32, height: f32| div().w_full().text_size(px(size * k)).line_height(px(height * k)).truncate();
        let words = h_flex()
            .id("dock-media")
            .gap(px(plan::MEDIA_GAP * k))
            .items_center()
            .rounded(px(7. * k))
            .child(cover)
            .child(
                v_flex()
                    .w(px(plan::MEDIA_TEXT * k))
                    .flex_shrink_0()
                    .overflow_hidden()
                    .child(line(12.5, 16.).child(song.title.clone()))
                    .when(!song.artist.is_empty(), |d| d.child(line(11., 14.).text_color(secondary).child(song.artist.clone()))),
            );
        // a click on the song opens the control centre, where its place in the track and the other programs' songs are
        row = row.gap(px(2. * k)).child(words.when(!hidden, |d| d.cursor_pointer().on_click(move |_, _, cx| crate::dock::panel::toggle_control_centre_on(mon, cx))));
        if !hidden {
            row = row.child(button("dock-media-toggle", toggle, Transport::PlayPause, cx));
            row = row.child(button("dock-media-next", L::SkipForward, Transport::Next, cx).when(!song.can_next, |d| d.opacity(0.35)));
        }
        Some(row.into_any_element())
    }
}
