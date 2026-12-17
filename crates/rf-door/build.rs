/// A debug build gets a main-thread stack of 8 MB instead of the linker's 1 MB.
///
/// WHY (issue 3304). Unoptimized, three frames of the first render (`Workspace::render` and the sidebar's two) take about 0.9 MB
/// between them, so the debug program overflowed its stack while drawing the first frame and ended before a window showed: the
/// command in AGENTS.md for trying a change did nothing. It is not a recursion, and the optimized builds keep those frames small,
/// so they are left as they are.
fn debug_stack() {
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") && std::env::var("OPT_LEVEL").as_deref() == Ok("0") {
        println!("cargo:rustc-link-arg-bin=moonfiles=/STACK:8388608");
    }
}

fn main() {
    debug_stack();
    println!("cargo:rerun-if-changed=moonfiles.rc");
    println!("cargo:rerun-if-changed=peek.rc");
    println!("cargo:rerun-if-changed=../rf-app/assets/moonfiles.ico");
    println!("cargo:rerun-if-changed=../rf-app/assets/peek.ico");
    // each exe gets its own name (Windows shows FileDescription in Open with / Task Manager)
    // The .rc files say 0.1.0 as a placeholder: the version resource (Task Manager, Properties →
    // Details, Apps & features) gets the crate's real version, written into a copy in OUT_DIR.
    #[cfg(windows)]
    {
        let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
        let dir = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
        let ver = std::env::var("CARGO_PKG_VERSION").unwrap();
        let nums: Vec<u32> = ver.split(['.', '-', '+']).take(3).map(|p| p.parse().unwrap_or(0)).collect();
        let commas = format!("{},{},{},0", nums.first().unwrap_or(&0), nums.get(1).unwrap_or(&0), nums.get(2).unwrap_or(&0));
        let out_assets = out.join("assets");
        let _ = std::fs::create_dir_all(&out_assets);
        let _ = std::fs::copy(dir.join("../rf-app/assets/moonfiles.ico"), out_assets.join("moonfiles.ico"));
        let _ = std::fs::copy(dir.join("../rf-app/assets/peek.ico"), out_assets.join("peek.ico"));
        for (rc, bin) in [("moonfiles.rc", "moonfiles"), ("peek.rc", "peek")] {
            let text = std::fs::read_to_string(dir.join(rc)).expect("read .rc")
                .replace("0,1,0,0", &commas)
                .replace("\"0.1.0\"", &format!("\"{ver}\""));
            let copy = out.join(rc);
            std::fs::write(&copy, text).expect("write .rc");
            embed_resource::compile_for(&copy, [bin], embed_resource::NONE).manifest_optional().expect("embed resources");
        }
    }
}
