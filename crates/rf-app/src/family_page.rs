//! Settings › FoolMoon: whether MoonFiles wears what was chosen in the launcher, and the other FoolMoon apps it works with.

use gpui_kit::assets::IconName as L;
use gpui_kit::component::h_flex;
use gpui_kit::*;

use crate::addons;
use crate::settings::{self, Settings};
use crate::settings_view::{button, card, section, sw, switch};
use crate::t;
use crate::theme::Palette;

/// (id, name, icon, what it does for MoonFiles)
fn family() -> [(&'static str, &'static str, L, &'static str); 4] {
    [
        (crate::moonget::ID, "MoonGet", L::CloudDownload, t!("İndirmeler: bir dosyayı birçok bağlantıyla indirir, kaldığı yerden sürdürür. İndirilenler MoonFiles'ın içinde listelenir.")),
        ("moontask", "MoonTask", L::Activity, t!("Çalışan programlar, işlemci, bellek ve diskler.")),
        ("moonterm", "MoonTerm", L::SquareTerminal, t!("Terminal: \"Terminalde aç\" komutu klasörü onda açabilir.")),
        ("moonbrowser", "MoonBrowser", L::Globe, t!("Firefox tabanlı tarayıcı.")),
    ]
}

pub fn page(p: &Palette, cx: &mut App) -> Vec<AnyElement> {
    let s = cx.global::<Settings>().clone();
    let follow_text = match crate::foolmoon_bridge::theme_name() {
        Some(name) => t!("Renkler, malzeme ve ışık launcher'da seçilir; değişince pencereler anında uyar. Şu an: {v}").replace("{v}", &name),
        None => t!("FoolMoon'da bir görünüm seçilince MoonFiles onu giyer.").to_string(),
    };
    let mut out = vec![
        card(p, L::Moon, t!("FoolMoon'un görünümünü izle"), Some(&follow_text), sw("follow-foolmoon", p, s.follow_foolmoon, |s, v| s.follow_foolmoon = v)),
        card(
            p,
            L::Package,
            t!("Uygulamalar ve güncellemeler"),
            Some(t!("Bütün FoolMoon uygulamaları launcher'ın Uygulamalar sayfasından kurulur, güncellenir ve kaldırılır.")),
            button("open-apps", p, t!("Sayfayı aç"), |_, _| open_page()),
        ),
        section(p, t!("Birlikte çalışanlar")),
    ];
    for (id, name, icon, what) in family() {
        let here = addons::installed(id);
        let desc = match &here {
            Some(a) => format!("{} · {what}", a.version),
            None => what.to_string(),
        };
        let exe = here.map(|a| a.exe);
        let control = button(SharedString::from(format!("fam-{id}")), p, if exe.is_some() { t!("Aç") } else { t!("Kur") }, move |_, _| match exe.clone() {
            Some(exe) => {
                std::thread::spawn(move || {
                    let _ = rf_win::shell::open(&exe);
                });
            }
            None => open_page(),
        });
        out.push(card(p, icon, name, Some(&desc), control));
    }
    if addons::installed(crate::moonget::ID).is_some() || crate::settings_view::collecting() {
        out.push(section(p, t!("MoonGet ayarları")));
        out.push(download_folder_card(p, cx));
        let own = s.hd_own_window;
        out.push(card(
            p,
            L::PictureInPicture2,
            t!("İndirilenler ayrı pencerede açılsın"),
            Some(t!("Kenar çubuğundaki MoonGet satırı, sayfayı sekme yerine kendi penceresinde açar")),
            switch("hd-own-window", p, own, move |_, cx| settings::update(cx, |s| s.hd_own_window = !own)),
        ));
    }
    out
}

pub fn open_page() {
    std::thread::spawn(crate::installer::open_apps_page);
}

/// MoonGet's folder for what the browsers hand it (MoonGet issues 1 and 3). The browser's helper reads it from
/// `host.json`, written again at each change, so it holds from the next download on.
fn download_folder_card(p: &Palette, cx: &mut App) -> AnyElement {
    let s = cx.global::<Settings>();
    let custom = !s.hd_downloads.trim().is_empty();
    let shown = crate::moonget::download_folder(s).map(|d| d.display().to_string()).unwrap_or_default();
    let write_host = |cx: &mut App| {
        // (off this thread: the registration waits a moment for the app's own)
        let now = cx.global::<Settings>().clone();
        cx.background_spawn(async move { crate::moonget::register_host_with(&now) }).detach();
    };
    card(
        p,
        L::FolderDown,
        t!("İndirme klasörü"),
        Some(shown.as_str()),
        h_flex()
            .gap_2()
            .children(custom.then(|| {
                button("hd-downloads-reset", p, t!("Varsayılan"), move |_, cx| {
                    settings::update(cx, |s| s.hd_downloads.clear());
                    write_host(cx);
                })
            }))
            .child(button("hd-downloads", p, t!("Değiştir…"), move |_, cx| {
                let (tx, rx) = futures::channel::oneshot::channel::<Option<std::path::PathBuf>>();
                let title = t!("İndirmelerin klasörünü seçin");
                rf_win::sta::run(move |owner| {
                    let _ = tx.send(rf_win::dialogs::pick(owner, title, rf_win::dialogs::Pick::Folder));
                });
                cx.spawn(async move |cx| {
                    if let Ok(Some(path)) = rx.await {
                        let _ = cx.update(|cx| {
                            settings::update(cx, |s| s.hd_downloads = path.to_string_lossy().into_owned());
                            write_host(cx);
                        });
                    }
                })
                .detach();
            }))
            .into_any_element(),
    )
}
