#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> eframe::Result<()> {
    fluent_media_player::app::run_cli_and_gui()
}
