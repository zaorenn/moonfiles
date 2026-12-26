//! How the dock's panels are dressed, beside their colour: the corner they end with, the shape of what is pressed in them, cards under
//! their parts, the sliders, the song's cover, the calendar, and what stands behind an app's picture on the dock. One value for all of
//! them, set when the settings are read and looked at by every view as it draws; nothing here watches anything.

use std::sync::RwLock;

/// The shape of what can be pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Form {
    #[default]
    Soft,
    Square,
    Round,
}

/// What stands behind an app's picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Plate {
    #[default]
    None,
    Soft,
    Round,
    /// A framed square, one beside the other as in a rack.
    Slot,
}

/// The value of `corner` that means "as the dock has them".
pub const CORNER_DOCK: u8 = 255;
pub const CORNER_MAX: u8 = 28;
pub const TRAY_COLS: u8 = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PanelStyle {
    pub corner: u8,
    pub form: Form,
    /// Each part of a panel stands on a card of its own.
    pub cards: bool,
    /// A line of the accent colour round the panel.
    pub edge: bool,
    /// Sliders as full bars, without a thumb.
    pub thick: bool,
    /// The playing song with its cover as wide as the panel.
    pub cover: bool,
    /// The calendar in as little room as it can be read in.
    pub dense: bool,
    /// The names of the days on a bar of the accent colour.
    pub week_bar: bool,
    pub plate: Plate,
    /// Icons in a row of the tray's panel, 3 to 8.
    pub tray_cols: u8,
    pub clock_line: bool,
    pub clock_plate: bool,
}

impl PanelStyle {
    pub const DEFAULT: PanelStyle = PanelStyle { corner: CORNER_DOCK, form: Form::Soft, cards: false, edge: false, thick: false, cover: false, dense: false, week_bar: false, plate: Plate::None, tray_cols: TRAY_COLS, clock_line: false, clock_plate: false };

    /// The radius of a card `h` high that is `soft` round as it comes.
    pub fn radius(self, soft: f32, h: f32) -> f32 {
        match self.form {
            Form::Soft => soft,
            Form::Square => (soft / 4.0).min(3.0),
            Form::Round => h / 2.0,
        }
    }

    /// The radius of a round button `side` wide: a square one keeps a hint of a corner.
    pub fn button_radius(self, side: f32) -> f32 {
        if self.form == Form::Square { 5.0 } else { side / 2.0 }
    }

    /// The corner a panel ends with, when it is not the dock's.
    pub fn panel_corner(self) -> Option<f32> {
        (self.corner != CORNER_DOCK).then(|| f32::from(self.corner.min(CORNER_MAX)))
    }

    /// The corner of a panel that does not grow out of its island, where it has to cut it itself: the system knows only square ones
    /// and its own 8 px.
    pub fn standing_corner(self) -> Option<f32> {
        self.panel_corner().filter(|c| *c >= 4.0)
    }

    /// The picture's share of its place, and the plate's radius as a share of it: `None` without a plate.
    pub fn plate_of(self) -> Option<(f32, f32)> {
        match self.plate {
            Plate::None => None,
            Plate::Soft => Some((0.70, 0.26)),
            Plate::Round => Some((0.62, 0.5)),
            Plate::Slot => Some((0.70, 0.05)),
        }
    }
}

pub fn form_of(v: u8) -> Form {
    match v {
        1 => Form::Square,
        2 => Form::Round,
        _ => Form::Soft,
    }
}

pub fn plate_kind(v: u8) -> Plate {
    match v {
        1 => Plate::Soft,
        2 => Plate::Round,
        3 => Plate::Slot,
        _ => Plate::None,
    }
}

static NOW: RwLock<PanelStyle> = RwLock::new(PanelStyle::DEFAULT);

pub fn set(s: PanelStyle) {
    let s = PanelStyle { tray_cols: s.tray_cols.clamp(3, 8), ..s };
    *NOW.write().unwrap_or_else(|e| e.into_inner()) = s;
}

pub fn now() -> PanelStyle {
    *NOW.read().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_it_comes_nothing_is_dressed() {
        let s = PanelStyle::DEFAULT;
        assert_eq!(s.radius(12.0, 64.0), 12.0);
        assert_eq!(s.button_radius(40.0), 20.0);
        assert_eq!(s.panel_corner(), None);
        assert_eq!(s.plate_of(), None);
        assert_eq!((form_of(0), plate_kind(0)), (Form::Soft, Plate::None));
        assert_eq!((form_of(99), plate_kind(99)), (Form::Soft, Plate::None), "a number nobody knows is the plain one");
    }

    #[test]
    fn the_forms_differ_and_a_round_card_is_a_pill() {
        let s = |form| PanelStyle { form, ..PanelStyle::DEFAULT };
        assert_eq!(s(Form::Round).radius(12.0, 64.0), 32.0);
        assert!(s(Form::Square).radius(12.0, 64.0) <= 3.0);
        assert!(s(Form::Square).button_radius(40.0) < 8.0);
        assert_eq!(PanelStyle { corner: 0, ..PanelStyle::DEFAULT }.panel_corner(), Some(0.0));
        assert_eq!(PanelStyle { corner: 200, ..PanelStyle::DEFAULT }.panel_corner(), Some(28.0));
        assert_eq!(PanelStyle { corner: 0, ..PanelStyle::DEFAULT }.standing_corner(), None, "the system cuts a square one");
        assert_eq!(PanelStyle { corner: 20, ..PanelStyle::DEFAULT }.standing_corner(), Some(20.0));
        assert_eq!(PanelStyle::DEFAULT.standing_corner(), None);
    }

    #[test]
    fn a_picture_on_a_plate_stays_inside_it() {
        for plate in [Plate::Soft, Plate::Round, Plate::Slot] {
            let (share, r) = PanelStyle { plate, ..PanelStyle::DEFAULT }.plate_of().unwrap();
            // the corner of the picture's box, from the middle, against the plate's rounded corner
            let half = share / 2.0;
            let inside = if half <= 0.5 - r { true } else { (half - (0.5 - r)).hypot(half - (0.5 - r)) <= r + 0.02 };
            assert!(inside, "{plate:?}");
        }
    }
}
