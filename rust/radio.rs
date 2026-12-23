//! What the controller's radios heard: packets, the level at the frequency
//! in use, and the latest scan of the band.
use crate::protocol::radio::{Levels, Measure, Packet, Radio, DAMAGED, NO_RSSI, NO_SNR, SENT};
use std::collections::VecDeque;

/// Latest packets kept, for the list and for export.
pub const PACKETS: usize = 2_000;
/// Levels kept: one minute at five a second.
pub const LEVELS: usize = 300;

/// One packet as received, or as sent by the deck.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    pub t_us: u64,
    pub khz: u32,
    /// The name of the modulation that was set, if known.
    pub preset: Option<&'static str>,
    pub damaged: bool,
    /// The deck sent it.
    pub sent: bool,
    /// Half dBm; `None` when the radio does not measure it.
    rssi: Option<i16>,
    /// Quarter dB.
    snr: Option<i8>,
    /// Length on the air; `data` may be shorter.
    pub length: u8,
    pub data: Vec<u8>,
}

impl Heard {
    pub fn dbm(&self) -> Option<f64> {
        self.rssi.map(|v| f64::from(v) / 2.0)
    }

    pub fn snr_db(&self) -> Option<f64> {
        self.snr.map(|v| f64::from(v) / 4.0)
    }

    pub fn hex(&self) -> String {
        let bytes: Vec<String> = self.data.iter().map(|b| format!("{b:02X}")).collect();
        bytes.join(" ")
    }

    /// The bytes as text when nearly all of them are: a node may end its
    /// text with zeros to fill a fixed length.
    pub fn text(&self) -> Option<String> {
        let end = self.data.iter().rposition(|b| *b != 0)? + 1;
        let s = std::str::from_utf8(&self.data[..end]).ok()?;
        s.chars()
            .all(|c| !c.is_control() || matches!(c, '\r' | '\n' | '\t'))
            .then(|| s.trim_end().replace(['\r', '\n', '\t'], " "))
    }
}

/// The latest scan, with the strongest value seen at each point.
#[derive(Clone, Debug, PartialEq)]
pub struct Scan {
    pub measure: Measure,
    pub first_khz: i32,
    pub step_khz: i32,
    /// `None` where nothing has arrived yet.
    pub values: Vec<Option<i8>>,
    pub peaks: Vec<Option<i8>>,
    pub at_us: u64,
}

impl Scan {
    pub fn khz(&self, i: usize) -> i32 {
        self.first_khz + i as i32 * self.step_khz
    }

    /// The point where the strongest signal was seen.
    pub fn strongest(&self) -> Option<(usize, i8)> {
        let seen = self.peaks.iter().enumerate();
        seen.filter_map(|(i, v)| Some((i, (*v)?)))
            // The first of equals, not the last.
            .rev()
            .max_by_key(|x| x.1)
    }
}

/// Everything one radio reported.
#[derive(Clone, Debug, Default)]
pub struct Log {
    pub packets: VecDeque<Heard>,
    /// Packets received, and those the deck sent itself.
    pub total: u64,
    pub sent: u64,
    pub damaged: u64,
    /// Packets no longer in the list.
    pub dropped: u64,
    /// Level in dBm at the listening frequency.
    pub levels: VecDeque<(u64, i8)>,
    pub scan: Option<Scan>,
}

impl Log {
    pub fn packet(&mut self, t_us: u64, p: &Packet<'_>, preset: Option<i32>) {
        let sent = p.flags & SENT != 0;
        *if sent {
            &mut self.sent
        } else {
            &mut self.total
        } += 1;
        let damaged = p.flags & DAMAGED != 0;
        self.damaged += u64::from(damaged);
        if self.packets.len() == PACKETS {
            self.packets.pop_front();
            self.dropped += 1;
        }
        self.packets.push_back(Heard {
            t_us,
            khz: p.khz,
            preset: preset.and_then(|c| preset_name(p.radio, c)),
            damaged,
            sent,
            rssi: (p.rssi != NO_RSSI).then_some(p.rssi),
            snr: (p.snr != NO_SNR).then_some(p.snr),
            length: p.length,
            data: p.data.to_vec(),
        });
    }

    pub fn levels(&mut self, t_us: u64, l: &Levels<'_>) {
        if l.step_khz == 0 {
            if self.levels.len() == LEVELS {
                self.levels.pop_front();
            }
            self.levels.push_back((t_us, l.values[0] as i8));
            return;
        }
        // A scan may take several messages; its place says where each goes.
        let (first, step, n) = l.radio.scan(l.first_khz as i32);
        let offset = l.first_khz as i32 - first;
        if i32::from(l.step_khz) != step || offset < 0 || offset % step != 0 {
            return;
        }
        let at = (offset / step) as usize;
        if at + l.values.len() > n {
            return;
        }
        let fresh = |s: &Scan| s.first_khz == first && s.measure == l.measure;
        if !self.scan.as_ref().is_some_and(fresh) {
            self.scan = Some(Scan {
                measure: l.measure,
                first_khz: first,
                step_khz: step,
                values: vec![None; n],
                peaks: vec![None; n],
                at_us: t_us,
            });
        }
        let Some(s) = &mut self.scan else { return };
        s.at_us = t_us;
        for (i, v) in l.values.iter().enumerate() {
            let v = Some(*v as i8);
            s.values[at + i] = v;
            s.peaks[at + i] = s.peaks[at + i].max(v);
        }
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The packets kept, oldest first.
    pub fn csv(&self) -> String {
        use std::fmt::Write;
        let mut s =
            String::from("time_us,frequency_khz,setting,rssi_dbm,snr_db,check,length,data\n");
        let number = |v: Option<f64>| v.map_or_else(String::new, |v| v.to_string());
        for p in &self.packets {
            let _ = writeln!(
                s,
                "{},{},{},{},{},{},{},{}",
                p.t_us,
                p.khz,
                p.preset.unwrap_or(""),
                number(p.dbm()),
                number(p.snr_db()),
                match (p.sent, p.damaged) {
                    (true, _) => "sent",
                    (_, true) => "damaged",
                    _ => "ok",
                },
                p.length,
                p.hex().replace(' ', ""),
            );
        }
        s
    }
}

pub fn name(r: Radio) -> &'static str {
    match r {
        Radio::Lora => "LoRa",
        Radio::Cc1101 => "CC1101",
        Radio::Nrf24 => "nRF24",
    }
}

pub fn preset_name(r: Radio, code: i32) -> Option<&'static str> {
    r.presets().get(usize::try_from(code).ok()?).copied()
}

/// "868.1 MHz", with as many decimals as the value needs.
pub fn mhz_text(khz: i32) -> String {
    let s = format!("{:.3}", f64::from(khz) / 1e3);
    let s = s.trim_end_matches('0');
    if s.ends_with('.') {
        format!("{s}0 MHz")
    } else {
        format!("{s} MHz")
    }
}

/// "−6 dBm · 0.25 mW" from 0.01 dBm.
pub fn power_text(cdbm: i32) -> String {
    let mw = 10f64.powf(f64::from(cdbm) / 1_000.0);
    // Two significant digits, which is all a nominal value is worth.
    let mw = match mw {
        v if v >= 10.0 => format!("{v:.0} mW"),
        v if v >= 1.0 => format!("{v:.1} mW"),
        v if v >= 0.1 => format!("{v:.2} mW"),
        v => format!("{:.0} µW", v * 1e3),
    };
    format!("{} dBm · {mw}", (cdbm / 100).to_string().replace('-', "−"))
}

/// Frequencies in common use in Europe, in kHz.
pub fn usual(r: Radio) -> &'static [i32] {
    match r {
        // The three LoRaWAN join channels, then Meshtastic.
        Radio::Lora => &[868_100, 868_300, 868_500, 869_525],
        Radio::Cc1101 => &[433_920, 434_420, 868_300, 868_950],
        Radio::Nrf24 => &[2_402_000, 2_440_000, 2_476_000, 2_500_000],
    }
}

/// Step of the frequency buttons, kHz.
pub fn tuning_step(r: Radio) -> i32 {
    match r {
        Radio::Nrf24 => 1_000,
        _ => 50,
    }
}

/// The next frequency `n` steps away that the radio can be set to.
pub fn tuned(r: Radio, khz: i32, n: i32) -> Option<i32> {
    let step = tuning_step(r);
    let grid = khz.div_euclid(step) * step;
    let first = if n > 0 || grid == khz {
        grid + n * step
    } else {
        grid
    };
    r.tunes(first).then_some(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(data: &[u8]) -> Packet<'_> {
        Packet {
            radio: Radio::Lora,
            flags: 0,
            khz: 868_100,
            rssi: -183,
            snr: -30,
            length: data.len() as u8,
            data,
        }
    }

    #[test]
    fn packets_are_kept_in_order_and_exported() {
        let mut l = Log::default();
        l.packet(1_000, &packet(b"hi\0\0"), Some(6));
        let mut bad = packet(&[0xFF, 1]);
        bad.flags = DAMAGED;
        (bad.rssi, bad.snr, bad.length) = (NO_RSSI, NO_SNR, 200);
        l.packet(2_000, &bad, None);
        assert_eq!((l.total, l.damaged), (2, 1));
        assert_eq!(l.packets[0].text().as_deref(), Some("hi"));
        assert_eq!(l.packets[1].text(), None);
        assert_eq!(l.packets[0].dbm(), Some(-91.5));
        assert_eq!(
            l.csv(),
            "time_us,frequency_khz,setting,rssi_dbm,snr_db,check,length,data\n\
             1000,868100,LoRaWAN SF7,-91.5,-7.5,ok,4,68690000\n\
             2000,868100,,,,damaged,200,FF01\n"
        );
        let mut own = packet(b"MV-DECK 1");
        own.flags = SENT;
        l.packet(3_000, &own, Some(0));
        assert_eq!((l.total, l.sent, l.dropped), (2, 1, 0));
        assert!(l.csv().ends_with(",sent,9,4D562D4445434B2031\n"));
        for k in 0..PACKETS as u64 {
            l.packet(k, &packet(b"x"), None);
        }
        assert_eq!((l.packets.len(), l.total), (PACKETS, PACKETS as u64 + 2));
        assert_eq!(l.dropped, 3);
    }

    #[test]
    fn a_scan_is_joined_from_its_parts_and_keeps_its_peaks() {
        let mut l = Log::default();
        let part = |first_khz, values| Levels {
            radio: Radio::Nrf24,
            measure: Measure::Busy,
            first_khz,
            step_khz: 1_000,
            values,
        };
        l.levels(1, &part(2_463_000, &[0; 63]));
        assert_eq!(l.scan.as_ref().unwrap().values[62], None);
        let mut low = [0; 63];
        low[20] = 90;
        l.levels(2, &part(2_400_000, &low));
        l.levels(3, &part(2_400_000, &[5; 63]));
        let s = l.scan.as_ref().unwrap();
        assert_eq!((s.values[20], s.peaks[20]), (Some(5), Some(90)));
        assert_eq!(s.strongest(), Some((20, 90)));
        assert_eq!(s.khz(20), 2_420_000);
        // Parts that do not fit the band are dropped.
        l.levels(4, &part(2_500_000, &[1; 63]));
        assert_eq!(l.scan.as_ref().unwrap().at_us, 3);
        // Another band starts a new scan.
        let other = Levels {
            radio: Radio::Cc1101,
            measure: Measure::Dbm,
            first_khz: 433_000,
            step_khz: 50,
            values: &[0x90; 37],
        };
        l.levels(5, &other);
        assert_eq!(l.scan.as_ref().unwrap().values.len(), 37);
    }

    #[test]
    fn power_reads_in_both_units() {
        for (cdbm, text) in [
            (-600, "−6 dBm · 0.25 mW"),
            (-1_000, "−10 dBm · 0.10 mW"),
            (-2_000, "−20 dBm · 10 µW"),
            (200, "2 dBm · 1.6 mW"),
            (1_400, "14 dBm · 25 mW"),
        ] {
            assert_eq!(power_text(cdbm), text);
        }
    }

    #[test]
    fn frequencies_read_and_step_naturally() {
        assert_eq!(mhz_text(868_100), "868.1 MHz");
        assert_eq!(mhz_text(869_525), "869.525 MHz");
        assert_eq!(mhz_text(2_476_000), "2476.0 MHz");
        assert_eq!(tuned(Radio::Lora, 869_525, 1), Some(869_550));
        assert_eq!(tuned(Radio::Lora, 869_525, -1), Some(869_500));
        assert_eq!(tuned(Radio::Lora, 868_100, -1), Some(868_050));
        assert_eq!(tuned(Radio::Cc1101, 464_000, 1), None, "a gap");
        assert_eq!(tuned(Radio::Nrf24, 2_525_000, 1), None);
        for r in Radio::ALL {
            assert!(usual(r).iter().all(|k| r.tunes(*k)), "{r:?}");
        }
    }
}
