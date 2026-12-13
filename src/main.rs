#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod deleter;
mod export;
mod hasher;
mod i18n;
mod model;
mod scanner;
mod settings;
mod ui;

use std::path::Path;
use std::sync::mpsc::channel;

fn main() -> eframe::Result<()> {
    // Steg 1: kommandoradsläge, t.ex. `dupfinder ~/OneDrive`
    if let Some(dir) = std::env::args().nth(1) {
        let settings = settings::Settings::load();
        let lang = i18n::LangPref::from_id(&settings.lang).resolve(i18n::Lang::detect());
        let (tx, _rx) = channel();
        let (groups, skipped) = scanner::scan(Path::new(&dir), false, &tx);
        if skipped > 0 {
            println!(
                "{}",
                match lang {
                    i18n::Lang::Sv => format!("{skipped} molnplatshållare hoppades över"),
                    i18n::Lang::En => format!("{skipped} cloud placeholders were skipped"),
                }
            );
        }
        for g in &groups {
            let size = ui::human_size(g.size);
            let (n, h) = (g.files.len(), &g.hash[..12]);
            println!(
                "\n{}",
                match lang {
                    i18n::Lang::Sv => format!("{n} kopior, {size} vardera ({h})"),
                    i18n::Lang::En => format!("{n} copies, {size} each ({h})"),
                }
            );
            for f in &g.files {
                println!("  {}", f.path.display());
            }
        }
        println!("\n{}", lang.groups(groups.len()));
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
        Box::new(|cc| {
            // Följ systemets ljusa/mörka tema, även om det ändras medan programmet körs.
            cc.egui_ctx.set_theme(eframe::egui::ThemePreference::System);
            Ok(Box::new(ui::DupApp::new()))
        }),
    )
}
