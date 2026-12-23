//! A small touch-friendly file picker. Avoids a desktop portal dependency and
//! works the same on the handheld and on a workstation.
use std::path::{Path, PathBuf};

/// Directory listings are capped so a huge folder cannot grow memory.
pub const ENTRY_LIMIT: usize = 500;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub bytes: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Browser {
    pub dir: PathBuf,
    pub entries: Vec<Entry>,
    pub truncated: bool,
    pub error: Option<String>,
    pub selected: usize,
    /// Lists songs instead of captures.
    pub songs: bool,
}

impl Browser {
    pub fn open(dir: impl Into<PathBuf>) -> Self {
        let mut b = Self::default();
        b.enter(dir.into());
        b
    }

    pub fn open_songs(dir: impl Into<PathBuf>) -> Self {
        let mut b = Self {
            songs: true,
            ..Self::default()
        };
        b.enter(dir.into());
        b
    }

    pub fn enter(&mut self, dir: PathBuf) {
        self.dir = dir;
        self.selected = 0;
        self.refresh();
    }

    pub fn parent(&mut self) {
        if let Some(p) = self.dir.parent().map(Path::to_path_buf) {
            self.enter(p);
        }
    }

    pub fn refresh(&mut self) {
        self.entries.clear();
        self.truncated = false;
        self.error = None;
        let read = match std::fs::read_dir(&self.dir) {
            Ok(r) => r,
            Err(e) => {
                self.error = Some(format!("Cannot list {}: {e}", self.dir.display()));
                return;
            }
        };
        for item in read.flatten() {
            let name = item.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let Ok(meta) = item.metadata() else { continue };
            let is_dir = meta.is_dir();
            let wanted = if self.songs {
                crate::onair::is_music(&name)
            } else {
                is_csv(&name) || crate::model::is_session_log(Path::new(&name))
            };
            if !is_dir && !wanted {
                continue;
            }
            if self.entries.len() == ENTRY_LIMIT {
                self.truncated = true;
                break;
            }
            self.entries.push(Entry {
                name,
                path: item.path(),
                is_dir,
                bytes: meta.len(),
            });
        }
        self.entries.sort_by(|a, b| {
            b.is_dir
                .cmp(&a.is_dir)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
    }

    pub fn move_selection(&mut self, delta: i32) {
        if self.entries.is_empty() {
            return;
        }
        let last = self.entries.len() - 1;
        self.selected = if delta < 0 {
            self.selected.saturating_sub(delta.unsigned_abs() as usize)
        } else {
            (self.selected + delta as usize).min(last)
        };
    }

    /// Activate the selected entry: enter a folder or return a file to load.
    pub fn activate(&mut self, index: usize) -> Option<PathBuf> {
        let entry = self.entries.get(index)?.clone();
        if entry.is_dir {
            self.enter(entry.path);
            None
        } else {
            Some(entry.path)
        }
    }
}

pub fn is_csv(name: &str) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("csv"))
}

pub fn human_bytes(n: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KiB", "MiB", "GiB"];
    let mut v = n as f64;
    let mut u = 0;
    while v >= 1024.0 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{n} B")
    } else {
        format!("{v:.1} {}", UNITS[u])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_folders_first_then_csv_only() {
        let root = std::env::temp_dir().join(format!("mv-deck-browser-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("zeta")).unwrap();
        std::fs::create_dir_all(root.join(".hidden")).unwrap();
        std::fs::write(root.join("b.CSV"), "x").unwrap();
        std::fs::write(root.join("a.csv"), "x").unwrap();
        std::fs::write(root.join("notes.txt"), "x").unwrap();
        let mut b = Browser::open(&root);
        let names: Vec<_> = b.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["zeta", "a.csv", "b.CSV"]);
        b.move_selection(-3);
        assert_eq!(b.selected, 0);
        b.move_selection(10);
        assert_eq!(b.selected, 2);
        assert_eq!(b.activate(1), Some(root.join("a.csv")));
        assert_eq!(b.activate(0), None);
        assert_eq!(b.dir, root.join("zeta"));
        b.parent();
        assert_eq!(b.dir, root);
        std::fs::write(root.join("song.mp3"), "x").unwrap();
        let b = Browser::open_songs(&root);
        let names: Vec<_> = b.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["zeta", "song.mp3"]);
        let missing = Browser::open(root.join("missing"));
        assert!(missing.error.is_some());
    }

    #[test]
    fn formats_sizes() {
        assert_eq!(human_bytes(512), "512 B");
        assert_eq!(human_bytes(15_888_903), "15.2 MiB");
    }
}
