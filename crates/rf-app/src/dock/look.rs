//! What the dock looks like: the system's light / dark theme and accent colour (the dock follows the system like the Windows taskbar
//! does, not the app's own theme setting) and the colours that go with each.

use gpui_kit::assets::IconName as L;
use gpui_kit::{Global, Hsla, rgb};

use crate::settings::{DockIconStyle, DockRunningMark};

/// A colour and how opaque it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tint {
    pub rgb: u32,
    pub alpha: f32,
}

impl Tint {
    pub const fn new(rgb: u32, alpha: f32) -> Tint {
        Tint { rgb, alpha }
    }

    pub fn hsla(self) -> Hsla {
        let mut h: Hsla = rgb(self.rgb).into();
        h.a = self.alpha;
        h
    }

    /// Between two tints: `t` 0 is `a`, 1 is `b` (colour channel by channel, and the opacity).
    pub fn mix(a: Tint, b: Tint, t: f32) -> Tint {
        let t = t.clamp(0.0, 1.0);
        let ch = |shift: u32| {
            let (x, y) = (((a.rgb >> shift) & 0xFF) as f32, ((b.rgb >> shift) & 0xFF) as f32);
            (x + (y - x) * t).round() as u32
        };
        Tint { rgb: ch(16) << 16 | ch(8) << 8 | ch(0), alpha: a.alpha + (b.alpha - a.alpha) * t }
    }
}

/// The colours of one island at one moment: the dark look (light text on dark glass) and the light look (dark text on light glass)
/// and everything between them while the island turns from one to the other (`tone.rs`). `0.0` is the dark look, `1.0` the light one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub mix: f32,
}

impl Palette {
    /// A palette at rest in the dark look (`true`) or the light one.
    #[cfg(test)]
    pub fn of(dark: bool) -> Palette {
        Palette { mix: if dark { 0.0 } else { 1.0 } }
    }

    fn pick(self, f: impl Fn(bool) -> Tint) -> Tint {
        Tint::mix(f(true), f(false), self.mix)
    }

    pub fn fallback_fill(self) -> Tint {
        self.pick(fallback_fill)
    }

    pub fn text(self) -> Tint {
        self.pick(text)
    }

    pub fn text_secondary(self) -> Tint {
        self.pick(text_secondary)
    }

    pub fn field_fill(self) -> Tint {
        self.pick(field_fill)
    }

    pub fn hover_fill(self) -> Tint {
        self.pick(hover_fill)
    }

    pub fn pressed_fill(self) -> Tint {
        self.pick(pressed_fill)
    }

    pub fn press_plate(self) -> Tint {
        self.pick(press_plate)
    }

    pub fn separator(self) -> Tint {
        self.pick(separator)
    }

    pub fn running_dot(self, in_front: bool) -> Tint {
        self.pick(|d| running_dot(d, in_front))
    }

    pub fn placeholder_fill(self) -> Tint {
        self.pick(placeholder_fill)
    }
}

/// What every island needs to know about the system: read again when `SystemEvent::ThemeChanged` or `LayoutChanged` arrives.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Env {
    /// The system is in the dark theme.
    pub dark: bool,
    /// The system accent colour, 0xRRGGBB.
    pub accent: u32,
    /// Device px per logical px of the primary monitor.
    pub scale: f32,
    /// The dock's size factor (`rf_win::dock::size`; 1.0 is the default size). Every length of the islands is multiplied by it; the
    /// panels' own contents are not (they keep `scale`).
    pub size: f32,
}

impl Global for Env {}

impl Env {
    #[cfg(test)]
    pub fn read(scale: f32) -> Env {
        Env::read_sized(scale, 1.0)
    }

    /// The environment for a dock of this size factor (1.0 is the default size).
    pub fn read_sized(scale: f32, size: f32) -> Env {
        Env {
            dark: rf_win::accent::system_is_dark(),
            accent: rf_win::accent::color(),
            scale: if scale > 0.0 { scale } else { 1.0 },
            size: rf_win::dock::size::sane(size),
        }
    }

    /// Device px per dock unit (a length of the default-size dock): the monitor's scale times the dock's size. What the layout takes
    /// where it took the monitor's scale before.
    pub fn unit(&self) -> f32 {
        rf_win::dock::size::unit(self.scale, self.size)
    }
}

static PLAIN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static APP_THEME: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static POPUP_NO_GLASS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Settings > Dock > "Solid background" (issue 113), or the One bar following an app theme that has no glass (OLED black, the Solid material):
/// the islands and popups paint an opaque fill and detach MoonGlass.
pub fn plain() -> bool {
    PLAIN.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_plain(on: bool) {
    PLAIN.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// No colour chosen.
const TINT_UNSET: u32 = u32::MAX;
static TINT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(TINT_UNSET);

/// The dock's own colour (`Settings::dock_tint`, 0xRRGGBB).
pub fn tint() -> Option<u32> {
    let v = TINT.load(std::sync::atomic::Ordering::Relaxed);
    (v != TINT_UNSET).then_some(v)
}

/// The islands' fill and this process's glass take the colour.
pub fn set_tint(rgb: Option<u32>) {
    TINT.store(rgb.map_or(TINT_UNSET, |v| v & 0xFF_FFFF), std::sync::atomic::Ordering::Relaxed);
    rf_win::glass::set_tint_colour_override(rgb);
}

/// The ground of a panel or a menu of the dock in this tone, when it is not the neutral grey: the dock's own colour, the theme the
/// dock wears, or FoolMoon's look where it has the panel's tone (a light theme over a dark bar would leave dark words on dark glass).
/// None too while the glass itself is cut from FoolMoon's liquid one: it is of the theme's colour already.
pub fn panel_ground(dark: bool) -> Option<u32> {
    if let Some(rgb) = tint() {
        return Some(rgb);
    }
    if WORN.load(std::sync::atomic::Ordering::Relaxed) < 2 && !plain() {
        return None;
    }
    if follows_app_theme() {
        return Some(solid_bar_rgb(&app_theme(dark)).0);
    }
    crate::foolmoon_bridge::ground(dark).map(|c| hsla_to_rgb_over(c, if dark { 0x1C1C1E } else { 0xF3F3F3 }))
}

/// Packed `(fill_rgb, border_rgb)` for the solid bar in the dock's own colour: its hairline is a little towards the text.
pub fn tinted_bar_rgb(rgb: u32) -> (u32, u32) {
    let to = if wants_light_text(rgb) { 0xFF_FFFF } else { 0 };
    (rgb, Tint::mix(Tint::new(rgb, 1.0), Tint::new(to, 1.0), 0.14).rgb)
}

/// Whether light text belongs on this colour.
pub fn wants_light_text(rgb: u32) -> bool {
    let ch = |s: u32| ((rgb >> s) & 0xFF) as f32;
    0.299 * ch(16) + 0.587 * ch(8) + 0.114 * ch(0) < 150.0
}

/// The tone of FoolMoon's liquid glass while the dock is made of it: 0 light, 1 dark, 2 when it is not.
static WORN: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(2);

pub fn set_worn(dark: Option<bool>) {
    WORN.store(dark.map_or(2, u8::from), std::sync::atomic::Ordering::Relaxed);
}

/// The tone a dock always has when it has a colour of its own, wears the app's theme, or is made of the shared glass, which is dark or light by itself: what
/// is behind it no longer decides.
pub fn tint_dark() -> Option<bool> {
    tone_of(tint(), WORN.load(std::sync::atomic::Ordering::Relaxed)).or_else(|| follows_app_theme().then(|| app_theme(true).dark))
}

fn tone_of(tint: Option<u32>, worn: u8) -> Option<bool> {
    tint.map(wants_light_text).or((worn < 2).then_some(worn == 1))
}

const OPACITY_UNSET: u8 = u8::MAX;
static OPACITY: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(OPACITY_UNSET);

/// Optional dock island opacity override (`0..=100`, or `None` when untouched).
pub fn opacity() -> Option<u8> {
    let v = OPACITY.load(std::sync::atomic::Ordering::Relaxed);
    (v != OPACITY_UNSET).then_some(v.min(100))
}

pub fn set_opacity(v: Option<u8>) {
    let raw = v.map_or(OPACITY_UNSET, |n| n.min(100));
    OPACITY.store(raw, std::sync::atomic::Ordering::Relaxed);
}

/// Settings > Dock > "One bar follows the app's theme" is on and the style is One bar: islands and popups take MoonFiles' theme palette.
pub fn follows_app_theme() -> bool {
    APP_THEME.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_follows_app_theme(on: bool) {
    APP_THEME.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// True while the dock follows the app's theme and MoonFiles' Appearance material is not MoonGlass (`BackdropPref::Glass`),
/// so dock popups (Start, Tray overflow, etc.) use MoonFiles' themed surface instead of MoonGlass refraction.
pub fn popup_no_glass() -> bool {
    POPUP_NO_GLASS.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_popup_no_glass(on: bool) {
    POPUP_NO_GLASS.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The rim's strength, the icons' style and the running mark, a byte each ([`set_drawn`]).
static DRAWN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn set_drawn((rim, icons, mark): (u8, DockIconStyle, DockRunningMark)) {
    let v = u32::from(rim.min(100)) | (icons as u32) << 8 | (mark as u32) << 16;
    DRAWN.store(v, std::sync::atomic::Ordering::Relaxed);
}

fn drawn() -> u32 {
    DRAWN.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn icon_style() -> DockIconStyle {
    match (drawn() >> 8) & 0xFF {
        1 => DockIconStyle::Line,
        2 => DockIconStyle::Mono,
        _ => DockIconStyle::Own,
    }
}

pub fn running_mark() -> DockRunningMark {
    match (drawn() >> 16) & 0xFF {
        1 => DockRunningMark::Bar,
        2 => DockRunningMark::None,
        _ => DockRunningMark::Dot,
    }
}

/// The line round an island, when one was chosen: light on the dark glass, and on the light one too, where it reads as the glass's edge.
pub fn rim(pal: Palette) -> Option<Hsla> {
    let v = (drawn() & 0xFF) as f32 / 100.0;
    (v > 0.0).then(|| Tint::mix(Tint::new(0xFFFFFF, 0.42 * v), Tint::new(0xFFFFFF, 0.9 * v), pal.mix).hsla())
}

/// The ink of the line drawings: the accent colour, or the dock's own words' when they are to be without one.
pub fn line_ink(pal: Palette, accent: u32) -> Hsla {
    match icon_style() {
        DockIconStyle::Mono => {
            let mut c = pal.text().hsla();
            c.a *= 0.9;
            c
        }
        _ => rgb(accent).into(),
    }
}

/// The line drawing for a known program, by what its identity says it is (`DockApp::key`: an application id or a program's path, in
/// lower case).
pub fn line_icon(key: &str) -> Option<L> {
    let name = key.rsplit(['\\', '/']).next().unwrap_or(key);
    let name = name.strip_suffix(".exe").unwrap_or(name);
    let is = |names: &[&str]| names.iter().any(|n| name == *n || key.contains(&format!("app.{n}")));
    Some(match () {
        _ if is(&["moonfiles", "explorer"]) || key == "microsoft.windows.explorer" => L::Folder,
        _ if is(&["moonbrowser", "msedge", "chrome", "firefox", "brave", "opera", "vivaldi", "zen", "arc", "librewolf", "waterfox", "floorp"]) || key == "c8a7fe9ac4b8f560" => L::Globe,
        _ if is(&["moonnotes", "notepad", "onenote"]) => L::NotebookPen,
        _ if is(&["moonterm", "windowsterminal", "wt", "cmd", "powershell", "pwsh"]) || key.starts_with("microsoft.windowsterminal") => L::SquareTerminal,
        _ if is(&["moontask", "taskmgr"]) => L::Gauge,
        _ if is(&["moonget"]) => L::Download,
        _ if is(&["foolmoon"]) => L::Moon,
        _ if is(&["outlook", "olk", "thunderbird"]) || key.starts_with("microsoft.outlookforwindows") => L::Mail,
        _ if is(&["discord", "whatsapp", "telegram", "slack", "signal", "ms-teams"]) || key.starts_with("com.squirrel.discord") || key.contains("whatsappdesktop") => L::MessageCircle,
        _ if is(&["spotify", "foobar2000", "itunes"]) || key.starts_with("spotifyab.") => L::Music,
        _ if is(&["steam", "epicgameslauncher", "playnite"]) || key.starts_with("valve.steam") => L::Gamepad2,
        _ if is(&["code", "cursor", "devenv", "idea64", "rider64", "zed"]) || key.starts_with("microsoft.visualstudio") => L::Code,
        _ if is(&["afterfx", "adobe premiere pro", "resolve", "obs64", "capcut"]) => L::Clapperboard,
        _ if is(&["photoshop", "krita", "gimp", "mspaint", "clipstudiopaint", "illustrator"]) => L::Palette,
        _ if is(&["vlc", "mpv", "mpc-hc64"]) => L::Play,
        _ if is(&["yt-dlp-gui", "qbittorrent"]) || key == "com.imsyy.yt-dlp-gui" => L::CloudDownload,
        _ if is(&["winword", "soffice", "acrobat", "notepad++"]) => L::FileText,
        _ if is(&["systemsettings"]) || key.starts_with("windows.immersivecontrolpanel") => L::Settings,
        _ if key.starts_with("microsoft.windowsstore") => L::Store,
        _ => return None,
    })
}

fn tint_of(c: Hsla) -> Tint {
    let r = c.to_rgb();
    let rgb = ((r.r.clamp(0.0, 1.0) * 255.0).round() as u32) << 16
        | ((r.g.clamp(0.0, 1.0) * 255.0).round() as u32) << 8
        | ((r.b.clamp(0.0, 1.0) * 255.0).round() as u32);
    Tint::new(rgb, r.a.clamp(0.0, 1.0))
}

fn fallback_fill_for(dark: bool, glass_available: bool, plain: bool, opacity: Option<u8>) -> Tint {
    let rgb = if dark { 0x1C1C1E } else { 0xF5F5F7 };
    if plain {
        let alpha = opacity.map_or(1.0, |v| f32::from(v.min(100)) / 100.0);
        return Tint::new(rgb, alpha);
    }
    let alpha = if !glass_available { 1.0 } else if dark { 0.72 } else { 0.78 };
    Tint::new(rgb, alpha)
}

/// The island's own fill, painted while the glass is not running (starting, failed) or "solid background" is on.
/// Keeps "solid background" fully opaque unless the user explicitly adjusted the opacity slider.
pub fn fallback_fill(dark: bool) -> Tint {
    if let Some(rgb) = tint() {
        let solid = plain() || !crate::settings::glass_available();
        return Tint::new(rgb, opacity().map_or(if solid { 1.0 } else { 0.8 }, |v| f32::from(v) / 100.0));
    }
    if follows_app_theme() {
        let plain = !crate::settings::glass_available() || plain();
        let p = app_theme(dark);
        let (rgb, _) = solid_bar_rgb(&p);
        let alpha = if plain { opacity().map_or(1.0, |v| f32::from(v.min(100)) / 100.0) } else { 0.82 };
        return Tint::new(rgb, alpha);
    }
    fallback_fill_for(dark, crate::settings::glass_available(), plain(), opacity())
}

pub fn text(dark: bool) -> Tint {
    if follows_app_theme() {
        return tint_of(app_theme(dark).text);
    }
    if dark { Tint::new(0xFFFFFF, 0.94) } else { Tint::new(0x1A1A1A, 0.92) }
}

pub fn text_secondary(dark: bool) -> Tint {
    if follows_app_theme() {
        return tint_of(app_theme(dark).text_secondary);
    }
    if dark { Tint::new(0xFFFFFF, 0.70) } else { Tint::new(0x000000, 0.62) }
}

/// The search field: white at 10 % on the dark glass, a dark veil of the same weight on the light one (white on light glass would
/// not show).
pub fn field_fill(dark: bool) -> Tint {
    if follows_app_theme() {
        let t = tint_of(app_theme(dark).tile_bg);
        if t.alpha > 0.01 {
            return t;
        }
    }
    if dark { Tint::new(0xFFFFFF, 0.10) } else { Tint::new(0x000000, 0.07) }
}

/// A button under the pointer.
pub fn hover_fill(dark: bool) -> Tint {
    if follows_app_theme() {
        return tint_of(app_theme(dark).hover);
    }
    if dark { Tint::new(0xFFFFFF, 0.10) } else { Tint::new(0x000000, 0.08) }
}

/// A button being pressed.
pub fn pressed_fill(dark: bool) -> Tint {
    if follows_app_theme() {
        return tint_of(app_theme(dark).pressed);
    }
    if dark { Tint::new(0xFFFFFF, 0.16) } else { Tint::new(0x000000, 0.13) }
}

/// The plate under a control while a button is held down on it: clearly stronger than the hover plate and the pressed fill, so that a
/// click can be seen on the island's buttons, the clock, the search field and the tray strip (the Start logo and the dock's icons have
/// presses of their own).
pub fn press_plate(dark: bool) -> Tint {
    if dark { Tint::new(0xFFFFFF, 0.24) } else { Tint::new(0x000000, 0.19) }
}

/// The thin separator of the middle and the right island.
pub fn separator(dark: bool) -> Tint {
    if dark { Tint::new(0xFFFFFF, 0.22) } else { Tint::new(0x000000, 0.20) }
}

/// The mark under a running app: quiet for a running app, full for the one in front.
pub fn running_dot(dark: bool, in_front: bool) -> Tint {
    match (dark, in_front) {
        (true, false) => Tint::new(0xFFFFFF, 0.60),
        (true, true) => Tint::new(0xFFFFFF, 0.95),
        (false, false) => Tint::new(0x000000, 0.50),
        (false, true) => Tint::new(0x000000, 0.85),
    }
}

/// The mark under an icon whose start failed: a soft red, the same on either look of the glass.
pub fn failed_dot() -> Tint {
    Tint::new(0xE5484D, 0.95)
}

/// The dot on an app whose window asks for attention: the red of a notification badge, in either theme.
pub fn attention_dot() -> Tint {
    Tint::new(0xE5484D, 1.0)
}

/// The running mark's size (logical px): a dot, and a wider one for the app in front.
pub fn running_dot_size(in_front: bool) -> (f32, f32) {
    if in_front { (14.0, 4.0) } else { (4.0, 4.0) }
}

/// The placeholder drawn while an icon loads (or when the app has none).
pub fn placeholder_fill(dark: bool) -> Tint {
    if dark { Tint::new(0xFFFFFF, 0.14) } else { Tint::new(0x000000, 0.10) }
}

/// Resolves MoonFiles' active theme palette (Light / Dark / OLED Black / custom `theme.toml` + custom accent)
/// for the dock while it follows the app's theme, without needing a GPUI `Window`.
pub fn app_theme(system_dark: bool) -> crate::theme::Palette {
    let mut p = match crate::settings::theme_override() {
        crate::settings::ThemePref::Light => crate::theme::Palette::light(),
        crate::settings::ThemePref::Dark => crate::theme::Palette::dark(),
        crate::settings::ThemePref::Black => crate::theme::Palette::black(),
        crate::settings::ThemePref::System => {
            if system_dark { crate::theme::Palette::dark() } else { crate::theme::Palette::light() }
        }
    };
    crate::themes::apply(&mut p);
    p
}

/// Converts a GPUI `Hsla` to packed `0xRRGGBB` (composited over `base_rgb` when translucent).
pub fn hsla_to_rgb_over(c: Hsla, base_rgb: u32) -> u32 {
    let rgba = c.to_rgb();
    let a = rgba.a.clamp(0.0, 1.0);
    let mix = |fg: f32, shift: u32| -> u32 {
        let bg = ((base_rgb >> shift) & 0xFF) as f32 / 255.0;
        ((fg * a + bg * (1.0 - a)).clamp(0.0, 1.0) * 255.0).round() as u32
    };
    (mix(rgba.r, 16) << 16) | (mix(rgba.g, 8) << 8) | mix(rgba.b, 0)
}

/// Packed `(fill_rgb, border_rgb)` for the One bar's solid backdrop from MoonFiles' active theme palette.
pub fn solid_bar_rgb(p: &crate::theme::Palette) -> (u32, u32) {
    let base = if p.dark { 0x1C1C1E } else { 0xF3F3F3 };
    let fill = if crate::settings::theme_override() == crate::settings::ThemePref::Black {
        0x000000
    } else {
        hsla_to_rgb_over(p.card_bg, base)
    };
    let border = hsla_to_rgb_over(p.border, fill);
    (fill, border)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_programs_have_a_line_drawing_and_others_none() {
        for (key, want) in [
            (r"c:\users\u\appdata\local\programs\moonfiles\moonfiles.exe", Some(L::Folder)),
            ("app.moonnotes", Some(L::NotebookPen)),
            ("microsoft.windowsterminal_8wekyb3d8bbwe!app", Some(L::SquareTerminal)),
            ("msedge", Some(L::Globe)),
            (r"c:\users\u\appdata\local\programs\zen browser\zen.exe", Some(L::Globe)),
            ("microsoft.outlookforwindows_8wekyb3d8bbwe!microsoft.outlookforwindows", Some(L::Mail)),
            (r"c:\program files\adobe\adobe after effects 2026\support files\afterfx.exe", Some(L::Clapperboard)),
            (r"d:\chrome\game.exe", None),
        ] {
            assert_eq!(line_icon(key).map(|l| l as u32), want.map(|l| l as u32), "{key}");
        }
    }

    #[test]
    fn the_shared_glass_brings_its_own_tone() {
        assert_eq!((tone_of(None, 0), tone_of(None, 1), tone_of(None, 2)), (Some(false), Some(true), None));
        assert_eq!(tone_of(Some(0xF4F2EE), 1), Some(false), "a colour chosen for the dock goes first");
    }

    #[test]
    fn a_dark_colour_takes_light_text_and_a_pale_one_dark_text() {
        assert!(wants_light_text(0x1A2B3C) && wants_light_text(0xDB3036));
        assert!(!wants_light_text(0xFBE9A8) && !wants_light_text(0xF4F2EE));
    }

    #[test]
    fn the_fallback_fill_is_the_one_the_design_names() {
        assert_eq!(fallback_fill(true), Tint::new(0x1C1C1E, 0.72));
        assert_eq!(fallback_fill(false), Tint::new(0xF5F5F7, 0.78));
    }

    #[test]
    fn solid_background_stays_opaque_until_opacity_is_set() {
        assert_eq!(fallback_fill_for(true, true, true, None), Tint::new(0x1C1C1E, 1.0));
        assert_eq!(fallback_fill_for(false, true, true, None), Tint::new(0xF5F5F7, 1.0));
        assert_eq!(fallback_fill_for(true, true, true, Some(40)), Tint::new(0x1C1C1E, 0.40));
        assert_eq!(fallback_fill_for(false, true, true, Some(0)), Tint::new(0xF5F5F7, 0.0));
        assert_eq!(fallback_fill_for(true, false, false, None), Tint::new(0x1C1C1E, 1.0));
    }

    #[test]
    fn dark_and_light_differ_everywhere() {
        let pairs = [
            (text(true), text(false)),
            (text_secondary(true), text_secondary(false)),
            (field_fill(true), field_fill(false)),
            (hover_fill(true), hover_fill(false)),
            (pressed_fill(true), pressed_fill(false)),
            (press_plate(true), press_plate(false)),
            (separator(true), separator(false)),
            (running_dot(true, true), running_dot(false, true)),
            (placeholder_fill(true), placeholder_fill(false)),
        ];
        for (d, l) in pairs {
            assert_ne!(d, l);
        }
    }

    #[test]
    fn text_is_light_on_dark_and_dark_on_light() {
        assert_eq!(text(true).rgb, 0xFFFFFF);
        assert!(text(false).rgb < 0x404040);
    }

    #[test]
    fn the_search_field_is_white_at_ten_percent_on_the_dark_glass() {
        assert_eq!(field_fill(true), Tint::new(0xFFFFFF, 0.10));
    }

    #[test]
    fn pressing_is_stronger_than_hovering() {
        for dark in [true, false] {
            assert!(pressed_fill(dark).alpha > hover_fill(dark).alpha);
        }
    }

    #[test]
    fn the_press_plate_is_stronger_than_the_hover_plate_and_the_pressed_fill() {
        for dark in [true, false] {
            assert!(press_plate(dark).alpha > pressed_fill(dark).alpha);
            assert!(press_plate(dark).alpha > hover_fill(dark).alpha);
        }
        assert_eq!(Palette::of(true).press_plate(), press_plate(true));
    }

    #[test]
    fn the_app_in_front_has_a_wider_mark() {
        let (w0, h0) = running_dot_size(false);
        let (w1, h1) = running_dot_size(true);
        assert!(w1 > w0);
        assert_eq!(h0, h1);
        assert!(running_dot(true, true).alpha > running_dot(true, false).alpha);
    }

    #[test]
    fn a_tint_becomes_a_colour_with_its_opacity() {
        let h = Tint::new(0x1C1C1E, 0.72).hsla();
        assert!((h.a - 0.72).abs() < 1e-6);
    }

    #[test]
    fn a_palette_at_rest_is_the_plain_look_and_between_it_is_a_mix() {
        assert_eq!(Palette::of(true).text(), text(true));
        assert_eq!(Palette::of(false).text(), text(false));
        assert_eq!(Palette::of(true).fallback_fill(), fallback_fill(true));
        assert_eq!(Palette::of(false).running_dot(true), running_dot(false, true));
        let mid = Palette { mix: 0.5 }.text();
        let (d, l) = (text(true), text(false));
        assert!(mid.rgb > l.rgb && mid.rgb < d.rgb, "between the dark text colour and the light one: {:06x}", mid.rgb);
        assert!(mid.alpha > l.alpha.min(d.alpha) - 1e-6 && mid.alpha < d.alpha.max(l.alpha) + 1e-6);
    }

    #[test]
    fn mixing_tints_stays_inside_their_range() {
        let (a, b) = (Tint::new(0x000000, 0.0), Tint::new(0xFFFFFF, 1.0));
        assert_eq!(Tint::mix(a, b, 0.0), a);
        assert_eq!(Tint::mix(a, b, 1.0), b);
        assert_eq!(Tint::mix(a, b, 7.0), b, "beyond the ends is the end");
        assert_eq!(Tint::mix(a, b, -1.0), a);
        let m = Tint::mix(a, b, 0.5);
        assert_eq!(m.rgb, 0x808080);
        assert!((m.alpha - 0.5).abs() < 1e-6);
    }

    #[test]
    fn a_broken_scale_reads_as_one() {
        assert_eq!(Env::read(0.0).scale, 1.0);
        assert_eq!(Env::read(1.5).scale, 1.5);
    }

    #[test]
    fn the_dock_unit_is_the_scale_times_the_size_and_the_default_size_changes_nothing() {
        assert_eq!(Env::read(1.5).size, 1.0);
        assert_eq!(Env::read(1.5).unit(), 1.5);
        assert_eq!(Env::read_sized(1.0, 1.4).unit(), 1.4);
        assert!((Env::read_sized(1.5, 0.85).unit() - 1.275).abs() < 1e-6);
        assert_eq!(Env::read_sized(1.0, f32::NAN).size, 1.0, "a broken size reads as the default");
    }
}
