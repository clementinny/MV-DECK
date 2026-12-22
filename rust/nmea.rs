//! NMEA 0183 sentences, as sent by GPS receivers. A sentence counts only
//! when its checksum is present and correct.

/// What the sentences so far say. A field a sentence leaves empty becomes
/// `None`: an old position never stands in for a missing one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fix {
    /// The receiver itself says that the position is valid.
    pub valid: bool,
    /// UTC as `hh:mm:ss`.
    pub time: Option<String>,
    /// `yyyy-mm-dd`.
    pub date: Option<String>,
    /// Degrees, north and east positive.
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub altitude_m: Option<f64>,
    pub speed_kmh: Option<f64>,
    pub satellites: Option<u32>,
    pub hdop: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SentenceError {
    /// No `$` or `!` at the start, or no `*hh` at the end.
    Form,
    Checksum,
}

/// The fields of one line without its line ending: the first is the address,
/// such as `GPGGA`.
pub fn sentence(line: &[u8]) -> Result<Vec<&str>, SentenceError> {
    let text = std::str::from_utf8(line).map_err(|_| SentenceError::Form)?;
    let body = text
        .strip_prefix('$')
        .or_else(|| text.strip_prefix('!'))
        .ok_or(SentenceError::Form)?;
    let (body, sum) = body.rsplit_once('*').ok_or(SentenceError::Form)?;
    if sum.len() != 2 {
        return Err(SentenceError::Form);
    }
    let want = u8::from_str_radix(sum, 16).map_err(|_| SentenceError::Form)?;
    if body.bytes().fold(0, |a, b| a ^ b) != want {
        return Err(SentenceError::Checksum);
    }
    Ok(body.split(',').collect())
}

/// `ddmm.mmmm` or `dddmm.mmmm` with its hemisphere, in degrees.
fn degrees(value: &str, side: &str) -> Option<f64> {
    let dot = value.find('.').unwrap_or(value.len());
    let split = dot.checked_sub(2)?;
    let whole: f64 = value.get(..split)?.parse().ok()?;
    let minutes: f64 = value.get(split..)?.parse().ok()?;
    if !(0.0..60.0).contains(&minutes) {
        return None;
    }
    let v = whole + minutes / 60.0;
    match side {
        "N" if v <= 90.0 => Some(v),
        "S" if v <= 90.0 => Some(-v),
        "E" if v <= 180.0 => Some(v),
        "W" if v <= 180.0 => Some(-v),
        _ => None,
    }
}

fn pairs(value: &str) -> Option<(&str, &str, &str)> {
    let ok = value.len() >= 6 && value.as_bytes()[..6].iter().all(u8::is_ascii_digit);
    ok.then(|| (&value[..2], &value[2..4], &value[4..6]))
}

fn time(value: &str) -> Option<String> {
    pairs(value).map(|(h, m, s)| format!("{h}:{m}:{s}"))
}

impl Fix {
    /// Take in the fields of a valid sentence. True when it was one of the
    /// kinds used here: GGA or RMC from any satellite system.
    pub fn update(&mut self, f: &[&str]) -> bool {
        let get = |i: usize| f.get(i).copied().unwrap_or("");
        match f.first().and_then(|a| a.get(a.len().saturating_sub(3)..)) {
            Some("GGA") => {
                self.time = time(get(1));
                self.latitude = degrees(get(2), get(3));
                self.longitude = degrees(get(4), get(5));
                self.valid = !matches!(get(6), "" | "0");
                self.satellites = get(7).parse().ok();
                self.hdop = get(8).parse().ok();
                self.altitude_m = get(9).parse().ok();
            }
            Some("RMC") => {
                self.time = time(get(1));
                self.valid = get(2) == "A";
                self.latitude = degrees(get(3), get(4));
                self.longitude = degrees(get(5), get(6));
                self.speed_kmh = get(7).parse::<f64>().ok().map(|k| k * 1.852);
                self.date = pairs(get(9)).map(|(d, m, y)| format!("20{y}-{m}-{d}"));
            }
            _ => return false,
        }
        true
    }
}

/// `body` as a complete sentence with its checksum and line ending.
pub fn encode(body: &str) -> String {
    let sum = body.bytes().fold(0, |a, b| a ^ b);
    format!("${body}*{sum:02X}\r\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    // The example sentences found in most NMEA descriptions.
    const GGA: &[u8] = b"$GPGGA,123519,4807.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,*47";
    const RMC: &[u8] = b"$GPRMC,123519,A,4807.038,N,01131.000,E,022.4,084.4,230394,003.1,W*6A";

    #[test]
    fn reference_sentences_decode() {
        let mut fix = Fix::default();
        assert!(fix.update(&sentence(GGA).unwrap()));
        assert!(fix.valid);
        assert!((fix.latitude.unwrap() - 48.1173).abs() < 1e-4);
        assert!((fix.longitude.unwrap() - 11.516_667).abs() < 1e-5);
        assert_eq!((fix.satellites, fix.hdop), (Some(8), Some(0.9)));
        assert_eq!(fix.altitude_m, Some(545.4));
        assert!(fix.update(&sentence(RMC).unwrap()));
        assert_eq!(fix.time.as_deref(), Some("12:35:19"));
        assert_eq!(fix.date.as_deref(), Some("2094-03-23"));
        assert!((fix.speed_kmh.unwrap() - 41.4848).abs() < 1e-3);
    }

    #[test]
    fn damaged_or_unsummed_lines_are_refused() {
        let mut bad = GGA.to_vec();
        bad[10] ^= 1;
        assert_eq!(sentence(&bad), Err(SentenceError::Checksum));
        assert_eq!(sentence(b"$GPGGA,1,2"), Err(SentenceError::Form));
        assert_eq!(sentence(b"hello*00"), Err(SentenceError::Form));
        assert_eq!(sentence(b"$\xFF*00"), Err(SentenceError::Form));
        assert_eq!(sentence(b""), Err(SentenceError::Form));
    }

    #[test]
    fn a_lost_position_does_not_keep_the_old_one() {
        let mut fix = Fix::default();
        fix.update(&sentence(GGA).unwrap());
        let empty = encode("GNGGA,123520,,,,,0,00,99.99,,,,,,");
        assert!(fix.update(&sentence(empty.trim_end().as_bytes()).unwrap()));
        assert!(!fix.valid);
        assert_eq!((fix.latitude, fix.longitude), (None, None));
        assert_eq!(fix.altitude_m, None);
        assert!(!fix.update(&["GPGSV", "1"]), "other kinds change nothing");
        // Impossible values are not positions.
        assert_eq!(degrees("4867.0", "N"), None);
        assert_eq!(degrees("9130.0", "N"), None);
        assert_eq!(degrees("1", "N"), None);
        assert_eq!(degrees("é.0", "N"), None);
    }
}
