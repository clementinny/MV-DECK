//! Remote controls: the files with their keys, learning a new key and
//! sending one.
use crate::i18n::t as tr;
use crate::live::Live;
use crate::model::RemoteCommand as Cmd;
use mv_deck::infrared::{self, Key, Signal};
use mv_deck::protocol::{field::infrared as f, subsystem::INFRARED as SUB};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// In the captures folder.
pub const FOLDER: &str = "remotes";
const SUFFIX: &str = "ir";

/// Names that collections of remotes use, in the order one learns them.
pub const NAMES: [&str; 28] = [
    "Power", "Vol_up", "Vol_dn", "Mute", "Ch_next", "Ch_prev", "Source", "Menu", "Up", "Down",
    "Left", "Right", "Ok", "Back", "Home", "Play", "Pause", "Stop", "1", "2", "3", "4", "5", "6",
    "7", "8", "9", "0",
];

/// A key's name for people.
pub fn label(name: &str) -> String {
    match name {
        "Power" => tr("On / off").into(),
        "Vol_up" => tr("Volume +").into(),
        "Vol_dn" => tr("Volume −").into(),
        "Mute" => tr("Mute").into(),
        "Ch_next" => tr("Channel +").into(),
        "Ch_prev" => tr("Channel −").into(),
        "Source" => tr("Input").into(),
        "Menu" => tr("Menu").into(),
        "Up" => tr("Up").into(),
        "Down" => tr("Down").into(),
        "Left" => tr("Left").into(),
        "Right" => tr("Right").into(),
        "Back" => tr("Back").into(),
        "Home" => tr("Home").into(),
        "Play" => tr("Play").into(),
        "Pause" => tr("Pause").into(),
        "Stop" => tr("Stop").into(),
        other => other.replace('_', " "),
    }
}

pub struct Remote {
    pub path: PathBuf,
    pub name: String,
    pub keys: Vec<Key>,
    /// Keys in the file of a kind not known here. A file with such keys is
    /// never written, or they would be lost.
    pub unknown: usize,
}

#[derive(Default)]
pub enum Mode {
    #[default]
    Use,
    /// Typing the name of a new remote.
    Naming(String),
    Learning {
        name: String,
        heard: Option<Signal>,
    },
    /// The next key pressed is removed.
    Removing,
}

#[derive(Default)]
pub struct RemoteState {
    pub remotes: Vec<Remote>,
    pub at: usize,
    pub mode: Mode,
    pub message: Option<String>,
    dir: PathBuf,
    /// Changes with every press, see [`mv_deck::infrared::Code::signal`].
    toggle: bool,
    /// Signals heard up to now.
    seen: u64,
    /// Which key was sent, and when.
    pub sent: Option<(usize, Instant)>,
    here: bool,
}

fn read(path: PathBuf) -> Option<Remote> {
    let is = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(SUFFIX));
    // Even a large remote needs a few hundred kilobytes.
    let small =
        |p: &PathBuf| std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() < 2_000_000);
    let text = (is && small(&path)).then(|| std::fs::read(&path).ok())??;
    let (keys, unknown) = infrared::parse(&String::from_utf8_lossy(&text))?;
    let name = path.file_stem()?.to_string_lossy().into_owned();
    Some(Remote {
        path,
        name,
        keys,
        unknown,
    })
}

impl RemoteState {
    pub fn remote(&self) -> Option<&Remote> {
        self.remotes.get(self.at)
    }

    /// Read the folder again and stay with the same remote.
    fn list(&mut self) {
        let stay = self.remote().map(|r| r.path.clone());
        let files = std::fs::read_dir(&self.dir).into_iter().flatten().flatten();
        self.remotes = files.filter_map(|e| read(e.path())).collect();
        self.remotes.sort_by_key(|r| r.name.to_lowercase());
        self.at = self
            .remotes
            .iter()
            .position(|r| Some(&r.path) == stay.as_ref())
            .unwrap_or(0);
    }

    fn choose(&mut self, path: &Path) {
        self.list();
        self.at = self
            .remotes
            .iter()
            .position(|r| r.path == path)
            .unwrap_or(0);
    }

    /// Call every frame. Listens only while a key is being learned here.
    pub fn update(&mut self, here: bool, captures: &Path, link: &mut Live) {
        if here && !self.here {
            self.dir = captures.join(FOLDER);
            self.list();
        }
        if !here && self.here {
            (self.mode, self.message) = (Mode::Use, None);
        }
        self.here = here;
        if !link.running() {
            return;
        }
        if let Mode::Learning { heard, .. } = &mut self.mode {
            let ear = &link.devices.infrared;
            if heard.is_none() && ear.total > self.seen {
                *heard = ear.heard.back().map(|h| h.1.clone());
            }
            self.seen = ear.total;
        }
        let want = matches!(self.mode, Mode::Learning { heard: None, .. });
        let d = &link.devices;
        let have = d.value(SUB, f::LISTEN);
        let asked = d.pending_for(SUB, f::LISTEN).is_some();
        if have.is_some_and(|h| (h == 1) != want) && !asked && !d.passive {
            let _ = link.set(SUB, f::LISTEN, want.into(), "infrared receiver");
        }
    }

    /// The first usual name that this remote has no key for.
    fn next_name(&self, after: Option<&str>) -> String {
        let has = |n: &str| {
            self.remote()
                .is_some_and(|r| r.keys.iter().any(|k| k.name == n))
        };
        let from = after
            .and_then(|a| NAMES.iter().position(|n| *n == a))
            .map_or(0, |k| k + 1);
        let around = (0..NAMES.len()).map(|k| NAMES[(from + k) % NAMES.len()]);
        let free = around.clone().find(|n| !has(n));
        free.unwrap_or("Power").to_owned()
    }

    fn learn(&mut self, after: Option<&str>, link: &Live) {
        self.seen = link.devices.infrared.total;
        self.mode = Mode::Learning {
            name: self.next_name(after),
            heard: None,
        };
    }

    /// Write the chosen remote with these keys.
    fn write(&mut self, keys: Vec<Key>) -> bool {
        let Some(r) = self.remotes.get_mut(self.at) else {
            return false;
        };
        if let Err(e) = crate::settings::write_atomic(&r.path, &infrared::file(&keys)) {
            self.message = Some(crate::tf!("Not saved: {}", e));
            return false;
        }
        r.keys = keys;
        true
    }

    fn create(&mut self, text: &str) -> Result<(), String> {
        let name = crate::files::folder_name(text)?;
        let path = self.dir.join(format!("{name}.{SUFFIX}"));
        if path.exists() {
            return Err(tr("There is already something with this name.").into());
        }
        crate::settings::write_atomic(&path, &infrared::file(&[]))
            .map_err(|e| crate::tf!("Not saved: {}", e))?;
        self.choose(&path);
        Ok(())
    }

    fn save_key(&mut self) -> Result<String, String> {
        let Mode::Learning {
            name,
            heard: Some(s),
        } = &self.mode
        else {
            return Err(String::new());
        };
        let name = name.trim().to_owned();
        if name.is_empty() {
            return Err(tr("Type a name first.").into());
        }
        let r = self.remote().ok_or(String::new())?;
        if r.keys.iter().any(|k| k.name == name) {
            return Err(tr("This remote already has a key with this name.").into());
        }
        let mut keys = r.keys.clone();
        keys.push(Key::heard(&name, s));
        if self.write(keys) {
            Ok(name)
        } else {
            Err(self.message.take().unwrap_or_default())
        }
    }

    /// Take over a `.ir` file from somewhere else.
    pub fn import(&mut self, from: &Path) {
        let done = (|| {
            let r = read(from.to_owned())
                .ok_or_else(|| tr("This is not a file with infrared signals").to_owned())?;
            let to = self.dir.join(format!("{}.{SUFFIX}", r.name));
            if to.exists() {
                return Err(tr("There is already something with this name.").into());
            }
            std::fs::create_dir_all(&self.dir)
                .and_then(|()| std::fs::copy(from, &to))
                .map_err(|e| crate::tf!("Not saved: {}", e))?;
            Ok::<_, String>(to)
        })();
        match done {
            Ok(to) => {
                self.mode = Mode::Use;
                self.choose(&to);
                self.message = None;
            }
            Err(e) => self.message = Some(e),
        }
    }

    pub fn command(&mut self, c: Cmd, link: &mut Live) {
        self.message = None;
        let fixed = self.remote().is_some_and(|r| r.unknown > 0);
        match c {
            Cmd::Pick(n) => {
                let count = self.remotes.len() as i32;
                if count > 0 {
                    self.at = (self.at as i32 + n).rem_euclid(count) as usize;
                }
                (self.mode, self.sent) = (Mode::Use, None);
            }
            Cmd::New => {
                let taken = |n: &str| self.remotes.iter().any(|r| r.name == n);
                let mut name = "TV".to_owned();
                let mut k = 1;
                while taken(&name) {
                    k += 1;
                    name = format!("TV {k}");
                }
                self.mode = Mode::Naming(name);
            }
            Cmd::Create => {
                if let Mode::Naming(text) = &self.mode {
                    let text = text.clone();
                    match self.create(&text) {
                        Ok(()) => self.learn(None, link),
                        Err(e) => self.message = Some(e),
                    }
                }
            }
            Cmd::Learn | Cmd::Remove if fixed => {
                self.message = Some(tr("This file has keys of a kind the deck does not know. It stays as it is, so that they are not lost.").into());
            }
            Cmd::Learn if self.remote().is_some() => self.learn(None, link),
            Cmd::Learn => {}
            Cmd::Suggest(n) => {
                if let Mode::Learning { name, .. } = &mut self.mode {
                    let count = NAMES.len() as i32;
                    let at = NAMES
                        .iter()
                        .position(|x| x == name)
                        .map_or(-1, |k| k as i32);
                    *name = NAMES[(at + n).rem_euclid(count) as usize].to_owned();
                }
            }
            Cmd::Again => {
                self.seen = link.devices.infrared.total;
                if let Mode::Learning { heard, .. } = &mut self.mode {
                    *heard = None;
                }
            }
            Cmd::Save => match self.save_key() {
                Ok(name) => self.learn(Some(&name), link),
                Err(e) => self.message = Some(e),
            },
            Cmd::Cancel => self.mode = Mode::Use,
            Cmd::Remove => self.mode = Mode::Removing,
            Cmd::Press(k) => self.press(k.into(), link),
        }
    }

    fn press(&mut self, k: usize, link: &mut Live) {
        let Some(r) = self.remote() else { return };
        let Some(key) = r.keys.get(k) else { return };
        if matches!(self.mode, Mode::Removing) {
            let name = label(&key.name);
            let mut keys = r.keys.clone();
            keys.remove(k);
            self.mode = Mode::Use;
            if self.write(keys) {
                self.message = Some(crate::tf!("Removed: {}", name));
                self.sent = None;
            }
            return;
        }
        let d = &link.devices;
        let busy = d.value(SUB, f::SENDING) == Some(1) || d.pending_for(SUB, f::SENDING).is_some();
        if busy || !matches!(self.mode, Mode::Use) {
            return;
        }
        let signal = key.signal(!self.toggle);
        self.toggle = !self.toggle;
        match link.send_infrared(&signal) {
            Ok(()) => self.sent = Some((k, Instant::now())),
            Err(e) => {
                let why = crate::i18n::td(&e.to_string()).to_owned();
                self.message = Some(crate::tf!("Not sent: {}.", why));
            }
        }
    }
}
