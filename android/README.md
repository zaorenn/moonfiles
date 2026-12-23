# Moon Bridge for Android

The phone's side of FoolMoon: the phone and the PC side by side, over the home network, with no account and no server in between.

| | |
| --- | --- |
| **Notifications** | They show in the PC's notch, with the app's own icon. Answer them, press their buttons or put them away from there; a call can be taken or turned down. Per app, and not while the phone is in your hand if you like. |
| **Files** | Send from the gallery, the file picker or any app's share sheet; what the PC sends lands in Downloads, with a card that opens it. |
| **Clipboard** | Both ways: from the app, a quick-settings tile or the home-screen widget. |
| **Remote** | Touchpad (two fingers scroll, a long press drags), keyboard, sound wheel, and a slide clicker with a timer that also listens to the volume keys. The PC allows it first, in FoolMoon ▸ Settings ▸ Devices. |
| **Find it** | The PC makes the phone ring, silent mode or not. |
| **What plays** | The phone's music shows in the notch and is paused or skipped from there. |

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
