use crate::i18n::{DeleteError, Status};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone)]
pub struct FileEntry {
    pub path: PathBuf,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

pub struct DuplicateGroup {
    pub size: u64,
    pub hash: String,
    pub files: Vec<FileEntry>,
    /// keep[i] == true betyder att files[i] behålls. Minst en är alltid true.
    pub keep: Vec<bool>,
}

impl DuplicateGroup {
    pub fn new(size: u64, hash: String, files: Vec<FileEntry>) -> Self {
        let keep = vec![true; files.len()];
        Self { size, hash, files, keep }
    }

    /// Bytes som frigörs om bara en kopia behålls.
    pub fn reclaimable(&self) -> u64 {
        self.size * (self.files.len() as u64 - 1)
    }

    pub fn kept_count(&self) -> usize {
        self.keep.iter().filter(|k| **k).count()
    }

    pub fn marked_count(&self) -> usize {
        self.files.len() - self.kept_count()
    }

    pub fn marked_bytes(&self) -> u64 {
        self.size * self.marked_count() as u64
    }

    pub fn keep_all(&mut self) {
        self.keep.iter_mut().for_each(|k| *k = true);
    }

    /// Behåll bara fil `idx`, markera resten för borttagning.
    pub fn keep_only(&mut self, idx: usize) {
        for (i, k) in self.keep.iter_mut().enumerate() {
            *k = i == idx;
        }
    }

    pub fn keep_newest(&mut self) {
        let idx = (0..self.files.len())
            .max_by_key(|&i| self.files[i].modified.unwrap_or(UNIX_EPOCH))
            .unwrap_or(0);
        self.keep_only(idx);
    }

    pub fn keep_oldest(&mut self) {
        let idx = (0..self.files.len())
            .filter(|&i| self.files[i].modified.is_some())
            .min_by_key(|&i| self.files[i].modified)
            .unwrap_or(0);
        self.keep_only(idx);
    }

    pub fn keep_shortest_path(&mut self) {
        let idx = (0..self.files.len())
            .min_by_key(|&i| self.files[i].path.as_os_str().len())
            .unwrap_or(0);
        self.keep_only(idx);
    }

    /// Tar bort redan raderade filer ur gruppen.
    pub fn remove_paths(&mut self, gone: &HashSet<PathBuf>) {
        let mut nf = Vec::new();
        let mut nk = Vec::new();
        for (f, k) in self.files.drain(..).zip(self.keep.drain(..)) {
            if !gone.contains(&f.path) {
                nf.push(f);
                nk.push(k);
            }
        }
        self.files = nf;
        self.keep = nk;
    }

    /// Behåll en fil under `dir` (den första), ta bort övriga.
    /// Returnerar false (och ändrar inget) om ingen fil ligger där.
    pub fn keep_in_folder(&mut self, dir: &Path) -> bool {
        match self.files.iter().position(|f| f.path.starts_with(dir)) {
            Some(i) => {
                self.keep_only(i);
                true
            }
            None => false,
        }
    }
}

/// Ett raderingsjobb för en grupp: behåll `keeper`, flytta `victims` till papperskorgen.
pub struct DeleteJob {
    pub size: u64,
    pub keeper: PathBuf,
    pub victims: Vec<PathBuf>,
}

#[derive(Default)]
pub struct DeleteReport {
    pub deleted: Vec<PathBuf>,
    pub failed: Vec<(PathBuf, DeleteError)>,
    pub freed: u64,
}

pub enum ScanMessage {
    Progress(Status),
    /// (grupper, antal hoppade över OneDrive-platshållare)
    Done(Vec<DuplicateGroup>, usize),
    DeleteDone(DeleteReport),
}
