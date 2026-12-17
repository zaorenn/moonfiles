/// The libraries the program loads only when the first call into them is made (`/DELAYLOAD`), not while the process is made.
///
/// WHY. The program is linked against 50 libraries (Direct3D, DirectWrite, Media Foundation, GDI+, WinINet, UI Automation...), and the
/// loader maps and starts each of them before `main` runs, in every process of it. That was 12 of the 59 ms and a third of the CPU of
/// a start that only hands a folder to the running window and ends: most of those libraries are first used by the window itself, in
/// the process that stays. Only what the loader needs anyway (kernel32, ntdll) and what every early step calls (advapi32 for the
/// registry, user32, the random numbers of std) stays out of the list.
fn delay_load() {
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    const LIBRARIES: &[&str] = &[
        "oleaut32", "ws2_32", "netapi32", "version", "combase", "shell32", "ole32", "icuuc", "comctl32", "shlwapi", "userenv", "uiautomationcore", "bcrypt",
        "gdiplus", "gdi32", "api-ms-win-core-winrt-error-l1-1-0", "winmm", "api-ms-win-core-winrt-l1-1-0", "imm32", "api-ms-win-shcore-scaling-l1-1-1",
        "dwmapi", "dcomp", "dxgi", "d3d11", "dwrite", "pdh", "iphlpapi", "dxva2", "psapi", "wlanapi", "mpr", "powrprof", "d3dcompiler_47", "propsys",
        "oleacc", "mfplat", "setupapi", "cfgmgr32", "mf", "mfreadwrite", "wininet", "crypt32", "wintrust", "winhttp", "rstrtmgr", "secur32",
    ];
    println!("cargo:rustc-link-arg-cdylib=delayimp.lib");
    for dll in LIBRARIES {
        println!("cargo:rustc-link-arg-cdylib=/DELAYLOAD:{dll}.dll");
    }
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    delay_load();
}
