//! The file manager's work: what is in the captures folder and on memory
//! sticks, and copying, renaming and deleting.
//!
//! Only things inside the captures folder can be renamed or deleted. A
//! memory stick is read, and copied to and from. Symbolic links are not
//! shown and not followed, so nothing outside these places is reached.
use crate::i18n::t as tr;
use crate::model::is_session_log;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Entries shown of one folder, newest first.
pub const SHOWN: usize = 500;
/// Folder on a memory stick that copies go into, and the one in the captures
/// folder for what comes from a stick.
const ON_STICK: &str = "MV-DECK";
const IMPORTED: &str = "imported";
/// Between two looks at the folder, and at the places.
const LIST_EVERY: Duration = Duration::from_secs(2);
const PROBE_EVERY: Duration = Duration::from_secs(if cfg!(windows) { 10 } else { 3 });
/// Left free on the target of a copy.
const SPARE: u64 = 4 << 20;
/// A name longer than this is refused.
const NAME_LIMIT: usize = 100;
/// The start of a session's name says where its data came from.
const ORIGINS: [&str; 2] = ["hardware-", "simulated-"];

/// Somewhere files can be: the captures folder, or a memory stick.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The stick's name; empty for the captures folder.
    pub name: String,
    pub root: PathBuf,
    /// Free and total bytes, when the system says.
    pub space: Option<(u64, u64)>,
    pub writable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub name: String,
    pub path: PathBuf,
    pub dir: bool,
    pub bytes: u64,
    /// Seconds since 1970.
    pub modified: Option<u64>,
}

/// What a file or folder is to this application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Folder,
    /// A recorded session, with its first log file.
    Session(PathBuf),
    /// One of the files a session is made of.
    SessionPart,
    /// A CSV that Replay reads.
    Capture,
    Table,
    Picture,
    Other,
}

#[derive(Clone, Debug)]
pub struct Detail {
    pub kind: Kind,
    /// The first lines, if it is text.
    pub preview: Vec<String>,
    pub picture: Option<Arc<egui::ColorImage>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    NoSpace { need: u64, free: u64 },
    Inside,
    Stopped,
    Other(String),
}

impl From<io::Error> for Failure {
    fn from(e: io::Error) -> Self {
        Self::Other(e.to_string())
    }
}

impl Failure {
    fn text(&self) -> String {
        use crate::browser::human_bytes as h;
        match self {
            Self::NoSpace { need, free } => {
                crate::tf!("{} are needed and {} are free", h(*need), h(*free))
            }
            Self::Inside => tr("a folder cannot be copied into itself").into(),
            Self::Stopped => tr("stopped").into(),
            Self::Other(e) => e.clone(),
        }
    }
}

/// What the person is being asked about the selected entry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Ask {
    #[default]
    Nothing,
    Delete,
    /// The new name, without the parts that stay.
    Rename(String),
}

/// A copy or a deletion on its own thread.
pub struct Job {
    pub name: String,
    pub copying: bool,
    pub total: Arc<AtomicU64>,
    pub done: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<Result<PathBuf, Failure>>>,
}

impl Job {
    fn start(
        name: String,
        copying: bool,
        work: impl FnOnce(&Progress) -> Result<PathBuf, Failure> + Send + 'static,
    ) -> Self {
        let (total, done) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
        let stop = Arc::new(AtomicBool::new(false));
        let p = Progress {
            total: Arc::clone(&total),
            done: Arc::clone(&done),
            stop: Arc::clone(&stop),
        };
        Self {
            name,
            copying,
            total,
            done,
            stop,
            thread: Some(crate::i18n::spawn(move || work(&p))),
        }
    }

    pub fn stop(&self) {
        self.stop.store(true, Relaxed);
    }

    /// From 0 to 1.
    pub fn part(&self) -> f32 {
        let total = self.total.load(Relaxed).max(1);
        (self.done.load(Relaxed) as f64 / total as f64).min(1.0) as f32
    }
}

impl Drop for Job {
    /// Nothing half-copied stays behind when the application closes.
    fn drop(&mut self) {
        self.stop();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Progress {
    total: Arc<AtomicU64>,
    done: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
}

type Probe = Arc<dyn Fn(&Path) -> Vec<Place> + Send + Sync>;
/// Files and bytes inside a folder.
type Measured = (u64, u64);

pub struct Files {
    /// The captures folder first, then memory sticks.
    pub places: Vec<Place>,
    /// Index of the place on screen.
    pub at: usize,
    pub dir: PathBuf,
    pub items: Vec<Item>,
    /// Entries that are not shown.
    pub more: usize,
    pub error: Option<String>,
    pub selected: Option<PathBuf>,
    pub detail: Option<Detail>,
    /// Of the selected folder, once counted.
    pub measured: Option<Measured>,
    pub ask: Ask,
    pub job: Option<Job>,
    measuring: Option<(PathBuf, JoinHandle<Measured>)>,
    probing: Option<JoinHandle<Vec<Place>>>,
    probed: Option<Instant>,
    listed: Option<Instant>,
    /// The open job's folder, which must keep its name and its notes.
    pub held: Option<PathBuf>,
    /// Finds the places. Tests put their own here.
    pub probe: Probe,
}

impl Default for Files {
    fn default() -> Self {
        Self {
            places: Vec::new(),
            at: 0,
            dir: PathBuf::new(),
            items: Vec::new(),
            more: 0,
            error: None,
            selected: None,
            detail: None,
            measured: None,
            ask: Ask::Nothing,
            job: None,
            measuring: None,
            probing: None,
            probed: None,
            listed: None,
            held: None,
            probe: Arc::new(crate::places::probe),
        }
    }
}

impl Files {
    pub fn place(&self) -> Option<&Place> {
        self.places.get(self.at)
    }

    pub fn in_captures(&self) -> bool {
        self.at == 0
    }

    pub fn item(&self) -> Option<&Item> {
        let s = self.selected.as_ref()?;
        self.items.iter().find(|i| i.path == *s)
    }

    /// Keep the folder, the places and a running job up to date. Returns a
    /// line to show when a job ended.
    pub fn update(&mut self, captures: &Path) -> Option<String> {
        if self.places.first().is_none_or(|p| p.root != captures) {
            // The first look, or another captures folder in the settings.
            self.places = vec![Place {
                name: String::new(),
                root: captures.to_owned(),
                space: None,
                writable: true,
            }];
            self.probed = None;
            self.show_place(0);
        }
        if self.probing.as_ref().is_some_and(JoinHandle::is_finished) {
            if let Some(Ok(found)) = self.probing.take().map(JoinHandle::join) {
                self.take_places(captures, found);
            }
        }
        let old = |t: Option<Instant>, d| t.is_none_or(|t| t.elapsed() >= d);
        if self.probing.is_none() && old(self.probed, PROBE_EVERY) {
            self.probed = Some(Instant::now());
            let (probe, root) = (Arc::clone(&self.probe), captures.to_owned());
            self.probing = Some(crate::i18n::spawn(move || probe(&root)));
        }
        if self
            .measuring
            .as_ref()
            .is_some_and(|(_, t)| t.is_finished())
        {
            if let Some((path, t)) = self.measuring.take() {
                if self.selected.as_ref() == Some(&path) {
                    self.measured = t.join().ok();
                }
            }
        }
        let note = self.finish_job();
        if old(self.listed, LIST_EVERY) {
            self.list();
        }
        note
    }

    fn take_places(&mut self, captures: &Path, found: Vec<Place>) {
        // Found for a folder that has been changed meanwhile.
        if found.first().is_none_or(|p| p.root != captures) {
            return;
        }
        let here = self.place().map(|p| p.root.clone());
        self.places = found;
        match self
            .places
            .iter()
            .position(|p| Some(&p.root) == here.as_ref())
        {
            Some(k) => self.at = k,
            // The stick was pulled out.
            None => self.show_place(0),
        }
    }

    fn finish_job(&mut self) -> Option<String> {
        let ended = |j: &Job| j.thread.as_ref().is_none_or(JoinHandle::is_finished);
        if !self.job.as_ref().is_some_and(ended) {
            return None;
        }
        let mut job = self.job.take()?;
        let result = job
            .thread
            .take()?
            .join()
            .unwrap_or_else(|_| Err(Failure::Other("the worker stopped unexpectedly".into())));
        self.probed = None;
        self.list();
        Some(match (result, job.copying) {
            (Ok(to), true) => crate::tf!("Copied to {}", to.display()),
            (Ok(_), false) => crate::tf!("Deleted {}", job.name),
            (Err(e), true) => crate::tf!("Not copied: {}", e.text()),
            (Err(e), false) => crate::tf!("Not deleted: {}", e.text()),
        })
    }

    pub fn show_place(&mut self, k: usize) {
        if let Some(p) = self.places.get(k) {
            self.dir = p.root.clone();
            self.at = k;
            self.select(None);
            self.list();
        }
    }

    /// Show a folder inside the captures folder.
    pub fn show_folder(&mut self, captures: &Path, dir: PathBuf) {
        self.update(captures);
        self.show_place(0);
        self.enter(dir);
    }

    fn enter(&mut self, dir: PathBuf) {
        self.dir = dir;
        self.select(None);
        self.list();
    }

    pub fn can_go_up(&self) -> bool {
        self.place().is_some_and(|p| p.root != self.dir)
    }

    pub fn up(&mut self) {
        if !self.can_go_up() {
            return;
        }
        let from = self.dir.clone();
        if let Some(p) = from.parent() {
            self.enter(p.to_owned());
            // Where one came from stays marked.
            self.select(Some(from));
        }
    }

    pub fn list(&mut self) {
        self.listed = Some(Instant::now());
        self.error = None;
        (self.items, self.more) = match list(&self.dir) {
            Ok(l) => l,
            // The folder is made with the first capture.
            Err(e) if e.kind() == io::ErrorKind::NotFound && self.in_captures() => {
                if self.can_go_up() {
                    return self.show_place(0);
                }
                (Vec::new(), 0)
            }
            Err(e) => {
                self.error = Some(e.to_string());
                (Vec::new(), 0)
            }
        };
        if self.selected.is_some() && self.item().is_none() {
            self.select(None);
        }
    }

    fn select(&mut self, path: Option<PathBuf>) {
        if self.selected == path {
            return;
        }
        self.ask = Ask::Nothing;
        self.measured = None;
        self.measuring = None;
        self.detail = path.as_deref().map(detail);
        if let Some(p) = path.clone().filter(|p| p.is_dir()) {
            let dir = p.clone();
            self.measuring = Some((p, crate::i18n::spawn(move || measure(&dir))));
        }
        self.selected = path;
    }

    /// Select an entry; one already selected is opened if it is a folder.
    pub fn touch(&mut self, k: usize) {
        let Some(i) = self.items.get(k) else { return };
        let (path, dir) = (i.path.clone(), i.dir);
        if self.selected.as_ref() == Some(&path) && dir {
            self.enter(path);
        } else {
            self.select(Some(path));
        }
    }

    pub fn step(&mut self, by: i32) {
        if self.items.is_empty() {
            return;
        }
        let last = self.items.len() as i32 - 1;
        let now = self
            .items
            .iter()
            .position(|i| Some(&i.path) == self.selected.as_ref());
        let k = now.map_or(0, |k| (k as i32 + by).clamp(0, last));
        self.select(Some(self.items[k as usize].path.clone()));
    }

    pub fn open_folder(&mut self) {
        if let Some(i) = self.item().filter(|i| i.dir) {
            let path = i.path.clone();
            self.enter(path);
        }
    }

    /// Why the selected entry can be neither renamed nor deleted. `busy` are
    /// the folders being written now.
    pub fn kept(&self, busy: &[PathBuf]) -> Option<&'static str> {
        let path = self.selected.as_ref()?;
        if !self.in_captures() {
            return Some(tr("On a memory stick files are only read and copied."));
        }
        let root = &self.places.first()?.root;
        if path == root || !path.starts_with(root) {
            return Some(tr(
                "Only what is inside the captures folder can be changed.",
            ));
        }
        let held = |h: &PathBuf| h.starts_with(path) || *path == h.join(crate::jobs::FILE);
        if self.held.as_ref().is_some_and(held) {
            return Some(tr("It belongs to the open job. Close the job first."));
        }
        if busy
            .iter()
            .any(|b| b.starts_with(path) || path.starts_with(b))
        {
            return Some(tr("It is being written now. Stop the source first."));
        }
        if session_log(path.parent()?).is_some() {
            return Some(tr(
                "It belongs to a session. Rename or delete the whole session folder.",
            ));
        }
        None
    }

    pub fn ask_rename(&mut self) {
        if let Some(i) = self.item() {
            self.ask = Ask::Rename(parts(&i.name, i.dir).1.to_owned());
        }
    }

    /// Returns a line to show when it did not work.
    pub fn rename(&mut self, busy: &[PathBuf]) -> Option<String> {
        let Ask::Rename(text) = self.ask.clone() else {
            return None;
        };
        if let Some(why) = self.kept(busy) {
            return Some(why.into());
        }
        let i = self.item()?.clone();
        let name = match new_name(&i.name, i.dir, &text) {
            Ok(n) => n,
            Err(why) => return Some(why.into()),
        };
        if name == i.name {
            self.ask = Ask::Nothing;
            return None;
        }
        let to = i.path.with_file_name(&name);
        // Another case of the same letters is the same file on some systems,
        // and a different one on others: only the listing tells.
        let same = name.to_lowercase() == i.name.to_lowercase();
        let listed = fs::read_dir(&self.dir)
            .is_ok_and(|mut d| d.any(|e| e.is_ok_and(|e| e.file_name() == *name)));
        if listed || to.exists() && !same {
            return Some(tr("There is already something with this name.").into());
        }
        if let Err(e) = fs::rename(&i.path, &to) {
            return Some(crate::tf!("Not renamed: {}", e));
        }
        self.list();
        self.select(Some(to));
        None
    }

    pub fn delete(&mut self, busy: &[PathBuf]) -> Option<String> {
        if self.ask != Ask::Delete || self.job.is_some() {
            return None;
        }
        self.ask = Ask::Nothing;
        if let Some(why) = self.kept(busy) {
            return Some(why.into());
        }
        let i = self.item()?.clone();
        self.job = Some(Job::start(i.name, false, move |_| {
            // Asked again here: it may have become a link meanwhile, and a
            // link is removed itself, never what it points to.
            if fs::symlink_metadata(&i.path)?.is_dir() {
                fs::remove_dir_all(&i.path)?;
            } else {
                fs::remove_file(&i.path)?;
            }
            Ok(i.path)
        }));
        None
    }

    /// What a copy would take: the selected entry, or else the captures
    /// folder that is open.
    pub fn copy_source(&self) -> Option<PathBuf> {
        match &self.selected {
            Some(p) => Some(p.clone()),
            None => (self.in_captures() && !self.items.is_empty()).then(|| self.dir.clone()),
        }
    }

    pub fn copy(&mut self, to: usize) {
        let (Some(from), Some(place)) = (self.copy_source(), self.places.get(to)) else {
            return;
        };
        if self.job.is_some() || to == self.at || !place.writable {
            return;
        }
        let target = place.root.join(if to == 0 { IMPORTED } else { ON_STICK });
        let root = place.root.clone();
        let name = from
            .file_name()
            .map_or_else(|| "captures".into(), |n| n.to_string_lossy().into_owned());
        let probe = Arc::clone(&self.probe);
        let captures = self.places[0].root.clone();
        let title = name.clone();
        self.job = Some(Job::start(title, true, move |p| {
            let need = measure(&from).1;
            p.total.store(need, Relaxed);
            let free = probe(&captures)
                .into_iter()
                .find(|x| x.root == root)
                .and_then(|x| x.space);
            if let Some((free, _)) = free.filter(|(free, _)| *free < need + SPARE) {
                return Err(Failure::NoSpace { need, free });
            }
            copy_into(&from, &target, &name, p)
        }));
    }
}

fn list(dir: &Path) -> io::Result<(Vec<Item>, usize)> {
    let mut all: Vec<Item> = fs::read_dir(dir)?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            // This does not follow a link.
            let m = e.metadata().ok()?;
            if name.starts_with('.') || !(m.is_dir() || m.is_file()) {
                return None;
            }
            let modified = m.modified().ok();
            let modified = modified.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
            Some(Item {
                name,
                path: e.path(),
                dir: m.is_dir(),
                bytes: m.len(),
                modified: modified.map(|d| d.as_secs()),
            })
        })
        .collect();
    all.sort_by(|a, b| (b.dir, b.modified, &a.name).cmp(&(a.dir, a.modified, &b.name)));
    let more = all.len().saturating_sub(SHOWN);
    all.truncate(SHOWN);
    Ok((all, more))
}

/// The first log file of a session folder.
fn session_log(dir: &Path) -> Option<PathBuf> {
    let files = fs::read_dir(dir).ok()?.flatten().map(|e| e.path());
    files.filter(|p| is_session_log(p)).min()
}

fn detail(path: &Path) -> Detail {
    if path.is_dir() {
        return match session_log(path) {
            Some(log) => Detail {
                preview: first_lines(&path.join("session.txt")),
                kind: Kind::Session(log),
                picture: None,
            },
            None => Detail {
                kind: Kind::Folder,
                preview: Vec::new(),
                picture: None,
            },
        };
    }
    let preview = first_lines(path);
    let part = path.parent().is_some_and(|d| session_log(d).is_some());
    let csv = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("csv"));
    let picture = photo(path).map(Arc::new);
    let kind = if part {
        Kind::SessionPart
    } else if csv && preview.first().is_some_and(|l| l == mv_deck::HEADER) {
        Kind::Capture
    } else if csv {
        Kind::Table
    } else if picture.is_some() {
        Kind::Picture
    } else {
        Kind::Other
    };
    Detail {
        kind,
        preview,
        picture,
    }
}

/// A PNG as the camera saves it. Its size is read before the rest, because a
/// small file can claim to be a picture that fills the memory.
fn photo(path: &Path) -> Option<egui::ColorImage> {
    const BYTES: u64 = 16 << 20;
    const SIDE: u32 = 2_048;
    let name = path.extension()?;
    if !name.eq_ignore_ascii_case("png") {
        return None;
    }
    let mut bytes = Vec::new();
    let file = fs::File::open(path).ok()?;
    file.take(BYTES + 1).read_to_end(&mut bytes).ok()?;
    let side = |k: usize| Some(u32::from_be_bytes(bytes.get(k..k + 4)?.try_into().ok()?));
    let fits = |v: u32| (1..=SIDE).contains(&v);
    if bytes.len() as u64 > BYTES
        || !bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR")
        || !fits(side(16)?)
        || !fits(side(20)?)
    {
        return None;
    }
    let i = eframe::icon_data::from_png_bytes(&bytes).ok()?;
    let size = [i.width as usize, i.height as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(size, &i.rgba))
}

fn first_lines(path: &Path) -> Vec<String> {
    let mut head = Vec::new();
    let read = fs::File::open(path).and_then(|f| f.take(4096).read_to_end(&mut head));
    if read.is_err() || head.contains(&0) {
        return Vec::new();
    }
    let clean = |l: &str| l.chars().filter(|c| !c.is_control()).take(90).collect();
    String::from_utf8_lossy(&head)
        .lines()
        .take(14)
        .map(clean)
        .collect()
}

/// Files and bytes in a file or folder, links left out.
fn measure(path: &Path) -> Measured {
    let Ok(m) = fs::symlink_metadata(path) else {
        return (0, 0);
    };
    if m.is_file() {
        return (1, m.len());
    }
    if !m.is_dir() {
        return (0, 0);
    }
    let Ok(read) = fs::read_dir(path) else {
        return (0, 0);
    };
    read.flatten()
        .map(|e| measure(&e.path()))
        .fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
}

/// The part of a name that says where the data came from, the part that can
/// be changed, and the ending.
pub fn parts(name: &str, dir: bool) -> (&str, &str, &str) {
    let origin = ORIGINS.into_iter().find(|o| name.starts_with(o));
    let (prefix, rest) = name.split_at(origin.map_or(0, str::len));
    let dot = rest.rfind('.').filter(|k| !dir && *k > 0);
    let (stem, suffix) = rest.split_at(dot.unwrap_or(rest.len()));
    (prefix, stem, suffix)
}

/// The whole new name, or why `text` cannot be used.
fn new_name(old: &str, dir: bool, text: &str) -> Result<String, &'static str> {
    let text = text.trim();
    let (prefix, _, suffix) = parts(old, dir);
    if text.is_empty() {
        return Err(tr("Type a name first."));
    }
    // What a memory stick or Windows would refuse is refused here already.
    let bad = |c: char| c.is_control() || "/\\:*?\"<>|".contains(c);
    if text.contains(bad) || text.starts_with('.') || text.ends_with('.') {
        return Err(tr(
            "A name cannot begin or end with a dot, or contain / \\ : * ? \" < > |",
        ));
    }
    let name = format!("{prefix}{text}{suffix}");
    if prefix.is_empty() && !parts(&name, dir).0.is_empty() {
        return Err(tr("Names that begin with hardware- or simulated- say where data came from. Choose another."));
    }
    if name.len() > NAME_LIMIT {
        return Err(tr("The name is too long."));
    }
    Ok(name)
}

/// `text` as the name of a new folder, or why it cannot be one.
pub fn folder_name(text: &str) -> Result<String, &'static str> {
    new_name("", true, text)
}

pub fn free_name(dir: &Path, name: &str, is_dir: bool) -> PathBuf {
    let mut path = dir.join(name);
    let dot = name.rfind('.').filter(|k| !is_dir && *k > 0);
    let (stem, suffix) = name.split_at(dot.unwrap_or(name.len()));
    let mut n = 1;
    while path.exists() {
        n += 1;
        path = dir.join(format!("{stem}-{n}{suffix}"));
    }
    path
}

/// Copy `from` into the folder `target` under a free name. It gets that name
/// only when everything has been written.
fn copy_into(from: &Path, target: &Path, name: &str, p: &Progress) -> Result<PathBuf, Failure> {
    if target.starts_with(from) {
        return Err(Failure::Inside);
    }
    fs::create_dir_all(target)?;
    let half = free_name(target, &format!(".{name}.part"), true);
    if let Err(e) = copy_tree(from, &half, p) {
        // Made by this copy, so it is ours to remove.
        let _ = match half.is_dir() {
            true => fs::remove_dir_all(&half),
            false => fs::remove_file(&half),
        };
        return Err(e);
    }
    let to = free_name(target, name, from.is_dir());
    fs::rename(&half, &to)?;
    // The names too must be on the stick before it is pulled out.
    #[cfg(unix)]
    fs::File::open(target)?.sync_all()?;
    Ok(to)
}

fn copy_tree(from: &Path, to: &Path, p: &Progress) -> Result<(), Failure> {
    let m = fs::symlink_metadata(from)?;
    if m.is_dir() {
        fs::create_dir(to)?;
        for e in fs::read_dir(from)? {
            let e = e?;
            copy_tree(&e.path(), &to.join(e.file_name()), p)?;
        }
        return Ok(());
    }
    if !m.is_file() {
        return Ok(());
    }
    // A log that is still growing is copied as long as it is now.
    let mut input = fs::File::open(from)?.take(m.len());
    let mut out = fs::File::create(to)?;
    let mut buf = vec![0; 256 << 10];
    let mut written = 0;
    loop {
        if p.stop.load(Relaxed) {
            return Err(Failure::Stopped);
        }
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])?;
        written += n as u64;
        p.done.fetch_add(n as u64, Relaxed);
    }
    if written != m.len() {
        return Err(Failure::Other(format!("{} became shorter", from.display())));
    }
    out.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mv-deck-files-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn place(root: &Path, name: &str, free: u64) -> Place {
        Place {
            name: name.into(),
            root: root.to_owned(),
            space: Some((free, 1 << 40)),
            writable: true,
        }
    }

    /// A file manager with a pretended stick, looked at once.
    fn with_stick(captures: &Path, stick: &Path, free: u64) -> Files {
        let all = vec![place(captures, "", 1 << 30), place(stick, "S", free)];
        let mut f = Files {
            probe: Arc::new(move |_| all.clone()),
            ..Files::default()
        };
        while f.places.len() < 2 {
            f.update(captures);
        }
        f
    }

    fn mark(f: &mut Files, name: &str) {
        f.list();
        let k = f.items.iter().position(|i| i.name == name);
        let path = f.items[k.expect(name)].path.clone();
        f.select(Some(path));
    }

    fn finish(f: &mut Files, captures: &Path) -> String {
        loop {
            if let Some(n) = f.update(captures) {
                return n;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn copies_go_to_the_stick_whole_and_replace_nothing() {
        let (cap, stick) = (folder("copy"), folder("copy-stick"));
        let s = cap.join("sessions").join("hardware-7");
        fs::create_dir_all(&s).unwrap();
        fs::write(s.join("link-0000.bin"), vec![7; 700_000]).unwrap();
        fs::write(s.join("session.txt"), "source: x\n").unwrap();
        let mut f = with_stick(&cap, &stick, 1 << 30);
        mark(&mut f, "sessions");
        f.open_folder();
        mark(&mut f, "hardware-7");
        let log = s.join("link-0000.bin");
        assert_eq!(f.detail.as_ref().unwrap().kind, Kind::Session(log));
        for name in ["hardware-7", "hardware-7-2"] {
            f.copy(1);
            finish(&mut f, &cap);
            let to = stick.join(ON_STICK).join(name);
            assert_eq!(fs::read(to.join("link-0000.bin")).unwrap().len(), 700_000);
            assert!(to.join("session.txt").is_file());
        }
        // Without a selection the open folder goes, and a stick is copied back.
        f.show_place(0);
        f.copy(1);
        finish(&mut f, &cap);
        let whole = stick.join(ON_STICK).join(cap.file_name().unwrap());
        assert!(whole.join("sessions").join("hardware-7").is_dir());
        f.show_place(1);
        assert_eq!(f.copy_source(), None);
        mark(&mut f, ON_STICK);
        assert!(f.kept(&[]).unwrap().contains("only read and copied"));
        f.ask = Ask::Delete;
        assert!(f.delete(&[]).is_some() && f.job.is_none());
        f.copy(0);
        finish(&mut f, &cap);
        assert!(cap
            .join(IMPORTED)
            .join(ON_STICK)
            .join("hardware-7")
            .is_dir());
        for d in [cap, stick] {
            fs::remove_dir_all(d).unwrap();
        }
    }

    #[test]
    fn a_copy_that_fails_or_is_stopped_leaves_nothing() {
        let (cap, stick) = (folder("fail"), folder("fail-stick"));
        fs::write(cap.join("a.csv"), vec![b'1'; 1000]).unwrap();
        let mut f = with_stick(&cap, &stick, 5000);
        mark(&mut f, "a.csv");
        f.copy(1);
        let note = finish(&mut f, &cap);
        assert!(
            note.contains("1000 B are needed and 4.9 KiB are free"),
            "{note}"
        );
        assert!(!stick.join(ON_STICK).exists());
        let p = Progress {
            total: Arc::default(),
            done: Arc::default(),
            stop: Arc::new(AtomicBool::new(true)),
        };
        let r = copy_into(&cap, &stick, "x", &p);
        assert_eq!(r, Err(Failure::Stopped));
        assert_eq!(fs::read_dir(&stick).unwrap().count(), 0);
        let r = copy_into(&cap, &cap.join("in"), "x", &p);
        assert_eq!(r, Err(Failure::Inside));
        for d in [cap, stick] {
            fs::remove_dir_all(d).unwrap();
        }
    }

    #[test]
    fn a_rename_keeps_the_origin_and_never_replaces() {
        assert_eq!(parts("hardware-7", true), ("hardware-", "7", ""));
        assert_eq!(parts("a.b.csv", false), ("", "a.b", ".csv"));
        assert_eq!(parts("a.b", true), ("", "a.b", ""));
        assert_eq!(
            new_name("simulated-7.csv", false, " dip ").unwrap(),
            "simulated-dip.csv"
        );
        for bad in ["", "..", "a/b", "a\\b", ".x", "x.", "hardware-1", "a:b"] {
            assert!(new_name("old", true, bad).is_err(), "{bad:?}");
        }
        assert!(new_name("old", true, &"x".repeat(101)).is_err());
        let cap = folder("rename");
        for n in ["a.csv", "b.csv"] {
            fs::write(cap.join(n), n).unwrap();
        }
        // Windows takes a.csv and A.csv for one file, Linux for two.
        let one = cap.join("A.csv").exists();
        if !one {
            fs::write(cap.join("A.csv"), "A.csv").unwrap();
        }
        let mut f = Files::default();
        f.update(&cap);
        mark(&mut f, "a.csv");
        for taken in ["b", "A"] {
            f.ask = Ask::Rename(taken.into());
            let refused = f.rename(&[]).is_some_and(|n| n.contains("already"));
            assert_eq!(refused, taken == "b" || !one, "{taken}");
        }
        if one {
            // Only the letters changed, and it is still the same file.
            assert_eq!(f.item().unwrap().name, "A.csv");
        }
        assert_eq!(fs::read_to_string(cap.join("b.csv")).unwrap(), "b.csv");
        f.ask = Ask::Rename("c".into());
        assert_eq!(f.rename(&[]), None);
        assert_eq!(f.item().unwrap().name, "c.csv");
        assert_eq!(fs::read_to_string(cap.join("c.csv")).unwrap(), "a.csv");
        assert_eq!(f.ask, Ask::Nothing);
        fs::remove_dir_all(cap).unwrap();
    }

    #[test]
    fn only_finished_things_inside_the_captures_are_deleted() {
        let cap = folder("delete");
        let s = cap.join("sessions").join("simulated-1");
        fs::create_dir_all(&s).unwrap();
        fs::write(s.join("link-0000.bin"), "x").unwrap();
        let mut f = Files::default();
        f.update(&cap);
        mark(&mut f, "sessions");
        // The session inside is being written.
        f.ask = Ask::Delete;
        let busy = [s.clone()];
        assert!(f.delete(&busy).unwrap().contains("being written"));
        f.open_folder();
        mark(&mut f, "simulated-1");
        assert!(f.kept(&busy).is_some() && f.kept(&[]).is_none());
        f.open_folder();
        mark(&mut f, "link-0000.bin");
        assert_eq!(f.detail.as_ref().unwrap().kind, Kind::SessionPart);
        assert!(f.kept(&[]).unwrap().contains("belongs to a session"));
        f.up();
        assert_eq!(f.item().unwrap().name, "simulated-1");
        // Without the question nothing happens.
        assert_eq!(f.delete(&[]), None);
        assert!(f.job.is_none());
        f.ask = Ask::Delete;
        assert_eq!(f.delete(&[]), None);
        assert!(finish(&mut f, &cap).contains("Deleted simulated-1"));
        assert!(!s.exists() && cap.join("sessions").exists());
        assert!(f.selected.is_none());
        fs::remove_dir_all(cap).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn links_are_neither_shown_nor_followed() {
        let (cap, other) = (folder("link"), folder("link-other"));
        fs::write(other.join("keep.txt"), "keep").unwrap();
        fs::create_dir(cap.join("d")).unwrap();
        std::os::unix::fs::symlink(&other, cap.join("out")).unwrap();
        std::os::unix::fs::symlink(&other, cap.join("d").join("out")).unwrap();
        let mut f = Files::default();
        f.update(&cap);
        assert_eq!(f.items.len(), 1);
        assert_eq!(measure(&cap), (0, 0));
        mark(&mut f, "d");
        f.ask = Ask::Delete;
        f.delete(&[]);
        finish(&mut f, &cap);
        assert!(!cap.join("d").exists());
        assert!(other.join("keep.txt").is_file());
        for d in [cap, other] {
            fs::remove_dir_all(d).unwrap();
        }
    }
}
