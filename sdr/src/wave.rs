//! Sound output of Windows, for which it has no program to hand samples to.
//! Mono, 16 bit. `winmm.dll` is part of every Windows.
use libloading::Library;
use std::ffi::c_void;
use std::time::{Duration, Instant};

type Handle = *mut c_void;

#[repr(C, packed)]
struct Format {
    tag: u16,
    channels: u16,
    rate: u32,
    bytes_per_second: u32,
    block_align: u16,
    bits: u16,
    extra: u16,
}

#[repr(C)]
struct Header {
    data: *mut i16,
    bytes: u32,
    recorded: u32,
    user: usize,
    flags: u32,
    loops: u32,
    next: *mut c_void,
    reserved: usize,
}

const DONE: u32 = 1;
const DEFAULT_DEVICE: u32 = u32::MAX;
/// Blocks that can wait in the sound card.
const BLOCKS: usize = 16;

struct Api {
    open: unsafe extern "system" fn(*mut Handle, u32, *const Format, usize, usize, u32) -> u32,
    prepare: unsafe extern "system" fn(Handle, *mut Header, u32) -> u32,
    write: unsafe extern "system" fn(Handle, *mut Header, u32) -> u32,
    unprepare: unsafe extern "system" fn(Handle, *mut Header, u32) -> u32,
    pause: unsafe extern "system" fn(Handle) -> u32,
    restart: unsafe extern "system" fn(Handle) -> u32,
    reset: unsafe extern "system" fn(Handle) -> u32,
    close: unsafe extern "system" fn(Handle) -> u32,
}

/// One block in the card. Header and samples stay where they are until the
/// driver has marked the header as done.
struct Block {
    header: *mut Header,
    _samples: Box<[i16]>,
}

pub struct WaveOut {
    device: Handle,
    api: Api,
    waiting: std::collections::VecDeque<Block>,
    /// Blocks to collect before sound starts, so it does not stutter.
    ahead: usize,
    paused: bool,
    _lib: Library,
}

const SIZE: u32 = std::mem::size_of::<Header>() as u32;

impl WaveOut {
    /// Open the output chosen in Windows.
    pub fn open(rate: u32, ahead: usize) -> Result<Self, String> {
        // SAFETY: a system library without surprising initialisers. The
        // types are those of `mmeapi.h`, and the library outlives them.
        let (lib, api) = unsafe {
            let lib = Library::new("winmm.dll").map_err(|e| e.to_string())?;
            macro_rules! get {
                ($name:literal) => {
                    *lib.get(concat!($name, "\0").as_bytes())
                        .map_err(|e| e.to_string())?
                };
            }
            let api = Api {
                open: get!("waveOutOpen"),
                prepare: get!("waveOutPrepareHeader"),
                write: get!("waveOutWrite"),
                unprepare: get!("waveOutUnprepareHeader"),
                pause: get!("waveOutPause"),
                restart: get!("waveOutRestart"),
                reset: get!("waveOutReset"),
                close: get!("waveOutClose"),
            };
            (lib, api)
        };
        let format = Format {
            tag: 1,
            channels: 1,
            rate,
            bytes_per_second: rate * 2,
            block_align: 2,
            bits: 16,
            extra: 0,
        };
        let mut device = std::ptr::null_mut();
        // SAFETY: both pointers are valid for the call; no callback is used.
        check("waveOutOpen", unsafe {
            (api.open)(&mut device, DEFAULT_DEVICE, &format, 0, 0, 0)
        })?;
        Ok(Self {
            device,
            api,
            waiting: std::collections::VecDeque::new(),
            ahead: ahead.clamp(1, BLOCKS),
            paused: false,
            _lib: lib,
        })
    }

    /// Give back the blocks that have been played.
    fn collect(&mut self) {
        while let Some(b) = self.waiting.front() {
            // SAFETY: the header lives until it is freed below. The driver
            // writes the flags from its own thread, hence volatile.
            let flags = unsafe { std::ptr::addr_of!((*b.header).flags).read_volatile() };
            if flags & DONE == 0 {
                return;
            }
            self.free_first();
        }
    }

    fn free_first(&mut self) {
        if let Some(b) = self.waiting.pop_front() {
            // SAFETY: the driver is finished with this block; the header came
            // from `Box::into_raw` and is not used again.
            unsafe {
                (self.api.unprepare)(self.device, b.header, SIZE);
                drop(Box::from_raw(b.header));
            }
        }
    }

    /// Queue samples. Waits while the card has plenty; an error means that it
    /// takes no more, for example because it was unplugged.
    pub fn write(&mut self, samples: &[i16]) -> Result<(), String> {
        let end = Instant::now() + Duration::from_millis(500);
        self.collect();
        while self.waiting.len() >= BLOCKS {
            if Instant::now() > end {
                return Err("the sound output does not play".into());
            }
            std::thread::sleep(Duration::from_millis(2));
            self.collect();
        }
        if self.waiting.is_empty() && !self.paused {
            // SAFETY: the device is open. Same below.
            check("waveOutPause", unsafe { (self.api.pause)(self.device) })?;
            self.paused = true;
        }
        let mut samples: Box<[i16]> = samples.into();
        let header = Box::into_raw(Box::new(Header {
            data: samples.as_mut_ptr(),
            bytes: std::mem::size_of_val(&*samples) as u32,
            recorded: 0,
            user: 0,
            flags: 0,
            loops: 0,
            next: std::ptr::null_mut(),
            reserved: 0,
        }));
        // SAFETY: header and samples stay in place until the driver is done.
        let r = unsafe {
            check(
                "waveOutPrepareHeader",
                (self.api.prepare)(self.device, header, SIZE),
            )
            .and_then(|()| check("waveOutWrite", (self.api.write)(self.device, header, SIZE)))
        };
        if let Err(e) = r {
            // SAFETY: the driver did not take the block.
            unsafe {
                (self.api.unprepare)(self.device, header, SIZE);
                drop(Box::from_raw(header));
            }
            return Err(e);
        }
        self.waiting.push_back(Block {
            header,
            _samples: samples,
        });
        if self.paused && self.waiting.len() >= self.ahead {
            check("waveOutRestart", unsafe { (self.api.restart)(self.device) })?;
            self.paused = false;
        }
        Ok(())
    }
}

impl Drop for WaveOut {
    fn drop(&mut self) {
        // SAFETY: the reset returns every block, so they can be freed before
        // the device is closed.
        unsafe { (self.api.reset)(self.device) };
        while !self.waiting.is_empty() {
            self.free_first();
        }
        unsafe { (self.api.close)(self.device) };
    }
}

fn check(what: &str, code: u32) -> Result<(), String> {
    match code {
        0 => Ok(()),
        n => Err(format!("{what} failed with code {n}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Many computers that run the tests have no sound output. Then opening
    /// says so; otherwise half a second of silence has to play in its time.
    #[test]
    fn plays_silence_or_says_why_not() {
        assert_eq!(std::mem::size_of::<Format>(), 18);
        let mut w = match WaveOut::open(48_000, 3) {
            Ok(w) => w,
            Err(e) => {
                println!("no sound output: {e}");
                return;
            }
        };
        let since = Instant::now();
        for _ in 0..50 {
            w.write(&[0; 480]).unwrap();
        }
        assert!(since.elapsed() > Duration::from_millis(200));
    }
}
