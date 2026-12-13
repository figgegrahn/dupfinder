use crate::model::DuplicateGroup;
use crate::ui::fmt_time;
use std::io;
use std::path::Path;

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

/// Skriver CSV med semikolon som separator och UTF-8 BOM, så att svenska Excel
/// öppnar den med rätt kolumner och korrekta å, ä, ö.
pub fn write_csv(path: &Path, groups: &[&DuplicateGroup]) -> io::Result<()> {
    let mut out = String::from("\u{feff}Grupp;Hash;Storlek (byte);Åtgärd;Sökväg;Ändrad\r\n");
    for (n, g) in groups.iter().enumerate() {
        for (f, keep) in g.files.iter().zip(&g.keep) {
            out.push_str(&format!(
                "{};{};{};{};{};{}\r\n",
                n + 1,
                g.hash,
                g.size,
                if *keep { "Behåll" } else { "Ta bort" },
                quote(&f.path.display().to_string()),
                fmt_time(f.modified)
            ));
        }
    }
    std::fs::write(path, out)
}
