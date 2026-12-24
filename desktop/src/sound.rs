//! Sound on this computer: the FM radio's and the continuity tone. Windows
//! has its own output for it; elsewhere a sound program of the system plays
//! what it gets on its input. All sound is mono, 16 bit.
use mv_deck::protocol::tone::Tone;
use std::io::Write;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Samples a second.
pub const RATE: u32 = mv_deck::fm::AUDIO_RATE;

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Where the sound goes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Sound {
    #[default]
    Starting,
    /// Through this program, or through Windows.
    Playing(&'static str),
    /// Nothing could play it.
    Missing,
}

/// Something that can play.
pub enum Way {
    /// The output of Windows, which collects this many blocks before it
    /// starts.
    #[cfg(windows)]
    Windows(usize),
    /// A program with its arguments.
    Program(&'static str, &'static [&'static str]),
}

/// Ways to play the radio, best first. It may lag, but must not stutter.
pub const RADIO: &[Way] = &[
    #[cfg(windows)]
    Way::Windows(8),
    Way::Program(
        "pacat",
        &[
            "--playback",
            "--format=s16le",
            "--rate=48000",
            "--channels=1",
            "--latency-msec=100",
            "--client-name=MV-DECK ZERO",
            "--stream-name=FM radio",
        ],
    ),
    Way::Program(
        "aplay",
        &[
            "-q", "-t", "raw", "-f", "S16_LE", "-r", "48000", "-c", "1", "-",
        ],
    ),
    Way::Program(
        "ffplay",
        &[
            "-nodisp",
            "-loglevel",
            "error",
            "-f",
            "s16le",
            "-sample_rate",
            "48000",
            "-i",
            "-",
        ],
    ),
];

/// Ways to play the continuity tone. It has to follow the probes at once, so
/// the buffers are short, and ffplay, which has long ones, is not among them.
pub const TONE: &[Way] = &[
    #[cfg(windows)]
    Way::Windows(3),
    Way::Program(
        "pacat",
        &[
            "--playback",
            "--format=s16le",
            "--rate=48000",
            "--channels=1",
            "--latency-msec=30",
            "--client-name=MV-DECK ZERO",
            "--stream-name=Continuity",
        ],
    ),
    Way::Program(
        "aplay",
        &[
            "-q",
            "-t",
            "raw",
            "-f",
            "S16_LE",
            "-r",
            "48000",
            "-c",
            "1",
            "--buffer-time=40000",
            "-",
        ],
    ),
];

/// Why there is no sound, in words that fit this computer.
pub fn missing() -> &'static str {
    if cfg!(windows) {
        crate::i18n::t("No sound: Windows has no sound output that works.")
    } else {
        crate::i18n::t("No sound: neither pacat, aplay nor ffplay could play on this computer.")
    }
}

/// An opened way.
enum Sink {
    #[cfg(windows)]
    Windows(mv_deck_sdr::wave::WaveOut),
    Program(ChildStdin),
}

impl Sink {
    /// False when it takes no more.
    fn put(&mut self, block: &[i16]) -> bool {
        match self {
            #[cfg(windows)]
            Self::Windows(w) => w.write(block).is_ok(),
            Self::Program(to) => {
                let bytes: Vec<u8> = block.iter().flat_map(|v| v.to_le_bytes()).collect();
                to.write_all(&bytes).is_ok()
            }
        }
    }
}

fn spawn(program: &str, args: &[&str], sink: Option<&str>) -> std::io::Result<Child> {
    let mut c = Command::new(program);
    // What PulseAudio's programs, and PipeWire in its place, listen to.
    c.envs(sink.map(|s| ("PULSE_SINK", s)));
    c.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c.spawn()
}

/// Plays blocks of samples. A block that finds the queue full is dropped:
/// the clocks of the source and the sound card differ a little.
pub struct Speaker {
    tx: Option<SyncSender<Vec<i16>>>,
    state: Arc<Mutex<Sound>>,
    child: Arc<Mutex<Option<Child>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Speaker {
    /// For sound that may lag a quarter of a second.
    pub fn start(ways: &'static [Way]) -> Self {
        Self::with(ways, 25, false, None)
    }

    /// The same, on this output of the sound server.
    pub fn on(ways: &'static [Way], sink: Option<String>) -> Self {
        Self::with(ways, 25, false, sink)
    }

    /// `queue` blocks may wait here. `short` also keeps the pipe to the
    /// program short.
    fn with(ways: &'static [Way], queue: usize, short: bool, sink: Option<String>) -> Self {
        let (tx, rx) = sync_channel::<Vec<i16>>(queue);
        let state = Arc::new(Mutex::new(Sound::Starting));
        let child = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let (s, c, end) = (Arc::clone(&state), Arc::clone(&child), Arc::clone(&stop));
        let thread = std::thread::Builder::new()
            .name("speaker".into())
            .spawn(move || play(ways, short, sink.as_deref(), &rx, &s, &c, &end))
            .ok();
        Self {
            tx: Some(tx),
            state,
            child,
            stop,
            thread,
        }
    }

    pub fn put(&self, samples: Vec<i16>) {
        if let Some(tx) = &self.tx {
            let _ = tx.try_send(samples);
        }
    }

    pub fn state(&self) -> Sound {
        lock(&self.state).clone()
    }
}

impl Drop for Speaker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.tx = None;
        // A program that no longer reads would hold the thread in a write.
        if let Some(c) = lock(&self.child).as_mut() {
            let _ = c.kill();
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn play(
    ways: &'static [Way],
    short: bool,
    sink: Option<&str>,
    rx: &Receiver<Vec<i16>>,
    state: &Mutex<Sound>,
    child: &Mutex<Option<Child>>,
    stop: &AtomicBool,
) {
    let mut n = 0;
    while let Some(way) = ways.get(n) {
        #[cfg(not(target_os = "linux"))]
        let _ = short;
        let (name, sink) = match way {
            #[cfg(windows)]
            Way::Windows(ahead) => (
                "Windows",
                mv_deck_sdr::wave::WaveOut::open(RATE, *ahead)
                    .ok()
                    .map(Sink::Windows),
            ),
            Way::Program(name, args) => {
                let mut slot = lock(child);
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let input = spawn(name, args, sink).ok().and_then(|mut c| {
                    let input = c.stdin.take();
                    #[cfg(target_os = "linux")]
                    if let Some(i) = input.as_ref().filter(|_| short) {
                        use std::os::fd::AsFd;
                        mv_deck_sdr::pipe::shorten(i.as_fd(), 4_096);
                    }
                    *slot = Some(c);
                    input
                });
                (*name, input.map(Sink::Program))
            }
        };
        let Some(mut sink) = sink else {
            n += 1;
            continue;
        };
        let since = Instant::now();
        let mut open = true;
        loop {
            let Ok(block) = rx.recv() else {
                open = false;
                break;
            };
            if stop.load(Ordering::Relaxed) || !sink.put(&block) {
                break;
            }
            // One that cannot reach the sound card ends at once.
            if since.elapsed() > Duration::from_millis(700) {
                *lock(state) = Sound::Playing(name);
            }
        }
        drop(sink);
        if let Some(mut c) = lock(child).take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        if !open || stop.load(Ordering::Relaxed) {
            return;
        }
        // Start it again if it had played for a while, else try the next.
        if since.elapsed() < Duration::from_secs(3) {
            n += 1;
        }
        *lock(state) = Sound::Starting;
    }
    *lock(state) = Sound::Missing;
    while rx.recv().is_ok() {}
}

/// Samples in one block of the tone: 10 ms.
const BLOCK: usize = RATE as usize / 100;
/// Blocks handed over in advance, so that a late thread is not heard.
const AHEAD: u32 = 2;
/// A tone nobody has confirmed for this long ends: the window may be
/// minimised or busy, and the probes may have parted meanwhile.
const CONFIRMED: Duration = Duration::from_millis(300);

/// The continuity tone. Its sound output stays open from the start, so the
/// tone follows within a few blocks.
pub struct Beeper {
    until: Arc<Mutex<Option<Instant>>>,
    state: Arc<Mutex<Sound>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Beeper {
    pub fn start(ways: &'static [Way]) -> Self {
        let until = Arc::new(Mutex::new(None));
        let state = Arc::new(Mutex::new(Sound::Starting));
        let stop = Arc::new(AtomicBool::new(false));
        let (u, s, end) = (Arc::clone(&until), Arc::clone(&state), Arc::clone(&stop));
        let run = move || {
            // Starting the program takes a while. What does not fit into the
            // short queue meanwhile is dropped, or every tone would be late.
            let speaker = Speaker::with(ways, AHEAD as usize, true, None);
            let mut tone = Tone::new(RATE, i16::MAX / 3);
            let mut due = Instant::now();
            for _ in 0..AHEAD {
                speaker.put(vec![0; BLOCK]);
            }
            while !end.load(Ordering::Relaxed) {
                let now = Instant::now();
                if let Some(d) = due.checked_duration_since(now) {
                    std::thread::sleep(d);
                } else if now - due > Duration::from_millis(200) {
                    // After a pause of the computer nothing is caught up.
                    due = now;
                }
                let on = lock(&u).is_some_and(|t| Instant::now() < t);
                speaker.put((0..BLOCK).map(|_| tone.next(on)).collect());
                due += pace(tone.silent());
                *lock(&s) = speaker.state();
            }
        };
        let thread = std::thread::Builder::new().name("tone".into());
        Self {
            until,
            state,
            stop,
            thread: thread.spawn(run).ok(),
        }
    }

    /// Sound, or be quiet. Has to be called again and again while it sounds.
    pub fn sound(&self, on: bool) {
        *lock(&self.until) = on.then(|| Instant::now() + CONFIRMED);
    }

    pub fn state(&self) -> Sound {
        lock(&self.state).clone()
    }
}

/// Time until the next block. Silence is sent a little too slowly: samples
/// that piled up because the clocks differ then drain, and the next tone is
/// not late.
fn pace(silent: bool) -> Duration {
    Duration::from_micros(if silent { 10_020 } else { 10_000 })
}

impl Drop for Beeper {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    const NONE: &[&str] = &[];

    #[test]
    fn a_program_that_fails_is_followed_by_the_next() {
        let s = Speaker::start(&[
            Way::Program("mv-deck-no-such-program", NONE),
            Way::Program("false", NONE),
        ]);
        let end = Instant::now() + Duration::from_secs(10);
        while s.state() != Sound::Missing {
            s.put(vec![0; 480]);
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(5));
        }
        let s = Speaker::start(&[Way::Program("false", NONE), Way::Program("cat", NONE)]);
        while s.state() != Sound::Playing("cat") {
            s.put(vec![0; 480]);
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(5));
        }
        // A program that stops reading does not hold the radio.
        let s = Speaker::start(&[Way::Program("sleep", &["60"])]);
        for _ in 0..300 {
            s.put(vec![0; 480]);
            std::thread::sleep(Duration::from_millis(1));
        }
        let t = Instant::now();
        drop(s);
        assert!(t.elapsed() < Duration::from_secs(2));
    }

    /// What the sound program receives: silence, the tone while it is
    /// confirmed, silence again, at the speed of sound output.
    #[test]
    fn the_tone_sounds_while_confirmed_and_ends_by_itself() {
        let file = std::env::temp_dir().join(format!("mv-deck-tone-{}", std::process::id()));
        let command = format!("exec cat > '{}'", file.display());
        let args: &'static [&'static str] =
            Box::leak(Box::new(["-c", &*Box::leak(command.into_boxed_str())]));
        let ways: &'static [Way] = Box::leak(Box::new([Way::Program("sh", args)]));
        let b = Beeper::start(ways);
        let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
        wait(200);
        for _ in 0..20 {
            b.sound(true);
            wait(20);
        }
        // Nobody confirms it any more.
        wait(700);
        drop(b);
        let raw = std::fs::read(&file).unwrap();
        let _ = std::fs::remove_file(&file);
        let v: Vec<i16> = raw
            .as_chunks()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b))
            .collect();
        let ms = |k: usize| k as u32 * 1_000 / RATE;
        let first = v.iter().position(|v| *v != 0).expect("a tone");
        let last = v.iter().rposition(|v| *v != 0).unwrap();
        // Generous limits: the computer that tests may be busy.
        assert!((100..400).contains(&ms(first)), "{} ms", ms(first));
        assert!((550..1_200).contains(&ms(last - first)));
        assert!(ms(v.len() - last) > 50, "silence at the end");
    }
}
