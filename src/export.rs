use crate::i18n::Lang;
use crate::model::DuplicateGroup;
use crate::ui::fmt_time;
use std::io;
use std::path::Path;

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

/// Skriver CSV med semikolon som separator och UTF-8 BOM, så att Excel öppnar den
/// med rätt kolumner och korrekta tecken. Rubriker och åtgärder följer språket.
pub fn write_csv(path: &Path, groups: &[&DuplicateGroup], lang: Lang) -> io::Result<()> {
    let mut out = String::from("\u{feff}");
    out.push_str(lang.pick(
        "Grupp;Hash;Storlek (byte);Åtgärd;Sökväg;Ändrad",
        "Group;Hash;Size (bytes);Action;Path;Modified",
    ));
    out.push_str("\r\n");
    let (keep_txt, remove_txt) = (lang.pick("Behåll", "Keep"), lang.pick("Ta bort", "Remove"));
    for (n, g) in groups.iter().enumerate() {
        for (f, keep) in g.files.iter().zip(&g.keep) {
            out.push_str(&format!(
                "{};{};{};{};{};{}\r\n",
                n + 1,
                g.hash,
                g.size,
                if *keep { keep_txt } else { remove_txt },
                quote(&f.path.display().to_string()),
                fmt_time(f.modified, lang)
            ));
        }
    }
    std::fs::write(path, out)
}
