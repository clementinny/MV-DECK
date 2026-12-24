//! New programs for the controllers: which files are there, and installing
//! them. The ESP32's goes over its link. The RP2040 is sent into its ROM
//! loader, which appears as a drive, and the file is copied there.
use crate::i18n::t as tr;
use crate::live::Live;
use mv_deck::hal::Outcome;
use mv_deck::protocol::{capability, Device};
use mv_deck::update::{copy_to_loader, loader_drive, practice, Fault, Image, Kind, Sending, Step};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::{Duration, Instant};

/// Where the Debian package puts the programs of its own version.
const PACKAGED: &str = "/usr/share/mv-deck/firmware";
/// Folder for others, beside the program and in the captures folder.
pub const FOLDER: &str = "firmware";
/// The loader's drive has to appear within this time.
const LOOK_FOR: Duration = Duration::from_secs(30);
/// The board has to come back within this time after the copy.
const COME_BACK: Duration = Duration::from_secs(30);

pub const KINDS: [Kind; 2] = [Kind::Sensor, Kind::Panel];

/// A program that can be installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// `None` for the invented one.
    pub path: Option<PathBuf>,
    pub image: Image,
}

/// What a search found: good files, and names of files with what is wrong.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shelf {
    pub good: Vec<Found>,
    pub bad: Vec<(String, String)>,
}

/// Look through the folders. The newest version comes first.
pub fn search(folders: &[PathBuf]) -> Shelf {
    let mut shelf = Shelf::default();
    for dir in folders {
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                let end = p.extension().map(|e| e.to_ascii_lowercase());
                p.is_file() && end.is_some_and(|e| e == "bin" || e == "uf2")
            })
            .take(100)
            .collect();
        files.sort();
        for path in files {
            match Image::open(&path) {
                Ok(image) if shelf.good.iter().any(|f| f.image == image) => {}
                Ok(image) => shelf.good.push(Found {
                    path: Some(path),
                    image,
                }),
                Err(why) => {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    shelf.bad.push((name.into_owned(), tr(why.text()).into()));
                }
            }
        }
    }
    shelf
        .good
        .sort_by_key(|f| std::cmp::Reverse(f.image.version));
    shelf
}

/// How far the RP2040 is.
#[derive(Debug, Default)]
pub enum Panel {
    #[default]
    Idle,
    /// Asked to restart into its loader.
    Asked(u16),
    /// Waiting for the drive and copying, on a thread.
    Copying(Receiver<Result<(), String>>),
    /// Copied; waiting for its first word.
    Waiting(Instant),
    Done,
    /// Copied, but no link to it is open that could tell the version.
    Copied,
    Failed(String),
}

impl Panel {
    pub fn running(&self) -> bool {
        matches!(self, Self::Asked(_) | Self::Copying(_) | Self::Waiting(_))
    }
}

/// Lists the roots of the mounted sticks.
type Drives = fn() -> Vec<PathBuf>;

pub struct Updates {
    pub shelf: Shelf,
    search: Option<Receiver<Shelf>>,
    searched: bool,
    /// Which file is chosen for each kind.
    pub chosen: [usize; 2],
    /// The person is asked whether to install this kind.
    pub ask: Option<Kind>,
    pub sending: Option<Sending>,
    /// Refused before anything was sent.
    pub refused: Option<Fault>,
    pub panel: Panel,
    panel_image: Option<Image>,
    panel_boot: Option<u32>,
    drives: Drives,
}

impl Default for Updates {
    fn default() -> Self {
        Self {
            shelf: Shelf::default(),
            search: None,
            searched: false,
            chosen: [0; 2],
            ask: None,
            sending: None,
            refused: None,
            panel: Panel::Idle,
            panel_image: None,
            panel_boot: None,
            drives: crate::places::roots,
        }
    }
}

fn index(kind: Kind) -> usize {
    usize::from(kind == Kind::Panel)
}

impl Updates {
    /// Look for files again.
    pub fn look(&mut self, captures: &Path) {
        let mut folders = vec![captures.join(FOLDER)];
        if let Some(dir) = std::env::current_exe()
            .ok()
            .and_then(|p| Some(p.parent()?.join(FOLDER)))
        {
            folders.push(dir);
        }
        folders.push(PACKAGED.into());
        let (tx, rx) = channel();
        self.searched = true;
        crate::i18n::spawn(move || {
            let _ = tx.send(search(&folders));
        });
        self.search = Some(rx);
    }

    /// The files of one kind, newest first.
    pub fn files(&self, kind: Kind) -> impl Iterator<Item = &Found> {
        self.shelf.good.iter().filter(move |f| f.image.kind == kind)
    }

    pub fn file(&self, kind: Kind) -> Option<&Found> {
        let n = self.files(kind).count().max(1);
        self.files(kind).nth(self.chosen[index(kind)] % n)
    }

    pub fn next_file(&mut self, kind: Kind) {
        let n = self.files(kind).count().max(1);
        let c = &mut self.chosen[index(kind)];
        *c = (*c + 1) % n;
        self.ask = None;
    }

    pub fn busy(&self) -> bool {
        self.panel.running() || self.sending.as_ref().is_some_and(Sending::running)
    }

    /// The simulator has something to install as well: an invented program.
    fn practise(&mut self, link: &Live) {
        let invented = |f: &Found| f.path.is_none();
        let version = link.devices.epoch.map(|e| e.firmware);
        match version
            .filter(|_| link.running() && link.source == crate::live::SourceSpec::Simulator)
        {
            Some([a, b, c]) if !self.busy() => {
                let next = [a, b, c.wrapping_add(1)];
                if !self
                    .shelf
                    .good
                    .iter()
                    .any(|f| invented(f) && f.image.version == next)
                {
                    self.shelf.good.retain(|f| !invented(f));
                    if let Ok(image) = Image::read(practice(next, 24_000)) {
                        self.shelf.good.insert(0, Found { path: None, image });
                    }
                }
            }
            Some(_) => {}
            None => self.shelf.good.retain(|f| !invented(f)),
        }
    }

    /// Start installing the chosen file. `link` is the controller's.
    pub fn install(&mut self, kind: Kind, link: &mut Live) {
        self.ask = None;
        let Some(image) = self
            .file(kind)
            .map(|f| f.image.clone())
            .filter(|_| !self.busy())
        else {
            return;
        };
        match kind {
            Kind::Sensor => match Sending::new(image, &link.devices, link.now_us()) {
                Ok(s) => (self.sending, self.refused) = (Some(s), None),
                Err(f) => (self.sending, self.refused) = (None, Some(f)),
            },
            Kind::Panel => {
                let there = link.running()
                    && link
                        .devices
                        .epoch
                        .is_some_and(|e| e.device == Device::Panel);
                self.panel_boot = link.devices.epoch.filter(|_| there).map(|e| e.boot_id);
                self.panel_image = Some(image);
                if there && link.devices.has(capability::LOADER) {
                    self.panel = Panel::Asked(link.ask_for_loader());
                } else {
                    // Someone holds BOOT while plugging it in.
                    self.copy();
                }
            }
        }
    }

    fn copy(&mut self) {
        let Some(image) = self.panel_image.clone() else {
            return;
        };
        let ((tx, rx), drives) = (channel(), self.drives);
        crate::i18n::spawn(move || {
            let _ = tx.send(copy_when_there(&image, drives));
        });
        self.panel = Panel::Copying(rx);
    }

    pub fn stop(&mut self, link: &mut Live) {
        if let Some(s) = &mut self.sending {
            link.stop_update(s);
        }
    }

    /// Called in every frame. `sensor` and `panel` are the links of the two
    /// controllers. Returns a note for the person when something ended.
    pub fn poll_files(&mut self, here: bool, captures: &Path) {
        if here && !self.searched {
            self.look(captures);
        }
        if let Some(rx) = &self.search {
            match rx.try_recv() {
                Ok(shelf) => {
                    let invented = self.shelf.good.iter().find(|f| f.path.is_none()).cloned();
                    self.shelf = shelf;
                    if let Some(f) = invented {
                        self.shelf.good.insert(0, f);
                    }
                    self.search = None;
                }
                Err(TryRecvError::Disconnected) => self.search = None,
                Err(TryRecvError::Empty) => {}
            }
        }
    }

    pub fn poll_sensor(&mut self, link: &mut Live) -> Option<String> {
        self.practise(link);
        let s = self.sending.as_mut().filter(|s| s.running())?;
        link.drive_update(s);
        match s.step {
            Step::Done => {
                let [a, b, c] = s.image.version;
                Some(crate::tf!(
                    "The ESP32 runs program {}",
                    format!("{a}.{b}.{c}")
                ))
            }
            Step::Failed(f) => Some(tr(f.text()).into()),
            _ => None,
        }
    }

    pub fn poll_panel(&mut self, link: &Live) -> Option<String> {
        let epoch = link
            .devices
            .epoch
            .filter(|e| link.running() && e.device == Device::Panel);
        match &mut self.panel {
            Panel::Asked(c) => {
                let found = link
                    .devices
                    .results
                    .iter()
                    .rev()
                    .find(|r| r.correlation == *c);
                match found.map(|r| r.outcome)? {
                    // It may have left before its answer was read.
                    Outcome::Ok | Outcome::Timeout => self.copy(),
                    Outcome::Refused(_) => {
                        self.panel = Panel::Failed(tr("The panel refused. Hold BOOT while plugging it in, then try again.").into());
                    }
                }
            }
            Panel::Copying(rx) => match rx.try_recv() {
                Ok(Ok(())) => self.panel = Panel::Waiting(Instant::now()),
                Ok(Err(e)) => self.panel = Panel::Failed(e),
                Err(TryRecvError::Disconnected) => {
                    self.panel = Panel::Failed(tr("The copy stopped.").into());
                }
                Err(TryRecvError::Empty) => {}
            },
            Panel::Waiting(since) => {
                let want = self.panel_image.as_ref().map(|i| i.version);
                match epoch.filter(|e| Some(e.boot_id) != self.panel_boot) {
                    Some(e) if Some(e.firmware) == want => {
                        self.panel = Panel::Done;
                        let [a, b, c] = e.firmware;
                        return Some(crate::tf!(
                            "The panel runs program {}",
                            format!("{a}.{b}.{c}")
                        ));
                    }
                    Some(_) => {
                        self.panel =
                            Panel::Failed(tr("The panel came back with another version.").into());
                    }
                    None if since.elapsed() > COME_BACK => {
                        self.panel = match self.panel_boot {
                            Some(_) => Panel::Failed(tr("The panel has not come back. Unplug it and plug it in again. If that does not help, hold BOOT while plugging it in and install once more.").into()),
                            None => Panel::Copied,
                        };
                    }
                    None => {}
                }
            }
            _ => return None,
        }
        match &self.panel {
            Panel::Failed(e) => Some(e.clone()),
            _ => None,
        }
    }
}

/// Wait for the loader's drive and copy the program onto it.
fn copy_when_there(image: &Image, drives: Drives) -> Result<(), String> {
    let end = Instant::now() + LOOK_FOR;
    loop {
        if let Some(drive) = loader_drive(&drives()) {
            return copy_to_loader(image, &drive)
                .map_err(|e| crate::tf!("Could not copy it: {}", e));
        }
        crate::places::mount_loader();
        if Instant::now() > end {
            return Err(tr("The panel's drive RPI-RP2 did not appear. Hold BOOT while plugging it in, then try again.").into());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_sorted_and_bad_ones_named() {
        let root = std::env::temp_dir().join(format!("mv-deck-shelf-{}", std::process::id()));
        let (a, b) = (root.join("a"), root.join("b"));
        for d in [&a, &b] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(a.join("old.bin"), practice([0, 8, 0], 900)).unwrap();
        std::fs::write(b.join("new.BIN"), practice([0, 10, 0], 900)).unwrap();
        std::fs::write(b.join("same.bin"), practice([0, 8, 0], 900)).unwrap();
        std::fs::write(b.join("cut.bin"), &practice([0, 9, 0], 900)[..500]).unwrap();
        std::fs::write(b.join("notes.txt"), "no program").unwrap();
        let s = search(&[root.join("missing"), a, b]);
        let versions: Vec<_> = s.good.iter().map(|f| f.image.version).collect();
        assert_eq!(versions, [[0, 10, 0], [0, 8, 0]]);
        assert_eq!(
            s.bad,
            [("cut.bin".to_owned(), "damaged or incomplete".to_owned())]
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Stands at the other end of a serial line and plays the panel.
    #[cfg(target_os = "linux")]
    struct FarEnd {
        child: std::process::Child,
        to: std::process::ChildStdin,
        from: Receiver<Vec<u8>>,
        path: String,
        frames: mv_deck::protocol::Deframer,
    }

    #[cfg(target_os = "linux")]
    impl FarEnd {
        fn new() -> Self {
            use std::io::{BufRead, BufReader, Read};
            const PTY: &str = "import os,pty,select,sys,tty\nm,s=pty.openpty();tty.setraw(s);print(os.ttyname(s),flush=True)\nwhile 1:\n r=select.select([m,0],[],[])[0]\n if m in r: os.write(1,os.read(m,4096))\n if 0 in r:\n  d=os.read(0,4096)\n  if not d: break\n  os.write(m,d)";
            let mut child = std::process::Command::new("python3")
                .args(["-c", PTY])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .spawn()
                .expect("python3");
            let to = child.stdin.take().unwrap();
            let mut out = BufReader::new(child.stdout.take().unwrap());
            let mut path = String::new();
            out.read_line(&mut path).unwrap();
            let (tx, from) = channel();
            std::thread::spawn(move || {
                let mut b = [0; 4096];
                while let Ok(n @ 1..) = out.read(&mut b) {
                    let _ = tx.send(b[..n].to_vec());
                }
            });
            Self {
                child,
                to,
                from,
                path: path.trim().into(),
                frames: Default::default(),
            }
        }

        fn say(&mut self, message: mv_deck::protocol::Message) {
            use std::io::Write;
            let f = mv_deck::protocol::Frame {
                seq: 0,
                ticks: 1_000,
                message,
            };
            self.to.write_all(&f.encode()).unwrap();
            self.to.flush().unwrap();
        }

        fn hello(&mut self, firmware: [u8; 3], boot_id: u32) {
            self.say(mv_deck::protocol::Message::Hello {
                device: Device::Panel,
                hw_rev: 3,
                firmware,
                boot_id,
                tick_hz: 1_000_000,
                capabilities: capability::STATUS | capability::LOADER,
            });
        }

        /// Answers every request; true when it was sent into its loader.
        fn answer(&mut self) -> bool {
            use mv_deck::protocol::{command, status, update::LOADER_KEY, Message};
            let mut asked = Vec::new();
            for b in self.from.try_iter() {
                self.frames.push(&b, |r| {
                    if let Ok(f) = r {
                        asked.push(f.message);
                    }
                });
            }
            let mut left = false;
            for m in asked {
                if let Message::Request {
                    correlation,
                    command: c,
                    args,
                } = m
                {
                    left |= c == command::ENTER_LOADER && args == LOADER_KEY;
                    self.say(Message::Ack {
                        correlation,
                        status: status::OK,
                    });
                }
            }
            left
        }
    }

    #[cfg(target_os = "linux")]
    impl Drop for FarEnd {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn the_panel_is_updated_through_its_loader() {
        fn drive() -> PathBuf {
            std::env::temp_dir().join(format!("mv-deck-rp2-{}", std::process::id()))
        }
        let image = Image {
            kind: Kind::Panel,
            version: [0, 7, 0],
            bytes: vec![1; 2048],
        };
        let mut far = FarEnd::new();
        let mut link = Live::default();
        link.source = crate::live::SourceSpec::Serial {
            path: far.path.clone(),
            baud: 115_200,
        };
        link.log_root = None;
        link.start();
        let mut u = Updates {
            drives: || vec![drive()],
            ..Updates::default()
        };
        u.shelf.good.push(Found { path: None, image });
        let mut notes = Vec::new();
        let mut step = |u: &mut Updates,
                        link: &mut Live,
                        far: &mut FarEnd,
                        until: &dyn Fn(&Updates, &Live) -> bool| {
            let end = Instant::now() + Duration::from_secs(8);
            let mut left = false;
            while Instant::now() < end && !until(u, link) {
                link.poll();
                left |= far.answer();
                notes.extend(u.poll_panel(link));
                std::thread::sleep(Duration::from_millis(5));
            }
            left
        };
        std::thread::sleep(Duration::from_millis(300));
        far.hello([0, 6, 0], 7);
        step(&mut u, &mut link, &mut far, &|_, l| {
            l.devices.epoch.is_some()
        });
        u.install(Kind::Panel, &mut link);
        assert!(matches!(u.panel, Panel::Asked(_)));
        let left = step(&mut u, &mut link, &mut far, &|u, _| {
            matches!(u.panel, Panel::Copying(_))
        });
        assert!(left && u.busy(), "the panel was asked to leave");
        // Its drive appears, takes the file and goes.
        std::fs::create_dir_all(drive()).unwrap();
        let info = drive().join("INFO_UF2.TXT");
        std::fs::write(info, "Board-ID: RPI-RP2").unwrap();
        step(&mut u, &mut link, &mut far, &|u, _| {
            matches!(u.panel, Panel::Waiting(_))
        });
        let copied = std::fs::read(drive().join(mv_deck::update::PANEL_FILE)).unwrap();
        assert_eq!(copied, vec![1; 2048]);
        std::fs::remove_dir_all(drive()).unwrap();
        // The old greeting is no success, the new one is.
        far.hello([0, 6, 0], 7);
        far.hello([0, 7, 0], 8);
        step(&mut u, &mut link, &mut far, &|u, _| !u.busy());
        assert!(matches!(u.panel, Panel::Done), "{:?}", u.panel);
        assert_eq!(notes, ["The panel runs program 0.7.0"]);
        link.stop();
    }
}
