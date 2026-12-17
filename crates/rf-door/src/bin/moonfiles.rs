#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    rf_door::open(b"moonfiles_main\0");
}
