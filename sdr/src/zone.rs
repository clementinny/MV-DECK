//! How far this computer's local time is from UTC, summer time included.
use std::ffi::c_int;

/// `struct tm`: nine integers everywhere, then fields that differ, for which
/// there is more room here than any system needs.
#[repr(C, align(16))]
struct Tm {
    second: c_int,
    minute: c_int,
    hour: c_int,
    day: c_int,
    month: c_int,
    /// Since 1900.
    year: c_int,
    weekday: c_int,
    /// Days since 1 January.
    yearday: c_int,
    summer: c_int,
    rest: [c_int; 23],
}

#[cfg(all(unix, target_pointer_width = "64"))]
fn local(unix_s: i64, tm: &mut Tm) -> bool {
    extern "C" {
        fn localtime_r(time: *const i64, tm: *mut Tm) -> *mut Tm;
    }
    // SAFETY: both pointers are valid for the call, time_t has 64 bits on
    // these systems, and `Tm` is at least as large as theirs.
    !unsafe { localtime_r(&unix_s, tm) }.is_null()
}

#[cfg(windows)]
fn local(unix_s: i64, tm: &mut Tm) -> bool {
    extern "C" {
        fn _localtime64_s(tm: *mut Tm, time: *const i64) -> c_int;
    }
    // SAFETY: as above; this function always takes a time of 64 bits.
    unsafe { _localtime64_s(tm, &unix_s) == 0 }
}

#[cfg(not(any(windows, all(unix, target_pointer_width = "64"))))]
fn local(_: i64, _: &mut Tm) -> bool {
    false
}

/// Seconds to add to UTC for local time at that moment, or `None` when the
/// system does not say. A computer without a time zone answers 0.
pub fn utc_offset_s(unix_s: i64) -> Option<i64> {
    let mut tm = Tm {
        second: 0,
        minute: 0,
        hour: 0,
        day: 0,
        month: 0,
        year: 0,
        weekday: 0,
        yearday: 0,
        summer: 0,
        rest: [0; 23],
    };
    if !local(unix_s, &mut tm) {
        return None;
    }
    // Days since 1970 from the year and the day in it.
    let y = i64::from(tm.year) + 1899;
    let days = y * 365 + y / 4 - y / 100 + y / 400 - 719_162 + i64::from(tm.yearday);
    let clock = i64::from(tm.hour) * 3_600 + i64::from(tm.minute) * 60 + i64::from(tm.second);
    let offset = days * 86_400 + clock - unix_s;
    // No place is further away than this.
    (offset.abs() <= 15 * 3_600).then_some(offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each zone needs a process of its own, because the system reads it once.
    #[test]
    fn the_zone_and_summer_time_are_followed() {
        const ASK: &str = "MV_DECK_ZONE_TEST";
        // 2026-12-23, 2026-07-01, and 2028-02-29.
        let times = [1_798_027_200, 1_782_864_000, 1_835_395_200];
        if std::env::var_os(ASK).is_some() {
            println!("offsets {:?}", times.map(|t| utc_offset_s(t).unwrap()));
            return;
        }
        // Written out in full, so no list of zones has to be installed.
        #[cfg(unix)]
        for (zone, want) in [
            ("UTC0", "[0, 0, 0]"),
            ("EET-2EEST,M3.5.0/3,M10.5.0/4", "[7200, 10800, 7200]"),
            ("NST3:30", "[-12600, -12600, -12600]"),
        ] {
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--nocapture", "the_zone_and_summer_time_are_followed"])
                .env(ASK, "1")
                .env("TZ", zone)
                .output()
                .unwrap();
            let text = String::from_utf8_lossy(&out.stdout).into_owned();
            assert!(text.contains(&format!("offsets {want}")), "{zone}: {text}");
        }
        assert!(times.iter().all(|t| utc_offset_s(*t).is_some()));
    }
}
