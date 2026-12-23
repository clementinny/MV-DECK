//! A minimal binding to librtlsdr, loaded at run time.
//!
//! The library is opened with `dlopen` (or `LoadLibrary`), so MV-DECK ZERO
//! builds and runs without it, and says plainly what is missing when it is
//! absent. All the `unsafe` code of the desktop application lives in this
//! small crate: each call passes a device pointer this crate owns, and
//! buffers whose length is passed alongside. The sound output of Windows is
//! here too for that reason, see `wave`, one call to Linux, see `pipe`, and
//! the question for the time zone, see `zone`.
use libloading::Library;
use std::ffi::{c_char, c_int, c_void, CStr};
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

#[cfg(target_os = "linux")]
pub mod pipe;
#[cfg(windows)]
pub mod wave;
pub mod zone;

type Dev = *mut c_void;
type Callback = unsafe extern "C" fn(*mut u8, u32, *mut c_void);

/// Names tried in order on this platform.
pub fn library_names() -> &'static [&'static str] {
    if cfg!(windows) {
        &["rtlsdr.dll", "librtlsdr.dll"]
    } else if cfg!(target_os = "macos") {
        &["librtlsdr.0.dylib", "librtlsdr.dylib"]
    } else {
        &["librtlsdr.so.0", "librtlsdr.so", "librtlsdr.so.2"]
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SdrError {
    /// None of the library names could be loaded.
    LibraryMissing(String),
    /// The library lacks a function this binding needs.
    Symbol(String),
    /// The library found no receiver.
    NoDevice,
    /// A call returned this negative code.
    Call(&'static str, i32),
}

impl fmt::Display for SdrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LibraryMissing(names) => write!(
                f,
                "librtlsdr is not installed (tried {names}); on Ubuntu 24.04: sudo apt install librtlsdr2, on older releases librtlsdr0"
            ),
            Self::Symbol(s) => write!(f, "librtlsdr has no {s}"),
            Self::NoDevice => write!(f, "no RTL-SDR receiver found"),
            // libusb's codes for an access problem and a claimed interface.
            Self::Call("rtlsdr_open", -3) => {
                write!(f, "no permission to use the RTL-SDR; librtlsdr's udev rules are missing")
            }
            Self::Call("rtlsdr_open", -6) => {
                write!(f, "another program or a TV driver is using the RTL-SDR")
            }
            Self::Call(name, code) => write!(f, "{name} failed with code {code}"),
        }
    }
}

impl std::error::Error for SdrError {}

struct Api {
    count: unsafe extern "C" fn() -> u32,
    name: unsafe extern "C" fn(u32) -> *const c_char,
    open: unsafe extern "C" fn(*mut Dev, u32) -> c_int,
    close: unsafe extern "C" fn(Dev) -> c_int,
    set_freq: unsafe extern "C" fn(Dev, u32) -> c_int,
    get_freq: unsafe extern "C" fn(Dev) -> u32,
    set_rate: unsafe extern "C" fn(Dev, u32) -> c_int,
    gain_mode: unsafe extern "C" fn(Dev, c_int) -> c_int,
    gains: unsafe extern "C" fn(Dev, *mut c_int) -> c_int,
    set_gain: unsafe extern "C" fn(Dev, c_int) -> c_int,
    reset: unsafe extern "C" fn(Dev) -> c_int,
    read_sync: unsafe extern "C" fn(Dev, *mut c_void, c_int, *mut c_int) -> c_int,
    read_async: unsafe extern "C" fn(Dev, Callback, *mut c_void, u32, u32) -> c_int,
    cancel_async: unsafe extern "C" fn(Dev) -> c_int,
    tuner: unsafe extern "C" fn(Dev) -> c_int,
}

/// The loaded library, without a device open.
pub struct Loaded {
    api: Api,
    // Keeps the function pointers above valid.
    _lib: Library,
}

/// Load librtlsdr from the first of `names` that opens.
pub fn load(names: &[&str]) -> Result<Loaded, SdrError> {
    let mut last = None;
    for n in names {
        // SAFETY: loading librtlsdr runs only its initialisers, which have
        // no preconditions.
        match unsafe { Library::new(*n) } {
            Ok(lib) => return bind(lib),
            Err(e) => last = Some(e),
        }
    }
    let _ = last;
    Err(SdrError::LibraryMissing(names.join(", ")))
}

fn bind(lib: Library) -> Result<Loaded, SdrError> {
    macro_rules! sym {
        ($name:literal) => {
            // SAFETY: the type matches the librtlsdr prototype for this
            // symbol; the pointer stays valid while `lib` lives, and `lib`
            // is stored beside it.
            *unsafe { lib.get(concat!($name, "\0").as_bytes()) }
                .map_err(|_| SdrError::Symbol($name.into()))?
        };
    }
    let api = Api {
        count: sym!("rtlsdr_get_device_count"),
        name: sym!("rtlsdr_get_device_name"),
        open: sym!("rtlsdr_open"),
        close: sym!("rtlsdr_close"),
        set_freq: sym!("rtlsdr_set_center_freq"),
        get_freq: sym!("rtlsdr_get_center_freq"),
        set_rate: sym!("rtlsdr_set_sample_rate"),
        gain_mode: sym!("rtlsdr_set_tuner_gain_mode"),
        gains: sym!("rtlsdr_get_tuner_gains"),
        set_gain: sym!("rtlsdr_set_tuner_gain"),
        reset: sym!("rtlsdr_reset_buffer"),
        read_sync: sym!("rtlsdr_read_sync"),
        read_async: sym!("rtlsdr_read_async"),
        cancel_async: sym!("rtlsdr_cancel_async"),
        tuner: sym!("rtlsdr_get_tuner_type"),
    };
    Ok(Loaded { api, _lib: lib })
}

impl Loaded {
    pub fn device_count(&self) -> u32 {
        // SAFETY: no arguments.
        unsafe { (self.api.count)() }
    }

    pub fn device_name(&self, index: u32) -> String {
        // SAFETY: returns a static string or null for a bad index.
        let p = unsafe { (self.api.name)(index) };
        if p.is_null() {
            return String::new();
        }
        // SAFETY: non-null, NUL-terminated, owned by the library.
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }

    /// Open receiver `index` with automatic gain at `rate` samples/s.
    pub fn open(self, index: u32, rate: u32) -> Result<RtlSdr, SdrError> {
        if self.device_count() <= index {
            return Err(SdrError::NoDevice);
        }
        let mut dev: Dev = std::ptr::null_mut();
        // SAFETY: `dev` is a valid out-pointer.
        let r = unsafe { (self.api.open)(&mut dev, index) };
        if r < 0 || dev.is_null() {
            return Err(SdrError::Call("rtlsdr_open", r));
        }
        let name = self.device_name(index);
        let sdr = RtlSdr {
            lib: self,
            dev,
            name,
        };
        sdr.check("rtlsdr_set_sample_rate", unsafe {
            // SAFETY: `dev` is open.
            (sdr.lib.api.set_rate)(sdr.dev, rate)
        })?;
        sdr.check("rtlsdr_set_tuner_gain_mode", unsafe {
            // SAFETY: `dev` is open; 0 selects automatic gain.
            (sdr.lib.api.gain_mode)(sdr.dev, 0)
        })?;
        sdr.check("rtlsdr_reset_buffer", unsafe {
            // SAFETY: `dev` is open.
            (sdr.lib.api.reset)(sdr.dev)
        })?;
        Ok(sdr)
    }
}

/// An open receiver. Used from one thread at a time; see [`Stream`] for the
/// one exception.
pub struct RtlSdr {
    lib: Loaded,
    dev: Dev,
    pub name: String,
}

// SAFETY: librtlsdr allows a device to be used from any one thread at a
// time; `RtlSdr` is moved to a worker and never shared.
unsafe impl Send for RtlSdr {}

impl RtlSdr {
    fn check(&self, name: &'static str, r: c_int) -> Result<(), SdrError> {
        if r < 0 {
            Err(SdrError::Call(name, r))
        } else {
            Ok(())
        }
    }

    /// Tune. The tuner decides what it can reach; a refusal is an error.
    pub fn set_center_freq(&self, hz: u32) -> Result<(), SdrError> {
        // SAFETY: `dev` is open.
        let r = unsafe { (self.lib.api.set_freq)(self.dev, hz) };
        self.check("rtlsdr_set_center_freq", r)
    }

    /// The gains the tuner offers, in 0.1 dB.
    pub fn gains(&self) -> Vec<i32> {
        // SAFETY: `dev` is open; a null list asks only for the count.
        let n = unsafe { (self.lib.api.gains)(self.dev, std::ptr::null_mut()) };
        let Ok(n) = usize::try_from(n) else {
            return Vec::new();
        };
        let mut list = vec![0 as c_int; n];
        if n > 0 {
            // SAFETY: the list holds the count the library just gave.
            let got = unsafe { (self.lib.api.gains)(self.dev, list.as_mut_ptr()) };
            list.truncate(usize::try_from(got).unwrap_or(0));
        }
        list
    }

    /// Fix the gain at one of [`gains`](Self::gains), in 0.1 dB, or return it
    /// to automatic with `None`.
    pub fn set_gain(&mut self, tenths: Option<i32>) -> Result<(), SdrError> {
        // SAFETY: `dev` is open; 1 selects manual gain.
        let r = unsafe { (self.lib.api.gain_mode)(self.dev, c_int::from(tenths.is_some())) };
        self.check("rtlsdr_set_tuner_gain_mode", r)?;
        if let Some(g) = tenths {
            // SAFETY: `dev` is open.
            let r = unsafe { (self.lib.api.set_gain)(self.dev, g) };
            self.check("rtlsdr_set_tuner_gain", r)?;
        }
        Ok(())
    }

    pub fn center_freq(&self) -> u32 {
        // SAFETY: `dev` is open.
        unsafe { (self.lib.api.get_freq)(self.dev) }
    }

    /// Fill `buf` with interleaved unsigned 8-bit IQ. Returns bytes read.
    pub fn read(&mut self, buf: &mut [u8]) -> Result<usize, SdrError> {
        let len = c_int::try_from(buf.len()).unwrap_or(c_int::MAX);
        let mut n: c_int = 0;
        // SAFETY: `buf` is valid for `len` bytes and `n` is a valid
        // out-pointer.
        let r = unsafe { (self.lib.api.read_sync)(self.dev, buf.as_mut_ptr().cast(), len, &mut n) };
        self.check("rtlsdr_read_sync", r)?;
        Ok(n.max(0) as usize)
    }

    /// The tuner chip, as librtlsdr names it.
    pub fn tuner(&self) -> &'static str {
        // SAFETY: `dev` is open.
        match unsafe { (self.lib.api.tuner)(self.dev) } {
            1 => "E4000",
            2 => "FC0012",
            3 => "FC0013",
            4 => "FC2580",
            5 => "R820T",
            6 => "R828D",
            _ => "unknown tuner",
        }
    }
}

impl Drop for RtlSdr {
    fn drop(&mut self) {
        // SAFETY: `dev` is open and closed exactly once, here.
        unsafe {
            (self.lib.api.close)(self.dev);
        }
    }
}

/// Takes a block of IQ. Runs on the stream's thread and must not wait.
pub type Sink = Box<dyn FnMut(&[u8]) + Send>;

/// Buffers the library keeps queued, so that no sample is lost between two
/// blocks. Reading with [`RtlSdr::read`] leaves gaps.
const QUEUED: u32 = 12;

struct Shared(RtlSdr);

// SAFETY: while the stream's thread is inside rtlsdr_read_async, the owner
// calls only rtlsdr_set_center_freq and rtlsdr_cancel_async. librtlsdr's own
// rtl_fm and rtl_tcp do the same from a second thread. The owner's calls
// cannot overlap, because they take `&mut Stream`.
unsafe impl Sync for Shared {}

struct Context {
    sink: Sink,
    stop: Arc<AtomicBool>,
    dev: Dev,
    cancel: unsafe extern "C" fn(Dev) -> c_int,
}

unsafe extern "C" fn deliver(buf: *mut u8, len: u32, ctx: *mut c_void) {
    // SAFETY: `ctx` is the `Context` that outlives rtlsdr_read_async, which
    // calls this function from one thread, one block at a time.
    let ctx = unsafe { &mut *ctx.cast::<Context>() };
    if ctx.stop.load(Ordering::Relaxed) {
        // SAFETY: `dev` is open while the stream's thread runs.
        unsafe { (ctx.cancel)(ctx.dev) };
    } else if !buf.is_null() {
        // SAFETY: the library passes `len` valid bytes for this call.
        (ctx.sink)(unsafe { std::slice::from_raw_parts(buf, len as usize) });
    }
}

/// A receiver that delivers samples without gaps from its own thread.
/// Dropping it stops the thread and closes the receiver.
pub struct Stream {
    sdr: Arc<Shared>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<c_int>>,
}

impl RtlSdr {
    /// Deliver IQ to `sink` in blocks of `len` bytes, a multiple of 512.
    pub fn stream(self, len: u32, sink: Sink) -> std::io::Result<Stream> {
        assert!(len > 0 && len.is_multiple_of(512));
        let sdr = Arc::new(Shared(self));
        let stop = Arc::new(AtomicBool::new(false));
        let (shared, stopped) = (Arc::clone(&sdr), Arc::clone(&stop));
        let thread = std::thread::Builder::new()
            .name("rtlsdr-stream".into())
            .spawn(move || {
                let Shared(sdr) = &*shared;
                let mut ctx = Context {
                    sink,
                    stop: stopped,
                    dev: sdr.dev,
                    cancel: sdr.lib.api.cancel_async,
                };
                let ctx = std::ptr::from_mut(&mut ctx).cast();
                // SAFETY: `dev` is open; `ctx` lives until the call returns.
                unsafe {
                    (sdr.lib.api.reset)(sdr.dev);
                    (sdr.lib.api.read_async)(sdr.dev, deliver, ctx, QUEUED, len)
                }
            })?;
        Ok(Stream {
            sdr,
            stop,
            thread: Some(thread),
        })
    }
}

impl Stream {
    pub fn set_center_freq(&mut self, hz: u32) -> Result<(), SdrError> {
        self.sdr.0.set_center_freq(hz)
    }

    /// Delivery ended by itself, as when the receiver is unplugged.
    pub fn ended(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let Some(t) = self.thread.take() else { return };
        // The library ignores a cancel that comes before reading started.
        while !t.is_finished() {
            // SAFETY: `dev` is open until the last `Arc` is gone.
            unsafe { (self.sdr.0.lib.api.cancel_async)(self.sdr.0.dev) };
            std::thread::sleep(Duration::from_millis(2));
        }
        let _ = t.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_library_is_a_plain_error() {
        let e = load(&["libmv-deck-no-such-rtlsdr.so.9"]).err().unwrap();
        assert!(e.to_string().contains("apt install librtlsdr2"), "{e}");
        assert!(!library_names().is_empty());
    }
}

#[cfg(test)]
mod system_tests {
    /// Runs against the installed library when there is one: it must load
    /// and, with no receiver plugged in, say so instead of failing oddly.
    #[test]
    fn installed_library_loads_and_reports_receivers_honestly() {
        let Ok(lib) = super::load(super::library_names()) else {
            eprintln!("librtlsdr not installed: skipped");
            return;
        };
        let n = lib.device_count();
        eprintln!("librtlsdr loaded, {n} receiver(s)");
        if n == 0 {
            assert_eq!(
                lib.open(0, 2_048_000).err(),
                Some(super::SdrError::NoDevice)
            );
        }
    }
}
