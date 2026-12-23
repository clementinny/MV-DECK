//! Writes the seconds around an event into the captures folder, whatever
//! application is on screen. What an event is, and which rows go in, is in
//! [`mv_deck::events`].
use crate::i18n::{t as tr, td};
use mv_deck::events::{Catcher, Caught, Save, MAX_FILES};
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Between two looks at the timeline.
const EVERY: Duration = Duration::from_millis(200);
/// Saved events listed on the screen.
pub const LISTED: usize = 5;

/// What became of one event.
#[derive(Clone, Debug)]
pub struct Entry {
    pub caught: Caught,
    /// When it happened, seconds since 1970.
    pub unix_s: u64,
    pub result: Result<PathBuf, Failure>,
    positions: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// [`MAX_FILES`] are there already.
    Full,
    Other(String),
}

impl From<std::io::Error> for Failure {
    fn from(e: std::io::Error) -> Self {
        Self::Other(e.to_string())
    }
}

impl Failure {
    pub fn text(&self) -> String {
        match self {
            Self::Full => tr("the events folder is full. Move or delete old files").into(),
            Self::Other(e) => e.clone(),
        }
    }
}

#[derive(Default)]
pub struct Events {
    pub catcher: Catcher,
    /// The panel in the timeline is open.
    pub panel: bool,
    /// Newest first.
    pub done: Vec<Entry>,
    /// Files written since the start.
    pub saved: usize,
    writing: Vec<JoinHandle<Entry>>,
    looked: Option<Instant>,
}

impl Events {
    /// Is it time to look again?
    pub fn due(&mut self) -> bool {
        let due = self.looked.is_none_or(|t| t.elapsed() >= EVERY);
        if due {
            self.looked = Some(Instant::now());
        }
        due
    }

    pub fn busy(&self) -> bool {
        !self.writing.is_empty()
    }

    /// Write one event on a thread of its own, so that a slow card does not
    /// stop the screen.
    pub fn write(&mut self, dir: PathBuf, save: Save, unix_s: u64) {
        let work = move || {
            let result = write(&dir, &save, unix_s);
            Entry {
                caught: save.caught,
                unix_s,
                result,
                positions: save.positions,
            }
        };
        self.writing.push(std::thread::spawn(work));
    }

    /// Take the finished files, or with `wait` all of them. Returns a line to
    /// show for the last one.
    pub fn collect(&mut self, wait: bool) -> Option<String> {
        let mut note = None;
        let mut k = 0;
        while k < self.writing.len() {
            if !wait && !self.writing[k].is_finished() {
                k += 1;
                continue;
            }
            let Ok(e) = self.writing.remove(k).join() else {
                continue;
            };
            self.saved += usize::from(e.result.is_ok());
            note = Some(line(&e));
            self.done.insert(0, e);
            self.done.truncate(LISTED);
        }
        note
    }
}

/// What the event was, in the language of the interface.
pub fn words(c: &Caught) -> String {
    let value = if c.fixed_words {
        let parts: Vec<String> = c.value.split(", ").map(td).collect();
        parts.join(", ")
    } else {
        c.value.clone()
    };
    format!("{}: {value}", td(c.what))
}

fn line(e: &Entry) -> String {
    match &e.result {
        Ok(_) if e.positions => {
            crate::tf!(
                "Event saved, with the positions received. {}",
                words(&e.caught)
            )
        }
        Ok(_) => crate::tf!("Event saved. {}", words(&e.caught)),
        Err(e) => crate::tf!("Event not saved: {}", e.text()),
    }
}

fn write(dir: &Path, save: &Save, unix_s: u64) -> Result<PathBuf, Failure> {
    std::fs::create_dir_all(dir)?;
    let files = std::fs::read_dir(dir)?.flatten();
    let csv = |p: &Path| p.extension().is_some_and(|x| x == "csv");
    if files.filter(|f| csv(&f.path())).count() >= MAX_FILES {
        return Err(Failure::Full);
    }
    let stem = save.caught.file_stem(unix_s);
    let mut path = dir.join(format!("{stem}.csv"));
    let mut n = 1;
    while path.exists() {
        n += 1;
        path = dir.join(format!("{stem}-{n}.csv"));
    }
    crate::settings::write_atomic(&path, &save.csv)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mv_deck::hal::Origin;
    use mv_deck::timeline::Lane;

    #[test]
    fn no_file_is_replaced_and_a_full_folder_is_said() {
        let dir = std::env::temp_dir().join(format!("mv-deck-events-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let save = Save {
            caught: Caught {
                t_us: 0,
                lane: Lane::Reports,
                origin: Origin::Simulated,
                what: "Report",
                value: "missed".into(),
                fixed_words: true,
            },
            csv: "t_s\n".into(),
            positions: false,
        };
        let mut e = Events::default();
        e.write(dir.clone(), save.clone(), 5);
        assert!(e.collect(true).is_some());
        e.write(dir.clone(), save.clone(), 5);
        e.collect(true);
        let names: Vec<_> = e
            .done
            .iter()
            .map(|d| d.result.clone().unwrap())
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names,
            [
                "simulated-5-report-missed-2.csv",
                "simulated-5-report-missed.csv"
            ]
        );
        for k in e.saved..MAX_FILES {
            std::fs::write(dir.join(format!("{k}.csv")), "").unwrap();
        }
        e.write(dir.clone(), save, 6);
        assert!(e.collect(true).unwrap().contains("folder is full"));
        assert_eq!(e.done[0].result, Err(Failure::Full));
        assert_eq!(e.saved, 2);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), MAX_FILES);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
