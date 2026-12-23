# Moon Bridge for Android

The phone's side of FoolMoon: the phone and the PC side by side, over the home network, with no account and no server in between.

| | |
| --- | --- |
| **Notifications** | They show in the PC's notch, with the app's own icon. Answer them, press their buttons or put them away from there; a call can be taken or turned down. Per app, and not while the phone is in your hand if you like. |
| **Files** | Send from the gallery, the file picker or any app's share sheet; what the PC sends lands in Downloads, with a card that opens it. |
| **Clipboard** | Both ways: from the app, a quick-settings tile or the home-screen widget. |
| **Remote** | Touchpad (two fingers scroll, a long press drags), keyboard, sound wheel, and a slide clicker with a timer that also listens to the volume keys. The PC allows it first, in FoolMoon ▸ Settings ▸ Devices. |
| **Find it** | The PC makes the phone ring, silent mode or not. |
| **What plays** | The phone's music shows in the notch with its cover, and the PC's on the phone and its lock screen; each is paused or skipped from the other. |
| **Tell Moon** | Write or say what the PC should do; Moon does it there and answers here. If it needs your leave, it asks on the phone. |
| **News** | While nobody is at the PC: a timer that rang, a download that came, a call you missed, a task Moon finished. |
| **New photos** | Photos and screenshots go to the PC by themselves on Wi-Fi, if you turn that on. Older ones stay. |
| **Look** | The app wears the PC's own colours and changes with them; or night, black and day. |

## Connecting

FoolMoon ▸ Settings ▸ Devices shows a code. Point the phone's camera at it, check that both screens show the same six digits, done. From then on
the two know each other by their keys: another device that takes the same name or address is turned away. Everything between them goes over
QUIC with TLS 1.3; the protocol is written down in [docs/nearby-protocol.md](../docs/nearby-protocol.md).

## Building

JDK 17, the Android SDK (platform 35) with its NDK, and Rust with the two Android targets:

```powershell
rustup target add aarch64-linux-android x86_64-linux-android
node android/build-core.mjs
cd android
gradle assembleRelease
```

`build-core.mjs` turns [crates/rf-nearby-mobile](../crates/rf-nearby-mobile) into the library the app talks to (JSON in, JSON out). The release APK
comes out unsigned; sign it with your own key. Android 8 or later.

There is a small computer to try the app against, without FoolMoon: `cargo run -p rf-nearby-mobile --example pc`. It listens on this PC alone
unless started with `--lan`.
