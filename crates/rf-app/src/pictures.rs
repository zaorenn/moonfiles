//! Pictures of MoonFiles' own windows, drawn by the real renderer into files, with no window on the screen:
//!
//!     MOONFILES_PICTURES=<folder> cargo test -p rf-app --lib pictures -- --ignored
//!
//! One process draws one look (`MOONFILES_LOOK`, a material of `foolmoon_core::Material`, or "own"); the pages are every page below.
//! Settings and the shared folder are the test's own, so nothing of the user's is read or changed.

use std::sync::Arc;

use foolmoon_core::{Choice, Material, Theme};
use gpui_kit::{AppContext as _, Bounds, HeadlessAppContext, WindowBounds, point, px, size};
use rf_core::history::Location;

use crate::settings::{self, Settings};

#[test]
#[ignore]
fn pictures() {
    let out = std::path::PathBuf::from(std::env::var("MOONFILES_PICTURES").expect("MOONFILES_PICTURES"));
    let _ = std::fs::create_dir_all(&out);
    let tmp = std::env::temp_dir().join(format!("mf-pictures-{}", std::process::id()));
    unsafe {
        std::env::set_var("MOONFILES_CONFIG_DIR", tmp.join("config"));
        std::env::set_var("MOONFILES_MULTI_INSTANCE", "1");
        std::env::set_var("FOOLMOON_SHARED", tmp.join("shared"));
    }
    let look = std::env::var("MOONFILES_LOOK").unwrap_or_default();
    let material = Material::ALL.into_iter().find(|m| format!("{m:?}").eq_ignore_ascii_case(&look)).unwrap_or(Material::ALL[0]);
    Theme { choice: Choice { material, ..Default::default() }, name: format!("{material:?}"), ..Default::default() }.save().unwrap();
    crate::foolmoon_bridge::start();

    let sample = tmp.join("Projeler");
    for d in ["Fotoğraflar", "Müzik", "Tasarım", "Yazılar"] {
        std::fs::create_dir_all(sample.join(d)).unwrap();
    }
    for (f, n) in [("Bütçe 2026.xlsx", 48_200), ("Rapor son.pdf", 1_240_000), ("notlar.md", 2_100), ("arşiv.zip", 18_400_000), ("sunum.pptx", 5_600_000), ("main.rs", 12_800), ("kapak.png", 320_000)] {
        std::fs::write(sample.join(f), vec![0u8; n]).unwrap();
    }
    // a project with what its tools make again, for the disk map's page
    for d in ["Kod/app/target/debug", "Kod/app/src", "Kod/web/node_modules/react", "Kod/web/node_modules/lodash"] {
        std::fs::create_dir_all(sample.join(d)).unwrap();
    }
    for (f, n) in [("Kod/app/Cargo.toml", 400), ("Kod/app/target/debug/app.exe", 9_400_000), ("Kod/app/src/main.rs", 60_000), ("Kod/web/node_modules/react/index.js", 4_200_000), ("Kod/web/node_modules/lodash/lodash.js", 2_300_000), ("Kod/web/index.html", 30_000)] {
        std::fs::write(sample.join(f), vec![0u8; n]).unwrap();
    }

    let mut cx = HeadlessAppContext::with_platform(gpui_platform::current_text_system(), Arc::new(gpui_kit::assets::AllAssets), gpui_platform::current_headless_renderer);
    cx.allow_parking();
    cx.update(|cx| {
        gpui_kit::init(cx);
        let mut s = Settings::default();
        s.follow_foolmoon = look != "own";
        s.name_index = false;
        s.dock_enabled = false;
        s.apply_side_effects();
        cx.set_global(s);
        settings::apply_component_theme(cx);
        cx.set_global(crate::tags::load());
        cx.set_global(crate::stopped_drives::StoppedDrives::default());
        let ops = cx.new(crate::status_center::Ops::new);
        cx.set_global(crate::status_center::OpsGlobal(ops));
        crate::actions::rebind(cx);
        crate::keymap_editor::init(cx);
    });
    crate::background::try_activate_main_services();
    let name = if look.is_empty() { "moonstone".into() } else { look.to_lowercase() };
    for (page, at) in [("folder", Location::Path(sample.clone())), ("home", Location::Home), ("settings", Location::Settings), ("disk", Location::DiskUsage(sample.clone()))] {
        let (handle, _ws) = cx
            .update(|cx| crate::open_main_window_handle(Some(at).into(), None, Some(WindowBounds::Windowed(Bounds { origin: point(px(0.), px(0.)), size: size(px(1280.), px(800.)) })), cx))
            .expect("the window");
        for _ in 0..40 {
            cx.run_until_parked();
            cx.advance_clock(std::time::Duration::from_millis(50));
            std::thread::sleep(std::time::Duration::from_millis(15));
            let _ = cx.update_window(handle, |_, window, _| window.refresh());
        }
        cx.run_until_parked();
        let pic = cx.capture_screenshot(handle).expect("drawn");
        let (w, h) = (pic.size().width.0 as u32, pic.size().height.0 as u32);
        let mut px = pic.as_bytes().to_vec();
        // what is clear shows the desktop; here a plain one stands for it
        let dark = crate::settings::effective_dark();
        for p in px.chunks_exact_mut(4) {
            let a = p[3] as u32;
            let under = if dark { 0x24 } else { 0xE4 };
            let mut v = [p[2], p[1], p[0]].map(|c| (c as u32 + under * (255 - a) / 255).min(255) as u8);
            v.iter_mut().zip(p.iter_mut()).for_each(|(v, p)| *p = *v);
            p[3] = 255;
        }
        image::RgbaImage::from_raw(w, h, px).unwrap().save(out.join(format!("{name}-{page}.png"))).unwrap();
        let _ = cx.update_window(handle, |_, window, _| window.remove_window());
        cx.run_until_parked();
    }
    let _ = std::fs::remove_dir_all(&tmp);
}
