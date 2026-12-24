//! New programs for the two controllers: is the file right, and sending it.
//!
//! The ESP32 takes its program over the link ([`Sending`]). The RP2040
//! restarts into its ROM loader, which shows up as a drive; the file is
//! copied there ([`loader_drive`]).
use crate::hal::{Devices, Outcome};
use crate::protocol::field::update as f;
use crate::protocol::update::{
    crc32, sensor_program, state, version, BLOCK, HEAD, LOADER_KEY, PANEL_MARK,
};
use crate::protocol::{capability, command, status, subsystem, Device};
use std::path::{Path, PathBuf};

/// Larger files are not read.
pub const LIMIT: u64 = 8 << 20;
/// Names of the published files.
pub const SENSOR_FILE: &str = "mv-deck-sensor.bin";
pub const PANEL_FILE: &str = "mv-deck-panel.uf2";

const UF2_FAMILY: u32 = 0xE48B_FF56;
const FLASH: u32 = 0x1000_0000;
/// Requests for one part before giving up.
const TRIES: u8 = 8;
/// Time for the check, the restart and the first word of the new program.
const RESTART_US: u64 = 90_000_000;
/// The new program has to run this long before it is confirmed.
pub const PROVE_US: u64 = 5_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The ESP32's program.
    Sensor,
    /// The RP2040's program.
    Panel,
}

impl Kind {
    pub fn device(self) -> Device {
        match self {
            Self::Sensor => Device::RadioSensor,
            Self::Panel => Device::Panel,
        }
    }
}

/// Why a file is not used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bad {
    /// Neither an ESP32 program nor a UF2 file.
    Unknown,
    /// A whole ESP32 flash image, which only fits over a cable.
    WholeFlash,
    /// A program, but not one of this project.
    Foreign,
    /// Cut short or changed.
    Damaged,
    Unreadable,
}

impl Bad {
    pub fn text(self) -> &'static str {
        match self {
            Self::Unknown => "not a program for a controller",
            Self::WholeFlash => "a whole flash image, for programming over a cable",
            Self::Foreign => "a program for something else",
            Self::Damaged => "damaged or incomplete",
            Self::Unreadable => "it could not be read",
        }
    }
}

/// A program file that was checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub kind: Kind,
    pub version: [u8; 3],
    pub bytes: Vec<u8>,
}

fn word(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*b.get(at..)?.first_chunk()?))
}

impl Image {
    pub fn read(bytes: Vec<u8>) -> Result<Self, Bad> {
        let (kind, version) = if bytes.first() == Some(&0xE9) {
            (Kind::Sensor, sensor(&bytes)?)
        } else if word(&bytes, 0) == Some(0x0A32_4655) {
            (Kind::Panel, panel(&bytes)?)
        } else if bytes.get(0x8000..0x8002) == Some(&[0xAA, 0x50]) {
            return Err(Bad::WholeFlash);
        } else {
            return Err(Bad::Unknown);
        };
        Ok(Self {
            kind,
            version,
            bytes,
        })
    }

    pub fn open(path: &Path) -> Result<Self, Bad> {
        let size = std::fs::metadata(path).map_err(|_| Bad::Unreadable)?.len();
        if size > LIMIT {
            return Err(Bad::Unknown);
        }
        Self::read(std::fs::read(path).map_err(|_| Bad::Unreadable)?)
    }
}

fn text(b: &[u8]) -> &str {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    std::str::from_utf8(&b[..end]).unwrap_or("")
}

/// Checks an ESP32 program as the chip's own bootloader does: every segment,
/// the checksum over them and the SHA-256 over everything.
fn sensor(b: &[u8]) -> Result<[u8; 3], Bad> {
    let head: &[u8; HEAD] = b.first_chunk().ok_or(Bad::Damaged)?;
    if !sensor_program(head) {
        return Err(Bad::Foreign);
    }
    let (mut at, mut sum) = (24usize, 0xEFu8);
    for _ in 0..b[1] {
        let length = word(b, at + 4).ok_or(Bad::Damaged)? as usize;
        let data = b
            .get(at + 8..)
            .and_then(|d| d.get(..length))
            .ok_or(Bad::Damaged)?;
        sum = data.iter().fold(sum, |s, x| s ^ x);
        at += 8 + length;
    }
    // The checksum is the last byte of a line of 16.
    let end = (at + 1).next_multiple_of(16);
    if b.get(end - 1) != Some(&sum) || b[23] != 1 || b.len() != end + 32 {
        return Err(Bad::Damaged);
    }
    if crate::lock::sha256(&b[..end]) != b[end..] {
        return Err(Bad::Damaged);
    }
    Ok(version(text(&head[48..80])))
}

/// Checks a UF2 file: whole, in order, for the RP2040, and this project's.
fn panel(b: &[u8]) -> Result<[u8; 3], Bad> {
    let (blocks, rest) = b.as_chunks::<512>();
    if !rest.is_empty() {
        return Err(Bad::Damaged);
    }
    let mut flash = Vec::with_capacity(blocks.len() * 256);
    for (n, k) in blocks.iter().enumerate() {
        let w = |i: usize| word(k, i * 4).unwrap_or(0);
        if w(7) != UF2_FAMILY {
            return Err(Bad::Foreign);
        }
        let place = FLASH + flash.len() as u32;
        if [w(0), w(1), w(127)] != [0x0A32_4655, 0x9E5D_5157, 0x0AB1_6F30]
            || [w(3), w(4), w(5), w(6)] != [place, 256, n as u32, blocks.len() as u32]
        {
            return Err(Bad::Damaged);
        }
        flash.extend_from_slice(&k[32..32 + 256]);
    }
    let mark = PANEL_MARK.as_bytes();
    let at = flash
        .windows(mark.len())
        .position(|w| w == mark)
        .ok_or(Bad::Foreign)?;
    Ok(version(text(&flash[at + mark.len()..])))
}

/// Among mounted drives, the one the RP2040's loader shows.
pub fn loader_drive(drives: &[PathBuf]) -> Option<PathBuf> {
    drives
        .iter()
        .find(|d| {
            std::fs::read_to_string(d.join("INFO_UF2.TXT"))
                .is_ok_and(|t| t.contains("Board-ID: RPI-RP2"))
        })
        .cloned()
}

/// Copy the program onto the loader's drive. The board restarts with the
/// last block, so an error at the end of the copy says nothing.
pub fn copy_to_loader(image: &Image, drive: &Path) -> std::io::Result<()> {
    use std::io::Write;
    if image.kind != Kind::Panel {
        return Err(std::io::Error::other("not a program for the RP2040"));
    }
    let mut file = std::fs::File::create(drive.join(PANEL_FILE))?;
    file.write_all(&image.bytes)?;
    let _ = file.sync_all();
    Ok(())
}

/// Ask the RP2040 to restart into its loader. Returns the request's number.
pub fn ask_for_loader(d: &mut Devices, now_us: u64) -> u16 {
    d.request(
        now_us,
        command::ENTER_LOADER,
        &LOADER_KEY,
        None,
        "RP2040 into its loader",
    )
}

/// Why sending failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// This controller cannot take programs over the link.
    Unsupported,
    TooLarge,
    /// An output is on or a radio is armed.
    SomethingOn,
    /// It is still trying an earlier program.
    Busy,
    /// No answer, or it lost the thread.
    Lost,
    /// It found the program damaged.
    Refused,
    /// It did not come back after the restart.
    Silent,
    /// The new program did not work, and the previous one runs again.
    WentBack,
    /// The person stopped it.
    Stopped,
}

impl Fault {
    pub fn text(self) -> &'static str {
        match self {
            Self::Unsupported => "This controller cannot be updated over the link. Program it once over a cable.",
            Self::TooLarge => "The program does not fit.",
            Self::SomethingOn => "Refused: an output or a transmitter is on. Switch everything off first.",
            Self::Busy => "The controller is still trying the last program. Wait a minute.",
            Self::Lost => "The link broke. The old program still runs. Try again.",
            Self::Refused => "The controller found the program damaged and kept the old one.",
            Self::Silent => "The controller did not come back. Wait a minute: it returns to the old program by itself.",
            Self::WentBack => "The new program did not work. The old one runs again.",
            Self::Stopped => "Stopped. The old program still runs.",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Begin,
    /// Sending, from this byte.
    Data(usize),
    End,
    /// It checks the program and restarts.
    Restarting,
    /// The new program runs and has to prove itself.
    Proving,
    Confirm,
    Done,
    Failed(Fault),
}

/// Sends one program to the ESP32 and waits until the new one is confirmed.
#[derive(Clone, Debug)]
pub struct Sending {
    pub image: Image,
    pub step: Step,
    asked: Option<u16>,
    tries: u8,
    boot: u32,
    since_us: u64,
    started_us: u64,
}

impl Sending {
    pub fn new(image: Image, d: &Devices, now_us: u64) -> Result<Self, Fault> {
        let space = d.value(subsystem::UPDATE, f::SPACE).unwrap_or(0);
        let boot = d.epoch.map(|e| e.boot_id);
        let Some(boot) = boot.filter(|_| d.has(capability::UPDATE) && space > 0) else {
            return Err(Fault::Unsupported);
        };
        if image.kind != Kind::Sensor || d.passive {
            return Err(Fault::Unsupported);
        }
        if image.bytes.len() > space as usize {
            return Err(Fault::TooLarge);
        }
        if d.something_on() {
            return Err(Fault::SomethingOn);
        }
        Ok(Self {
            image,
            step: Step::Begin,
            asked: None,
            tries: 0,
            boot,
            since_us: now_us,
            started_us: now_us,
        })
    }

    pub fn running(&self) -> bool {
        !matches!(self.step, Step::Done | Step::Failed(_))
    }

    /// Part of the program that has arrived, 0 to 1.
    pub fn part(&self) -> f32 {
        match self.step {
            Step::Begin => 0.0,
            Step::Data(at) => at as f32 / self.image.bytes.len() as f32,
            _ => 1.0,
        }
    }

    /// Seconds left for sending, once that can be told.
    pub fn left_s(&self, now_us: u64) -> Option<u64> {
        let Step::Data(at) = self.step else {
            return None;
        };
        let took = now_us.saturating_sub(self.started_us);
        (at > 40 * BLOCK)
            .then(|| took * (self.image.bytes.len() - at) as u64 / at as u64 / 1_000_000 + 1)
    }

    fn go(&mut self, step: Step, now_us: u64) {
        self.step = step;
        self.asked = None;
        self.tries = 0;
        self.since_us = now_us;
    }

    fn ask(&mut self, d: &mut Devices, now_us: u64) {
        let (c, args, what): (_, Vec<u8>, _) = match self.step {
            Step::Begin => {
                let mut a = (self.image.bytes.len() as u32).to_le_bytes().to_vec();
                a.extend(crc32(0, &self.image.bytes).to_le_bytes());
                (command::UPDATE_BEGIN, a, "New program: begin")
            }
            Step::Data(at) => {
                let mut a = (at as u32).to_le_bytes().to_vec();
                let end = (at + BLOCK).min(self.image.bytes.len());
                a.extend(&self.image.bytes[at..end]);
                (command::UPDATE_DATA, a, "New program: data")
            }
            Step::End => (command::UPDATE_END, Vec::new(), "New program: end"),
            Step::Confirm => (command::UPDATE_CONFIRM, Vec::new(), "New program: keep"),
            _ => return,
        };
        self.asked = Some(d.request(now_us, c, &args, None, what));
        self.tries += 1;
    }

    /// Give up. The controller keeps its old program.
    pub fn stop(&mut self, d: &mut Devices, now_us: u64) {
        if matches!(self.step, Step::Begin | Step::Data(_)) {
            d.request(
                now_us,
                command::UPDATE_BEGIN,
                &[0; 8],
                None,
                "New program: stop",
            );
            self.go(Step::Failed(Fault::Stopped), now_us);
        }
    }

    /// Go on as far as the answers allow. Called often.
    pub fn drive(&mut self, d: &mut Devices, now_us: u64) {
        let boot = d.epoch.map(|e| e.boot_id);
        match self.step {
            Step::Done | Step::Failed(_) => return,
            Step::Restarting => {
                let st = d.value(subsystem::UPDATE, f::STATUS);
                if boot.is_some_and(|b| b != self.boot) {
                    match st {
                        Some(state::TRIAL) => {
                            self.boot = boot.unwrap_or(0);
                            self.go(Step::Proving, now_us);
                        }
                        Some(_) => self.go(Step::Failed(Fault::WentBack), now_us),
                        None => {}
                    }
                } else if st == Some(state::IDLE) {
                    self.go(Step::Failed(Fault::Refused), now_us);
                }
                if self.step == Step::Restarting && now_us - self.since_us > RESTART_US {
                    self.go(Step::Failed(Fault::Silent), now_us);
                }
                return;
            }
            Step::Proving => {
                if boot != Some(self.boot) {
                    // It started once more: wait for what comes up.
                    self.go(Step::Restarting, now_us);
                } else if now_us - self.since_us > PROVE_US {
                    let runs = d.epoch.map(|e| e.firmware);
                    self.go(
                        if runs == Some(self.image.version) {
                            Step::Confirm
                        } else {
                            Step::Failed(Fault::Refused)
                        },
                        now_us,
                    );
                }
                return;
            }
            _ => {}
        }
        if boot != Some(self.boot) && self.step == Step::End {
            // It restarted before its answer came through.
            self.go(Step::Restarting, now_us);
            return;
        }
        if boot != Some(self.boot) {
            self.go(Step::Failed(Fault::Lost), now_us);
            return;
        }
        let Some(asked) = self.asked else {
            self.ask(d, now_us);
            return;
        };
        let Some(outcome) = d
            .results
            .iter()
            .rev()
            .find(|r| r.correlation == asked)
            .map(|r| r.outcome)
        else {
            return;
        };
        match (outcome, self.step) {
            (Outcome::Ok, step) => {
                let next = match step {
                    Step::Begin => Step::Data(0),
                    Step::Data(at) if at + BLOCK < self.image.bytes.len() => Step::Data(at + BLOCK),
                    Step::Data(_) => Step::End,
                    Step::End => Step::Restarting,
                    _ => Step::Done,
                };
                self.go(next, now_us);
                self.ask(d, now_us);
            }
            (Outcome::Timeout, _) if self.tries < TRIES => self.ask(d, now_us),
            (Outcome::Refused(st), Step::Begin) => {
                let fault = match st {
                    status::UNSAFE => Fault::SomethingOn,
                    status::BUSY => Fault::Busy,
                    status::INVALID => Fault::TooLarge,
                    _ => Fault::Unsupported,
                };
                self.go(Step::Failed(fault), now_us);
            }
            _ => self.go(Step::Failed(Fault::Lost), now_us),
        }
    }
}

/// An invented program with everything in place, for the simulator and for
/// tests. It does nothing on a real controller but fail and go back.
pub fn practice(version: [u8; 3], length: usize) -> Vec<u8> {
    let mut b = vec![0u8; 24];
    (b[0], b[1], b[23]) = (0xE9, 1, 1);
    let data = length.max(HEAD);
    b.extend([0; 4]);
    b.extend((data as u32).to_le_bytes());
    b.extend((0..data).map(|i| (i * 31 + i / 256) as u8));
    b[32..HEAD].fill(0);
    b[32..36].copy_from_slice(&0xABCD_5432u32.to_le_bytes());
    let [x, y, z] = version;
    for (at, t) in [
        (48, format!("{x}.{y}.{z}")),
        (80, crate::protocol::update::SENSOR_NAME.into()),
    ] {
        b[at..at + t.len()].copy_from_slice(t.as_bytes());
    }
    let sum = b[32..].iter().fold(0xEF, |s, x| s ^ x);
    b.resize((b.len() + 1).next_multiple_of(16), 0);
    *b.last_mut().expect("not empty") = sum;
    b.extend(crate::lock::sha256(&b));
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link::Session;
    use crate::protocol::Deframer;
    use crate::sim::SimDevice;

    fn uf2(mark: &str) -> Vec<u8> {
        let mut flash = vec![7u8; 1000];
        flash.extend(mark.as_bytes());
        flash.resize(1536, 0);
        let mut out = Vec::new();
        for (n, page) in flash.chunks(256).enumerate() {
            let place = FLASH + n as u32 * 256;
            for w in [
                0x0A32_4655,
                0x9E5D_5157,
                0x2000,
                place,
                256,
                n as u32,
                6,
                UF2_FAMILY,
            ] {
                out.extend(w.to_le_bytes());
            }
            out.extend(page);
            out.resize(out.len() + 220, 0);
            out.extend(0x0AB1_6F30u32.to_le_bytes());
        }
        out
    }

    #[test]
    fn good_files_are_recognised_with_their_version() {
        let i = Image::read(practice([0, 9, 12], 5_000)).unwrap();
        assert_eq!((i.kind, i.version), (Kind::Sensor, [0, 9, 12]));
        let i = Image::read(uf2("mv-deck-panel firmware 0.6.1\0")).unwrap();
        assert_eq!((i.kind, i.version), (Kind::Panel, [0, 6, 1]));
    }

    #[test]
    fn every_change_in_a_file_is_noticed() {
        let good = practice([1, 0, 0], 3_000);
        for at in (0..good.len())
            .step_by(7)
            .chain(good.len() - 40..good.len())
        {
            let mut b = good.clone();
            b[at] ^= 0x10;
            assert!(Image::read(b).is_err(), "byte {at}");
        }
        for n in 0..good.len() {
            assert!(Image::read(good[..n].to_vec()).is_err(), "cut at {n}");
        }
        let mut long = good;
        long.push(0);
        assert_eq!(Image::read(long), Err(Bad::Damaged));
        let u = uf2("mv-deck-panel firmware 0.6.1\0");
        assert_eq!(Image::read(u[..u.len() - 512].to_vec()), Err(Bad::Damaged));
        assert_eq!(Image::read(u[..u.len() - 1].to_vec()), Err(Bad::Damaged));
    }

    #[test]
    fn other_files_are_refused_by_name() {
        assert_eq!(Image::read(b"hello".to_vec()), Err(Bad::Unknown));
        assert_eq!(Image::read(Vec::new()), Err(Bad::Unknown));
        assert_eq!(Image::read(uf2("somebody else")), Err(Bad::Foreign));
        let mut b = practice([1, 0, 0], 3_000);
        b[80] = b'x';
        assert_eq!(Image::read(b), Err(Bad::Foreign));
        let mut whole = vec![0xFF; 0x9000];
        whole[0x8000..0x8002].copy_from_slice(&[0xAA, 0x50]);
        assert_eq!(Image::read(whole), Err(Bad::WholeFlash));
    }

    #[test]
    fn only_the_loaders_drive_is_written_to() {
        let root = std::env::temp_dir().join(format!("mv-deck-loader-{}", std::process::id()));
        let (stick, loader) = (root.join("stick"), root.join("RPI-RP2"));
        for d in [&stick, &loader] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(stick.join("INFO_UF2.TXT"), "Board-ID: OTHER").unwrap();
        let drives = [root.join("gone"), stick.clone(), loader.clone()];
        assert_eq!(loader_drive(&drives), None);
        std::fs::write(
            loader.join("INFO_UF2.TXT"),
            "UF2 Bootloader v3.0\r\nModel: Raspberry Pi RP2\r\nBoard-ID: RPI-RP2\r\n",
        )
        .unwrap();
        assert_eq!(loader_drive(&drives), Some(loader.clone()));
        let i = Image::read(uf2("mv-deck-panel firmware 0.6.1\0")).unwrap();
        copy_to_loader(&i, &loader).unwrap();
        assert_eq!(std::fs::read(loader.join(PANEL_FILE)).unwrap(), i.bytes);
        let wrong = Image::read(practice([1, 0, 0], 3_000)).unwrap();
        assert!(copy_to_loader(&wrong, &loader).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A simulated controller and the host's side of its link.
    struct Bench {
        dev: SimDevice,
        d: Devices,
        s: Session,
        f: Deframer,
        now: u64,
        /// Device time at its last start.
        start: u64,
    }

    impl Bench {
        fn new() -> Self {
            let mut b = Self {
                dev: SimDevice::new(5),
                d: Devices::default(),
                s: Session::default(),
                f: Deframer::default(),
                now: 0,
                start: 0,
            };
            b.run(1_500_000, &mut None);
            b
        }

        fn run(&mut self, us: u64, sending: &mut Option<Sending>) {
            let end = self.now + us;
            while self.now < end {
                self.now += 20_000;
                if let Some(s) = sending {
                    s.drive(&mut self.d, self.now);
                }
                let sent = self.d.take_outbox();
                self.dev.receive(&sent);
                let mut out = Vec::new();
                self.dev.advance(self.now - self.start, &mut out);
                if self.dev.take_restart() {
                    self.dev.reboot();
                    self.start = self.now;
                }
                let (s, d, now) = (&mut self.s, &mut self.d, self.now);
                self.f.push(&out, |r| {
                    if let Ok(f) = r {
                        s.frame(f, now, |e| d.ingest(&e, now));
                    }
                });
                self.d.tick(self.now);
            }
        }

        fn send(&mut self, version: [u8; 3], us: u64) -> Sending {
            let image = Image::read(practice(version, 9_000)).unwrap();
            let mut s = Some(Sending::new(image, &self.d, self.now).unwrap());
            self.run(us, &mut s);
            s.unwrap()
        }

        fn firmware(&self) -> [u8; 3] {
            self.d.epoch.unwrap().firmware
        }
    }

    #[test]
    fn a_program_is_sent_started_and_confirmed() {
        let mut b = Bench::new();
        let before = b.firmware();
        let s = b.send([0, 9, 0], 30_000_000);
        assert_eq!(s.step, Step::Done);
        assert_ne!(b.firmware(), before);
        assert_eq!(b.firmware(), [0, 9, 0]);
        assert_eq!(b.d.value(subsystem::UPDATE, f::STATUS), Some(state::IDLE));
        // It stays, also after a restart.
        b.dev.reboot();
        b.start = b.now;
        b.run(2_000_000, &mut None);
        assert_eq!(b.firmware(), [0, 9, 0]);
    }

    #[test]
    fn lost_frames_only_cost_time() {
        let mut b = Bench::new();
        let image = Image::read(practice([0, 9, 0], 9_000)).unwrap();
        let mut s = Some(Sending::new(image, &b.d, b.now).unwrap());
        for _ in 0..4 {
            b.dev.faults.drop = 3;
            b.run(1_000_000, &mut s);
        }
        b.run(60_000_000, &mut s);
        assert_eq!(s.unwrap().step, Step::Done);
    }

    #[test]
    fn a_program_that_fails_is_given_back() {
        let mut b = Bench::new();
        let before = b.firmware();
        b.dev.next_program_fails = true;
        let s = b.send([0, 9, 0], 30_000_000);
        assert_eq!(s.step, Step::Failed(Fault::WentBack));
        assert_eq!(b.firmware(), before);
    }

    #[test]
    fn it_is_refused_while_something_is_on() {
        let mut b = Bench::new();
        b.d.set(
            b.now,
            subsystem::DC_SUPPLY,
            crate::protocol::field::dc::OUTPUT,
            1,
            "on",
        )
        .unwrap();
        b.run(500_000, &mut None);
        let image = Image::read(practice([0, 9, 0], 9_000)).unwrap();
        assert_eq!(
            Sending::new(image, &b.d, b.now).unwrap_err(),
            Fault::SomethingOn
        );
    }

    #[test]
    fn a_screen_left_dark_lights_up_again() {
        use crate::protocol::field::power::SCREEN;
        let mut b = Bench::new();
        let lit = |b: &Bench| b.d.value(subsystem::POWER, SCREEN);
        b.d.set(b.now, subsystem::POWER, SCREEN, 0, "screen off")
            .unwrap();
        // This host keeps saying so, and nothing dangerous is on.
        b.run(10_000_000, &mut None);
        assert_eq!(lit(&b), Some(0));
        assert!(b.d.keeps_alive() && !b.d.something_on());
        // Then it falls silent.
        b.d.passive = true;
        b.run(2_500_000, &mut None);
        assert_eq!(lit(&b), Some(0));
        b.run(1_500_000, &mut None);
        assert_eq!(lit(&b), Some(1));
    }

    #[test]
    fn it_can_be_stopped_and_started_again() {
        let mut b = Bench::new();
        let before = b.firmware();
        let mut s = Some(b.send([0, 9, 0], 200_000));
        assert!(matches!(s.as_ref().unwrap().step, Step::Data(_)));
        s.as_mut().unwrap().stop(&mut b.d, b.now);
        b.run(2_000_000, &mut s);
        assert_eq!(s.unwrap().step, Step::Failed(Fault::Stopped));
        assert_eq!(b.firmware(), before);
        assert_eq!(b.d.value(subsystem::UPDATE, f::STATUS), Some(state::IDLE));
        assert_eq!(b.send([0, 9, 0], 30_000_000).step, Step::Done);
    }

    #[test]
    fn a_silent_controller_ends_the_sending() {
        let mut b = Bench::new();
        let image = Image::read(practice([0, 9, 0], 9_000)).unwrap();
        let mut s = Sending::new(image, &b.d, b.now).unwrap();
        for _ in 0..600 {
            b.now += 20_000;
            s.drive(&mut b.d, b.now);
            b.d.take_outbox();
            b.d.tick(b.now);
        }
        assert_eq!(s.step, Step::Failed(Fault::Lost));
    }
}
