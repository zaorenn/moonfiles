//! How far the glass is behind its window while the window is dragged, read from what is really on the screen.
//!
//! A striped sheet lies on the screen and a pane of clear, unbent glass is moved over it, as a hand would. The glass shows the sheet where
//! it was drawn for; when that is not where the window is now, the stripes in it are off by exactly that much. So the number needs no
//! clock and trusts nothing the engine says about itself.
//!
//!   cargo run --release --example glass_drag_check -- [x y] [px per second] [seconds]
#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    win::run()
}

#[cfg(windows)]
mod win {
    use rf_glass::{GlassOptions, GlassState, Material};
    use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering::Relaxed};
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
    use windows::Win32::Graphics::Direct3D11::*;
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_OUTDUPL_FRAME_INFO, IDXGIFactory1, IDXGIOutput1};
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::{Interface, w};

    const W: i32 = 1500;
    const H: i32 = 420;
    /// The pane, and the part of the sheet it never leaves while it goes to and fro: that part is read.
    const PW: i32 = 900;
    const READ: i32 = 220;

    static STOP: AtomicBool = AtomicBool::new(false);
    static MOVES: AtomicU32 = AtomicU32::new(0);
    /// Which way the pane goes: 1 or -1.
    static WAY: AtomicI32 = AtomicI32::new(1);

    unsafe extern "system" fn proc(h: HWND, m: u32, a: WPARAM, l: LPARAM) -> LRESULT {
        unsafe {
            if m == WM_PAINT && GetWindowLongPtrW(h, GWLP_USERDATA) == 1 {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                for x in 0..W {
                    let v = (x % 256) as u32;
                    let b = CreateSolidBrush(COLORREF(v | v << 8 | v << 16));
                    FillRect(dc, &RECT { left: x, top: 0, right: x + 1, bottom: H }, b);
                    let _ = DeleteObject(b.into());
                }
                let _ = EndPaint(h, &ps);
                return LRESULT(0);
            }
            DefWindowProcW(h, m, a, l)
        }
    }

    fn pump() {
        unsafe {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
        }
    }

    pub fn run() {
        let a: Vec<f64> = std::env::args().skip(1).filter_map(|s| s.parse().ok()).collect();
        let (x0, y0) = (*a.first().unwrap_or(&100.) as i32, *a.get(1).unwrap_or(&100.) as i32);
        let (speed, secs) = (*a.get(2).unwrap_or(&1500.), *a.get(3).unwrap_or(&4.));
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let inst = GetModuleHandleW(None).unwrap();
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst.into(), lpszClassName: w!("rf-drag"), ..Default::default() });
            let make = |ex: WINDOW_EX_STYLE, x, y, w, h| CreateWindowExW(ex | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, w!("rf-drag"), w!("drag check"), WS_POPUP, x, y, w, h, None, None, Some(inst.into()), None).unwrap();
            let sheet = make(WINDOW_EX_STYLE(0), x0, y0, W, H);
            SetWindowLongPtrW(sheet, GWLP_USERDATA, 1);
            let _ = ShowWindow(sheet, SW_SHOWNOACTIVATE);
            pump();
            let room = (PW - READ) / 2 - 40;
            let (home, top) = (x0 + (W - PW) / 2, y0 + 60);
            let pane = make(WS_EX_NOREDIRECTIONBITMAP, home, top, PW, 300);
            let _ = ShowWindow(pane, SW_SHOWNOACTIVATE);
            let k = pane.0 as isize;
            rf_glass::set_material(Some(k), Some(Material { sigma: 1., saturate: 1., gain: 1., lift: 0., tint: [0.; 3], density: 0., refract: 0., fringe: 0., reflect: 0., angle: 315., round: 12. }));
            assert!(rf_glass::attach_with(k, GlassOptions::window(true)), "no glass here");
            let t = Instant::now();
            while rf_glass::state(k) != GlassState::Running && t.elapsed() < Duration::from_secs(8) {
                pump();
                std::thread::sleep(Duration::from_millis(10));
            }
            let t = Instant::now();
            while t.elapsed() < Duration::from_millis(700) {
                pump();
                std::thread::sleep(Duration::from_millis(5));
            }

            let reader = std::thread::spawn(move || read(x0, x0 + (W - READ) / 2, top + 150));
            let _ = SendMessageW(pane, WM_ENTERSIZEMOVE, None, None);
            let (t, mut worst) = (Instant::now(), Duration::ZERO);
            let mut last = home;
            while t.elapsed().as_secs_f64() < secs {
                // to and fro at an even speed
                let leg = 2. * room as f64;
                let d = (t.elapsed().as_secs_f64() * speed + leg / 2.) % (2. * leg);
                let x = home + (if d < leg { d } else { 2. * leg - d } - leg / 2.) as i32;
                if x != last {
                    WAY.store((x - last).signum(), Relaxed);
                    last = x;
                    let one = Instant::now();
                    let _ = SetWindowPos(pane, None, x, top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                    worst = worst.max(one.elapsed());
                    MOVES.fetch_add(1, Relaxed);
                }
                pump();
                // a hand's mouse says something about every millisecond
                let s = Instant::now();
                while s.elapsed() < Duration::from_millis(1) {
                    std::thread::yield_now();
                }
            }
            let _ = SendMessageW(pane, WM_EXITSIZEMOVE, None, None);
            STOP.store(true, Relaxed);
            let mut off = reader.join().unwrap();
            println!("{:.0} moves a second, the slowest took {:.1} ms; {} pictures a second read", MOVES.load(Relaxed) as f64 / secs, worst.as_secs_f64() * 1e3, (off.len() as f64 / secs) as u32);
            off.sort_unstable();
            let at = |q: f64| off.get(((off.len() - 1) as f64 * q) as usize).copied().unwrap_or(-1);
            let ms = |px: i32| px as f64 / speed * 1e3;
            println!("the glass is behind by (less than 0: ahead): 1 of 10 {} px, half the time {} px ({:.1} ms), 9 of 10 {} px ({:.1} ms), 99 of 100 {} px ({:.1} ms)", at(0.1), at(0.5), ms(at(0.5)), at(0.9), ms(at(0.9)), at(0.99), ms(at(0.99)));
            rf_glass::detach(k);
            std::thread::sleep(Duration::from_millis(100));
            let _ = DestroyWindow(pane);
            let _ = DestroyWindow(sheet);
        }
    }

    /// Takes every picture Windows composes for the screen and says how far the stripes in the pane are off.
    fn read(sheet: i32, x: i32, y: i32) -> Vec<i32> {
        let mut out = vec![];
        unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1().unwrap();
            let (adapter, output, at) = (0..)
                .map_while(|a| factory.EnumAdapters1(a).ok())
                .flat_map(|a| (0..).map_while(move |o| a.EnumOutputs(o).ok().map(|o| (a.clone(), o))))
                .find_map(|(a, o)| {
                    let r = o.GetDesc().ok()?.DesktopCoordinates;
                    (x >= r.left && x < r.right && y >= r.top && y < r.bottom).then_some((a, o, r))
                })
                .expect("no screen there");
            let (mut dev, mut ctx) = (None, None);
            D3D11CreateDevice(&adapter, D3D_DRIVER_TYPE_UNKNOWN, Default::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx)).unwrap();
            let (dev, ctx) = (dev.unwrap(), ctx.unwrap());
            let dup = output.cast::<IDXGIOutput1>().unwrap().DuplicateOutput(&dev).expect("the screen cannot be read");
            let d = D3D11_TEXTURE2D_DESC { Width: READ as u32, Height: 1, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_STAGING, BindFlags: 0, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, MiscFlags: 0 };
            let mut line = None;
            dev.CreateTexture2D(&d, None, Some(&mut line)).unwrap();
            let line = line.unwrap();
            let (px, py) = ((x - at.left) as u32, (y - at.top) as u32);
            while !STOP.load(Relaxed) {
                let (mut info, mut res) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
                if dup.AcquireNextFrame(50, &mut info, &mut res).is_err() {
                    continue;
                }
                let way = WAY.load(Relaxed);
                if info.LastPresentTime != 0 {
                    let tex: ID3D11Texture2D = res.unwrap().cast().unwrap();
                    ctx.CopySubresourceRegion(&line, 0, 0, 0, 0, &tex, 0, Some(&D3D11_BOX { left: px, top: py, front: 0, right: px + READ as u32, bottom: py + 1, back: 1 }));
                    let mut m = D3D11_MAPPED_SUBRESOURCE::default();
                    ctx.Map(&line, 0, D3D11_MAP_READ, 0, Some(&mut m)).unwrap();
                    let seen = std::slice::from_raw_parts(m.pData as *const u32, READ as usize);
                    // the middle one of all the differences: the few points at a stripe's jump say nothing
                    let mut d: Vec<i32> = (0..READ).map(|i| (((x + i - sheet) - ((seen[i as usize] >> 8) & 255) as i32 + 128).rem_euclid(256) - 128) * way).collect();
                    ctx.Unmap(&line, 0);
                    d.sort_unstable();
                    out.push(d[d.len() / 2]);
                }
                let _ = dup.ReleaseFrame();
            }
        }
        out
    }
}
