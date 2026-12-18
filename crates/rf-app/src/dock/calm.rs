//! Bağlama göre dock: what the moment is about stands out, the rest steps back. While a focus session runs in the launcher
//! (foolmoon_core::focus) the apps that pull away from it are drawn faint (still there, still a click away): games, chats and
//! films while working; chats and mail while presenting; nothing while gaming. While MoonGet downloads, the Downloads folder wears
//! the running mark. Pure: the dock asks for each icon as it draws it.

use foolmoon_core::focus::Mode;

/// How faint an app that steps back is drawn.
pub const FAINT: f32 = 0.38;

const PLAY: &[&str] = &[
    "steam", "epicgameslauncher", "battle.net", "riotclientservices", "leagueclient", "ubisoftconnect", "eadesktop", "gog galaxy",
    "galaxyclient", "minecraft", "roblox", "xbox", "netflix", "disney", "primevideo", "spotify", "vlc", "tiktok", "twitch",
];
const TALK: &[&str] = &["discord", "whatsapp", "telegram", "signal", "slack", "teams", "messenger", "skype", "zoom", "instagram"];
const MAIL: &[&str] = &["outlook", "thunderbird", "mail", "hxoutlook"];

/// The program's own name out of a dock key (an AppUserModelID or a program path), lower case, without folder or ".exe".
fn stem(key: &str) -> String {
    let k = key.to_ascii_lowercase();
    let last = k.rsplit(['\\', '/', '!']).next().unwrap_or(&k);
    last.trim_end_matches(".exe").to_string()
}

fn any_of(list: &[&str], key: &str, name: &str) -> bool {
    let (s, n) = (stem(key), name.to_ascii_lowercase());
    // the AppUserModelID of a store app is "Publisher.Name_hash!App": its middle names the app too
    let whole = key.to_ascii_lowercase();
    list.iter().any(|w| s.contains(w) || n.contains(w) || whole.contains(&format!(".{w}")))
}

/// Whether an app steps back now, for the kind of session running. One in front never does.
pub fn steps_back(mode: Option<Mode>, key: &str, name: &str, in_front: bool) -> bool {
    if in_front {
        return false;
    }
    match mode {
        Some(Mode::Work) => any_of(PLAY, key, name) || any_of(TALK, key, name),
        Some(Mode::Present) => any_of(TALK, key, name) || any_of(MAIL, key, name),
        Some(Mode::Game) | None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_of_focus_dims_its_own_distractions() {
        let steam = r"c:\program files (x86)\steam\steam.exe";
        let code = r"c:\users\me\appdata\local\programs\microsoft vs code\code.exe";
        let wa = "5319275a.whatsappdesktop_cv1g1gvanyjgm!app";
        assert!(steps_back(Some(Mode::Work), steam, "Steam", false));
        assert!(steps_back(Some(Mode::Work), wa, "WhatsApp", false));
        assert!(!steps_back(Some(Mode::Work), code, "Visual Studio Code", false));
        assert!(!steps_back(Some(Mode::Work), steam, "Steam", true), "the one in front is the one in use");
        assert!(!steps_back(Some(Mode::Game), steam, "Steam", false));
        assert!(steps_back(Some(Mode::Present), "microsoft.outlookforwindows_8wekyb3d8bbwe!microsoft.outlookforwindows", "Outlook", false));
        assert!(!steps_back(Some(Mode::Present), steam, "Steam", false));
        assert!(!steps_back(None, wa, "WhatsApp", false));
    }
}
