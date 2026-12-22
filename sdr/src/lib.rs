//! A minimal binding to librtlsdr, loaded at run time.
//!
//! The library is opened with `dlopen` (or `LoadLibrary`), so MV-DECK ZERO
//! builds and runs without it, and says plainly what is missing when it is
//! absent. All the `unsafe` code of the desktop application lives in this
//! one small file: each call passes a device pointer this crate owns, and
//! buffers whose length is passed alongside.
use libloading::Library;
use std::ffi::{c_char, c_int, c_void, CStr};
use std::fmt;

type Dev = *mut c_void;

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

/// An open receiver. Used from one thread at a time.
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
    pub fn set_center_freq(&mut self, hz: u32) -> Result<(), SdrError> {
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
