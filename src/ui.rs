use crate::deleter;
use crate::export;
use crate::i18n::{DeleteError, Info, Lang, LangPref, Status};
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

pub fn fmt_time(t: Option<SystemTime>, lang: Lang) -> String {
    match t {
        Some(t) => chrono::DateTime::<chrono::Local>::from(t)
            .format("%Y-%m-%d %H:%M")
            .to_string(),
        None => lang.pick("okänt datum", "unknown date").into(),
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

    fn label(self, l: Lang) -> &'static str {
        match self {
            SortKey::Reclaimable => l.pick("Mest att frigöra", "Most to free up"),
            SortKey::FileSize => l.pick("Filstorlek", "File size"),
            SortKey::Copies => l.pick("Antal kopior", "Number of copies"),
            SortKey::Path => l.pick("Sökväg (A–Ö)", "Path (A–Z)"),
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
    lang_pref: LangPref,
    auto_lang: Lang,
    filter_ext: String,
    failures: Vec<(PathBuf, DeleteError)>,
    status: Status,
    info: Option<Info>,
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
            lang_pref: LangPref::from_id(&s.lang),
            auto_lang: Lang::detect(),
            filter_ext: String::new(),
            failures: Vec::new(),
            status: Status::Idle,
            info: None,
            groups: Vec::new(),
            searched: false,
        }
    }

    fn lang(&self) -> Lang {
        self.lang_pref.resolve(self.auto_lang)
    }

    fn save_settings(&self) {
        Settings {
            last_root: self.root.clone(),
            verify: self.verify,
            include_cloud: self.include_cloud,
            sort: self.sort.id().to_string(),
            lang: self.lang_pref.id().to_string(),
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
        self.info = None;
        self.status = Status::StartingDelete;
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
        self.info = None;
        self.failures.clear();
        self.status = Status::Starting;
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
                    self.status = Status::Done;
                    if skipped > 0 {
                        self.info = Some(Info::CloudSkipped(skipped));
                    }
                }
                ScanMessage::DeleteDone(rep) => {
                    let gone: HashSet<PathBuf> = rep.deleted.iter().cloned().collect();
                    for g in &mut self.groups {
                        g.remove_paths(&gone);
                    }
                    self.groups.retain(|g| g.files.len() > 1);
                    self.deleting = false;
                    self.status = Status::Done;
                    self.info = Some(Info::Deleted {
                        deleted: rep.deleted.len(),
                        freed: rep.freed,
                        failed: rep.failed.len(),
                    });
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
        let lang = self.lang();
        let t = |sv: &'static str, en: &'static str| lang.pick(sv, en);

        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!self.busy(), egui::Button::new(t("Välj katalog…", "Choose folder…")))
                    .clicked()
                {
                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                        self.root = Some(p);
                    }
                }
                let can = self.root.is_some() && !self.busy();
                if ui
                    .add_enabled(can, egui::Button::new(t("Starta sökning", "Start search")))
                    .clicked()
                {
                    self.start();
                }
                if self.busy() {
                    ui.spinner();
                }
                ui.label(lang.status(&self.status));

                ui.separator();
                ui.label(t("Språk:", "Language:"));
                let mut lang_changed = false;
                egui::ComboBox::from_id_salt("lang")
                    .selected_text(self.lang_pref.label(lang))
                    .show_ui(ui, |ui| {
                        for p in LangPref::ALL {
                            if ui.selectable_value(&mut self.lang_pref, p, p.label(lang)).changed() {
                                lang_changed = true;
                            }
                        }
                    });
                if lang_changed {
                    self.save_settings();
                }
            });
            ui.label(match &self.root {
                Some(p) => format!("{} {}", t("Katalog:", "Folder:"), p.display()),
                None => t("Ingen katalog vald", "No folder selected").into(),
            });
            #[cfg(windows)]
            ui.checkbox(
                &mut self.include_cloud,
                t(
                    "Inkludera OneDrive-filer som bara finns i molnet (de laddas ner vid sökning)",
                    "Include OneDrive files that only exist in the cloud (they are downloaded during the search)",
                ),
            );
            ui.add_space(4.0);
            ui.label(t(
                "Filerna i varje grupp har exakt samma innehåll, men kan ha olika namn \
                 och ligga i olika mappar. Bocka ur \"Behåll\" för filer du vill ta bort; \
                 minst en fil per grupp behålls alltid.",
                "The files in each group have exactly the same content, but may have different \
                 names and be located in different folders. Untick \"Keep\" for files you want \
                 to remove; at least one file per group is always kept.",
            ));

            if !self.groups.is_empty() && !self.busy() {
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(t("Filtyp:", "File type:"));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.filter_ext)
                            .hint_text(t("t.ex. jpg, png, pdf", "e.g. jpg, png, pdf"))
                            .desired_width(150.0),
                    );
                    let mut resort = false;
                    egui::ComboBox::from_label(t("Sortera", "Sort by"))
                        .selected_text(self.sort.label(lang))
                        .show_ui(ui, |ui| {
                            for k in SortKey::ALL {
                                if ui.selectable_value(&mut self.sort, k, k.label(lang)).changed() {
                                    resort = true;
                                }
                            }
                        });
                    if resort {
                        sort_groups(&mut self.groups, self.sort);
                        self.save_settings();
                    }
                    if ui.button(t("Exportera CSV…", "Export CSV…")).clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .set_file_name(t("dubbletter.csv", "duplicates.csv"))
                            .add_filter("CSV", &["csv"])
                            .save_file()
                        {
                            let vis: Vec<&DuplicateGroup> =
                                self.groups.iter().filter(|g| matches(g, &exts)).collect();
                            self.info = Some(match export::write_csv(&path, &vis, lang) {
                                Ok(()) => Info::Exported {
                                    groups: vis.len(),
                                    path: path.display().to_string(),
                                },
                                Err(e) => Info::ExportFailed(e.to_string()),
                            });
                        }
                    }
                });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.strong(t("Alla synliga grupper:", "All visible groups:"));
                    if ui.button(t("Behåll nyaste", "Keep newest")).clicked() {
                        self.groups.iter_mut().filter(|g| matches(g, &exts)).for_each(|g| g.keep_newest());
                        self.info = Some(Info::KeepNewest);
                    }
                    if ui.button(t("Behåll äldsta", "Keep oldest")).clicked() {
                        self.groups.iter_mut().filter(|g| matches(g, &exts)).for_each(|g| g.keep_oldest());
                        self.info = Some(Info::KeepOldest);
                    }
                    if ui.button(t("Behåll kortast sökväg", "Keep shortest path")).clicked() {
                        self.groups.iter_mut().filter(|g| matches(g, &exts)).for_each(|g| g.keep_shortest_path());
                        self.info = Some(Info::KeepShortest);
                    }
                    if ui.button(t("Behåll en i vald mapp…", "Keep one in chosen folder…")).clicked() {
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
                            self.info = Some(Info::KeepFolder { n, total });
                        }
                    }
                    if ui.button(t("Behåll alla", "Keep all")).clicked() {
                        self.groups.iter_mut().filter(|g| matches(g, &exts)).for_each(|g| g.keep_all());
                        self.info = Some(Info::KeepAll);
                    }
                });
            }
            if let Some(info) = &self.info {
                ui.weak(lang.info(info));
            }
            ui.add_space(6.0);
        });

        egui::TopBottomPanel::bottom("bottom").show(ctx, |ui| {
            let (mut n, mut marked, mut bytes, mut rec) = (0usize, 0usize, 0u64, 0u64);
            for g in self.groups.iter().filter(|g| matches(g, &exts)) {
                n += 1;
                marked += g.marked_count();
                bytes += g.marked_bytes();
                rec += g.reclaimable();
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let hidden = self.groups.len() - n;
                let hidden_txt = if hidden > 0 {
                    match lang {
                        Lang::Sv => format!(" (+{hidden} dolda av filtret)"),
                        Lang::En => format!(" (+{hidden} hidden by the filter)"),
                    }
                } else {
                    String::new()
                };
                let (b, r) = (human_size(bytes), human_size(rec));
                ui.label(match lang {
                    Lang::Sv => format!(
                        "{}{}. {} markerade för borttagning, {} frigörs (max möjligt: {}).",
                        lang.groups(n), hidden_txt, lang.files(marked), b, r
                    ),
                    Lang::En => format!(
                        "{}{}. {} marked for removal, {} freed (maximum possible: {}).",
                        lang.groups(n), hidden_txt, lang.files(marked), b, r
                    ),
                });
                let can = marked > 0 && !self.busy();
                if ui
                    .add_enabled(can, egui::Button::new(t("Ta bort markerade", "Remove marked")))
                    .clicked()
                {
                    self.confirm = true;
                }
            });
            ui.add_space(4.0);
        });

        if self.confirm {
            let (mut marked, mut bytes) = (0usize, 0u64);
            for g in self.groups.iter().filter(|g| matches(g, &exts)) {
                marked += g.marked_count();
                bytes += g.marked_bytes();
            }
            let mut go = false;
            let mut cancel = false;
            egui::Window::new(t("Bekräfta borttagning", "Confirm removal"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(match lang {
                        Lang::Sv => format!(
                            "{} ({}) flyttas till {}. I varje grupp behålls de filer du lämnat ibockade.",
                            lang.files(marked), human_size(bytes), lang.bin()
                        ),
                        Lang::En => format!(
                            "{} ({}) will be moved to {}. In each group, the files you left ticked are kept.",
                            lang.files(marked), human_size(bytes), lang.bin()
                        ),
                    });
                    ui.add_space(6.0);
                    ui.checkbox(
                        &mut self.verify,
                        t(
                            "Jämför innehållet byte för byte med den behållna filen före borttagning (säkrast, men långsammare)",
                            "Compare the content byte by byte with the kept file before removal (safest, but slower)",
                        ),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button(t("Avbryt", "Cancel")).clicked() {
                            cancel = true;
                        }
                        let go_label = match lang {
                            Lang::Sv => format!("Flytta till {}", lang.bin()),
                            Lang::En => format!("Move to {}", lang.bin()),
                        };
                        if ui.button(go_label).clicked() {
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
                let head = format!(
                    "{} {}",
                    lang.files(self.failures.len()),
                    t("kunde inte tas bort", "could not be removed")
                );
                egui::CollapsingHeader::new(RichText::new(head).color(Color32::from_rgb(200, 70, 70)))
                    .show(ui, |ui| {
                        for (p, e) in &self.failures {
                            ui.monospace(p.display().to_string());
                            ui.weak(lang.delete_error(e));
                        }
                    });
            }
            if self.searched && self.groups.is_empty() {
                ui.label(t("Inga dubbletter hittades.", "No duplicates found."));
            } else if !self.groups.is_empty() && !self.groups.iter().any(|g| matches(g, &exts)) {
                ui.label(t("Inga grupper matchar filtret.", "No groups match the filter."));
            }
            egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
                for g in self.groups.iter_mut().filter(|g| matches(g, &exts)) {
                    let mut title = match lang {
                        Lang::Sv => format!(
                            "{} kopior × {}  (kan frigöra {})",
                            g.files.len(), human_size(g.size), human_size(g.reclaimable())
                        ),
                        Lang::En => format!(
                            "{} copies × {}  (can free {})",
                            g.files.len(), human_size(g.size), human_size(g.reclaimable())
                        ),
                    };
                    if g.marked_count() > 0 {
                        title.push_str(&match lang {
                            Lang::Sv => format!("  –  {} markerade", g.marked_count()),
                            Lang::En => format!("  –  {} marked", g.marked_count()),
                        });
                    }
                    egui::CollapsingHeader::new(title).id_salt(g.hash.clone()).show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            if ui.small_button(t("Nyaste", "Newest")).clicked() { g.keep_newest(); }
                            if ui.small_button(t("Äldsta", "Oldest")).clicked() { g.keep_oldest(); }
                            if ui.small_button(t("Kortast sökväg", "Shortest path")).clicked() { g.keep_shortest_path(); }
                            if ui.small_button(t("Behåll alla", "Keep all")).clicked() { g.keep_all(); }
                        });
                        let kept = g.kept_count();
                        for (j, f) in g.files.iter().enumerate() {
                            let is_kept = g.keep[j];
                            // Sista kvarvarande fil kan inte bockas ur.
                            let locked = is_kept && kept == 1;
                            ui.horizontal_wrapped(|ui| {
                                let cb = egui::Checkbox::new(&mut g.keep[j], t("Behåll", "Keep"));
                                ui.add_enabled(!locked, cb).on_disabled_hover_text(t(
                                    "Minst en fil i gruppen måste behållas",
                                    "At least one file in the group must be kept",
                                ));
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
                                ui.weak(fmt_time(f.modified, lang));
                            });
                        }
                    });
                }
            });
        });
    }
}
