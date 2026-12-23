//! Checks which I²C modules answer, and whether each is the expected chip.
//!
//! Every check only reads. A module without an identity register is reported
//! as answering, never as identified. Identity values are from the
//! manufacturers' data sheets; none has been read from the real parts yet.
use crate::tca9548a::Mux;
use embedded_hal::i2c::{Error, ErrorKind, I2c};
use mv_deck_protocol::module::{pack, status, Module, Place, ALL, MUX};

/// How one part is recognised.
enum Check {
    /// Read one byte without naming a register.
    Read,
    /// Read this register; any value will do.
    Register(u8),
    /// Register, mask and expected value.
    Id8(u8, u8, u8),
    Id16(u8, u16),
    /// Any motion sensor the driver can read.
    Motion,
    /// The TH06's two-byte identity command. The type byte is reported but
    /// not judged, because the module is a reused one.
    Th06,
}

fn check_for(id: u8) -> Check {
    match id {
        // Reading REF, not STATUS: reading STATUS would clear its faults.
        2 => Check::Register(0x00),
        5 | 8 | 9 => Check::Id16(0xFF, 0x2260),
        7 => Check::Th06,
        10 => Check::Register(0x0F),
        11 => Check::Motion,
        6 | 12 => Check::Register(0x01),
        // The measured temperature: the part has no fixed identity.
        17 => Check::Register(0x07),
        18 => Check::Id8(0x48, crate::bq25798::PART_MASK, crate::bq25798::PART),
        // Bits 7 to 5 name the part: 7 is the DRV2605L.
        14 => Check::Id8(0x00, 0xE0, 0xE0),
        16 => Check::Id8(0xC0, 0xFF, 0xEE),
        _ => Check::Read,
    }
}

fn ask<B: I2c>(bus: &mut B, m: &Module) -> Result<i32, B::Error> {
    let mut b = [0u8; 2];
    Ok(match check_for(m.id) {
        Check::Read => {
            bus.read(m.address, &mut b[..1])?;
            pack(status::ANSWERS, None)
        }
        Check::Register(r) => {
            bus.write_read(m.address, &[r], &mut b[..1])?;
            pack(status::ANSWERS, None)
        }
        Check::Id8(r, mask, want) => {
            bus.write_read(m.address, &[r], &mut b[..1])?;
            let ok = b[0] & mask == want;
            pack(
                if ok { status::FOUND } else { status::OTHER },
                Some(u16::from(b[0])),
            )
        }
        Check::Motion => {
            bus.write_read(m.address, &[crate::mpu::WHO_AM_I], &mut b[..1])?;
            let ok = crate::mpu::supported(b[0]);
            pack(
                if ok { status::FOUND } else { status::OTHER },
                Some(u16::from(b[0])),
            )
        }
        Check::Id16(r, want) => {
            bus.write_read(m.address, &[r], &mut b)?;
            let v = u16::from_be_bytes(b);
            pack(
                if v == want {
                    status::FOUND
                } else {
                    status::OTHER
                },
                Some(v),
            )
        }
        Check::Th06 => {
            bus.write_read(m.address, &[0xFC, 0xC9], &mut b[..1])?;
            pack(status::ANSWERS, Some(u16::from(b[0])))
        }
    })
}

fn failed<E: Error>(e: &E) -> i32 {
    pack(
        match e.kind() {
            ErrorKind::NoAcknowledge(_) => status::MISSING,
            _ => status::BUS_ERROR,
        },
        None,
    )
}

/// The latest result of every module. One module is checked per
/// [`step`](Self::step), so the loop is never held for the whole list.
pub struct Survey {
    values: [i32; ALL.len()],
    next: Option<usize>,
}

impl Default for Survey {
    /// Starts with a check, as after boot.
    fn default() -> Self {
        Self {
            values: [0; ALL.len()],
            next: Some(0),
        }
    }
}

impl Survey {
    pub fn restart(&mut self) {
        self.next = Some(0);
    }

    pub fn running(&self) -> bool {
        self.next.is_some()
    }

    /// Check the next module. Returns its id and packed result.
    pub fn step<B: I2c>(&mut self, bus: &mut B, mux: &Mux) -> Option<(u8, i32)> {
        let k = self.next?;
        self.next = (k + 1 < ALL.len()).then_some(k + 1);
        let m = &ALL[k];
        let value = match m.place {
            Place::Main | Place::Isolated => ask(bus, m).unwrap_or_else(|e| failed(&e)),
            // Without the multiplexer nothing can be said about what is
            // behind it.
            Place::Channel(_) if !self.mux_answers() => pack(status::NOT_CHECKED, None),
            Place::Channel(c) => match mux.with(bus, c, |b| ask(b, m)) {
                Ok(v) => v,
                Err(crate::tca9548a::MuxError::Device(e)) => failed(&e),
                Err(_) => pack(status::NOT_CHECKED, None),
            },
        };
        self.values[k] = value;
        Some((m.id, value))
    }

    fn mux_answers(&self) -> bool {
        self.values[usize::from(MUX) - 1] == pack(status::ANSWERS, None)
    }

    /// Every module as (id, packed result).
    pub fn fields(&self) -> impl Iterator<Item = (u8, i32)> + '_ {
        ALL.iter().map(|m| m.id).zip(self.values.iter().copied())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tca9548a::fake::Bus;
    use mv_deck_protocol::module::unpack;
    use std::vec;
    use std::vec::Vec;

    fn run(bus: &mut Bus) -> Vec<(u8, Option<u16>)> {
        let mut s = Survey::default();
        let mux = Mux::default();
        while s.step(bus, &mux).is_some() {}
        assert!(!s.running());
        s.fields().map(|f| unpack(f.1)).collect()
    }

    #[test]
    fn each_module_is_judged_by_what_it_answers() {
        let mut bus = Bus::default();
        // The whole second half of the main bus is not fitted.
        bus.absent.extend([0x75, 0x21, 0x22, 0x44, 0x49, 0x41]);
        bus.reads.extend([
            vec![0x00],       // mux
            vec![0x06],       // TH06 type
            vec![0x22, 0x60], // INA226
            vec![0x00],       // DS3231
            vec![0x47],       // some other motion sensor
            vec![0x85],       // ADS1115
            vec![0xC0],       // MCP4725
            vec![0xE0],       // DRV2605L
            vec![0x00],       // PN532
            vec![0xEE],       // VL53L0X
            vec![0x00],       // MLX90614
        ]);
        let r = run(&mut bus);
        assert_eq!(r[0], (status::ANSWERS, None));
        assert!(r[1..6].iter().all(|x| *x == (status::MISSING, None)));
        assert_eq!(r[6], (status::ANSWERS, Some(0x06)));
        assert_eq!(r[7], (status::FOUND, Some(0x2260)));
        assert_eq!(r[8], (status::MISSING, None));
        assert_eq!(r[10], (status::OTHER, Some(0x47)));
        assert_eq!(r[13], (status::FOUND, Some(0xE0)));
        assert_eq!(r[15], (status::FOUND, Some(0xEE)));
        assert_eq!(r[16], (status::ANSWERS, None));
        // Each channel is released again, and no register is written.
        assert_eq!(bus.writes.last(), Some(&(0x70, vec![0])));
        assert!(bus
            .writes
            .iter()
            .all(|w| w.1.len() == 1 || w.1 == [0xFC, 0xC9]));
    }

    #[test]
    fn a_missing_multiplexer_leaves_its_channels_unknown() {
        let mut bus = Bus::default();
        bus.absent.extend([0x70, 0x75, 0x21, 0x22, 0x44, 0x49]);
        let r = run(&mut bus);
        assert!(r[..6].iter().all(|x| x.0 == status::MISSING));
        assert!(r[6..].iter().all(|x| x.0 == status::NOT_CHECKED));
    }
}
