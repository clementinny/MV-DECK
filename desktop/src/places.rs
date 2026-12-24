//! Finds memory sticks and free space, by asking the system's own tools.
//! That can take a moment, so it runs on a thread of the file manager.
use crate::files::Place;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The captures folder first, then every memory stick that is connected.
pub fn probe(captures: &Path) -> Vec<Place> {
    let mut all = vec![Place {
        name: String::new(),
        root: captures.to_owned(),
        space: None,
        writable: true,
    }];
    if cfg!(windows) {
        let drives = powershell_drives();
        let drive = captures.to_string_lossy().get(..2).map(str::to_uppercase);
        let own = drives.iter().find(|d| Some(&d.id) == drive.as_ref());
        all[0].space = own.and_then(|d| d.space);
        all.extend(drives.into_iter().filter(|d| d.removable).map(|d| Place {
            name: d.id.clone(),
            root: PathBuf::from(format!("{}\\", d.id)),
            space: d.space,
            writable: true,
        }));
        return all;
    }
    if let Ok(mounts) = std::fs::read_to_string("/proc/mounts") {
        all.extend(sticks(&mounts));
    }
    for p in &mut all {
        // The folder may not exist yet; its disk does.
        let there = p.root.ancestors().find(|a| a.exists());
        let out = Command::new("df")
            .args(["-P", "-k"])
            .arg(there.unwrap_or(Path::new("/")))
            .env("LC_ALL", "C")
            .output();
        p.space = out
            .ok()
            .and_then(|o| df(&String::from_utf8_lossy(&o.stdout)));
    }
    all
}

/// The roots of every memory stick, quickly.
pub fn roots() -> Vec<PathBuf> {
    if cfg!(windows) {
        return ('D'..='Z')
            .map(|c| PathBuf::from(format!("{c}:\\")))
            .collect();
    }
    let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
    sticks(&mounts).into_iter().map(|p| p.root).collect()
}

/// Without a desktop that opens new drives by itself, ask for the drive of
/// the RP2040's loader.
pub fn mount_loader() {
    let device = Path::new("/dev/disk/by-label/RPI-RP2");
    if device.exists() {
        let _ = Command::new("udisksctl")
            .args(["mount", "--no-user-interaction", "-b"])
            .arg(device)
            .output();
    }
}

/// Where the desktop puts memory sticks and cards.
fn sticks(mounts: &str) -> Vec<Place> {
    let place = |l: &str| {
        let mut f = l.split(' ');
        let (device, at) = (f.next()?, unescape(f.next()?));
        let options = f.nth(1)?;
        let desktop = at.starts_with("/media/") || at.starts_with("/run/media/");
        if !device.starts_with("/dev/") || !desktop {
            return None;
        }
        let root = PathBuf::from(at);
        Some(Place {
            name: root.file_name()?.to_string_lossy().into_owned(),
            root,
            space: None,
            writable: options.split(',').any(|o| o == "rw"),
        })
    };
    mounts.lines().filter_map(place).collect()
}

/// `/proc/mounts` writes a space as `\040`, and so on.
fn unescape(s: &str) -> String {
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut k = 0;
    while k < b.len() {
        let code = s.get(k + 1..k + 4).filter(|_| b[k] == b'\\');
        match code.and_then(|c| u8::from_str_radix(c, 8).ok()) {
            Some(c) => {
                out.push(c);
                k += 4;
            }
            None => {
                out.push(b[k]);
                k += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Free and total bytes from `df -P -k`.
fn df(text: &str) -> Option<(u64, u64)> {
    let mut f = text.lines().nth(1)?.split_whitespace().rev();
    // From the right, because the first column can contain spaces: the mount
    // point, the percentage, then available, used and total.
    let at = f.find(|w| w.ends_with('%'));
    at?;
    let free: u64 = f.next()?.parse().ok()?;
    let _used = f.next()?;
    let total: u64 = f.next()?.parse().ok()?;
    Some((free * 1024, total * 1024))
}

struct Drive {
    id: String,
    removable: bool,
    space: Option<(u64, u64)>,
}

fn powershell_drives() -> Vec<Drive> {
    let mut c = Command::new("powershell");
    c.args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        "ConvertTo-Json -Compress @(Get-CimInstance Win32_LogicalDisk | Select-Object DeviceID,DriveType,FreeSpace,Size)",
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console flashes up.
        c.creation_flags(0x0800_0000);
    }
    let out = c.output().map(|o| o.stdout).unwrap_or_default();
    drives(&String::from_utf8_lossy(&out))
}

fn drives(json: &str) -> Vec<Drive> {
    let list: Vec<serde_json::Value> = serde_json::from_str(json).unwrap_or_default();
    let drive = |v: &serde_json::Value| {
        let n = |k: &str| v.get(k)?.as_u64();
        Some(Drive {
            id: v.get("DeviceID")?.as_str()?.to_uppercase(),
            // 2 is a removable disk.
            removable: n("DriveType") == Some(2),
            space: n("FreeSpace").zip(n("Size")),
        })
    };
    // A card reader without a card has a letter and no size.
    let usable = |d: &Drive| !d.removable || d.space.is_some();
    list.iter().filter_map(drive).filter(usable).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_sticks_the_desktop_mounted_are_places() {
        let m = "/dev/mmcblk0p2 / ext4 rw,relatime 0 0\n\
                 /dev/sda1 /media/deck/MY\\040STICK vfat rw,nosuid 0 0\n\
                 /dev/sdb1 /run/media/deck/CARD exfat ro,nosuid 0 0\n\
                 /dev/sdc1 /mnt ext4 rw 0 0\n\
                 tmpfs /media/tmp tmpfs rw 0 0\n";
        let s = sticks(m);
        let seen: Vec<_> = s.iter().map(|p| (p.name.as_str(), p.writable)).collect();
        assert_eq!(seen, [("MY STICK", true), ("CARD", false)]);
        assert_eq!(s[0].root, Path::new("/media/deck/MY STICK"));
    }

    #[test]
    fn free_space_is_read_or_not_known() {
        let t = "Filesystem 1024-blocks Used Available Capacity Mounted on\n\
                 my disk 1000 400 600 40% /media/deck/A B\n";
        assert_eq!(df(t), Some((600 * 1024, 1000 * 1024)));
        assert_eq!(df("df: no such file"), None);
        if cfg!(target_os = "linux") {
            let p = probe(&std::env::temp_dir().join("not").join("there"));
            let (free, total) = p[0].space.unwrap();
            assert!(free <= total && total > 0);
        }
        let json = r#"[{"DeviceID":"C:","DriveType":3,"FreeSpace":5,"Size":9},
            {"DeviceID":"E:","DriveType":2,"FreeSpace":1,"Size":2},
            {"DeviceID":"F:","DriveType":2,"FreeSpace":null,"Size":null}]"#;
        let d = drives(json);
        let seen: Vec<_> = d.iter().map(|d| (d.id.as_str(), d.removable)).collect();
        assert_eq!(seen, [("C:", false), ("E:", true)]);
        assert!(drives("").is_empty());
    }
}
