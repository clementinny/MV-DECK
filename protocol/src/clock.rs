//! Calendar for the deck's clock: seconds since the start of 2000, UTC.

/// Unix time of the start of 2000.
pub const EPOCH: i64 = 946_684_800;
/// Anything earlier is a clock that was never set: the start of 2025.
pub const PLAUSIBLE: i32 = 789_004_800;

/// A date and time of day, 2000 to 2099.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Date {
    /// Since 2000.
    pub year: u8,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

/// Every fourth year from 2000 to 2099 is a leap year.
fn length(year: u8, month: u8) -> u8 {
    match month {
        2 if year.is_multiple_of(4) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

impl Date {
    /// `None` for negative seconds. An i32 ends in 2068.
    pub fn from_seconds(s: i32) -> Option<Self> {
        let s = u32::try_from(s).ok()?;
        let (mut days, rest) = (s / 86_400, s % 86_400);
        let mut year = 0u8;
        loop {
            let n = if year.is_multiple_of(4) { 366 } else { 365 };
            if days < n {
                break;
            }
            days -= n;
            year += 1;
        }
        let mut month = 1;
        while days >= u32::from(length(year, month)) {
            days -= u32::from(length(year, month));
            month += 1;
        }
        Some(Self {
            year,
            month,
            day: days as u8 + 1,
            hour: (rest / 3_600) as u8,
            minute: (rest / 60 % 60) as u8,
            second: (rest % 60) as u8,
        })
    }

    /// `None` for a date that does not exist or lies after 2067.
    pub fn seconds(&self) -> Option<i32> {
        let d = *self;
        let real = d.year <= 67
            && (1..=12).contains(&d.month)
            && (1..=length(d.year, d.month)).contains(&d.day)
            && d.hour < 24
            && d.minute < 60
            && d.second < 60;
        if !real {
            return None;
        }
        let years = u32::from(d.year);
        let before: u32 = (1..d.month).map(|m| u32::from(length(d.year, m))).sum();
        let days = years * 365 + years.div_ceil(4) + before + u32::from(d.day) - 1;
        let s = u32::from(d.hour) * 3_600 + u32::from(d.minute) * 60 + u32::from(d.second);
        i32::try_from(days * 86_400 + s).ok()
    }

    /// 1 for Monday to 7 for Sunday.
    pub fn weekday(&self) -> Option<u8> {
        // 1 January 2000 was a Saturday.
        Some(((self.seconds()? / 86_400 + 5) % 7 + 1) as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_dates_and_back() {
        for (s, d, weekday) in [
            (0, (0, 1, 1, 0, 0, 0), 6),
            (5_097_600, (0, 2, 29, 0, 0, 0), 2),
            (PLAUSIBLE, (25, 1, 1, 0, 0, 0), 3),
            (851_385_599, (26, 12, 23, 23, 59, 59), 3),
            (888_710_400, (28, 2, 29, 0, 0, 0), 2),
        ] {
            let (year, month, day, hour, minute, second) = d;
            let d = Date {
                year,
                month,
                day,
                hour,
                minute,
                second,
            };
            assert_eq!(Date::from_seconds(s), Some(d));
            assert_eq!(d.seconds(), Some(s));
            assert_eq!(d.weekday(), Some(weekday), "{d:?}");
        }
        // Every day until the number ends.
        for day in (0..24_800).step_by(1) {
            let s = day * 86_400 + 3_661;
            assert_eq!(Date::from_seconds(s).unwrap().seconds(), Some(s));
        }
        assert_eq!(Date::from_seconds(-1), None);
    }

    #[test]
    fn dates_that_do_not_exist() {
        let d = |month, day, hour| Date {
            year: 26,
            month,
            day,
            hour,
            minute: 0,
            second: 0,
        };
        for bad in [
            d(0, 1, 0),
            d(13, 1, 0),
            d(2, 29, 0),
            d(4, 31, 0),
            d(1, 1, 24),
        ] {
            assert_eq!(bad.seconds(), None);
        }
    }
}
