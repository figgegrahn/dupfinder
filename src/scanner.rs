use crate::hasher::{full_hash, partial_hash};
use crate::model::{DuplicateGroup, FileEntry, ScanMessage};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::fs::Metadata;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use walkdir::WalkDir;

fn say(tx: &Sender<ScanMessage>, s: String) {
    let _ = tx.send(ScanMessage::Progress(s));
}

/// OneDrive "Files On-Demand": filer som bara är platshållare i molnet.
/// Att läsa dem skulle ladda ner dem, så de hoppas över som standard.
#[cfg(windows)]
fn is_cloud_placeholder(md: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const OFFLINE: u32 = 0x0000_1000;
    const RECALL_ON_OPEN: u32 = 0x0004_0000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
    md.file_attributes() & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
}
#[cfg(not(windows))]
fn is_cloud_placeholder(_md: &Metadata) -> bool {
    false
}

/// Slår ihop hårda länkar till samma fil, så en fil inte blir dubblett av sig själv.
fn dedupe_hardlinks(files: Vec<FileEntry>) -> Vec<FileEntry> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for f in files {
        match same_file::Handle::from_path(&f.path) {
            Ok(h) => {
                if seen.insert(h) {
                    out.push(f);
                }
            }
            Err(_) => out.push(f),
        }
    }
    out
}

/// Returnerar (dubblettgrupper, antal överhoppade molnplatshållare).
pub fn scan(
    root: &Path,
    include_cloud: bool,
    tx: &Sender<ScanMessage>,
) -> (Vec<DuplicateGroup>, usize) {
    let mut skipped_cloud = 0usize;
    // Steg 1: traversera och gruppera på storlek.
    let mut by_size: HashMap<u64, Vec<FileEntry>> = HashMap::new();
    let mut count = 0usize;
    for e in WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if !e.file_type().is_file() {
            continue;
        }
        let Ok(md) = e.metadata() else { continue };
        if !include_cloud && is_cloud_placeholder(&md) {
            skipped_cloud += 1;
            continue;
        }
        let size = md.len();
        if size == 0 {
            continue;
        }
        by_size.entry(size).or_default().push(FileEntry {
            path: e.into_path(),
            size,
            modified: md.modified().ok(),
        });
        count += 1;
        if count % 500 == 0 {
            say(tx, format!("Läser kataloger… {count} filer"));
        }
    }

    // Steg 2: förfilter med hash av de första 4 KB.
    let candidates: Vec<FileEntry> = by_size
        .into_values()
        .filter(|v| v.len() > 1)
        .flatten()
        .collect();
    let total = candidates.len();
    let done = AtomicUsize::new(0);
    let hashed: Vec<([u8; 32], FileEntry)> = candidates
        .into_par_iter()
        .filter_map(|f| {
            let h = partial_hash(&f.path).ok()?;
            let d = done.fetch_add(1, Ordering::Relaxed) + 1;
            if d % 200 == 0 {
                say(tx, format!("Snabbkontroll {d}/{total}"));
            }
            Some((h, f))
        })
        .collect();

    let mut partial_groups: HashMap<(u64, [u8; 32]), Vec<FileEntry>> = HashMap::new();
    for (h, f) in hashed {
        partial_groups.entry((f.size, h)).or_default().push(f);
    }

    // Steg 3: full BLAKE3-hash av de som fortfarande matchar.
    let to_full: Vec<FileEntry> = partial_groups
        .into_values()
        .filter(|v| v.len() > 1)
        .flatten()
        .collect();
    let total = to_full.len();
    let done = AtomicUsize::new(0);
    let full: Vec<([u8; 32], FileEntry)> = to_full
        .into_par_iter()
        .filter_map(|f| {
            let h = full_hash(&f.path).ok()?;
            let d = done.fetch_add(1, Ordering::Relaxed) + 1;
            if d % 20 == 0 || d == total {
                say(tx, format!("Fullständig kontroll {d}/{total}"));
            }
            Some((h, f))
        })
        .collect();

    let mut groups: HashMap<[u8; 32], Vec<FileEntry>> = HashMap::new();
    for (h, f) in full {
        groups.entry(h).or_default().push(f);
    }

    let mut result: Vec<DuplicateGroup> = groups
        .into_iter()
        .filter(|(_, v)| v.len() > 1)
        .map(|(h, files)| (h, dedupe_hardlinks(files)))
        .filter(|(_, v)| v.len() > 1)
        .map(|(h, mut files)| {
            files.sort_by(|a, b| a.path.cmp(&b.path));
            DuplicateGroup::new(
                files[0].size,
                blake3::Hash::from(h).to_hex().to_string(),
                files,
            )
        })
        .collect();
    result.sort_by(|a, b| b.reclaimable().cmp(&a.reclaimable()));
    (result, skipped_cloud)
}
