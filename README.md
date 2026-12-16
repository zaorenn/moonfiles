# MoonFiles

Ultra-fast Windows file manager built in Rust & GPUI for the **FoolMoon Ecosystem**.

Based on [gelenmedya/rustyfiles](https://github.com/gelenmedya/rustyfiles) (MIT License), streamlined and integrated with **FoolMoon Launcher**, **FoolMoon Notch**, and **FoolMoon Hub**:

- **Zero shell overlap:** Built-in `rf-launcher` / dock binary is excluded and `Alt+Space` hotkey is disabled by default so it never conflicts with FoolMoon Launcher.
- **Live Shared Theme Sync:** Automatically watches `%APPDATA%\FoolMoon\shared\theme.json` and syncs your active FoolMoon Studio accent & palette live.
- **Instant Launcher Search Bridge:** Serves `\\.\pipe\FoolMoon.Files.Search` so FoolMoon Launcher (`Alt+Space`) queries MoonFiles' multi-drive Rust index directly with zero duplicate indexing.
- **Full Power Preserved:** 0.1s 100k-file folders (`rf-core`), 10× faster RAR/7z/ZIP/ISO as folders (`rf-archive`), `Space` Quick Look (`rf-player` / `rustdecoder`), format conversion (`rf-convert`), and LAN sharing (`rf-nearby`).

## License

MIT License — original work Copyright (c) 2026 Özer Güzel (gelenmedya), MoonFiles modifications Copyright (c) 2026 zaorenn. See [LICENSE](LICENSE).
