//! What an SFTP server's listing waits on (issue 1379), asked in the app's own dialogs: the server's key the first time it is met,
//! and a password when none of the user's keys was taken. Answered, the folder is listed again.

use gpui_kit::*;
use rf_win::sftp::Question;

use crate::folder_view::FolderView;
use crate::t;

pub fn ask(q: Question, view: WeakEntity<FolderView>, window: &mut Window, cx: &mut App) {
    match q {
        Question::UnknownKey { target, algorithm, fingerprint } => {
            // (OpenSSH's own question, in the app's words: the fingerprint is what the user can check with the server's owner)
            let msg = format!(
                "{}\n\n{algorithm}\n{fingerprint}\n\n{}",
                t!("MoonFiles {server} sunucusuna daha önce bağlanmadı ve onun gerçekten o sunucu olduğunu bilemez. Anahtarı:")
                    .replace("{server}", &target),
                t!("Yalnızca sunucunun parmak izi buysa güven. Güvenirsen ssh'nin yaptığı gibi known_hosts dosyasına eklenir."),
            );
            let answer = crate::prompt::ask(t!("Bu sunucuya güvenilsin mi?"), msg, window, cx);
            cx.spawn(async move |cx| {
                if !answer.await.unwrap_or(false) {
                    cancelled(&view, cx);
                    return;
                }
                // (with the fingerprint shown: a key met meanwhile by another listing of the same server is not the one answered for)
                let trusted = cx.background_spawn(async move { rf_win::sftp::trust(&target, &fingerprint) }).await;
                let _ = view.update(cx, |v, cx| match trusted {
                    Ok(()) => v.refresh(cx),
                    Err(e) => v.show_error(format!("known_hosts: {e}"), cx),
                });
            })
            .detach();
        }
        Question::Password { target, wrong, keys } => {
            use crate::prompt::{Button, Kind};
            // (with no key at all the user is not told that a key was refused, PR 1490)
            let msg = if wrong {
                t!("Parola kabul edilmedi. Yeniden dene.")
            } else if keys {
                t!("SSH anahtarlarının hiçbiri kabul edilmedi. Parola yalnızca bu bağlantıda kullanılır, kaydedilmez.")
            } else {
                t!("SSH aracısında ve .ssh klasöründe anahtar bulunamadı. Parola yalnızca bu bağlantıda kullanılır, kaydedilmez.")
            };
            // (the dialog put away without a password, by Cancel or Escape, drops `tx` with its buttons: the folder then says the
            // sign-in was cancelled, not that the server is still waiting, PR 1490)
            let (tx, rx) = futures::channel::oneshot::channel::<()>();
            let tx = std::rc::Rc::new(std::cell::Cell::new(Some(tx)));
            let on_ok = view.clone();
            crate::prompt::show_secret(
                format!("{} — {target}", t!("Parola")),
                Some(msg.to_string()),
                t!("Parola").to_string(),
                vec![
                    Button::new(t!("Tamam"), Kind::Primary, move |text, _, cx| {
                        let pw = text.unwrap_or_default();
                        if pw.is_empty() {
                            return Err(t!("Parola boş olamaz").to_string());
                        }
                        if let Some(tx) = tx.take() {
                            let _ = tx.send(());
                        }
                        rf_win::sftp::set_password(&target, pw);
                        let _ = on_ok.update(cx, |v, cx| v.refresh(cx));
                        Ok(())
                    }),
                    Button::cancel(),
                ],
                window,
                cx,
            );
            cx.spawn(async move |cx| {
                if rx.await.is_err() {
                    cancelled(&view, cx);
                }
            })
            .detach();
        }
    }
}

/// The folder of a question answered "no" or put away: it says so, in place of "waiting for an answer".
fn cancelled(view: &WeakEntity<FolderView>, cx: &mut AsyncApp) {
    let _ = view.update(cx, |v, cx| v.show_error(t!("Oturum açma iptal edildi. Yeniden denemek için yenile.").to_string(), cx));
}
