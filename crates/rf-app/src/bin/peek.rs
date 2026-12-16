#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Peek: Hızlı Bakış, MoonFiles'tan ayrı süreç.

fn main() {
    rf_app::look::app::main();
}
