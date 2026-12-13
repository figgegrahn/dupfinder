use crate::deleter;
use crate::export;
use crate::model::{DeleteJob, DuplicateGroup, ScanMessage};
use crate::scanner;
use crate::settings::Settings;
use eframe::egui::{self, Color32, RichText};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, SystemTime};

pub fn human_size(b: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 { format!("{b} B") } else { format!("{v:.1} {}", U[i]) }
}

pub fn fmt_time(t: Option<SystemTime>) -> String {
    match t {
        Some(t) => chrono::DateTime::<chrono::Local>::from(t)
            .format("%Y-%m-%d %H:%M")
            .to_string(),
        None => "okänt datum".into(),
    }
}

// ---------- sortering och filtrering ----------

#[derive(Clone, Copy, PartialEq)]
enum SortKey {
    Reclaimable,
    FileSize,
    Copies,
    Path,
}

impl SortKey {
    const ALL: [SortKey; 4] = [SortKey::Reclaimable, SortKey::FileSize, SortKey::Copies, SortKey::Path];

    fn label(self) -> &'static str {
        match self {
            SortKey::Reclaimable => "Mest att frigöra",
            SortKey::FileSize => "Filstorlek",
            SortKey::Copies => "Antal kopior",
            SortKey::Path => "Sökväg (A–Ö)",
        }
    }
    fn id(self) -> &'static str {
        match self {
            SortKey::Reclaimable => "reclaimable",
            SortKey::FileSize => "size",
            SortKey::Copies => "copies",
            SortKey::Path => "path",
        }
    }
    fn from_id(s: &str) -> SortKey {
        SortKey::ALL.into_iter().find(|k| k.id() == s).unwrap_or(SortKey::Reclaimable)
    }
}

fn sort_groups(groups: &mut [DuplicateGroup], key: SortKey) {
    match key {
        SortKey::Reclaimable => groups.sort_by(|a, b| b.reclaimable().cmp(&a.reclaimable())),
        SortKey::FileSize => groups.sort_by(|a, b| b.size.cmp(&a.size)),
        SortKey::Copies => groups.sort_by(|a, b| b.files.len().cmp(&a.files.len())),
        SortKey::Path => groups.sort_by(|a, b| a.files[0].path.cmp(&b.files[0].path)),
    }
}

/// "jpg, .PNG pdf" -> ["jpg", "png", "pdf"]
fn parse_exts(s: &str) -> Vec<String> {
    s.split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .map(|e| e.trim().trim_start_matches('.').to_lowercase())
        .filter(|e| !e.is_empty())
        .collect()
}

/// En grupp visas om någon av dess filer har en vald filändelse (eller om filtret är tomt).
fn matches(g: &DuplicateGroup, exts: &[String]) -> bool {
    exts.is_empty()
        || g.files.iter().any(|f| {
            f.path
                .extension()
                .map(|e| exts.contains(&e.to_string_lossy().to_lowercase()))
                .unwrap_or(false)
        })
}

// ---------- appen ----------

pub struct DupApp {
    root: Option<PathBuf>,
    rx: Option<Receiver<ScanMessage>>,
    scanning: bool,
    deleting: bool,
    confirm: bool,
    verify: bool,
    include_cloud: bool,
    sort: SortKey,
    filter_ext: String,
    failures: Vec<(PathBuf, String)>,
    status: String,
    info: String,
    groups: Vec<DuplicateGroup>,
    searched: bool,
}

impl DupApp {
    pub fn new() -> Self {
        let s = Settings::load();
        Self {
            root: s.last_root,
            rx: None,
            scanning: false,
            deleting: false,
            confirm: false,
            verify: s.verify,
            include_cloud: s.include_cloud,
            sort: SortKey::from_id(&s.sort),
            filter_ext: String::new(),
            failures: Vec::new(),
            status: String::new(),
            info: String::new(),
            groups: Vec::new(),
            searched: false,
        }
    }

    fn save_settings(&self) {
        Settings {
            last_root: self.root.clone(),
            verify: self.verify,
            include_cloud: self.include_cloud,
            sort: self.sort.id().to_string(),
        }
        .save();
    }

    fn busy(&self) -> bool {
        self.scanning || self.deleting
    }

    fn start_delete(&mut self) {
        let exts = parse_exts(&self.filter_ext);
        let jobs: Vec<DeleteJob> = self
            .groups
            .iter()
            .filter(|g| matches(g, &exts) && g.marked_count() > 0)
            .filter_map(|g| {
                let ki = g.keep.iter().position(|k| *k)?;
                let victims = g
                    .files
                    .iter()
                    .zip(&g.keep)
                    .filter(|(_, k)| !**k)
                    .map(|(f, _)| f.path.clone())
                    .collect();
                Some(DeleteJob { size: g.size, keeper: g.files[ki].path.clone(), victims })
            })
            .collect();
        if jobs.is_empty() {
            return;
        }
        self.save_settings();
        let verify = self.verify;
        let (tx, rx) = channel();
        self.rx = Some(rx);
        self.deleting = true;
        self.failures.clear();
        self.info.clear();
        self.status = "Startar borttagning…".into();
        std::thread::spawn(move || {
            let rep = deleter::run(jobs, verify, &tx);
            let _ = tx.send(ScanMessage::DeleteDone(rep));
        });
    }

    fn start(&mut self) {
        let Some(root) = self.root.clone() else { return };
        self.save_settings();
        let (tx, rx) = channel();
        self.rx = Some(rx);
        self.scanning = true;
        self.searched = false;
        self.groups.clear();
        self.info.clear();
        self.failures.clear();
        self.status = "Startar…".into();
        let include_cloud = self.include_cloud;
        std::thread::spawn(move || {
            let (groups, skipped) = scanner::scan(&root, include_cloud, &tx);
            let _ = tx.send(ScanMessage::Done(groups, skipped));
        });
    }

    fn poll(&mut self) {
        let Some(rx) = &self.rx else { return };
        while let Ok(msg) = rx.try_recv() {
            match msg {
                ScanMessage::Progress(s) => self.status = s,
                ScanMessage::Done(mut g, skipped) => {
                    sort_groups(&mut g, self.sort);
                    self.groups = g;
                    self.scanning = false;
                    self.searched = true;
                    self.status = "Klart".into();
                    if skipped > 0 {
                        self.info = format!(
                            "{skipped} OneDrive-filer som bara finns i molnet hoppades över \
                             (annars hade de laddats ner). Du kan inkludera dem i en ny sökning."
                        );
                    }
                }
                ScanMessage::DeleteDone(rep) => {
                    let gone: HashSet<PathBuf> = rep.deleted.iter().cloned().collect();
                    for g in &mut self.groups {
                        g.remove_paths(&gone);
                    }
                    self.groups.retain(|g| g.files.len() > 1);
                    self.deleting = false;
                    self.status = "Klart".into();
                    self.info = format!(
                        "{} filer flyttades till papperskorgen ({} frigjort).{}",
                        rep.deleted.len(),
                        human_size(rep.freed),
                        if rep.failed.is_empty() {
                            String::new()
                        } else {
                            format!(" {} filer kunde inte tas bort, se nedan.", rep.failed.len())
                        }
                    );
                    self.failures = rep.failed;
                }
            }
        }
    }
}

impl eframe::App for DupApp {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        self.poll();
        if self.busy() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        let exts = parse_exts(&self.filter_ext);

        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(!self.busy(), egui::Button::new("Välj katalog…")).clicked() {
                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                        self.root = Some(p);
                    }
                }
                let can = self.root.is_some() && !self.busy();
                if ui.add_enabled(can, egui::Button::new("Starta sökning")).clicked() {
                    self.start();
                }
                if self.busy() {
                    ui.spinner();
                }
                ui.label(&self.status);
            });
            ui.label(match &self.root {
                Some(p) => format!("Katalog: {}", p.display()),
                None => "Ingen katalog vald".into(),
            });
            #[cfg(windows)]
            ui.checkbox(
                &mut self.include_cloud,
                "Inkludera OneDrive-filer som bara finns i molnet (de laddas ner vid sökning)",
            );
            ui.add_space(4.0);
            ui.label(
                "Filerna i varje grupp har exakt samma innehåll, men kan ha olika namn \
                 och ligga i olika mappar. Bocka ur \"Behåll\" för filer du vill ta bort; \
                 minst en fil per grupp behålls alltid.",
            );

            if !self.groups.is_empty() && !self.busy() {
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label("Filtyp:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.filter_ext)
                            .hint_text("t.ex. jpg, png, pdf")
                            .desired_width(150.0),
                    );
                    let mut resort = false;
                    egui::ComboBox::from_label("Sortera")
                        .selected_text(self.sort.label())
                        .show_ui(ui, |ui| {
                            for k in SortKey::ALL {
                                if ui.selectable_value(&mut self.sort, k, k.label()).changed() {
                                    resort = true;
                                }
                            }
                        });
                    if resort {
                        sort_groups(&mut self.groups, self.sort);
                        self.save_settings();
                    }
                    if ui.button("Exportera CSV…").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .set_file_name("dubbletter.csv")
                            .add_filter("CSV", &["csv"])
                            .save_file()
                        {
                            let vis: Vec<&DuplicateGroup> =
                                self.groups.iter().filter(|g| matches(g, &exts)).collect();
                            self.info = match export::write_csv(&path, &vis) {
                                Ok(()) => format!("Exporterade {} grupper till {}", vis.len(), path.display()),
                                Err(e) => format!("Kunde inte spara CSV: {e}"),
                            };
                        }
                    }
                });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.strong("Alla synliga grupper:");
                    if ui.button("Behåll nyaste").clicked() {
                        self.groups.iter_mut().filter(|g| matches(g, &exts)).for_each(|g| g.keep_newest());
                        self.info = "Nyaste filen behålls i varje synlig grupp.".into();
                    }
                    if ui.button("Behåll äldsta").clicked() {
                        self.groups.iter_mut().filter(|g| matches(g, &exts)).for_each(|g| g.keep_oldest());
                        self.info = "Äldsta filen behålls i varje synlig grupp.".into();
                    }
                    if ui.button("Behåll kortast sökväg").clicked() {
                        self.groups.iter_mut().filter(|g| matches(g, &exts)).for_each(|g| g.keep_shortest_path());
                        self.info = "Filen med kortast sökväg behålls i varje synlig grupp.".into();
                    }
                    if ui.button("Behåll en i vald mapp…").clicked() {
                        let mut dlg = rfd::FileDialog::new();
                        if let Some(r) = &self.root {
                            dlg = dlg.set_directory(r);
                        }
                        if let Some(dir) = dlg.pick_folder() {
                            let total = self.groups.iter().filter(|g| matches(g, &exts)).count();
                            let n = self
                                .groups
                                .iter_mut()
                                .filter(|g| matches(g, &exts))
                                .map(|g| g.keep_in_folder(&dir))
                                .filter(|ok| *ok)
                                .count();
                            self.info = format!(
                                "{n} av {total} synliga grupper har en fil i den mappen. \
                                 Övriga grupper är orörda."
                            );
                        }
                    }
                    if ui.button("Behåll alla").clicked() {
                        self.groups.iter_mut().filter(|g| matches(g, &exts)).for_each(|g| g.keep_all());
                        self.info = "Inget är markerat för borttagning i de synliga grupperna.".into();
                    }
                });
            }
            if !self.info.is_empty() {
                ui.weak(&self.info);
            }
            ui.add_space(6.0);
        });

        egui::TopBottomPanel::bottom("bottom").show(ctx, |ui| {
            let vis = self.groups.iter().filter(|g| matches(g, &exts));
            let (mut n, mut marked, mut bytes, mut rec) = (0usize, 0usize, 0u64, 0u64);
            for g in vis {
                n += 1;
                marked += g.marked_count();
                bytes += g.marked_bytes();
                rec += g.reclaimable();
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let hidden = self.groups.len() - n;
                ui.label(format!(
                    "{} grupper{}. {} filer markerade för borttagning, {} frigörs (max möjligt: {}).",
                    n,
                    if hidden > 0 { format!(" (+{hidden} dolda av filtret)") } else { String::new() },
                    marked,
                    human_size(bytes),
                    human_size(rec)
                ));
                let can = marked > 0 && !self.busy();
                if ui.add_enabled(can, egui::Button::new("Ta bort markerade")).clicked() {
                    self.confirm = true;
                }
            });
            ui.add_space(4.0);
        });

        if self.confirm {
            let vis = self.groups.iter().filter(|g| matches(g, &exts));
            let (mut marked, mut bytes) = (0usize, 0u64);
            for g in vis {
                marked += g.marked_count();
                bytes += g.marked_bytes();
            }
            let mut go = false;
            let mut cancel = false;
            egui::Window::new("Bekräfta borttagning")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(format!(
                        "{} filer ({}) flyttas till papperskorgen. \
                         I varje grupp behålls de filer du lämnat ibockade.",
                        marked,
                        human_size(bytes)
                    ));
                    ui.add_space(6.0);
                    ui.checkbox(
                        &mut self.verify,
                        "Jämför innehållet byte för byte med den behållna filen före borttagning (säkrast, men långsammare)",
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Avbryt").clicked() {
                            cancel = true;
                        }
                        if ui.button("Flytta till papperskorgen").clicked() {
                            go = true;
                        }
                    });
                });
            if cancel {
                self.confirm = false;
            }
            if go {
                self.confirm = false;
                self.start_delete();
            }
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            if !self.failures.is_empty() {
                egui::CollapsingHeader::new(
                    RichText::new(format!("{} filer kunde inte tas bort", self.failures.len()))
                        .color(Color32::from_rgb(200, 70, 70)),
                )
                .show(ui, |ui| {
                    for (p, e) in &self.failures {
                        ui.monospace(p.display().to_string());
                        ui.weak(e);
                    }
                });
            }
            if self.searched && self.groups.is_empty() {
                ui.label("Inga dubbletter hittades.");
            } else if !self.groups.is_empty() && !self.groups.iter().any(|g| matches(g, &exts)) {
                ui.label("Inga grupper matchar filtret.");
            }
            egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
                for g in self.groups.iter_mut().filter(|g| matches(g, &exts)) {
                    let mut title = format!(
                        "{} kopior × {}  (kan frigöra {})",
                        g.files.len(), human_size(g.size), human_size(g.reclaimable())
                    );
                    if g.marked_count() > 0 {
                        title.push_str(&format!("  –  {} markerade", g.marked_count()));
                    }
                    egui::CollapsingHeader::new(title).id_salt(g.hash.clone()).show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            if ui.small_button("Nyaste").clicked() { g.keep_newest(); }
                            if ui.small_button("Äldsta").clicked() { g.keep_oldest(); }
                            if ui.small_button("Kortast sökväg").clicked() { g.keep_shortest_path(); }
                            if ui.small_button("Behåll alla").clicked() { g.keep_all(); }
                        });
                        let kept = g.kept_count();
                        for (j, f) in g.files.iter().enumerate() {
                            let is_kept = g.keep[j];
                            // Sista kvarvarande fil kan inte bockas ur.
                            let locked = is_kept && kept == 1;
                            ui.horizontal_wrapped(|ui| {
                                let cb = egui::Checkbox::new(&mut g.keep[j], "Behåll");
                                ui.add_enabled(!locked, cb).on_disabled_hover_text(
                                    "Minst en fil i gruppen måste behållas",
                                );
                                let path = f.path.display().to_string();
                                if is_kept {
                                    ui.monospace(path);
                                } else {
                                    ui.label(
                                        RichText::new(path)
                                            .monospace()
                                            .strikethrough()
                                            .color(Color32::from_rgb(200, 70, 70)),
                                    );
                                }
                                ui.weak(fmt_time(f.modified));
                            });
                        }
                    });
                }
            });
        });
    }
}
