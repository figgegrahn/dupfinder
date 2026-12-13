use crate::hasher::files_identical;
use crate::model::{DeleteJob, DeleteReport, ScanMessage};
use std::path::Path;
use std::sync::mpsc::Sender;

/// Flyttar markerade filer till papperskorgen. Varje fil kontrolleras först.
pub fn run(jobs: Vec<DeleteJob>, verify: bool, tx: &Sender<ScanMessage>) -> DeleteReport {
    let total: usize = jobs.iter().map(|j| j.victims.len()).sum();
    let mut rep = DeleteReport::default();
    let mut n = 0;
    for job in jobs {
        for v in &job.victims {
            n += 1;
            let _ = tx.send(ScanMessage::Progress(format!("Flyttar till papperskorgen {n}/{total}…")));
            match check_and_trash(&job.keeper, v, verify) {
                Ok(()) => {
                    rep.deleted.push(v.clone());
                    rep.freed += job.size;
                }
                Err(e) => rep.failed.push((v.clone(), e)),
            }
        }
    }
    rep
}

fn check_and_trash(keeper: &Path, victim: &Path, verify: bool) -> Result<(), String> {
    if !keeper.is_file() {
        return Err("den behållna filen saknas, så ingenting togs bort".into());
    }
    if !victim.is_file() {
        return Err("filen finns inte längre".into());
    }
    if same_file::is_same_file(keeper, victim).unwrap_or(false) {
        return Err("är samma fil som den behållna".into());
    }
    if verify {
        match files_identical(keeper, victim) {
            Ok(true) => {}
            Ok(false) => return Err("innehållet skiljer sig från den behållna filen".into()),
            Err(e) => return Err(format!("kunde inte jämföras: {e}")),
        }
    }
    trash::delete(victim).map_err(|e| e.to_string())
}
