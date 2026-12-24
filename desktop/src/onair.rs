//! The sound for the FM transmitter: the microphone or a song, played on
//! this computer's sound output, from where a cable takes it to the module.
//!
//! WAV files with 16 bit are read here. Every other format goes through
//! `ffmpeg`, the microphone through `parec` or `arecord`.
use crate::i18n::t as tr;
use crate::sound::{lock, Sound, Speaker, Way, RADIO, RATE};
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Samples in one block: 20 ms.
const BLOCK: usize = RATE as usize / 50;
/// Steps of the volume.
pub const VOLUME_MAX: u8 = 20;

const FORMATS: [&str; 9] = [
    "wav", "mp3", "flac", "ogg", "opus", "m4a", "aac", "wma", "aiff",
];

pub fn is_music(name: &str) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|e| FORMATS.iter().any(|f| e.eq_ignore_ascii_case(f)))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Microphone,
    Song(PathBuf),
}

/// What the player is doing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// Loudest sample of the last block, 0 to 1.
    pub peak: f32,
    pub seconds: f32,
    pub sound: Sound,
    /// The sound card it leaves through, if it was chosen here.
    pub card: Option<String>,
    /// It is over: the song has ended, or why it could not go on.
    pub ended: Option<Result<(), String>>,
}

/// A WAV file as mono samples at [`RATE`].
struct Wav {
    file: BufReader<File>,
    channels: usize,
    /// Its own samples left.
    left: u64,
    /// File samples in one of ours.
    step: f64,
    /// Place between `now` and `next`.
    at: f64,
    now: f32,
    next: f32,
}

impl Wav {
    /// `None` for anything but plain 16-bit WAV.
    fn open(path: &Path) -> Option<Self> {
        let mut file = BufReader::new(File::open(path).ok()?);
        let mut head = [0u8; 12];
        file.read_exact(&mut head).ok()?;
        if &head[..4] != b"RIFF" || &head[8..] != b"WAVE" {
            return None;
        }
        let mut format = None;
        loop {
            let mut chunk = [0u8; 8];
            file.read_exact(&mut chunk).ok()?;
            let size = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
            // Every chunk ends on an even byte.
            let skip = i64::from(size) + i64::from(size & 1);
            match &chunk[..4] {
                b"fmt " if size >= 16 => {
                    let mut f = [0u8; 16];
                    file.read_exact(&mut f).ok()?;
                    file.seek(SeekFrom::Current(skip - 16)).ok()?;
                    let word = |k: usize| u16::from_le_bytes([f[k], f[k + 1]]);
                    let rate = u32::from_le_bytes([f[4], f[5], f[6], f[7]]);
                    let plain = word(0) == 1 && word(14) == 16;
                    if !plain || !(1..=8).contains(&word(2)) || !(4_000..=192_000).contains(&rate) {
                        return None;
                    }
                    format = Some((usize::from(word(2)), rate));
                }
                b"data" => {
                    let (channels, rate) = format?;
                    return Some(Self {
                        file,
                        channels,
                        left: u64::from(size) / (2 * channels as u64),
                        step: f64::from(rate) / f64::from(RATE),
                        at: 1.0,
                        now: 0.0,
                        next: 0.0,
                    });
                }
                _ => {
                    file.seek(SeekFrom::Current(skip)).ok()?;
                }
            }
        }
    }

    /// The next of its own samples, all channels together.
    fn own(&mut self) -> Option<f32> {
        self.left = self.left.checked_sub(1)?;
        let mut sum = 0i32;
        for _ in 0..self.channels {
            let mut b = [0u8; 2];
            self.file.read_exact(&mut b).ok()?;
            sum += i32::from(i16::from_le_bytes(b));
        }
        Some(sum as f32 / self.channels as f32)
    }

    fn read(&mut self) -> Vec<i16> {
        let mut out = Vec::with_capacity(BLOCK);
        while out.len() < BLOCK {
            while self.at >= 1.0 {
                let Some(v) = self.own() else { return out };
                (self.now, self.next) = (self.next, v);
                self.at -= 1.0;
            }
            let t = self.at as f32;
            out.push((self.now + (self.next - self.now) * t) as i16);
            self.at += self.step;
        }
        out
    }
}

enum Feed {
    Wav(Box<Wav>),
    /// A program that writes samples, and whether it does so at the speed of
    /// sound by itself.
    Program {
        live: bool,
    },
}

/// Programs that record from the microphone, with their arguments.
const MICROPHONE: [(&str, &[&str]); 2] = [
    (
        "parec",
        &[
            "--format=s16le",
            "--rate=48000",
            "--channels=1",
            "--latency-msec=40",
            "--client-name=MV-DECK ZERO",
        ],
    ),
    (
        "arecord",
        &["-q", "-t", "raw", "-f", "S16_LE", "-r", "48000", "-c", "1"],
    ),
];

fn spawn(program: &str, args: &[&std::ffi::OsStr]) -> std::io::Result<Child> {
    let mut c = Command::new(program);
    c.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console flashes up.
        c.creation_flags(0x0800_0000);
    }
    c.spawn()
}

/// ffmpeg's names for the kinds of file that hold one song.
const SONGS: &str = "mp3,wav,flac,ogg,mov,aac,aiff,asf,matroska,w64,caf";

/// The programs that can read this source, best first.
fn programs(source: &Source) -> Vec<(&'static str, Vec<std::ffi::OsString>)> {
    match source {
        Source::Microphone => MICROPHONE
            .iter()
            .map(|(name, args)| (*name, args.iter().map(Into::into).collect()))
            .collect(),
        Source::Song(path) => {
            // With its protocol named, a strange file name cannot be taken
            // for something else.
            let mut file = std::ffi::OsString::from("file:");
            file.push(path);
            let mut args: Vec<std::ffi::OsString> =
                ["-v", "error", "-nostdin"].map(Into::into).into();
            // A playlist that calls itself a song could make ffmpeg open other
            // files of the deck, and the song would then be sent by radio.
            args.extend(["-protocol_whitelist", "file", "-format_whitelist"].map(Into::into));
            args.extend([SONGS, "-i"].map(Into::into));
            args.push(file);
            args.extend(["-vn", "-f", "s16le", "-ac", "1", "-ar", "48000", "-"].map(Into::into));
            vec![("ffmpeg", args)]
        }
    }
}

fn unreadable(source: &Source) -> String {
    match source {
        Source::Microphone if cfg!(windows) => {
            tr("The microphone works only on the deck, under Linux").into()
        }
        Source::Microphone => {
            tr("No microphone: neither parec nor arecord could record from one").into()
        }
        Source::Song(_) => {
            tr("This song cannot be read. Other formats than 16-bit WAV need the program ffmpeg")
                .into()
        }
    }
}

/// The panel controller's own sound card, as the sound server spells it.
const PANEL: &str = "MV-DECK_ZERO_Panel";

/// Among the sound server's outputs, the USB sound card the cable is on: the
/// first that is not the deck's own speaker.
fn cable_in(list: &str) -> Option<String> {
    list.lines()
        .filter_map(|l| l.split('\t').nth(1))
        .find(|n| n.contains(".usb-") && !n.contains(PANEL))
        .map(str::to_owned)
}

fn cable_sink() -> Option<String> {
    let out = Command::new("pactl")
        .args(["list", "short", "sinks"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    cable_in(&String::from_utf8_lossy(&out.stdout))
}

/// A name for people: `alsa_output.usb-C-Media_USB_Audio-00.analog-stereo`
/// is the C-Media USB Audio.
fn card_name(sink: &str) -> String {
    let name = sink.split_once(".usb-").map_or(sink, |x| x.1);
    let name = name.rsplit_once('.').map_or(name, |x| x.0);
    let end = name.rfind('-').unwrap_or(name.len());
    let number = name[end..].trim_start_matches('-');
    let name = if number.bytes().all(|b| b.is_ascii_digit()) {
        &name[..end]
    } else {
        name
    };
    name.replace('_', " ")
}

/// Plays one source until it ends or is dropped.
pub struct Player {
    status: Arc<Mutex<Status>>,
    volume: Arc<AtomicU8>,
    child: Arc<Mutex<Option<Child>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Player {
    pub fn start(source: Source, volume: u8) -> Self {
        // Tests make no sound.
        let players = if cfg!(test) { &[] } else { RADIO };
        Self::with(source, volume, players)
    }

    fn with(source: Source, volume: u8, players: &'static [Way]) -> Self {
        let status = Arc::new(Mutex::new(Status::default()));
        let volume = Arc::new(AtomicU8::new(volume));
        let child = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let work = Work {
            status: Arc::clone(&status),
            volume: Arc::clone(&volume),
            child: Arc::clone(&child),
            stop: Arc::clone(&stop),
        };
        let thread = Some(crate::i18n::spawn(move || work.run(&source, players)));
        Self {
            status,
            volume,
            child,
            stop,
            thread,
        }
    }

    pub fn status(&self) -> Status {
        lock(&self.status).clone()
    }

    pub fn set_volume(&self, v: u8) {
        self.volume.store(v, Ordering::Relaxed);
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // The thread may be waiting for samples.
        if let Some(c) = lock(&self.child).as_mut() {
            let _ = c.kill();
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Work {
    status: Arc<Mutex<Status>>,
    volume: Arc<AtomicU8>,
    child: Arc<Mutex<Option<Child>>>,
    stop: Arc<AtomicBool>,
}

impl Work {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    fn run(&self, source: &Source, players: &'static [Way]) {
        let sink = if cfg!(test) { None } else { cable_sink() };
        lock(&self.status).card = sink.as_deref().map(card_name);
        let speaker = Speaker::on(players, sink);
        let wav = match source {
            Source::Song(p) => Wav::open(p),
            Source::Microphone => None,
        };
        let mut played = false;
        if let Some(w) = wav {
            played = self.play(&speaker, Feed::Wav(Box::new(w)), None);
        } else {
            for (name, args) in programs(source) {
                let pipe = {
                    let mut slot = lock(&self.child);
                    if self.stopped() {
                        return;
                    }
                    let args: Vec<_> = args.iter().map(AsRef::as_ref).collect();
                    let Ok(mut c) = spawn(name, &args) else {
                        continue;
                    };
                    let pipe = c.stdout.take();
                    *slot = Some(c);
                    pipe
                };
                let live = *source == Source::Microphone;
                played = self.play(&speaker, Feed::Program { live }, pipe);
                if let Some(mut c) = lock(&self.child).take() {
                    let _ = c.kill();
                    let _ = c.wait();
                }
                if played || self.stopped() {
                    break;
                }
            }
        }
        let mut st = lock(&self.status);
        st.peak = 0.0;
        st.ended = Some(match (played, source) {
            (false, s) => Err(unreadable(s)),
            (true, Source::Song(_)) => Ok(()),
            (true, Source::Microphone) => Err(tr("The microphone has stopped").into()),
        });
    }

    /// Returns whether there was any sound.
    fn play(
        &self,
        speaker: &Speaker,
        mut feed: Feed,
        mut pipe: Option<std::process::ChildStdout>,
    ) -> bool {
        let mut blocks = 0u32;
        let mut due = Instant::now();
        while !self.stopped() {
            let mut block = match &mut feed {
                Feed::Wav(w) => w.read(),
                Feed::Program { .. } => {
                    let mut bytes = vec![0u8; BLOCK * 2];
                    let n = pipe.as_mut().map_or(0, |p| fill(p, &mut bytes));
                    bytes[..n - n % 2]
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|b| i16::from_le_bytes(*b))
                        .collect()
                }
            };
            if block.is_empty() {
                break;
            }
            // As the ear hears it: half the steps are a quarter of the way.
            let v = f32::from(self.volume.load(Ordering::Relaxed)) / f32::from(VOLUME_MAX);
            let mut peak = 0.0f32;
            for s in &mut block {
                let x = f32::from(*s) * v * v;
                peak = peak.max(x.abs() / 32_768.0);
                *s = x as i16;
            }
            blocks += 1;
            {
                let mut st = lock(&self.status);
                st.peak = peak;
                st.seconds = blocks as f32 * BLOCK as f32 / RATE as f32;
                st.sound = speaker.state();
            }
            speaker.put(block);
            if !matches!(feed, Feed::Program { live: true }) {
                due += Duration::from_secs(1) * BLOCK as u32 / RATE;
                let now = Instant::now();
                match due.checked_duration_since(now) {
                    Some(d) => std::thread::sleep(d),
                    // After a pause of the computer nothing is caught up.
                    None if now - due > Duration::from_millis(200) => due = now,
                    None => {}
                }
            }
        }
        blocks > 0
    }
}

/// Read until the buffer is full or the source ends.
fn fill(from: &mut impl Read, b: &mut [u8]) -> usize {
    let mut n = 0;
    while n < b.len() {
        match from.read(&mut b[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    n
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A WAV file with a steady tone.
    pub fn wav(path: &Path, rate: u32, channels: u16, seconds: f32) {
        let n = (rate as f32 * seconds) as u32;
        let size = n * 2 * u32::from(channels);
        let mut b = Vec::new();
        b.extend(b"RIFF");
        b.extend((36 + 10 + size).to_le_bytes());
        b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        b.extend(channels.to_le_bytes());
        b.extend(rate.to_le_bytes());
        b.extend((rate * 2 * u32::from(channels)).to_le_bytes());
        b.extend((2 * channels).to_le_bytes());
        b.extend(16u16.to_le_bytes());
        // A chunk with an odd length in between.
        b.extend(b"note");
        b.extend(1u32.to_le_bytes());
        b.extend([7, 0]);
        b.extend(b"data");
        b.extend(size.to_le_bytes());
        for k in 0..n {
            let t = f64::from(k) / f64::from(rate) * 440.0 * std::f64::consts::TAU;
            for _ in 0..channels {
                b.extend(((t.sin() * 16_000.0) as i16).to_le_bytes());
            }
        }
        std::fs::write(path, b).unwrap();
    }

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mv-deck-onair-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn any_rate_becomes_ours_at_the_same_pitch() {
        let d = folder("rate");
        for (rate, channels) in [(48_000, 1), (44_100, 2), (8_000, 1), (96_000, 2)] {
            let p = d.join("a.wav");
            wav(&p, rate, channels, 1.0);
            let mut w = Wav::open(&p).unwrap();
            let mut all = Vec::new();
            loop {
                let b = w.read();
                if b.is_empty() {
                    break;
                }
                all.extend(b);
            }
            assert!(all.len().abs_diff(48_000) < 20, "{rate}: {}", all.len());
            let crossings = all.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count();
            assert!(crossings.abs_diff(440) <= 1, "{rate}: {crossings}");
            let peak = all.iter().max().unwrap();
            assert!((15_000..=16_000).contains(peak), "{rate}: {peak}");
        }
        std::fs::write(d.join("b.wav"), b"RIFF....WAVEnonsense").unwrap();
        assert!(Wav::open(&d.join("b.wav")).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    fn wait(p: &Player, done: impl Fn(&Status) -> bool) -> Status {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            let s = p.status();
            if done(&s) || Instant::now() > end {
                return s;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_song_plays_at_the_speed_of_sound_and_ends() {
        let d = folder("song");
        let p = d.join("a.wav");
        wav(&p, 44_100, 2, 0.6);
        let t = Instant::now();
        let player = Player::start(Source::Song(p.clone()), VOLUME_MAX);
        let s = wait(&player, |s| s.seconds > 0.1);
        assert!((s.peak - 0.488).abs() < 0.02, "{}", s.peak);
        player.set_volume(VOLUME_MAX / 2);
        let s = wait(&player, |s| s.peak < 0.13);
        assert!((s.peak - 0.122).abs() < 0.01, "{}", s.peak);
        let s = wait(&player, |s| s.ended.is_some());
        assert_eq!(s.ended, Some(Ok(())));
        assert!(t.elapsed() > Duration::from_millis(550));
        // One that is no song at all.
        let bad = d.join("b.mp3");
        std::fs::write(&bad, "text").unwrap();
        let player = Player::start(Source::Song(bad), VOLUME_MAX);
        let s = wait(&player, |s| s.ended.is_some());
        assert!(matches!(s.ended, Some(Err(_))), "{s:?}");
        // A long one ends at once when it is no longer wanted.
        wav(&p, 48_000, 1, 30.0);
        let player = Player::start(Source::Song(p), VOLUME_MAX);
        wait(&player, |s| s.seconds > 0.1);
        let t = Instant::now();
        drop(player);
        assert!(t.elapsed() < Duration::from_secs(1));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_cable_is_never_on_the_decks_own_speaker() {
        let panel = "1\talsa_output.usb-MV-DECK_ZERO_Panel_controller-00.mono-fallback\tm\ts\n";
        let hdmi = "0\talsa_output.platform-hdmi.stereo\tm\ts16le\tIDLE\n";
        let usb = "2\talsa_output.usb-C-Media_USB_Audio_Device-00.analog-stereo\tm\ts\n";
        let found = cable_in(&format!("{hdmi}{panel}{usb}")).unwrap();
        assert_eq!(card_name(&found), "C-Media USB Audio Device");
        assert_eq!(cable_in(&format!("{hdmi}{panel}")), None);
        assert_eq!(cable_in(""), None);
        assert_eq!(
            card_name("alsa_output.usb-Sound-Blaster.x"),
            "Sound-Blaster"
        );
    }

    #[test]
    fn a_playlist_in_disguise_opens_nothing() {
        let list = programs(&Source::Song("/x/a.mp3".into()));
        let args: Vec<_> = list[0].1.iter().map(|a| a.to_string_lossy()).collect();
        let at = |a: &str| args.iter().position(|x| x == a).unwrap();
        assert!(at("-protocol_whitelist") < at("-i") && at("-format_whitelist") < at("-i"));
        // With ffmpeg here, the real thing: a "song" that names another file.
        let dir = std::env::temp_dir().join(format!("mv-deck-list-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut wav = b"RIFF\xFF\xFF\xFF\xFFWAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
        wav.extend(48_000u32.to_le_bytes());
        wav.extend(96_000u32.to_le_bytes());
        wav.extend(b"\x02\0\x10\0data\xFF\xFF\xFF\xFF");
        wav.extend(vec![1u8; 20_000]);
        std::fs::write(dir.join("private.wav"), wav).unwrap();
        std::fs::write(
            dir.join("song.mp3"),
            "ffconcat version 1.0\nfile private.wav\n",
        )
        .unwrap();
        let read = |name: &str| {
            let (program, args) = programs(&Source::Song(dir.join(name))).remove(0);
            let args: Vec<_> = args.iter().map(AsRef::as_ref).collect();
            let out = spawn(program, &args).ok()?.wait_with_output().ok()?;
            Some(out.stdout.len())
        };
        if let Some(n) = read("private.wav") {
            assert!(n > 10_000, "an ordinary file plays: {n}");
            assert_eq!(read("song.mp3"), Some(0));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn names_of_songs() {
        assert!(is_music("a.MP3") && is_music("b c.wav"));
        assert!(!is_music("mp3") && !is_music("a.csv"));
    }
}
