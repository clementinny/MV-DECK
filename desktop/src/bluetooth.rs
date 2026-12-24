//! Bluetooth through BlueZ, the Linux Bluetooth service.
//!
//! The app asks BlueZ over the system bus with `busctl`, which comes with
//! systemd, and searches with BlueZ's own `bluetoothctl`. Nothing here talks
//! to a radio directly. Addresses of nearby devices are shown and never
//! stored or logged.
use serde_json::Value;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::{Duration, Instant};

const REFRESH: Duration = Duration::from_secs(2);
pub const SEARCH_S: u64 = 20;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Adapter {
    pub path: String,
    pub name: String,
    pub address: String,
    pub powered: bool,
    pub discovering: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Device {
    pub address: String,
    /// Empty when the device has not said its name.
    pub name: String,
    /// dBm; only while the device is being heard.
    pub rssi: Option<i16>,
    pub paired: bool,
    pub connected: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub adapters: Vec<Adapter>,
    /// Connected first, then paired, then the strongest.
    pub devices: Vec<Device>,
}

/// Read busctl's JSON answer to `GetManagedObjects`.
pub fn parse(text: &str) -> Result<Report, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("BlueZ's answer: {e}"))?;
    let objects = v["data"][0]
        .as_object()
        .ok_or("BlueZ's answer has no object list")?;
    let mut r = Report::default();
    for (path, interfaces) in objects {
        let text = |i: &Value, k: &str| i[k]["data"].as_str().unwrap_or_default().to_owned();
        let flag = |i: &Value, k: &str| i[k]["data"].as_bool().unwrap_or(false);
        let a = &interfaces["org.bluez.Adapter1"];
        if a.is_object() {
            r.adapters.push(Adapter {
                path: path.clone(),
                name: text(a, "Alias"),
                address: text(a, "Address"),
                powered: flag(a, "Powered"),
                discovering: flag(a, "Discovering"),
            });
        }
        let d = &interfaces["org.bluez.Device1"];
        if d.is_object() {
            r.devices.push(Device {
                address: text(d, "Address"),
                name: text(d, "Name"),
                rssi: d["RSSI"]["data"].as_i64().and_then(|v| v.try_into().ok()),
                paired: flag(d, "Paired"),
                connected: flag(d, "Connected"),
            });
        }
    }
    r.adapters.sort_by(|a, b| a.path.cmp(&b.path));
    r.devices.sort_by(|a, b| {
        let key = |d: &Device| (!d.connected, !d.paired, -i32::from(d.rssi.unwrap_or(-999)));
        key(a).cmp(&key(b)).then_with(|| a.address.cmp(&b.address))
    });
    Ok(r)
}

/// What a failed call means for the person.
fn explain(stderr: &str) -> String {
    use crate::i18n::t as tr;
    if stderr.contains("not provided by any") || stderr.contains("not activatable") {
        tr("The Bluetooth service, BlueZ, is not running.").into()
    } else if stderr.contains("AccessDenied") || stderr.contains("Access denied") {
        tr("This user may not use Bluetooth.").into()
    } else {
        let line = stderr.lines().next().unwrap_or("").trim();
        crate::tf!("Bluetooth is not reachable: {}", line)
    }
}

fn busctl(args: &[&str]) -> Result<String, String> {
    let out = Command::new("busctl")
        .args(["--system", "--json=short", "--timeout=3"])
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| crate::tf!("Bluetooth is not reachable: {}", format!("busctl: {e}")))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(explain(&String::from_utf8_lossy(&out.stderr)))
    }
}

fn query() -> Result<Report, String> {
    busctl(&[
        "call",
        "org.bluez",
        "/",
        "org.freedesktop.DBus.ObjectManager",
        "GetManagedObjects",
    ])
    .and_then(|t| parse(&t))
}

#[derive(Default)]
pub struct Bluetooth {
    /// `None` until the first answer.
    pub report: Option<Result<Report, String>>,
    pub message: Option<String>,
    asked: Option<Receiver<Result<Report, String>>>,
    set: Option<Receiver<Result<String, String>>>,
    at: Option<Instant>,
    search: Option<(Child, Instant)>,
}

impl Bluetooth {
    /// Call every frame while the view is shown. Never blocks.
    pub fn poll(&mut self) {
        if let Some(rx) = &self.asked {
            match rx.try_recv() {
                Err(TryRecvError::Empty) => {}
                r => {
                    self.report = Some(r.unwrap_or_else(|e| Err(e.to_string())));
                    self.asked = None;
                }
            }
        } else if self.at.is_none_or(|t| t.elapsed() >= REFRESH) {
            self.at = Some(Instant::now());
            let (tx, rx) = channel();
            crate::i18n::spawn(move || tx.send(query()));
            self.asked = Some(rx);
        }
        if let Some(rx) = &self.set {
            match rx.try_recv() {
                Err(TryRecvError::Empty) => {}
                r => {
                    self.message = r.ok().and_then(Result::err);
                    self.set = None;
                    self.at = None;
                }
            }
        }
        // bluetoothctl ends by itself; waiting on it leaves no zombie.
        if let Some((child, _)) = &mut self.search {
            if !matches!(child.try_wait(), Ok(None)) {
                self.search = None;
                self.at = None;
            }
        }
    }

    /// Seconds left in a search.
    pub fn searching(&self) -> Option<u64> {
        let (_, t) = self.search.as_ref()?;
        Some(SEARCH_S.saturating_sub(t.elapsed().as_secs()))
    }

    /// Search for devices. BlueZ stops when the asking program ends, so
    /// `bluetoothctl` stays running for the whole search.
    pub fn search(&mut self) {
        if self.search.is_some() {
            return self.stop();
        }
        self.message = None;
        let child = Command::new("bluetoothctl")
            .args(["--timeout", &SEARCH_S.to_string(), "scan", "on"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        match child {
            Ok(c) => self.search = Some((c, Instant::now())),
            Err(e) => self.message = Some(crate::tf!("Could not search: {}", e)),
        }
    }

    pub fn power(&mut self, on: bool) {
        let Some(Ok(r)) = &self.report else { return };
        let Some(path) = r.adapters.first().map(|a| a.path.clone()) else {
            return;
        };
        if !on {
            self.stop();
        }
        let (tx, rx) = channel();
        crate::i18n::spawn(move || {
            let v = if on { "true" } else { "false" };
            tx.send(busctl(&[
                "set-property",
                "org.bluez",
                &path,
                "org.bluez.Adapter1",
                "Powered",
                "b",
                v,
            ]))
        });
        self.set = Some(rx);
    }

    /// End a search. Called when the view is left as well.
    pub fn stop(&mut self) {
        if let Some((mut c, _)) = self.search.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        self.at = None;
    }
}

impl Drop for Bluetooth {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// busctl's own output for a stand-in BlueZ on a private bus.
    const ANSWER: &str = include_str!("bluez-sample.json");

    #[test]
    fn reads_adapters_and_devices() {
        let r = parse(ANSWER).unwrap();
        assert_eq!(r.adapters.len(), 1);
        let a = &r.adapters[0];
        assert_eq!((a.path.as_str(), a.powered), ("/org/bluez/hci0", true));
        let names: Vec<_> = r
            .devices
            .iter()
            .map(|d| (d.name.as_str(), d.rssi))
            .collect();
        assert_eq!(
            names,
            [
                ("Test headset", None),
                ("Test sensor", Some(-48)),
                ("Test board", Some(-67)),
                ("", Some(-91)),
            ]
        );
        assert!(r.devices[0].connected && r.devices[0].paired);
    }

    #[test]
    fn a_missing_service_is_explained() {
        let e = explain("Call failed: The name org.bluez was not provided by any .service files");
        assert!(e.contains("not running"), "{e}");
        assert!(parse("{}").is_err());
        assert!(parse("nonsense").is_err());
        assert_eq!(parse(r#"{"data":[{}]}"#), Ok(Report::default()));
    }
}
