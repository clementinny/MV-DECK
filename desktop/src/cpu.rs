//! The top speed of the deck's processor. It is lowered while the battery is
//! low, because full speed could then overload the deck's main switch, see
//! docs/hardware/power.md. How much power a speed takes has not been
//! measured on the deck (bench check B32).
use std::path::Path;

pub const DIR: &str = "/sys/devices/system/cpu/cpufreq";
/// Part of the full speed that is left, %.
const PART: u64 = 60;

fn number(path: &Path) -> Option<u64> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

/// The highest offered speed within [`PART`] of the full one, kHz.
fn slower(policy: &Path, full: u64) -> u64 {
    let most = full * PART / 100;
    let offered = std::fs::read_to_string(policy.join("scaling_available_frequencies"));
    let offered = offered.unwrap_or_default();
    let speeds = offered.split_whitespace().filter_map(|v| v.parse().ok());
    let within = speeds.clone().filter(|v| *v <= most).max();
    within.or_else(|| speeds.min()).unwrap_or(most)
}

/// Set the top speed of every group of cores. Returns why it could not.
pub fn pace(dir: &Path, slow: bool) -> Result<(), String> {
    let mut any = false;
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for policy in entries.flatten().map(|e| e.path()) {
        let name = policy.file_name().unwrap_or_default().to_string_lossy();
        if !name.starts_with("policy") {
            continue;
        }
        let Some(full) = number(&policy.join("cpuinfo_max_freq")) else {
            continue;
        };
        any = true;
        let want = if slow { slower(&policy, full) } else { full };
        let file = policy.join("scaling_max_freq");
        if number(&file) != Some(want) {
            std::fs::write(&file, want.to_string())
                .map_err(|e| format!("{}: {e}", file.display()))?;
        }
    }
    if any {
        Ok(())
    } else {
        Err(format!("{}: no processor speeds", dir.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speeds_are_lowered_to_an_offered_step_and_restored() {
        let dir = std::env::temp_dir().join(format!("mv-deck-cpu-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (name, full, offered) in [
            (
                "policy0",
                "2016000",
                "408000 816000 1200000 1416000 2016000",
            ),
            ("policy4", "2208000", ""),
        ] {
            let p = dir.join(name);
            std::fs::create_dir_all(&p).unwrap();
            for (file, text) in [
                ("cpuinfo_max_freq", full),
                ("scaling_max_freq", full),
                ("scaling_available_frequencies", offered),
            ] {
                std::fs::write(p.join(file), format!("{text}\n")).unwrap();
            }
        }
        std::fs::create_dir_all(dir.join("boost")).unwrap();
        let now = |p: &str| number(&dir.join(p).join("scaling_max_freq")).unwrap();
        pace(&dir, true).unwrap();
        assert_eq!((now("policy0"), now("policy4")), (1_200_000, 1_324_800));
        pace(&dir, false).unwrap();
        assert_eq!((now("policy0"), now("policy4")), (2_016_000, 2_208_000));
        assert!(pace(&dir.join("boost"), true).is_err());
        assert!(pace(&dir.join("missing"), true).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn the_start_script_opens_one_file_and_only_on_the_deck() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let dir = std::env::temp_dir().join(format!("mv-deck-cpufreq-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let policy = dir.join("policy0");
        std::fs::create_dir_all(&policy).unwrap();
        let mode = |f: &str| {
            let m = std::fs::metadata(policy.join(f)).unwrap();
            m.permissions().mode() & 0o777
        };
        for f in ["scaling_max_freq", "scaling_min_freq"] {
            std::fs::write(policy.join(f), "1").unwrap();
            let closed = PermissionsExt::from_mode(0o644);
            std::fs::set_permissions(policy.join(f), closed).unwrap();
        }
        let group = std::fs::metadata(&policy).unwrap().gid().to_string();
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/packaging/mv-deck-cpufreq");
        let run = |model: &str| {
            std::fs::write(dir.join("model"), model).unwrap();
            let done = std::process::Command::new("sh")
                .arg(script)
                .env("MV_DECK_MODEL", dir.join("model"))
                .env("MV_DECK_CPUFREQ", &dir)
                .env("MV_DECK_GROUP", &group)
                .status();
            assert!(done.unwrap().success());
        };
        run("Some other board\0");
        assert_eq!(mode("scaling_max_freq"), 0o644);
        run("FriendlyElec NanoPi R76S\0");
        assert_eq!(mode("scaling_max_freq"), 0o664);
        assert_eq!(mode("scaling_min_freq"), 0o644);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
