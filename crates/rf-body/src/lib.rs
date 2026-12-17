//! MoonFiles and Peek are one body of code with two ways in. As two programs each held a copy of all of it (87 and 89 MB), so the
//! disk had it twice and, with both running, so had the memory. Here it is once: `moonfiles.exe` and `peek.exe` (crates/rf-door) are
//! small doors that load this library and call their way in, and Windows shares its pages between them.

#[unsafe(no_mangle)]
pub extern "C" fn moonfiles_main() {
    rf_app::main();
}

#[unsafe(no_mangle)]
pub extern "C" fn peek_main() {
    rf_app::look::app::main();
}
