use std::path::PathBuf;

/// Enkla inställningar som sparas som textfil i användarens egen konfigurationsmapp
/// (%APPDATA%\dupfinder på Windows, ~/.config/dupfinder på Linux). Kräver inga adminrättigheter.
pub struct Settings {
    pub last_root: Option<PathBuf>,
    pub verify: bool,
    pub include_cloud: bool,
    pub sort: String,
    /// "auto", "sv" eller "en"
    pub lang: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self { last_root: None, verify: true, include_cloud: false, sort: String::new(), lang: String::new() }
    }
}

fn file() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("dupfinder").join("settings.txt"))
}

impl Settings {
    pub fn load() -> Self {
        let mut s = Settings::default();
        let Some(p) = file() else { return s };
        let Ok(text) = std::fs::read_to_string(p) else { return s };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            match k {
                "last_root" if !v.is_empty() => s.last_root = Some(PathBuf::from(v)),
                "verify" => s.verify = v == "true",
                "include_cloud" => s.include_cloud = v == "true",
                "sort" => s.sort = v.to_string(),
                "lang" => s.lang = v.to_string(),
                _ => {}
            }
        }
        s
    }

    pub fn save(&self) {
        let Some(p) = file() else { return };
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let text = format!(
            "last_root={}\nverify={}\ninclude_cloud={}\nsort={}\nlang={}\n",
            self.last_root.as_ref().map(|p| p.display().to_string()).unwrap_or_default(),
            self.verify,
            self.include_cloud,
            self.sort,
            self.lang
        );
        let _ = std::fs::write(p, text);
    }
}
