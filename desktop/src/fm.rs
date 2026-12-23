//! FM radio: a thread takes IQ from the RTL-SDR or from the simulated band,
//! turns it into sound and hands that to a sound program of the computer.
//! The receiver only receives; nothing here can send.
use mv_deck::dsp::Estimator;
use mv_deck::fm::{
    FmReceiver, Quality, Reception, SimBand, AUDIO_RATE, BAND_KHZ, OFFSET_HZ, RATE, STEP_KHZ,
};
use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{
    channel, sync_channel, Receiver, RecvTimeoutError, Sender, SyncSender, TryRecvError,
};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// One block of IQ: 10 ms, and a multiple of 512 bytes as USB needs.
const BLOCK: usize = 24_064;
/// Blocks skipped after tuning, while the receiver settles, and blocks a
/// search listens to before it judges a frequency.
const SETTLE: u32 = 3;
const JUDGE: u32 = 3;
/// Lines of the spectrum over the whole [`RATE`]; the half around the
/// station is shown.
const BINS: usize = 256;
/// Volume steps.
pub const VOLUME_MAX: u8 = 20;

pub fn clamp_khz(khz: i32) -> i32 {
    let k = (khz + STEP_KHZ / 2).div_euclid(STEP_KHZ) * STEP_KHZ;
    k.clamp(BAND_KHZ.0, BAND_KHZ.1)
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Where IQ comes from.
trait Front {
    fn tune(&mut self, khz: i32) -> Result<(), String>;
    /// The next block, without a gap to the one before.
    fn read(&mut self, iq: &mut Vec<u8>) -> Result<(), String>;
    /// Blocks lost because this computer was too slow.
    fn lost(&self) -> u64 {
        0
    }
}

fn center(khz: i32) -> u32 {
    khz as u32 * 1_000 + OFFSET_HZ
}

/// The simulated band at the speed of a real receiver.
struct SimFront {
    band: SimBand,
    due: Instant,
    paced: bool,
}

impl Front for SimFront {
    fn tune(&mut self, khz: i32) -> Result<(), String> {
        self.band.center_hz = center(khz);
        Ok(())
    }

    fn read(&mut self, iq: &mut Vec<u8>) -> Result<(), String> {
        iq.resize(BLOCK, 0);
        self.band.fill(iq);
        if self.paced {
            self.due += Duration::from_secs_f64(BLOCK as f64 / 2.0 / f64::from(RATE));
            let now = Instant::now();
            match self.due.checked_duration_since(now) {
                Some(d) => std::thread::sleep(d),
                // After a pause of the computer there is nothing to catch up.
                None if now - self.due > Duration::from_millis(300) => self.due = now,
                None => {}
            }
        }
        Ok(())
    }
}

/// An RTL-SDR that streams without gaps.
struct SdrFront {
    stream: mv_deck_sdr::Stream,
    blocks: Receiver<Vec<u8>>,
    lost: Arc<AtomicU64>,
}

impl SdrFront {
    fn open(khz: i32) -> Result<(Self, String), String> {
        let lib = mv_deck_sdr::load(mv_deck_sdr::library_names()).map_err(|e| e.to_string())?;
        let dev = lib.open(0, RATE).map_err(|e| e.to_string())?;
        let name = format!("{} · {}", dev.name, dev.tuner());
        dev.set_center_freq(center(khz))
            .map_err(|e| e.to_string())?;
        let (tx, blocks) = sync_channel::<Vec<u8>>(32);
        let lost = Arc::new(AtomicU64::new(0));
        let count = Arc::clone(&lost);
        let sink = Box::new(move |iq: &[u8]| {
            if tx.try_send(iq.to_vec()).is_err() {
                count.fetch_add(1, Ordering::Relaxed);
            }
        });
        let stream = dev.stream(BLOCK as u32, sink).map_err(|e| e.to_string())?;
        Ok((
            Self {
                stream,
                blocks,
                lost,
            },
            name,
        ))
    }
}

impl Front for SdrFront {
    fn tune(&mut self, khz: i32) -> Result<(), String> {
        self.stream
            .set_center_freq(center(khz))
            .map_err(|e| e.to_string())?;
        while self.blocks.try_recv().is_ok() {}
        Ok(())
    }

    fn read(&mut self, iq: &mut Vec<u8>) -> Result<(), String> {
        match self.blocks.recv_timeout(Duration::from_secs(1)) {
            Ok(b) => {
                *iq = b;
                Ok(())
            }
            Err(RecvTimeoutError::Timeout) if !self.stream.ended() => {
                Err("the receiver sends no samples".into())
            }
            Err(_) => Err("the receiver was unplugged".into()),
        }
    }

    fn lost(&self) -> u64 {
        self.lost.load(Ordering::Relaxed)
    }
}

/// Where the sound goes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Sound {
    #[default]
    Starting,
    /// Through this program.
    Playing(&'static str),
    /// No program could play it.
    Missing,
}

/// Programs that play raw sound from their input, best first.
const PLAYERS: [(&str, &[&str]); 3] = [
    (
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
    (
        "aplay",
        &[
            "-q", "-t", "raw", "-f", "S16_LE", "-r", "48000", "-c", "1", "-",
        ],
    ),
    (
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

fn spawn(program: &str, args: &[&str]) -> std::io::Result<Child> {
    let mut c = Command::new(program);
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
/// the clocks of the receiver and the sound card differ a little.
struct Speaker {
    tx: Option<SyncSender<Vec<i16>>>,
    state: Arc<Mutex<Sound>>,
    child: Arc<Mutex<Option<Child>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Speaker {
    fn start(players: &'static [(&'static str, &'static [&'static str])]) -> Self {
        let (tx, rx) = sync_channel::<Vec<i16>>(25);
        let state = Arc::new(Mutex::new(Sound::Starting));
        let child = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let (s, c, end) = (Arc::clone(&state), Arc::clone(&child), Arc::clone(&stop));
        let thread = std::thread::Builder::new()
            .name("fm-sound".into())
            .spawn(move || play(players, &rx, &s, &c, &end))
            .ok();
        Self {
            tx: Some(tx),
            state,
            child,
            stop,
            thread,
        }
    }

    fn put(&self, samples: Vec<i16>) {
        if let Some(tx) = &self.tx {
            let _ = tx.try_send(samples);
        }
    }

    fn state(&self) -> Sound {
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
    players: &[(&'static str, &[&str])],
    rx: &Receiver<Vec<i16>>,
    state: &Mutex<Sound>,
    child: &Mutex<Option<Child>>,
    stop: &AtomicBool,
) {
    let mut n = 0;
    while let Some((name, args)) = players.get(n) {
        let input = {
            let mut slot = lock(child);
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let Ok(mut c) = spawn(name, args) else {
                n += 1;
                continue;
            };
            let input = c.stdin.take();
            *slot = Some(c);
            input
        };
        let since = Instant::now();
        let mut open = true;
        if let Some(mut to) = input {
            loop {
                let Ok(block) = rx.recv() else {
                    open = false;
                    break;
                };
                let bytes: Vec<u8> = block.iter().flat_map(|v| v.to_le_bytes()).collect();
                if to.write_all(&bytes).is_err() {
                    break;
                }
                // One that cannot reach the sound card ends at once.
                if since.elapsed() > Duration::from_millis(700) {
                    *lock(state) = Sound::Playing(name);
                }
            }
        }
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

enum Cmd {
    Tune(i32),
    Seek(i32),
    Volume(u8),
}

/// What the view shows, renewed ten times a second.
#[derive(Clone, Debug, Default)]
pub struct Status {
    pub khz: i32,
    /// The receiver's name once it is open.
    pub name: Option<String>,
    pub quality: Option<Quality>,
    pub seeking: bool,
    /// A search went round the band and heard nothing. Until the next one.
    pub found_nothing: bool,
    /// Levels within 300 kHz of the station, dB.
    pub levels: Vec<f32>,
    pub sound: Sound,
    pub lost: u64,
    /// Why the radio stopped.
    pub error: Option<String>,
}

/// A running radio. Dropping it closes the receiver and ends the sound.
pub struct Radio {
    cmd: Option<Sender<Cmd>>,
    status: Arc<Mutex<Status>>,
    thread: Option<JoinHandle<()>>,
    pub receiver: bool,
}

impl Radio {
    pub fn start(khz: i32, volume: u8, receiver: bool) -> Self {
        // Tests make no sound and leave this computer's receiver alone.
        let players: &[_] = if cfg!(test) { &[] } else { &PLAYERS };
        Self::with(khz, volume, receiver, players, !cfg!(test))
    }

    fn with(
        khz: i32,
        volume: u8,
        receiver: bool,
        players: &'static [(&'static str, &'static [&'static str])],
        paced: bool,
    ) -> Self {
        let khz = clamp_khz(khz);
        let status = Arc::new(Mutex::new(Status {
            khz,
            ..Status::default()
        }));
        let (cmd, rx) = channel();
        let st = Arc::clone(&status);
        let run = move || {
            let mut front: Box<dyn Front> = if receiver {
                match SdrFront::open(khz) {
                    Ok((f, name)) => {
                        lock(&st).name = Some(name);
                        Box::new(f)
                    }
                    Err(e) => {
                        lock(&st).error = Some(e);
                        return;
                    }
                }
            } else {
                Box::new(SimFront {
                    band: SimBand::new(center(khz)),
                    due: Instant::now(),
                    paced,
                })
            };
            let speaker = Speaker::start(players);
            if let Err(e) = listen(front.as_mut(), &rx, &st, &speaker, khz, volume) {
                lock(&st).error = Some(e);
            }
        };
        let thread = std::thread::Builder::new().name("fm-radio".into());
        let thread = match thread.spawn(run) {
            Ok(t) => Some(t),
            Err(e) => {
                lock(&status).error = Some(e.to_string());
                None
            }
        };
        Self {
            cmd: Some(cmd),
            status,
            thread,
            receiver,
        }
    }

    pub fn status(&self) -> Status {
        lock(&self.status).clone()
    }

    fn send(&self, c: Cmd) {
        if let Some(tx) = &self.cmd {
            let _ = tx.send(c);
        }
    }

    pub fn tune(&self, khz: i32) {
        self.send(Cmd::Tune(clamp_khz(khz)));
    }

    /// Search up (1) or down (−1) for the next station.
    pub fn seek(&self, direction: i32) {
        self.send(Cmd::Seek(direction.signum()));
    }

    pub fn volume(&self, v: u8) {
        self.send(Cmd::Volume(v));
    }
}

impl Drop for Radio {
    fn drop(&mut self) {
        self.cmd = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Search {
    from: i32,
    direction: i32,
    /// The first frequency with a station, and how well it came in.
    candidate: Option<(i32, Quality)>,
}

fn next_khz(khz: i32, direction: i32) -> i32 {
    match khz + direction * STEP_KHZ {
        k if k > BAND_KHZ.1 => BAND_KHZ.0,
        k if k < BAND_KHZ.0 => BAND_KHZ.1,
        k => k,
    }
}

/// A quadratic scale sounds even to the ear.
fn loudness(volume: u8) -> f32 {
    (f32::from(volume.min(VOLUME_MAX)) / f32::from(VOLUME_MAX)).powi(2)
}

fn listen(
    front: &mut dyn Front,
    cmd: &Receiver<Cmd>,
    status: &Mutex<Status>,
    speaker: &Speaker,
    mut khz: i32,
    mut volume: u8,
) -> Result<(), String> {
    let mut rx = FmReceiver::default();
    let mut est = Estimator::new(BINS);
    let (mut iq, mut audio) = (Vec::new(), Vec::new());
    let mut search: Option<Search> = None;
    // Blocks since the frequency changed.
    let mut heard = 0u32;
    let mut gain = 0.0f32;
    let mut quality: Option<Quality> = None;
    front.tune(khz)?;
    loop {
        let mut retune = None;
        loop {
            match cmd.try_recv() {
                Ok(Cmd::Tune(k)) => {
                    search = None;
                    retune = Some(k);
                }
                Ok(Cmd::Seek(direction)) => {
                    let from = retune.unwrap_or(khz);
                    lock(status).found_nothing = false;
                    search = Some(Search {
                        from,
                        direction,
                        candidate: None,
                    });
                    retune = Some(next_khz(from, direction));
                }
                Ok(Cmd::Volume(v)) => volume = v,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }
        if let Some(k) = retune {
            khz = k;
            front.tune(khz)?;
            rx.restart();
            (heard, quality) = (0, None);
            let mut st = lock(status);
            (st.khz, st.quality, st.seeking) = (khz, None, search.is_some());
        }
        front.read(&mut iq)?;
        heard += 1;
        audio.clear();
        rx.feed(&iq, &mut audio);
        if heard == SETTLE {
            rx.quality();
        }
        if search.is_some() && heard == SETTLE + JUDGE {
            let q = rx.quality().unwrap_or_default();
            let here = (q.reception() > Reception::None).then_some((khz, q));
            let s = search.as_mut().expect("checked above");
            // A strong station is also heard one step beside its centre.
            let found = match (s.candidate, here) {
                (None, Some(h)) => {
                    s.candidate = Some(h);
                    None
                }
                (Some(c), Some(h)) if h.1.offset_khz.abs() < c.1.offset_khz.abs() => Some(h),
                (Some(c), _) => Some(c),
                (None, None) => None,
            };
            let back = khz == s.from;
            let next = match found {
                Some((k, _)) => k,
                None if back && s.candidate.is_none() => s.from,
                None => next_khz(khz, s.direction),
            };
            if found.is_some() || back && s.candidate.is_none() {
                lock(status).found_nothing = found.is_none();
                search = None;
            }
            khz = next;
            front.tune(khz)?;
            rx.restart();
            (heard, quality) = (0, None);
            let mut st = lock(status);
            (st.khz, st.quality, st.seeking) = (khz, None, search.is_some());
        }
        if search.is_none() && heard > SETTLE && heard.is_multiple_of(10) {
            quality = rx.quality();
            let levels = est.spectrum(&iq);
            let mut st = lock(status);
            st.quality = quality;
            if let Some(mut l) = levels {
                // The station lies in the middle of the lower half.
                l.truncate(BINS / 2);
                st.levels = l;
            }
            (st.sound, st.lost) = (speaker.state(), front.lost());
        }
        // Quiet while tuning, low while there is only noise, no clicks.
        let target = match quality.map(|q| q.reception()) {
            _ if search.is_some() || heard <= SETTLE => 0.0,
            Some(Reception::None) => 0.15,
            _ => 1.0,
        } * loudness(volume);
        let samples = audio
            .iter()
            .map(|v| {
                gain += (target - gain) * (1.0 / (0.01 * AUDIO_RATE as f32));
                (v * gain * 24_000.0).clamp(-32_767.0, 32_767.0) as i16
            })
            .collect();
        speaker.put(samples);
    }
}

/// The view's state; the radio plays on when another view is shown.
pub struct FmState {
    pub radio: Option<Radio>,
    pub status: Status,
    pub khz: i32,
    pub volume: u8,
    pub favourites: Vec<i32>,
    /// Use the RTL-SDR, not the simulated band.
    pub receiver: bool,
}

/// Stations that can be kept.
pub const FAVOURITES: usize = 8;

impl Default for FmState {
    fn default() -> Self {
        Self {
            radio: None,
            status: Status::default(),
            khz: 95_600,
            volume: 10,
            favourites: Vec::new(),
            receiver: false,
        }
    }
}

impl FmState {
    pub fn on(&self) -> bool {
        self.radio.is_some()
    }

    pub fn uses_receiver(&self) -> bool {
        self.radio.as_ref().is_some_and(|r| r.receiver)
    }

    pub fn start(&mut self) {
        self.radio = None;
        self.status = Status::default();
        self.radio = Some(Radio::start(self.khz, self.volume, self.receiver));
    }

    pub fn stop(&mut self) {
        self.radio = None;
        self.status = Status::default();
    }

    /// Take the newest figures; a radio that failed is closed.
    pub fn poll(&mut self) {
        let Some(r) = &self.radio else { return };
        let st = r.status();
        if st.khz != 0 {
            self.khz = st.khz;
        }
        if st.error.is_some() {
            self.radio = None;
        }
        self.status = st;
    }

    pub fn tune(&mut self, khz: i32) {
        self.khz = clamp_khz(khz);
        if let Some(r) = &self.radio {
            r.tune(self.khz);
            // Show the new number at once.
            let mut st = lock(&r.status);
            (st.khz, st.quality, st.found_nothing) = (self.khz, None, false);
        }
    }

    /// Keep this station, or forget it.
    pub fn keep(&mut self) {
        let k = self.khz;
        if let Some(i) = self.favourites.iter().position(|f| *f == k) {
            self.favourites.remove(i);
        } else if self.favourites.len() < FAVOURITES {
            self.favourites.push(k);
            self.favourites.sort_unstable();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mv_deck::fm::SIM_STATIONS;

    fn wait(r: &Radio, what: &str, f: impl Fn(&Status) -> bool) -> Status {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            let s = r.status();
            if f(&s) {
                return s;
            }
            assert!(Instant::now() < end, "{what}: {s:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_search_stops_at_every_station_and_goes_round_the_band() {
        let r = Radio::start(91_200, 10, false);
        let s = wait(&r, "plays", |s| s.quality.is_some());
        assert_eq!(s.quality.unwrap().reception(), Reception::Good);
        assert_eq!(s.levels.len(), BINS / 2);
        let peak = (0..BINS / 2)
            .max_by(|a, b| s.levels[*a].total_cmp(&s.levels[*b]))
            .unwrap();
        assert!(peak.abs_diff(BINS / 4) < 20, "the station is in the middle");
        let stations = SIM_STATIONS.map(|s| s.0);
        for want in [stations[1], stations[2], stations[3], stations[0]] {
            r.seek(1);
            // The frequency moves on before `seeking` can be seen.
            let before = want;
            let s = wait(&r, "up", |s| !s.seeking && s.khz == before);
            assert!(!s.found_nothing);
        }
        r.seek(-1);
        wait(&r, "down", |s| !s.seeking && s.khz == stations[3]);
        r.tune(12_345);
        wait(&r, "limits", |s| s.khz == BAND_KHZ.0);
    }

    /// A band without any station.
    struct Silent;
    impl Front for Silent {
        fn tune(&mut self, _: i32) -> Result<(), String> {
            Ok(())
        }
        fn read(&mut self, iq: &mut Vec<u8>) -> Result<(), String> {
            iq.clear();
            iq.extend((0..BLOCK as u32).map(|i| 120 + (i.wrapping_mul(2_654_435_761) >> 28) as u8));
            Ok(())
        }
    }

    #[test]
    fn a_search_that_finds_nothing_ends_where_it_began() {
        let status = Mutex::new(Status::default());
        let speaker = Speaker::start(&[]);
        let (tx, rx) = channel();
        tx.send(Cmd::Seek(1)).unwrap();
        std::thread::scope(|s| {
            let (status, speaker) = (&status, &speaker);
            s.spawn(move || listen(&mut Silent, &rx, status, speaker, 100_000, 10));
            let end = Instant::now() + Duration::from_secs(60);
            while !lock(status).found_nothing {
                assert!(Instant::now() < end);
                std::thread::sleep(Duration::from_millis(10));
            }
            assert_eq!(lock(status).khz, 100_000);
            drop(tx);
        });
    }

    #[cfg(unix)]
    #[test]
    fn a_program_that_fails_is_followed_by_the_next() {
        const NONE: &[&str] = &[];
        let s = Speaker::start(&[("mv-deck-no-such-program", NONE), ("false", NONE)]);
        let end = Instant::now() + Duration::from_secs(10);
        while s.state() != Sound::Missing {
            s.put(vec![0; 480]);
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(5));
        }
        let s = Speaker::start(&[("false", NONE), ("cat", NONE)]);
        while s.state() != Sound::Playing("cat") {
            s.put(vec![0; 480]);
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(5));
        }
        // A program that stops reading does not hold the radio.
        let s = Speaker::start(&[("sleep", &["60"])]);
        for _ in 0..300 {
            s.put(vec![0; 480]);
            std::thread::sleep(Duration::from_millis(1));
        }
        let t = Instant::now();
        drop(s);
        assert!(t.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn stations_are_kept_sorted_and_forgotten() {
        let mut s = FmState::default();
        for k in [104_300, 91_200, 95_600] {
            s.tune(k);
            s.keep();
        }
        assert_eq!(s.favourites, [91_200, 95_600, 104_300]);
        s.keep();
        assert_eq!(s.favourites, [91_200, 104_300]);
        assert_eq!(clamp_khz(95_640), 95_600);
        assert_eq!(clamp_khz(200_000), 108_000);
        assert_eq!((loudness(0), loudness(VOLUME_MAX)), (0.0, 1.0));
    }
}
