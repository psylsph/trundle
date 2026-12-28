// Prevents an extra console window on Windows in release (§11 packaging).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    ride_desktop_lib::run()
}
