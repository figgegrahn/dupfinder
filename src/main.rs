#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod deleter;
mod export;
mod hasher;
mod model;
mod scanner;
mod settings;
mod ui;

use std::path::Path;
use std::sync::mpsc::channel;

fn main() -> eframe::Result<()> {
    // Steg 1: kommandoradsläge, t.ex. `dupfinder ~/OneDrive`
    if let Some(dir) = std::env::args().nth(1) {
        let (tx, _rx) = channel();
        let (groups, skipped) = scanner::scan(Path::new(&dir), false, &tx);
        if skipped > 0 {
            println!("{skipped} molnplatshållare hoppades över");
        }
        for g in &groups {
            println!("\n{} kopior, {} vardera ({})", g.files.len(), ui::human_size(g.size), &g.hash[..12]);
            for f in &g.files {
                println!("  {}", f.path.display());
            }
        }
        println!("\n{} grupper", groups.len());
        return Ok(());
    }

    // Steg 2: grafiskt läge
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default().with_inner_size([900.0, 650.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Dubblettsökare",
        options,
        Box::new(|_cc| Ok(Box::new(ui::DupApp::new()))),
    )
}
