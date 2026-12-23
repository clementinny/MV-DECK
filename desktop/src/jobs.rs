//! Jobs: one folder for each repair, with what was captured, notes and the
//! settings used.
//!
//! A job is the folder `jobs/NAME` in the captures folder. While it is open
//! everything the applications save goes into it. Its `job.txt` is plain
//! text that can also be written by hand: it is read again before every
//! change, and lines not understood are kept.
use crate::files::folder_name;
use crate::i18n::t as tr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Folder of all jobs inside the captures folder.
pub const FOLDER: &str = "jobs";
pub const FILE: &str = "job.txt";
/// Longest note, in characters.
pub const NOTE_LIMIT: usize = 500;
/// A longer file was not written here, and is left alone.
const FILE_LIMIT: u64 = 1 << 20;
const LIST_EVERY: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Note {
    /// `2026-12-23 18:06:00 UTC`, or empty when written by hand without it.
    pub at: String,
    pub text: String,
}

/// What `job.txt` holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Record {
    /// Lines before the first section, as they are.
    pub head: Vec<String>,
    pub settings: Vec<(String, String)>,
    pub notes: Vec<Note>,
}

fn is_time(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 23 && s.ends_with(" UTC") && b[..4].iter().all(u8::is_ascii_digit) && b[4] == b'-'
}

impl Record {
    pub fn parse(text: &str) -> Self {
        #[derive(PartialEq)]
        enum At {
            Head,
            Settings,
            Notes,
        }
        let mut r = Self::default();
        let mut at = At::Head;
        for line in text.lines() {
            let line = line.trim_end();
            // Notes come last, so a note may look like anything.
            match line {
                "" => continue,
                "[settings]" if at != At::Notes => at = At::Settings,
                "[notes]" if at != At::Notes => at = At::Notes,
                _ => match at {
                    At::Head => r.head.push(line.into()),
                    At::Settings => {
                        let (k, v) = line.split_once('=').unwrap_or((line, ""));
                        r.settings.push((k.trim().into(), v.trim().into()));
                    }
                    At::Notes => {
                        let timed = line.split_once(" | ").filter(|(t, _)| is_time(t));
                        let (at, text) = timed.unwrap_or(("", line));
                        r.notes.push(Note {
                            at: at.into(),
                            text: text.into(),
                        });
                    }
                },
            }
        }
        r
    }

    pub fn to_text(&self) -> String {
        let mut t = String::new();
        for l in &self.head {
            t += l;
            t.push('\n');
        }
        t += "\n[settings]\n";
        for (k, v) in &self.settings {
            t += &match v.as_str() {
                "" => format!("{k}\n"),
                _ => format!("{k} = {v}\n"),
            };
        }
        t += "\n[notes]\n";
        for n in &self.notes {
            t += &match n.at.as_str() {
                "" => format!("{}\n", n.text),
                _ => format!("{} | {}\n", n.at, n.text),
            };
        }
        t
    }

    pub fn created(&self) -> Option<&str> {
        self.head.iter().find_map(|l| l.strip_prefix("created: "))
    }

    pub fn number(&self, key: &str) -> Option<i32> {
        let v = self.settings.iter().find(|(k, _)| k == key)?;
        v.1.parse().ok()
    }

    /// Put `text` where `old` is, or at the end if that is gone or `None`.
    /// An empty text removes the note.
    fn set_note(&mut self, old: Option<&Note>, text: &str, now: &str) {
        let text = one_line(text);
        let at = old.and_then(|o| self.notes.iter().position(|n| n == o));
        match (at, text.is_empty()) {
            (Some(k), true) => {
                self.notes.remove(k);
            }
            (Some(k), false) => self.notes[k].text = text,
            (None, true) => {}
            (None, false) => self.notes.push(Note {
                at: now.into(),
                text,
            }),
        }
    }
}

fn one_line(text: &str) -> String {
    let t: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(NOTE_LIMIT)
        .collect();
    t.trim().into()
}

/// A job without its file is a job without notes.
pub fn read(dir: &Path) -> Result<Record, String> {
    let path = dir.join(FILE);
    match fs::metadata(&path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Record::default()),
        Err(e) => return Err(e.to_string()),
        Ok(m) if m.len() > FILE_LIMIT => return Err(tr("job.txt is too long to be read").into()),
        Ok(_) => {}
    }
    let text = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    Ok(Record::parse(&text))
}

/// Read, change and write. A file that cannot be read is not written over.
fn change(dir: &Path, f: impl FnOnce(&mut Record)) -> Result<Record, String> {
    let mut r = read(dir)?;
    f(&mut r);
    crate::settings::write_atomic(&dir.join(FILE), &r.to_text()).map_err(|e| e.to_string())?;
    Ok(r)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    /// Last change of its notes, seconds since 1970.
    pub changed: u64,
}

fn list(root: &Path) -> io::Result<Vec<Entry>> {
    let found = match fs::read_dir(root.join(FOLDER)) {
        Ok(d) => d,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut all: Vec<Entry> = found
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            // Only names that can be opened again after a restart.
            let name = e.file_name().into_string().ok()?;
            folder_name(&name).ok().filter(|n| *n == name)?;
            let m = fs::metadata(e.path().join(FILE)).or_else(|_| e.metadata());
            let t = m.and_then(|m| m.modified()).ok();
            let t = t.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
            Some(Entry {
                name,
                changed: t.map_or(0, |d| d.as_secs()),
            })
        })
        .collect();
    all.sort_by(|a, b| b.changed.cmp(&a.changed).then_with(|| a.name.cmp(&b.name)));
    Ok(all)
}

#[derive(Default)]
pub struct Jobs {
    root: PathBuf,
    pub list: Vec<Entry>,
    pub error: Option<String>,
    pub selected: Option<String>,
    /// Of the selected job.
    pub record: Option<Result<Record, String>>,
    /// The name being typed for a new job.
    pub naming: Option<String>,
    /// The note being typed, and the one it replaces.
    pub text: String,
    pub editing: Option<Note>,
    listed: Option<Instant>,
}

impl Jobs {
    /// Keep the list and the selected job up to date. `open` is selected
    /// when nothing else is.
    pub fn update(&mut self, root: &Path, open: Option<&str>) {
        if self.root != root {
            *self = Self {
                root: root.to_owned(),
                ..Self::default()
            };
        }
        if self.listed.is_none_or(|t| t.elapsed() >= LIST_EVERY) {
            self.refresh();
        }
        if self.selected.is_none() {
            if let Some(name) = open {
                self.select(name);
            }
        }
    }

    pub fn dir(&self, name: &str) -> PathBuf {
        self.root.join(FOLDER).join(name)
    }

    pub fn refresh(&mut self) {
        self.listed = Some(Instant::now());
        self.error = None;
        self.list = list(&self.root).unwrap_or_else(|e| {
            self.error = Some(e.to_string());
            Vec::new()
        });
        let there = |s: &String| self.list.iter().any(|e| e.name == *s);
        self.selected = self.selected.take().filter(there);
        self.record = self.selected.as_ref().map(|s| read(&self.dir(s)));
    }

    pub fn select(&mut self, name: &str) {
        self.selected = Some(name.to_owned());
        self.refresh();
    }

    pub fn step(&mut self, by: i32) {
        if self.list.is_empty() {
            return;
        }
        let now = self
            .list
            .iter()
            .position(|e| Some(&e.name) == self.selected.as_ref());
        let last = self.list.len() as i32 - 1;
        let k = now.map_or(0, |k| (k as i32 + by).clamp(0, last));
        let name = self.list[k as usize].name.clone();
        self.select(&name);
    }

    /// Ask for a name, starting with today's date so that no keyboard is
    /// needed.
    pub fn ask_name(&mut self, now: &str) {
        let base = format!("job-{}", &now[..10]);
        let mut name = base.clone();
        let mut n = 1;
        while self.dir(&name).exists() {
            n += 1;
            name = format!("{base}-{n}");
        }
        self.naming = Some(name);
    }

    /// Make the folder. Returns the name.
    pub fn create(&mut self, now: &str) -> Result<String, String> {
        let name = folder_name(self.naming.as_deref().unwrap_or_default())?;
        fs::create_dir_all(self.root.join(FOLDER)).map_err(|e| e.to_string())?;
        let dir = self.dir(&name);
        fs::create_dir(&dir).map_err(|e| match e.kind() {
            io::ErrorKind::AlreadyExists => {
                tr("There is already something with this name.").to_owned()
            }
            _ => e.to_string(),
        })?;
        change(&dir, |r| {
            r.head = vec!["MV-DECK ZERO job".into(), format!("created: {now}")];
        })?;
        self.naming = None;
        self.select(&name);
        Ok(name)
    }

    /// Take a note back into the field.
    pub fn edit(&mut self, k: usize) {
        if let Some(Ok(r)) = &self.record {
            if let Some(n) = r.notes.get(k) {
                self.text.clone_from(&n.text);
                self.editing = Some(n.clone());
            }
        }
    }

    pub fn cancel(&mut self) {
        self.naming = None;
        if self.editing.take().is_some() {
            self.text.clear();
        }
    }

    pub fn asking(&self) -> bool {
        self.naming.is_some() || self.editing.is_some()
    }

    /// Save what is in the field into the job `name`.
    pub fn save_note(&mut self, name: &str, now: &str) -> Result<(), String> {
        change(&self.dir(name), |r| {
            r.set_note(self.editing.as_ref(), &self.text, now);
        })?;
        self.text.clear();
        self.editing = None;
        self.refresh();
        Ok(())
    }

    pub fn add_note(&mut self, name: &str, text: &str, now: &str) -> Result<(), String> {
        change(&self.dir(name), |r| r.set_note(None, text, now))?;
        self.refresh();
        Ok(())
    }

    /// Replace the kept settings that are given; others stay.
    pub fn keep(&mut self, name: &str, new: Vec<(&str, String)>) -> Result<(), String> {
        change(&self.dir(name), |r| {
            for (k, v) in new {
                match r.settings.iter_mut().find(|(o, _)| o == k) {
                    Some(old) => old.1 = v,
                    None => r.settings.push((k.into(), v)),
                }
            }
        })?;
        self.refresh();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: &str = "2026-12-23 18:06:00 UTC";

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mv-deck-jobs-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn what_a_person_wrote_into_the_file_stays() {
        let text = "MV-DECK ZERO job\ncreated: 2026-12-23 18:06:00 UTC\nowner: me\n\n[settings]\nterminal_speed = 9600\nmine\n\n[notes]\n2026-12-23 18:07:00 UTC | fuse F1 | open\nby hand | no time\n[settings]\n";
        let r = Record::parse(text);
        assert_eq!(r.created(), Some(NOW));
        assert_eq!(r.number("terminal_speed"), Some(9600));
        assert_eq!(r.number("mine"), None);
        assert_eq!(r.notes[0].text, "fuse F1 | open");
        assert_eq!(r.notes[1].text, "by hand | no time");
        assert_eq!(r.notes[2].text, "[settings]", "a note may be anything");
        assert_eq!(r.to_text(), text);
        assert_eq!(Record::parse(&text.replace('\n', "\r\n")), r);
    }

    #[test]
    fn notes_are_added_changed_and_removed() {
        let root = folder("notes");
        let mut j = Jobs::default();
        j.update(&root, None);
        assert!(j.list.is_empty() && j.error.is_none());
        assert!(!root.exists(), "looking makes nothing");
        j.ask_name(NOW);
        assert_eq!(j.naming.as_deref(), Some("job-2026-12-23"));
        let name = j.create(NOW).unwrap();
        j.ask_name(NOW);
        assert_eq!(j.naming.as_deref(), Some("job-2026-12-23-2"));
        for bad in ["", "../x", "a/b", "job-2026-12-23"] {
            j.naming = Some(bad.into());
            assert!(j.create(NOW).is_err(), "{bad}");
        }
        j.cancel();
        j.text = " one\ntwo ".into();
        j.save_note(&name, NOW).unwrap();
        j.add_note(&name, "three", NOW).unwrap();
        // Changed by hand between touching the note and saving it.
        j.edit(0);
        assert_eq!(j.text, "one two");
        let file = j.dir(&name).join(FILE);
        let text = fs::read_to_string(&file).unwrap();
        fs::write(&file, text.replace("[notes]\n", "[notes]\nby hand\n")).unwrap();
        j.text = "ONE".into();
        j.save_note(&name, "later").unwrap();
        let notes = |j: &Jobs| -> Vec<String> {
            let r = j.record.as_ref().unwrap().as_ref().unwrap();
            r.notes.iter().map(|n| n.text.clone()).collect()
        };
        assert_eq!(notes(&j), ["by hand", "ONE", "three"]);
        assert_eq!(
            j.record.as_ref().unwrap().as_ref().unwrap().notes[1].at,
            NOW
        );
        j.edit(1);
        j.text.clear();
        j.save_note(&name, NOW).unwrap();
        assert_eq!(notes(&j), ["by hand", "three"]);
        j.keep(&name, vec![("a", "1".into()), ("b", "2".into())])
            .unwrap();
        j.keep(&name, vec![("a", "3".into())]).unwrap();
        let r = read(&j.dir(&name)).unwrap();
        assert_eq!((r.number("a"), r.number("b")), (Some(3), Some(2)));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_file_that_cannot_be_read_is_not_written_over() {
        let root = folder("broken");
        let mut j = Jobs::default();
        j.update(&root, None);
        j.naming = Some("x".into());
        let name = j.create(NOW).unwrap();
        let file = j.dir(&name).join(FILE);
        fs::write(&file, [0xff, 0xfe, 0x00]).unwrap();
        j.text = "keep me".into();
        assert!(j.save_note(&name, NOW).is_err());
        assert_eq!(j.text, "keep me", "what was typed is not lost");
        assert_eq!(fs::read(&file).unwrap(), [0xff, 0xfe, 0x00]);
        fs::remove_dir_all(root).unwrap();
    }
}
