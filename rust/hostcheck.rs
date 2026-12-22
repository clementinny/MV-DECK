//! Read-only checks of the computer MV-DECK ZERO runs on, used by the
//! `mv-deck-doctor` tool and the Diagnostics application.
//!
//! Checks the system, display session, GPU device nodes, serial ports and
//! their permissions, the controllers on USB, touch input, temperature and
//! the folders the application uses, then prints one line per finding with
//! a hint for anything that needs action. It changes nothing, except that
//! it writes and removes one probe file to test the captures folder.
//!
//! Home folders are printed as `~`, and no user or host name is printed, so
//! the report can be pasted into a bug report as it is. `--root` reads
//! `/proc`, `/sys`, `/dev` and `/etc` under another folder, for tests.
use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Info,
    Ok,
    Warn,
    Fail,
}

impl Level {
    pub fn tag(self) -> &'static str {
        match self {
            Level::Info => "INFO",
            Level::Ok => "OK",
            Level::Warn => "WARN",
            Level::Fail => "FAIL",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Finding {
    pub level: Level,
    pub topic: &'static str,
    pub text: String,
    pub hint: Option<String>,
}

fn f(level: Level, topic: &'static str, text: impl Into<String>) -> Finding {
    Finding {
        level,
        topic,
        text: text.into(),
        hint: None,
    }
}

fn hinted(level: Level, topic: &'static str, text: impl Into<String>, hint: &str) -> Finding {
    Finding {
        hint: Some(hint.to_owned()),
        ..f(level, topic, text)
    }
}

/// Where to read the system from, and the environment to judge.
pub struct Host {
    root: PathBuf,
    env: HashMap<String, String>,
}

impl Host {
    /// This computer, read under `root` (normally `/`).
    pub fn here(root: PathBuf) -> Self {
        Self {
            root,
            env: std::env::vars().collect(),
        }
    }
}

impl Host {
    fn path(&self, abs: &str) -> PathBuf {
        self.root.join(abs.trim_start_matches('/'))
    }

    fn read(&self, abs: &str) -> Option<String> {
        fs::read_to_string(self.path(abs)).ok()
    }

    fn env(&self, k: &str) -> Option<&str> {
        self.env
            .get(k)
            .map(String::as_str)
            .filter(|v| !v.is_empty())
    }

    /// Replace the home folder with `~` so no user name is printed.
    fn tidy(&self, p: &Path) -> String {
        let s = p.display().to_string();
        match self.env("HOME") {
            Some(h) if s.starts_with(h) => format!("~{}", &s[h.len()..]),
            _ => s,
        }
    }

    fn list(&self, abs: &str) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(self.path(abs))
            .map(|d| {
                d.filter_map(Result::ok)
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v
    }
}

fn os_release_name(text: &str) -> Option<String> {
    text.lines()
        .find_map(|l| l.strip_prefix("PRETTY_NAME="))
        .map(|v| v.trim_matches('"').to_owned())
}

fn system(h: &Host) -> Vec<Finding> {
    let os = h
        .read("/etc/os-release")
        .and_then(|t| os_release_name(&t))
        .unwrap_or_else(|| "unknown OS".into());
    let kernel = h
        .read("/proc/sys/kernel/osrelease")
        .map_or_else(|| "unknown".into(), |k| k.trim().to_owned());
    let model = h
        .read("/proc/device-tree/model")
        .map(|m| m.trim_end_matches(['\0', '\n']).to_owned());
    let mut out = vec![f(
        Level::Info,
        "system",
        format!(
            "{os} · kernel {kernel} · {}",
            model.as_deref().unwrap_or("no device-tree model")
        ),
    )];
    match &model {
        Some(m) if m.contains("R76S") => out.push(f(Level::Ok, "board", m.clone())),
        Some(m) => out.push(f(
            Level::Info,
            "board",
            format!("{m}: not the NanoPi R76S; board checks are for reference only"),
        )),
        None => {}
    }
    out
}

fn meminfo_kib(text: &str, key: &str) -> Option<u64> {
    text.lines().find_map(|l| {
        l.strip_prefix(key)?
            .trim()
            .strip_suffix("kB")?
            .trim()
            .parse()
            .ok()
    })
}

fn memory(h: &Host) -> Vec<Finding> {
    let Some(t) = h.read("/proc/meminfo") else {
        return vec![f(Level::Info, "memory", "/proc/meminfo not readable")];
    };
    let (Some(total), Some(avail)) = (
        meminfo_kib(&t, "MemTotal:"),
        meminfo_kib(&t, "MemAvailable:"),
    ) else {
        return vec![f(Level::Info, "memory", "MemTotal or MemAvailable missing")];
    };
    let text = format!("{} MiB total, {} MiB available", total / 1024, avail / 1024);
    if avail < 300 * 1024 {
        vec![hinted(
            Level::Warn,
            "memory",
            text,
            "close the browser or other programs; MV-DECK ZERO needs about 120 MiB",
        )]
    } else {
        vec![f(Level::Ok, "memory", text)]
    }
}

fn display(h: &Host) -> Vec<Finding> {
    let kind = h.env("XDG_SESSION_TYPE").unwrap_or("unknown");
    match (h.env("WAYLAND_DISPLAY"), h.env("DISPLAY")) {
        (None, None) => vec![hinted(
            Level::Fail,
            "display",
            format!("no DISPLAY or WAYLAND_DISPLAY (session type {kind})"),
            "run from a terminal on the board's desktop, not over SSH, or the app cannot open a window",
        )],
        (w, x) => vec![f(
            Level::Ok,
            "display",
            format!(
                "{kind} session{}{}",
                w.map_or_else(String::new, |w| format!(" · Wayland {w}")),
                x.map_or_else(String::new, |x| format!(" · X11 {x}"))
            ),
        )],
    }
}

fn gpu(h: &Host) -> Vec<Finding> {
    let render: Vec<String> = h
        .list("/dev/dri")
        .into_iter()
        .filter(|n| n.starts_with("renderD"))
        .collect();
    let mali = h.path("/dev/mali0").exists();
    let mut out = Vec::new();
    if render.is_empty() && !mali {
        out.push(hinted(
            Level::Warn,
            "gpu",
            "no /dev/dri/renderD* or /dev/mali0",
            "the app will fall back to software rendering; use the official FriendlyELEC desktop image",
        ));
    } else {
        let mut parts: Vec<String> = render.iter().map(|r| format!("/dev/dri/{r}")).collect();
        if mali {
            parts.push("/dev/mali0".into());
        }
        out.push(hinted(
            Level::Ok,
            "gpu",
            parts.join(", "),
            "confirm with `glxinfo -B`: the renderer should name Mali, not llvmpipe",
        ));
    }
    out
}

/// Group ids of this process, from `/proc/self/status`.
fn own_groups(h: &Host) -> Vec<u32> {
    h.read("/proc/self/status")
        .and_then(|t| {
            t.lines().find_map(|l| {
                l.strip_prefix("Groups:").map(|g| {
                    g.split_whitespace()
                        .filter_map(|n| n.parse().ok())
                        .collect()
                })
            })
        })
        .unwrap_or_default()
}

fn group_id(h: &Host, name: &str) -> Option<u32> {
    h.read("/etc/group")?.lines().find_map(|l| {
        let mut it = l.split(':');
        (it.next()? == name).then_some(())?;
        it.nth(1)?.parse().ok()
    })
}

/// Open a serial device without waiting for carrier and without making it
/// the controlling terminal. Linux flag values.
fn try_open(p: &Path) -> std::io::Result<()> {
    let mut o = fs::OpenOptions::new();
    o.read(true).write(true);
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        const O_NOCTTY: i32 = 0o400;
        const O_NONBLOCK: i32 = 0o4000;
        o.custom_flags(O_NOCTTY | O_NONBLOCK);
    }
    o.open(p).map(drop)
}

fn serial(h: &Host) -> Vec<Finding> {
    let mut out = Vec::new();
    let dialout = group_id(h, "dialout");
    let member = dialout.is_some_and(|g| own_groups(h).contains(&g));
    match (dialout, member) {
        (Some(_), true) => out.push(f(Level::Ok, "groups", "member of dialout")),
        (Some(_), false) => out.push(hinted(
            Level::Warn,
            "groups",
            "not a member of dialout",
            "sudo usermod -aG dialout $USER, then log out and back in",
        )),
        (None, _) => out.push(f(Level::Info, "groups", "no dialout group on this system")),
    }
    let check = |dev: &str, what: &str, out: &mut Vec<Finding>| {
        let p = h.path(dev);
        if !p.exists() {
            return false;
        }
        match try_open(&p) {
            Ok(()) => out.push(f(Level::Ok, "serial", format!("{dev} opens · {what}"))),
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => out.push(hinted(
                Level::Fail,
                "serial",
                format!("{dev}: permission denied · {what}"),
                "join the dialout group (see groups above)",
            )),
            Err(e) => out.push(f(Level::Warn, "serial", format!("{dev}: {e} · {what}"))),
        }
        true
    };
    if !check(
        "/dev/ttyS6",
        "R76S UART6 for the ESP32 (CON7 pins 4 and 6)",
        &mut out,
    ) {
        out.push(hinted(
            Level::Warn,
            "serial",
            "/dev/ttyS6 missing",
            "UART6 is not enabled in this image; check the FriendlyELEC wiki for the overlay",
        ));
    }
    let acm: Vec<String> = h
        .list("/dev")
        .into_iter()
        .filter(|n| n.starts_with("ttyACM") || n.starts_with("ttyUSB"))
        .collect();
    if acm.is_empty() {
        out.push(f(
            Level::Info,
            "serial",
            "no /dev/ttyACM* or /dev/ttyUSB*: no USB controller plugged in",
        ));
    }
    for n in acm {
        check(&format!("/dev/{n}"), "USB serial", &mut out);
    }
    out
}

/// Known USB devices: vendor, product, what it is.
const USB_KNOWN: &[(&str, &str, &str)] = &[
    (
        "1209",
        "0001",
        "MV-DECK panel controller (RP2040, test VID:PID)",
    ),
    (
        "2e8a",
        "0003",
        "RP2040 in BOOTSEL mode: copy the .uf2 to it",
    ),
    ("10c4", "ea60", "CP210x USB serial, typical of ESP32 boards"),
    ("1a86", "7523", "CH340 USB serial, typical of ESP32 boards"),
    ("1a86", "55d4", "CH9102 USB serial, typical of ESP32 boards"),
    ("0bda", "2838", "RTL-SDR receiver"),
];

fn usb(h: &Host) -> Vec<Finding> {
    let mut out = Vec::new();
    for d in h.list("/sys/bus/usb/devices") {
        let base = format!("/sys/bus/usb/devices/{d}");
        let (Some(v), Some(p)) = (
            h.read(&format!("{base}/idVendor")),
            h.read(&format!("{base}/idProduct")),
        ) else {
            continue;
        };
        let (v, p) = (v.trim().to_owned(), p.trim().to_owned());
        if let Some((_, _, what)) = USB_KNOWN.iter().find(|k| k.0 == v && k.1 == p) {
            out.push(f(Level::Ok, "usb", format!("{v}:{p} {what}")));
        }
    }
    if out.is_empty() {
        out.push(f(
            Level::Info,
            "usb",
            "no MV-DECK controller or known adapter on USB",
        ));
    }
    out
}

/// Test a bit in a `/proc/bus/input/devices` bitmap: space-separated hex
/// words of the kernel's `long`, most significant first.
fn has_bit(bitmap: &str, bit: usize) -> bool {
    let width = usize::BITS as usize;
    let words: Vec<u64> = bitmap
        .split_whitespace()
        .rev()
        .map(|w| u64::from_str_radix(w, 16).unwrap_or(0))
        .collect();
    words
        .get(bit / width)
        .is_some_and(|w| w >> (bit % width) & 1 == 1)
}

const ABS_X: usize = 0x00;
const ABS_MT_POSITION_X: usize = 0x35;
const BTN_TOUCH: usize = 0x14a;

/// Input devices as (name, is a touch surface).
fn input_devices(text: &str) -> Vec<(String, bool)> {
    text.split("\n\n")
        .filter_map(|block| {
            let field = |prefix: &str| {
                block
                    .lines()
                    .find_map(|l| l.strip_prefix(prefix))
                    .unwrap_or("")
            };
            let name = field("N: Name=").trim_matches('"').to_owned();
            if name.is_empty() {
                return None;
            }
            let (abs, key) = (field("B: ABS="), field("B: KEY="));
            let touch = name.to_lowercase().contains("touch")
                || has_bit(abs, ABS_MT_POSITION_X)
                || (has_bit(key, BTN_TOUCH) && has_bit(abs, ABS_X));
            Some((name, touch))
        })
        .collect()
}

fn input(h: &Host) -> Vec<Finding> {
    let Some(t) = h.read("/proc/bus/input/devices") else {
        return vec![f(
            Level::Info,
            "input",
            "/proc/bus/input/devices not readable",
        )];
    };
    let devices = input_devices(&t);
    let touch: Vec<&str> = devices
        .iter()
        .filter(|d| d.1)
        .map(|d| d.0.as_str())
        .collect();
    let panel = devices.iter().any(|d| d.0.contains("MV-DECK"));
    let mut out = vec![if touch.is_empty() {
        hinted(
            Level::Warn,
            "input",
            "no touch device found",
            "check the touch cable; `cat /proc/bus/input/devices` lists every input",
        )
    } else {
        f(Level::Ok, "input", format!("touch: {}", touch.join(", ")))
    }];
    if panel {
        out.push(f(
            Level::Ok,
            "input",
            "MV-DECK panel keyboard and mouse present",
        ));
    }
    out
}

/// RTL-SDR readiness: the library the app loads at run time, and the
/// kernel's DVB driver, which claims the receiver before librtlsdr can.
fn sdr(h: &Host) -> Vec<Finding> {
    let mut out = Vec::new();
    let dirs = [
        "/usr/lib",
        "/usr/lib64",
        "/usr/local/lib",
        "/usr/lib/x86_64-linux-gnu",
        "/usr/lib/aarch64-linux-gnu",
    ];
    let lib = dirs
        .iter()
        .flat_map(|d| h.list(d).into_iter().map(move |n| format!("{d}/{n}")))
        .find(|p| {
            p.rsplit('/')
                .next()
                .is_some_and(|n| n.starts_with("librtlsdr.so"))
        });
    out.push(match lib {
        Some(p) => f(Level::Ok, "rtl-sdr", format!("library {p}")),
        None => hinted(
            Level::Info,
            "rtl-sdr",
            "librtlsdr not installed: the Spectrum app shows synthetic data only",
            "sudo apt install librtlsdr2 (librtlsdr0 on older releases)",
        ),
    });
    let dvb = h
        .read("/proc/modules")
        .is_some_and(|m| m.lines().any(|l| l.starts_with("dvb_usb_rtl28xxu ")));
    if dvb {
        out.push(hinted(
            Level::Warn,
            "rtl-sdr",
            "the DVB-T driver dvb_usb_rtl28xxu is loaded and will claim the receiver",
            "echo 'blacklist dvb_usb_rtl28xxu' | sudo tee /etc/modprobe.d/rtl-sdr.conf, then unplug and replug the receiver",
        ));
    }
    out
}

/// SDIO identity of the Realtek RTL8822CS on the board's M.2 module (HW-19).
const RTL8822CS: (&str, &str) = ("0x024c", "0xc822");

fn wireless(h: &Host) -> Vec<Finding> {
    let nets: Vec<String> = h
        .list("/sys/class/net")
        .into_iter()
        .filter(|n| h.path(&format!("/sys/class/net/{n}/wireless")).exists())
        .collect();
    let module = h.list("/sys/bus/sdio/devices").iter().any(|d| {
        let id = |k: &str| {
            h.read(&format!("/sys/bus/sdio/devices/{d}/{k}"))
                .map(|v| v.trim().to_ascii_lowercase())
        };
        id("vendor").as_deref() == Some(RTL8822CS.0) && id("device").as_deref() == Some(RTL8822CS.1)
    });
    let part = if module { " · RTL8822CS module" } else { "" };
    let mut out = vec![match (nets.is_empty(), module) {
        (false, _) => f(Level::Ok, "wi-fi", format!("{}{part}", nets.join(", "))),
        (true, true) => hinted(
            Level::Warn,
            "wi-fi",
            "RTL8822CS module found, but no driver uses it",
            "use FriendlyELEC's image, or a kernel with rtw88_8822cs and its firmware",
        ),
        (true, false) => f(Level::Info, "wi-fi", "no wireless interface"),
    }];
    let adapters: Vec<String> = h
        .list("/sys/class/bluetooth")
        .into_iter()
        .filter(|n| n.starts_with("hci") && !n.contains(':'))
        .collect();
    let service = [
        "/usr/libexec/bluetooth/bluetoothd",
        "/usr/lib/bluetooth/bluetoothd",
    ]
    .iter()
    .any(|p| h.path(p).exists());
    let blocked = h.list("/sys/class/rfkill").iter().any(|r| {
        let get = |k: &str| {
            h.read(&format!("/sys/class/rfkill/{r}/{k}"))
                .unwrap_or_default()
        };
        get("type").trim() == "bluetooth"
            && (get("soft").trim() == "1" || get("hard").trim() == "1")
    });
    out.push(match (adapters.is_empty(), service) {
        (true, _) => f(
            Level::Info,
            "bluetooth",
            if module {
                "no adapter: the module's Bluetooth is on its serial line and needs its own driver"
            } else {
                "no adapter"
            },
        ),
        (false, false) => hinted(
            Level::Warn,
            "bluetooth",
            format!("{} without BlueZ", adapters.join(", ")),
            "sudo apt install bluez",
        ),
        (false, true) if blocked => hinted(
            Level::Warn,
            "bluetooth",
            format!("{} blocked", adapters.join(", ")),
            "rfkill unblock bluetooth",
        ),
        (false, true) => f(
            Level::Ok,
            "bluetooth",
            format!("{} with BlueZ", adapters.join(", ")),
        ),
    });
    out
}

fn thermal(h: &Host) -> Vec<Finding> {
    let mut hottest: Option<(i64, String)> = None;
    for z in h.list("/sys/class/thermal") {
        if !z.starts_with("thermal_zone") {
            continue;
        }
        let base = format!("/sys/class/thermal/{z}");
        let Some(t) = h
            .read(&format!("{base}/temp"))
            .and_then(|t| t.trim().parse::<i64>().ok())
        else {
            continue;
        };
        let kind = h
            .read(&format!("{base}/type"))
            .map_or_else(|| z.clone(), |k| k.trim().to_owned());
        if hottest.as_ref().is_none_or(|(m, _)| t > *m) {
            hottest = Some((t, kind));
        }
    }
    match hottest {
        None => vec![f(Level::Info, "thermal", "no thermal zones")],
        Some((t, kind)) => {
            let text = format!("hottest {kind} at {:.1} °C", t as f64 / 1000.0);
            if t >= 80_000 {
                vec![hinted(
                    Level::Warn,
                    "thermal",
                    text,
                    "the board needs a heatsink or airflow inside the enclosure",
                )]
            } else {
                vec![f(Level::Ok, "thermal", text)]
            }
        }
    }
}

fn folders(h: &Host) -> Vec<Finding> {
    let home = h.env("HOME").map(PathBuf::from);
    let data = h
        .env("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|p| p.join(".local/share")));
    let config = h
        .env("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|p| p.join(".config")));
    let mut out = Vec::new();
    if let Some(c) = config {
        let s = c.join("mv-deck/settings.conf");
        out.push(f(
            Level::Info,
            "settings",
            if s.exists() {
                format!("{} present", h.tidy(&s))
            } else {
                format!("{} not created yet: defaults in use", h.tidy(&s))
            },
        ));
        let a = c.join("autostart/mv-deck.desktop");
        out.push(f(
            Level::Info,
            "autostart",
            if a.exists() {
                "full screen at login is on"
            } else {
                "full screen at login is off"
            },
        ));
    }
    let Some(d) = data else {
        out.push(f(Level::Warn, "captures", "no HOME or XDG_DATA_HOME"));
        return out;
    };
    let caps = d.join("mv-deck/captures");
    if !caps.exists() {
        out.push(f(
            Level::Info,
            "captures",
            format!("{} not created yet; the app creates it", h.tidy(&caps)),
        ));
        return out;
    }
    let probe = caps.join(".doctor-probe");
    match fs::write(&probe, b"probe").and_then(|()| fs::remove_file(&probe)) {
        Ok(()) => out.push(f(
            Level::Ok,
            "captures",
            format!("{} writable", h.tidy(&caps)),
        )),
        Err(e) => out.push(hinted(
            Level::Fail,
            "captures",
            format!("{}: {e}", h.tidy(&caps)),
            "session logs cannot be written; choose another folder in Settings",
        )),
    }
    out
}

/// Every check, in report order.
pub fn findings(h: &Host) -> Vec<Finding> {
    [
        system(h),
        memory(h),
        display(h),
        gpu(h),
        serial(h),
        usb(h),
        input(h),
        sdr(h),
        wireless(h),
        thermal(h),
        folders(h),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// The text report and whether no check failed.
pub fn report(h: &Host) -> (String, bool) {
    let all = findings(h);
    let mut s = format!(
        "MV-DECK ZERO doctor {} · {} · read-only checks\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::ARCH
    );
    for x in &all {
        let _ = writeln!(s, "{:<5} {:<10} {}", x.level.tag(), x.topic, x.text);
        if let Some(hint) = &x.hint {
            let _ = writeln!(s, "{:<16} → {hint}", "");
        }
    }
    let count = |l: Level| all.iter().filter(|x| x.level == l).count();
    let _ = writeln!(
        s,
        "\n{} OK, {} WARN, {} FAIL. Paste this whole report when asking for help.",
        count(Level::Ok),
        count(Level::Warn),
        count(Level::Fail)
    );
    (s, count(Level::Fail) == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake {
        dir: PathBuf,
    }

    impl Fake {
        fn new(tag: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("mv-deck-doctor-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self { dir }
        }

        fn put(&self, abs: &str, text: &str) -> &Self {
            let p = self.dir.join(abs.trim_start_matches('/'));
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
            self
        }

        fn host(&self, env: &[(&str, &str)]) -> Host {
            Host {
                root: self.dir.clone(),
                env: env
                    .iter()
                    .map(|(k, v)| ((*k).into(), (*v).into()))
                    .collect(),
            }
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    fn levels(v: &[Finding]) -> Vec<Level> {
        v.iter().map(|x| x.level).collect()
    }

    /// A NanoPi as the wiki describes it, set up correctly.
    fn nanopi(tag: &str) -> Fake {
        let fake = Fake::new(tag);
        fake.put("/etc/os-release", "NAME=\"Ubuntu\"\nPRETTY_NAME=\"Ubuntu 24.04.1 LTS\"\n")
            .put("/proc/sys/kernel/osrelease", "6.1.99\n")
            .put("/proc/device-tree/model", "FriendlyElec NanoPi R76S\0")
            .put("/proc/meminfo", "MemTotal:        3984000 kB\nMemFree: 1 kB\nMemAvailable:    2900000 kB\n")
            .put("/dev/dri/renderD128", "")
            .put("/dev/ttyS6", "")
            .put("/dev/ttyACM0", "")
            .put("/etc/group", "root:x:0:\ndialout:x:20:pi\n")
            .put("/proc/self/status", "Name:\tdoctor\nGroups:\t4 20 27\n")
            .put("/sys/bus/usb/devices/1-1/idVendor", "1209\n")
            .put("/sys/bus/usb/devices/1-1/idProduct", "0001\n")
            .put(
                "/proc/bus/input/devices",
                "I: Bus=0003\nN: Name=\"ILITEK ILITEK-TP\"\nB: KEY=400 0 0 0 0 0\nB: ABS=260800000000003\n\nN: Name=\"MV-DECK ZERO Panel controller Mouse\"\nB: REL=903\n",
            )
            .put("/sys/class/thermal/thermal_zone0/temp", "47250\n")
            .put("/sys/class/thermal/thermal_zone0/type", "soc-thermal\n")
            .put("/sys/class/thermal/thermal_zone1/temp", "45000\n");
        fake
    }

    #[test]
    fn a_ready_board_has_no_warnings() {
        let fake = nanopi("ready");
        let home = fake.dir.join("home/pi");
        fs::create_dir_all(home.join(".local/share/mv-deck/captures")).unwrap();
        let h = fake.host(&[
            ("DISPLAY", ":0"),
            ("XDG_SESSION_TYPE", "x11"),
            ("HOME", home.to_str().unwrap()),
        ]);
        let (text, ok) = report(&h);
        assert!(ok, "{text}");
        assert!(!text.contains("WARN "), "{text}");
        for want in [
            "Ubuntu 24.04.1 LTS · kernel 6.1.99 · FriendlyElec NanoPi R76S",
            "OK    board",
            "x11 session · X11 :0",
            "/dev/dri/renderD128",
            "member of dialout",
            "/dev/ttyS6 opens",
            "/dev/ttyACM0 opens",
            "1209:0001 MV-DECK panel controller",
            "touch: ILITEK ILITEK-TP",
            "MV-DECK panel keyboard",
            "hottest soc-thermal at 47.2 °C",
            "~/.local/share/mv-deck/captures writable",
            "~/.config/mv-deck/settings.conf not created yet",
        ] {
            assert!(text.contains(want), "missing {want:?} in\n{text}");
        }
        assert!(
            !text.contains(home.to_str().unwrap()),
            "home path leaked:\n{text}"
        );
        assert!(!home
            .join(".local/share/mv-deck/captures/.doctor-probe")
            .exists());
    }

    #[test]
    fn missing_pieces_are_warned_with_hints() {
        let fake = Fake::new("bare");
        fake.put("/etc/group", "dialout:x:20:\n")
            .put("/proc/self/status", "Groups:\t4 27\n")
            .put(
                "/proc/meminfo",
                "MemTotal: 3000000 kB\nMemAvailable: 200000 kB\n",
            )
            .put("/sys/class/thermal/thermal_zone0/temp", "85000\n");
        let h = fake.host(&[]);
        assert_eq!(levels(&display(&h)), [Level::Fail]);
        assert_eq!(levels(&gpu(&h)), [Level::Warn]);
        assert_eq!(levels(&memory(&h)), [Level::Warn]);
        assert_eq!(levels(&thermal(&h)), [Level::Warn]);
        let s = serial(&h);
        assert_eq!(s[0].level, Level::Warn);
        assert!(s[0]
            .hint
            .as_deref()
            .unwrap()
            .contains("usermod -aG dialout"));
        assert!(s.iter().any(|x| x.text == "/dev/ttyS6 missing"));
        assert!(s.iter().any(|x| x.text.starts_with("no /dev/ttyACM*")));
        assert_eq!(levels(&input(&h)), [Level::Info]);
        assert_eq!(levels(&usb(&h)), [Level::Info]);
        let (text, ok) = report(&h);
        assert!(!ok, "a failed check sets the exit status");
        assert!(
            text.contains("→ run from a terminal on the board's desktop"),
            "{text}"
        );
    }

    #[test]
    fn rtl_sdr_library_and_dvb_driver_are_checked() {
        let fake = Fake::new("sdr");
        let h = fake.host(&[]);
        assert_eq!(levels(&sdr(&h)), [Level::Info]);
        fake.put("/usr/lib/aarch64-linux-gnu/librtlsdr.so.2", "")
            .put(
                "/proc/modules",
                "snd 1 0 - Live 0x0\ndvb_usb_rtl28xxu 45056 0 - Live 0x0\n",
            );
        let s = sdr(&fake.host(&[]));
        assert_eq!(levels(&s), [Level::Ok, Level::Warn]);
        assert!(s[1]
            .hint
            .as_deref()
            .unwrap()
            .contains("blacklist dvb_usb_rtl28xxu"));
    }

    #[test]
    fn parsers_handle_real_formats() {
        assert_eq!(
            os_release_name("ID=debian\nPRETTY_NAME=\"Debian GNU/Linux 13 (trixie)\"\n").as_deref(),
            Some("Debian GNU/Linux 13 (trixie)")
        );
        assert_eq!(
            meminfo_kib("MemTotal:        3984000 kB\n", "MemTotal:"),
            Some(3_984_000)
        );
        assert_eq!(meminfo_kib("MemTotal: lots\n", "MemTotal:"), None);
        // A multitouch panel by capability, a mouse and a single-touch
        // resistive panel; 64-bit bitmap words.
        let devices = input_devices(
            "N: Name=\"ILITEK-TP\"\nB: ABS=260800000000003\n\nN: Name=\"Logitech USB Mouse\"\nB: KEY=1f0000 0 0 0 0\nB: REL=1943\n\nN: Name=\"ADS7846\"\nB: KEY=400 0 0 0 0 0\nB: ABS=1000003\n",
        );
        if usize::BITS == 64 {
            assert_eq!(
                devices,
                [
                    ("ILITEK-TP".to_owned(), true),
                    ("Logitech USB Mouse".to_owned(), false),
                    ("ADS7846".to_owned(), true)
                ]
            );
        }
        assert!(has_bit("1 0", 64) || usize::BITS != 64);
        assert!(!has_bit("", 3));
        let fake = Fake::new("parse");
        fake.put("/etc/group", "dial:x:9:\ndialout:x:20:a,b\n");
        assert_eq!(group_id(&fake.host(&[]), "dialout"), Some(20));
        assert_eq!(group_id(&fake.host(&[]), "video"), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn unreadable_serial_device_is_a_failure() {
        use std::os::unix::fs::PermissionsExt;
        let fake = Fake::new("perm");
        fake.put("/dev/ttyS6", "");
        let p = fake.dir.join("dev/ttyS6");
        fs::set_permissions(&p, fs::Permissions::from_mode(0o000)).unwrap();
        if try_open(&p).is_ok() {
            // Running as root: permissions do not apply.
            return;
        }
        let s = serial(&fake.host(&[]));
        assert!(s
            .iter()
            .any(|x| x.level == Level::Fail && x.text.contains("permission denied")));
    }

    #[test]
    fn wireless_module_driver_and_bluez_are_told_apart() {
        let h = Fake::new("wireless");
        let get = |h: &Fake, topic: &str| {
            let x = wireless(&h.host(&[]));
            let x = x.into_iter().find(|x| x.topic == topic).unwrap();
            (x.level, x.text)
        };
        assert_eq!(get(&h, "wi-fi").0, Level::Info);
        assert_eq!(get(&h, "bluetooth").0, Level::Info);
        h.put("/sys/bus/sdio/devices/mmc2:0001:1/vendor", "0x024c\n")
            .put("/sys/bus/sdio/devices/mmc2:0001:1/device", "0xc822\n");
        assert_eq!(get(&h, "wi-fi").0, Level::Warn, "module without a driver");
        h.put("/sys/class/net/wlan0/wireless/x", "")
            .put("/sys/class/net/eth0/address", "");
        assert_eq!(
            get(&h, "wi-fi"),
            (Level::Ok, "wlan0 · RTL8822CS module".into())
        );
        h.put("/sys/class/bluetooth/hci0/x", "");
        assert_eq!(get(&h, "bluetooth").0, Level::Warn, "no BlueZ");
        h.put("/usr/libexec/bluetooth/bluetoothd", "");
        assert_eq!(get(&h, "bluetooth").0, Level::Ok);
        h.put("/sys/class/rfkill/rfkill0/type", "bluetooth\n")
            .put("/sys/class/rfkill/rfkill0/soft", "1\n");
        assert_eq!(get(&h, "bluetooth").0, Level::Warn, "blocked");
    }
}
