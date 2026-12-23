//! The paired phone as this PC's touchpad and keyboard, or the mouse and keyboard of the PC beside this one: what their events press here. Each call is one `SendInput`; a window of a higher
//! integrity level does not take it (Windows' own rule), and nothing here works around that.

use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSE_EVENT_FLAGS, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, MOUSEINPUT, SendInput, VIRTUAL_KEY,
};

fn mouse(dx: i32, dy: i32, data: i32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dy, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: 0 } } }
}

fn key(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 } } }
}

fn send(inputs: &[INPUT]) {
    if !inputs.is_empty() {
        unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
    }
}

/// Moves the pointer by so many pixels, from where it is. (Not a relative mouse event: Windows would speed that up by the user's
/// mouse setting a second time, after the phone's own.)
pub fn move_by(dx: i32, dy: i32) {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN};
    use windows::Win32::UI::Input::KeyboardAndMouse::{MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_VIRTUALDESK};
    if dx == 0 && dy == 0 {
        return;
    }
    let mut p = POINT::default();
    unsafe {
        if GetCursorPos(&mut p).is_err() {
            return;
        }
        let (x0, y0, w, h) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
        let (x, y) = (absolute(p.x + dx, x0, w), absolute(p.y + dy, y0, h));
        send(&[mouse(x, y, 0, MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK)]);
    }
}

/// A pixel of the desktop (all screens: from `start`, `size` wide) as `SendInput` counts it (0 to 65535), so that it comes back to
/// the same pixel. Pure.
pub fn absolute(at: i32, start: i32, size: i32) -> i32 {
    if size <= 1 {
        return 0;
    }
    let p = i64::from((at - start).clamp(0, size - 1));
    ((p * 65536 + 32768) / i64::from(size)) as i32
}

/// Turns the wheel by `x` and `y` units (120: one notch; upwards and to the right).
pub fn wheel(x: i32, y: i32) {
    let mut v = Vec::with_capacity(2);
    if y != 0 {
        v.push(mouse(0, 0, y, MOUSEEVENTF_WHEEL));
    }
    if x != 0 {
        v.push(mouse(0, 0, x, MOUSEEVENTF_HWHEEL));
    }
    send(&v);
}

/// What a key of the PC beside this one carries (`dwExtraInfo`), so that the family's own keyboard hooks take it as typed: the
/// Windows key opens FoolMoon there too, and Alt+Tab its switcher. FoolMoon knows the same number (`winkey.rs`).
pub const TYPED_BESIDE: usize = 0x464D_4B42;

/// Presses or lets go of a key as another PC's keyboard gave it.
pub fn code(vk: u16, scan: u16, ext: bool, down: bool) {
    let mut f = if down { KEYBD_EVENT_FLAGS(0) } else { KEYEVENTF_KEYUP };
    if ext {
        f |= KEYEVENTF_EXTENDEDKEY;
    }
    let mut k = key(vk, scan, f);
    k.Anonymous.ki.dwExtraInfo = TYPED_BESIDE;
    send(&[k]);
}

/// Presses or lets go of a mouse button ("left", "right", "middle", and "x1" and "x2" at its side). With the user's buttons swapped, "left" stays the main one.
pub fn button(name: &str, down: bool) {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SWAPBUTTON};
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    if let Some(n) = ["x1", "x2"].iter().position(|x| *x == name) {
        return send(&[mouse(0, 0, n as i32 + 1, if down { MOUSEEVENTF_XDOWN } else { MOUSEEVENTF_XUP })]);
    }
    let flags = match (name, swapped, down) {
        ("left", false, true) | ("right", true, true) => MOUSEEVENTF_LEFTDOWN,
        ("left", false, false) | ("right", true, false) => MOUSEEVENTF_LEFTUP,
        ("right", false, true) | ("left", true, true) => MOUSEEVENTF_RIGHTDOWN,
        ("right", false, false) | ("left", true, false) => MOUSEEVENTF_RIGHTUP,
        ("middle", _, true) => MOUSEEVENTF_MIDDLEDOWN,
        ("middle", _, false) => MOUSEEVENTF_MIDDLEUP,
        _ => return,
    };
    send(&[mouse(0, 0, 0, flags)]);
}

/// Types `text` as it is, whatever the keyboard's layout; a line break is Enter.
pub fn text(text: &str) {
    let mut v = Vec::new();
    for c in text.chars() {
        if c == '\n' {
            v.extend([key(0x0D, 0, KEYBD_EVENT_FLAGS(0)), key(0x0D, 0, KEYEVENTF_KEYUP)]);
            continue;
        }
        if c.is_control() {
            continue;
        }
        let mut b = [0u16; 2];
        for u in c.encode_utf16(&mut b) {
            v.extend([key(0, *u, KEYEVENTF_UNICODE), key(0, *u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)]);
        }
    }
    send(&v);
}

/// The virtual key of a key's name, and whether it is an "extended" one. Pure.
pub fn vk_of(name: &str) -> Option<(u16, bool)> {
    Some(match name {
        "enter" => (0x0D, false),
        "backspace" => (0x08, false),
        "escape" => (0x1B, false),
        "tab" => (0x09, false),
        "space" => (0x20, false),
        "left" => (0x25, true),
        "up" => (0x26, true),
        "right" => (0x27, true),
        "down" => (0x28, true),
        "home" => (0x24, true),
        "end" => (0x23, true),
        "page_up" => (0x21, true),
        "page_down" => (0x22, true),
        "delete" => (0x2E, true),
        "win" => (0x5B, true),
        _ => return None,
    })
}

/// Presses and lets go of a key by its name.
pub fn press(name: &str) {
    let Some((vk, extended)) = vk_of(name) else { return };
    let e = if extended { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) };
    send(&[key(vk, 0, e), key(vk, 0, e | KEYEVENTF_KEYUP)]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pixel_comes_back_to_itself_on_any_desktop() {
        for (start, size) in [(0, 1920), (0, 2560), (-1920, 4480), (0, 1080), (-300, 3840)] {
            for at in [start, start + 1, start + size / 3, start + size - 1] {
                let a = i64::from(absolute(at, start, size));
                assert!((0..=65535).contains(&a));
                // (how Windows turns it back)
                assert_eq!((a * i64::from(size) / 65536) as i32 + start, at, "{start} {size} {at}");
            }
            assert_eq!(absolute(start - 50, start, size), absolute(start, start, size), "it stays on the desktop");
        }
    }
}
