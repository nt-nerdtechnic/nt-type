// Prevents an extra console window on Windows in release. Does nothing on macOS.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    nt_type_lib::run()
}
