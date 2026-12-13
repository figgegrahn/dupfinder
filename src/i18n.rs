use crate::ui::human_size;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Sv,
    En,
}

impl Lang {
    /// Väljer texten för aktuellt språk. Texter ligger bredvid varandra där de används.
    pub fn pick(self, sv: &'static str, en: &'static str) -> &'static str {
        match self {
            Lang::Sv => sv,
            Lang::En => en,
        }
    }

    /// Följer systemspråket: svenska om det börjar på "sv", annars engelska.
    pub fn detect() -> Lang {
        match sys_locale::get_locale() {
            Some(l) if l.to_lowercase().starts_with("sv") => Lang::Sv,
            _ => Lang::En,
        }
    }

    pub fn files(self, n: usize) -> String {
        match self {
            Lang::Sv => format!("{n} {}", if n == 1 { "fil" } else { "filer" }),
            Lang::En => format!("{n} {}", if n == 1 { "file" } else { "files" }),
        }
    }

    pub fn groups(self, n: usize) -> String {
        match self {
            Lang::Sv => format!("{n} {}", if n == 1 { "grupp" } else { "grupper" }),
            Lang::En => format!("{n} {}", if n == 1 { "group" } else { "groups" }),
        }
    }

    /// Papperskorgen, med rätt namn för plattformen på engelska.
    pub fn bin(self) -> &'static str {
        match self {
            Lang::Sv => "papperskorgen",
            Lang::En => {
                if cfg!(windows) { "the Recycle Bin" } else { "the trash" }
            }
        }
    }

    pub fn status(self, s: &Status) -> String {
        match (self, s) {
            (_, Status::Idle) => String::new(),
            (Lang::Sv, Status::Starting) => "Startar…".into(),
            (Lang::En, Status::Starting) => "Starting…".into(),
            (Lang::Sv, Status::ReadingDirs(n)) => format!("Läser kataloger… {n} filer"),
            (Lang::En, Status::ReadingDirs(n)) => format!("Reading folders… {n} files"),
            (Lang::Sv, Status::QuickCheck(d, t)) => format!("Snabbkontroll {d}/{t}"),
            (Lang::En, Status::QuickCheck(d, t)) => format!("Quick check {d}/{t}"),
            (Lang::Sv, Status::FullCheck(d, t)) => format!("Fullständig kontroll {d}/{t}"),
            (Lang::En, Status::FullCheck(d, t)) => format!("Full check {d}/{t}"),
            (Lang::Sv, Status::StartingDelete) => "Startar borttagning…".into(),
            (Lang::En, Status::StartingDelete) => "Starting removal…".into(),
            (Lang::Sv, Status::Trashing(n, t)) => format!("Flyttar till {} {n}/{t}…", self.bin()),
            (Lang::En, Status::Trashing(n, t)) => format!("Moving to {} {n}/{t}…", self.bin()),
            (Lang::Sv, Status::Done) => "Klart".into(),
            (Lang::En, Status::Done) => "Done".into(),
        }
    }

    pub fn delete_error(self, e: &DeleteError) -> String {
        match (self, e) {
            (Lang::Sv, DeleteError::KeeperMissing) => "den behållna filen saknas, så ingenting togs bort".into(),
            (Lang::En, DeleteError::KeeperMissing) => "the kept file is missing, so nothing was removed".into(),
            (Lang::Sv, DeleteError::VictimMissing) => "filen finns inte längre".into(),
            (Lang::En, DeleteError::VictimMissing) => "the file no longer exists".into(),
            (Lang::Sv, DeleteError::SameFile) => "är samma fil som den behållna".into(),
            (Lang::En, DeleteError::SameFile) => "is the same file as the kept one".into(),
            (Lang::Sv, DeleteError::ContentDiffers) => "innehållet skiljer sig från den behållna filen".into(),
            (Lang::En, DeleteError::ContentDiffers) => "the content differs from the kept file".into(),
            (Lang::Sv, DeleteError::CompareFailed(e)) => format!("kunde inte jämföras: {e}"),
            (Lang::En, DeleteError::CompareFailed(e)) => format!("could not be compared: {e}"),
            (_, DeleteError::Trash(e)) => e.clone(),
        }
    }

    pub fn info(self, i: &Info) -> String {
        match (self, i) {
            (Lang::Sv, Info::CloudSkipped(n)) => format!(
                "{n} OneDrive-filer som bara finns i molnet hoppades över (annars hade de \
                 laddats ner). Du kan inkludera dem i en ny sökning."
            ),
            (Lang::En, Info::CloudSkipped(n)) => format!(
                "{n} OneDrive files that exist only in the cloud were skipped (otherwise they \
                 would have been downloaded). You can include them in a new search."
            ),
            (Lang::Sv, Info::Deleted { deleted, freed, failed }) => format!(
                "{} flyttades till {} ({} frigjort).{}",
                self.files(*deleted),
                self.bin(),
                human_size(*freed),
                if *failed > 0 {
                    format!(" {} kunde inte tas bort, se nedan.", self.files(*failed))
                } else {
                    String::new()
                }
            ),
            (Lang::En, Info::Deleted { deleted, freed, failed }) => format!(
                "{} moved to {} ({} freed).{}",
                self.files(*deleted),
                self.bin(),
                human_size(*freed),
                if *failed > 0 {
                    format!(" {} could not be removed, see below.", self.files(*failed))
                } else {
                    String::new()
                }
            ),
            (Lang::Sv, Info::Exported { groups, path }) => {
                format!("Exporterade {} till {path}", self.groups(*groups))
            }
            (Lang::En, Info::Exported { groups, path }) => {
                format!("Exported {} to {path}", self.groups(*groups))
            }
            (Lang::Sv, Info::ExportFailed(e)) => format!("Kunde inte spara CSV: {e}"),
            (Lang::En, Info::ExportFailed(e)) => format!("Could not save CSV: {e}"),
            (Lang::Sv, Info::KeepNewest) => "Nyaste filen behålls i varje synlig grupp.".into(),
            (Lang::En, Info::KeepNewest) => "The newest file is kept in each visible group.".into(),
            (Lang::Sv, Info::KeepOldest) => "Äldsta filen behålls i varje synlig grupp.".into(),
            (Lang::En, Info::KeepOldest) => "The oldest file is kept in each visible group.".into(),
            (Lang::Sv, Info::KeepShortest) => {
                "Filen med kortast sökväg behålls i varje synlig grupp.".into()
            }
            (Lang::En, Info::KeepShortest) => {
                "The file with the shortest path is kept in each visible group.".into()
            }
            (Lang::Sv, Info::KeepAll) => {
                "Inget är markerat för borttagning i de synliga grupperna.".into()
            }
            (Lang::En, Info::KeepAll) => {
                "Nothing is marked for removal in the visible groups.".into()
            }
            (Lang::Sv, Info::KeepFolder { n, total }) => format!(
                "{n} av {total} synliga grupper har en fil i den mappen. Övriga grupper är orörda."
            ),
            (Lang::En, Info::KeepFolder { n, total }) => format!(
                "{n} of {total} visible groups have a file in that folder. The other groups are untouched."
            ),
        }
    }
}

/// Användarens val: följ systemet eller tvinga ett språk.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LangPref {
    Auto,
    Sv,
    En,
}

impl LangPref {
    pub const ALL: [LangPref; 3] = [LangPref::Auto, LangPref::Sv, LangPref::En];

    pub fn id(self) -> &'static str {
        match self {
            LangPref::Auto => "auto",
            LangPref::Sv => "sv",
            LangPref::En => "en",
        }
    }

    pub fn from_id(s: &str) -> LangPref {
        LangPref::ALL.into_iter().find(|p| p.id() == s).unwrap_or(LangPref::Auto)
    }

    pub fn resolve(self, auto: Lang) -> Lang {
        match self {
            LangPref::Auto => auto,
            LangPref::Sv => Lang::Sv,
            LangPref::En => Lang::En,
        }
    }

    pub fn label(self, ui: Lang) -> &'static str {
        match self {
            LangPref::Auto => ui.pick("Auto (systemspråk)", "Auto (system language)"),
            LangPref::Sv => "Svenska",
            LangPref::En => "English",
        }
    }
}

/// Statusrad som skickas från bakgrundstrådar och översätts först vid visning.
#[derive(Clone)]
pub enum Status {
    Idle,
    Starting,
    ReadingDirs(usize),
    QuickCheck(usize, usize),
    FullCheck(usize, usize),
    StartingDelete,
    Trashing(usize, usize),
    Done,
}

pub enum DeleteError {
    KeeperMissing,
    VictimMissing,
    SameFile,
    ContentDiffers,
    CompareFailed(String),
    Trash(String),
}

/// Informationsrad under knapparna. Lagras som data så att den byter språk direkt.
pub enum Info {
    CloudSkipped(usize),
    Deleted { deleted: usize, freed: u64, failed: usize },
    Exported { groups: usize, path: String },
    ExportFailed(String),
    KeepNewest,
    KeepOldest,
    KeepShortest,
    KeepAll,
    KeepFolder { n: usize, total: usize },
}
