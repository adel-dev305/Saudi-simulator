// Prevents an additional console window on Windows 10 & Windows 11 in release builds
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    saudi_play_launcher_lib::run();
}
