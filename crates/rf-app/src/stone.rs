//! Surfaces cut from FoolMoon's stone: raised out of it (buttons, cards), pressed into it (fields, tracks, switches) and floating over
//! it (menus, dialogs). The light falls from the upper left on all of them; the shadows come worked out from the shared look.
//!
//! When MoonFiles wears its own look, or a window is liquid glass, the same surfaces have the hairline they always had. Either way the
//! hairline keeps its place, so nothing moves when the look changes.

use std::borrow::Borrow;

use gpui_kit::{Hsla, StyleRefinement, Styled, transparent_black};

use crate::foolmoon_bridge as fm;
use crate::theme::Palette;

pub trait Stone: Styled + Sized {
    /// Out of the stone: 1 a button, 2 a card, 3 what hovers over the page. `fill` is its ground in MoonFiles' own look.
    fn raised(self, p: impl Borrow<Palette>, level: u8, fill: Hsla) -> Self {
        let p = p.borrow();
        match fm::raised(p, level) {
            // (a shadow is painted under the whole of its box, so the box must not be seen through)
            Some((stone, shades)) => self.bg(stone).border_1().border_color(transparent_black()).shadow(shades),
            None => self.bg(fill).border_1().border_color(p.border),
        }
    }

    /// Into the stone: 1 a field or a track, 2 something held down.
    fn sunk(self, p: impl Borrow<Palette>, level: u8, fill: Hsla) -> Self {
        let p = p.borrow();
        match fm::sunk(p, level) {
            Some((stone, shades)) => self.bg(stone).border_1().border_color(transparent_black()).shadow(shades),
            None => self.bg(fill).border_1().border_color(p.border),
        }
    }

    /// [`Stone::raised`] without a hairline's place: what is marked by its ground alone (the tab in front).
    fn lifted(self, p: impl Borrow<Palette>, fill: Hsla) -> Self {
        match fm::raised(p.borrow(), 1) {
            Some((stone, shades)) => self.bg(stone).shadow(shades),
            None => self.bg(fill),
        }
    }

    /// The rim of a pane that keeps its own ground: it lies a little lower than the window.
    fn rim(self, p: impl Borrow<Palette>) -> Self {
        let p = p.borrow();
        match fm::sunk(p, 1) {
            Some((_, shades)) => self.border_1().border_color(transparent_black()).shadow(shades),
            None => self.border_1().border_color(p.border),
        }
    }

    /// Over everything: menus, suggestions, dialogs.
    fn floats(self, p: impl Borrow<Palette>) -> Self {
        let p = p.borrow();
        let d = self.bg(p.card_bg).border_1().border_color(p.border);
        match fm::floating(p) {
            Some(shades) => d.shadow(shades),
            None => d.shadow_lg(),
        }
    }
}
impl<T: Styled> Stone for T {}

impl Palette {
    /// Whether fields and tracks are pressed into the stone (else they have a hairline).
    pub fn grooved(&self) -> bool {
        fm::sunk(self, 1).is_some()
    }

    /// A raised surface under the pointer.
    pub fn over(&self) -> Hsla {
        if fm::raised(self, 1).is_some() { self.tile_hover } else { self.pressed }
    }
}

/// A button while it is held: it goes into the stone. For `.active(…)`.
pub fn held(p: &Palette, s: StyleRefinement) -> StyleRefinement {
    match fm::sunk(p, 2) {
        Some((stone, shades)) => s.bg(stone).shadow(shades),
        None => s.opacity(0.8),
    }
}
