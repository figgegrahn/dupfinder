use crate::hasher::files_identical;
use crate::i18n::{DeleteError, Status};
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
            let _ = tx.send(ScanMessage::Progress(Status::Trashing(n, total)));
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

fn check_and_trash(keeper: &Path, victim: &Path, verify: bool) -> Result<(), DeleteError> {
    if !keeper.is_file() {
        return Err(DeleteError::KeeperMissing);
    }
    if !victim.is_file() {
        return Err(DeleteError::VictimMissing);
    }
    if same_file::is_same_file(keeper, victim).unwrap_or(false) {
        return Err(DeleteError::SameFile);
    }
    if verify {
        match files_identical(keeper, victim) {
            Ok(true) => {}
            Ok(false) => return Err(DeleteError::ContentDiffers),
            Err(e) => return Err(DeleteError::CompareFailed(e.to_string())),
        }
    }
    trash::delete(victim).map_err(|e| DeleteError::Trash(e.to_string()))
}
