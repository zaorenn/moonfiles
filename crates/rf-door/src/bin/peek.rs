#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Peek: the quick look, a process of its own beside MoonFiles.

fn main() {
    rf_door::open(b"peek_main\0");
}
