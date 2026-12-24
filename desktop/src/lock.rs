//! The screen lock: its PIN on disk, what is being typed, and when it locks
//! by itself. What it protects, and what not, is in docs/security.md.
use crate::i18n::t as tr;
use mv_deck::lock::{fits, too_easy, Answer, Pin, LONGEST};
use std::path::PathBuf;

/// Minutes without a touch until it locks; 0 for never.
pub const AFTER_MIN: [u16; 4] = [5, 15, 60, 0];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Change,
    Remove,
}

/// What the number keys are open for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// The deck is locked.
    Locked,
    /// The present PIN is asked before it is changed or removed.
    Present(Next),
    New,
    /// The new PIN once more.
    Again(String),
}

#[derive(Default)]
pub struct Lock {
    pin: Option<Pin>,
    pub step: Option<Step>,
    pub typed: String,
    pub message: Option<String>,
    path: Option<PathBuf>,
    /// Rounds of the hash; `None` for the usual number.
    pub rounds: Option<u32>,
}

/// Only the owner may read it.
fn keep(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    // An old one could have other rights.
    let _ = std::fs::remove_file(&tmp);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(&tmp)?;
    f.write_all(text.as_bytes())?;
    // After a power failure there is the old file or the new one.
    f.sync_all()?;
    std::fs::rename(&tmp, path)
}

impl Lock {
    /// Read the PIN and lock the screen if there is one. False when the file
    /// is damaged: then there is no PIN. Whoever can damage the file could
    /// also delete it, so refusing to open would protect nothing.
    pub fn open(&mut self, path: Option<PathBuf>) -> bool {
        *self = Self {
            path,
            rounds: self.rounds,
            ..Self::default()
        };
        let Some(Ok(text)) = self.path.as_ref().map(std::fs::read_to_string) else {
            return true;
        };
        self.pin = Pin::parse(&text);
        self.now();
        self.pin.is_some()
    }

    pub fn is_set(&self) -> bool {
        self.pin.is_some()
    }

    /// A PIN can be kept on this computer.
    pub fn possible(&self) -> bool {
        self.path.is_some()
    }

    pub fn locked(&self) -> bool {
        self.step == Some(Step::Locked)
    }

    /// The number keys cover the screen.
    pub fn asks(&self) -> bool {
        self.step.is_some()
    }

    fn go(&mut self, step: Option<Step>) {
        (self.step, self.message) = (step, None);
        self.typed.clear();
    }

    /// Lock the screen.
    pub fn now(&mut self) {
        if self.is_set() {
            self.go(Some(Step::Locked));
        }
    }

    pub fn begin(&mut self, next: Next) {
        if self.locked() || !self.possible() {
            return;
        }
        self.go(match (self.is_set(), next) {
            (true, n) => Some(Step::Present(n)),
            (false, Next::Change) => Some(Step::New),
            (false, Next::Remove) => None,
        });
    }

    /// Leave the number keys. A locked screen stays locked.
    pub fn cancel(&mut self) {
        if !self.locked() {
            self.go(None);
        }
    }

    pub fn key(&mut self, c: char) {
        self.message = None;
        match c {
            '<' => {
                self.typed.pop();
            }
            '0'..='9' if self.typed.len() < LONGEST => self.typed.push(c),
            _ => {}
        }
    }

    /// Seconds until a PIN is looked at again.
    pub fn wait_s(&mut self, now: u64) -> u64 {
        if matches!(self.step, Some(Step::New | Step::Again(_)) | None) {
            return 0;
        }
        self.pin.as_mut().map_or(0, |p| {
            p.settle(now);
            p.wait_s(now)
        })
    }

    fn save(&mut self) -> Result<(), String> {
        let Some(path) = &self.path else {
            return Err("—".into());
        };
        match &self.pin {
            Some(p) => keep(path, &p.text()),
            None => std::fs::remove_file(path),
        }
        .map_err(|e| crate::tf!("Could not save {}: {}", path.display(), e))
    }

    /// Take what was typed. Gives a text to show once the keys are closed.
    pub fn enter(&mut self, now: u64) -> Option<String> {
        let typed = std::mem::take(&mut self.typed);
        let step = self.step.clone()?;
        match step {
            Step::Locked | Step::Present(_) => {
                let pin = self.pin.as_mut()?;
                pin.settle(now);
                let had = pin.failed;
                let answer = pin.check(&typed, now);
                match answer {
                    Answer::Wait(_) => return None,
                    Answer::Wrong => {
                        // Kept, so that a restart gives no fresh tries.
                        let _ = self.save();
                        self.message = Some(tr("Wrong PIN").into());
                        return None;
                    }
                    Answer::Right if had > 0 => {
                        let _ = self.save();
                    }
                    Answer::Right => {}
                }
                match step {
                    Step::Present(Next::Change) => self.go(Some(Step::New)),
                    Step::Present(Next::Remove) => {
                        self.pin = None;
                        self.go(None);
                        return Some(match self.save() {
                            Ok(()) => tr("The PIN is removed.").into(),
                            Err(e) => e,
                        });
                    }
                    _ => {
                        self.go(None);
                        // Somebody tried while the owner was away.
                        return (had > 0)
                            .then(|| crate::tf!("Wrong PINs since it was last opened: {}", had));
                    }
                }
            }
            Step::New => {
                self.message = if !fits(&typed) {
                    Some(tr("Use 4 to 8 digits.").into())
                } else if too_easy(&typed) {
                    Some(tr("Too easy to guess. Not the same digit, nor digits in a row.").into())
                } else {
                    self.go(Some(Step::Again(typed)));
                    None
                };
            }
            Step::Again(first) if first == typed => {
                self.pin = match self.rounds {
                    Some(r) => Pin::with_rounds(&typed, r),
                    None => Pin::new(&typed),
                };
                self.go(None);
                return Some(match self.save() {
                    Ok(()) => tr("The PIN is set. The padlock at the top locks the screen.").into(),
                    Err(e) => {
                        // Not kept: it would be gone after a restart.
                        self.pin = None;
                        e
                    }
                });
            }
            Step::Again(_) => {
                self.go(Some(Step::New));
                self.message = Some(tr("The two PINs differ. Begin again.").into());
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enter(l: &mut Lock, pin: &str, now: u64) -> Option<String> {
        pin.chars().for_each(|c| l.key(c));
        l.enter(now)
    }

    #[test]
    fn a_pin_is_set_used_changed_and_removed() {
        let dir = std::env::temp_dir().join(format!("mv-deck-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("lock.conf");
        let fresh = || {
            let mut l = Lock {
                rounds: Some(5),
                ..Lock::default()
            };
            assert!(l.open(Some(path.clone())));
            l
        };
        let mut l = fresh();
        l.now();
        assert!(!l.asks(), "nothing to lock with");
        l.begin(Next::Change);
        for (pin, why) in [("12", "4 to 8"), ("1111", "easy"), ("1234", "easy")] {
            assert_eq!(enter(&mut l, pin, 1), None);
            assert!(l.message.as_ref().unwrap().contains(why), "{pin}");
        }
        enter(&mut l, "4711", 1);
        enter(&mut l, "4712", 1);
        assert_eq!(l.step, Some(Step::New), "typed differently");
        enter(&mut l, "4711", 1);
        assert!(enter(&mut l, "4711", 1).unwrap().contains("is set"));
        assert!(!l.asks());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }

        // After a restart it is locked, and Cancel does not open it.
        let mut l = fresh();
        assert!(l.locked());
        l.cancel();
        l.begin(Next::Remove);
        assert!(l.locked());
        for _ in 0..5 {
            enter(&mut l, "0000", 100);
        }
        assert_eq!(l.wait_s(100), 30);
        let mut l = fresh();
        assert_eq!(l.wait_s(110), 20, "a restart gives no fresh tries");
        enter(&mut l, "4711", 110);
        assert!(l.locked(), "not looked at while waiting");
        let said = enter(&mut l, "4711", 131).unwrap();
        assert!(!l.asks() && said.contains('5'), "{said}");

        l.begin(Next::Change);
        enter(&mut l, "4711", 140);
        enter(&mut l, "2580", 140);
        enter(&mut l, "2580", 140);
        let mut l = fresh();
        enter(&mut l, "4711", 150);
        assert!(l.locked(), "the old one is worth nothing");
        enter(&mut l, "2580", 150);
        l.begin(Next::Remove);
        assert!(enter(&mut l, "2580", 160).is_some());
        assert!(!l.is_set() && !path.exists());

        std::fs::write(&path, "pin = half a li").unwrap();
        let mut l = Lock::default();
        assert!(!l.open(Some(path.clone())), "said");
        assert!(!l.asks(), "a damaged file does not lock the owner out");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
