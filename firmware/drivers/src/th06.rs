//! TH06 humidity and temperature sensor (Si7006-compatible command set) at
//! 0x40, behind TCA9548A channel 0 because the INA226 also answers at 0x40.
//!
//! A measurement is started with "measure RH, no hold master" and read
//! back later, so the controller loop never waits on the conversion. The
//! temperature measured during the RH conversion is then read without a
//! second conversion.
use embedded_hal::i2c::I2c;

pub const ADDRESS: u8 = 0x40;
const MEASURE_RH_NO_HOLD: u8 = 0xF5;
const TEMP_FROM_PREVIOUS_RH: u8 = 0xE0;
const READ_ID_2: [u8; 2] = [0xFC, 0xC9];
/// Wait at least this long between start and read (12-bit RH plus 14-bit
/// temperature, with margin).
pub const CONVERSION_US: u64 = 30_000;

/// CRC-8, polynomial x^8 + x^5 + x^4 + 1 (0x31), initial value 0.
pub fn crc8(data: &[u8]) -> u8 {
    let mut crc = 0u8;
    for &b in data {
        crc ^= b;
        for _ in 0..8 {
            crc = if crc & 0x80 != 0 {
                (crc << 1) ^ 0x31
            } else {
                crc << 1
            };
        }
    }
    crc
}

/// Relative humidity in milli-%RH, clamped to 0..=100 %.
pub fn humidity_mpct(code: u16) -> i32 {
    let v = ((125_000i64 * i64::from(code)) >> 16) as i32 - 6_000;
    v.clamp(0, 100_000)
}

/// Temperature in m°C.
pub fn temperature_mc(code: u16) -> i32 {
    ((175_720i64 * i64::from(code)) >> 16) as i32 - 46_850
}

#[derive(Debug, PartialEq, Eq)]
pub enum Th06Error<E> {
    Bus(E),
    Checksum,
}

impl<E> From<E> for Th06Error<E> {
    fn from(e: E) -> Self {
        Self::Bus(e)
    }
}

/// Read the device-type byte (SNB_3): 0x06 on an Si7006. The TH06's value
/// is to be recorded at bring-up, so the firmware logs it and does not
/// reject other values.
pub fn device_type<B: I2c>(bus: &mut B) -> Result<u8, Th06Error<B::Error>> {
    let mut b = [0u8; 6];
    bus.write_read(ADDRESS, &READ_ID_2, &mut b)?;
    if crc8(&b[..2]) != b[2] {
        return Err(Th06Error::Checksum);
    }
    Ok(b[0])
}

pub fn start<B: I2c>(bus: &mut B) -> Result<(), B::Error> {
    bus.write(ADDRESS, &[MEASURE_RH_NO_HOLD])
}

/// (m%RH, m°C) from a finished conversion.
pub fn read<B: I2c>(bus: &mut B) -> Result<(i32, i32), Th06Error<B::Error>> {
    let mut rh = [0u8; 3];
    bus.read(ADDRESS, &mut rh)?;
    if crc8(&rh[..2]) != rh[2] {
        return Err(Th06Error::Checksum);
    }
    let mut t = [0u8; 2];
    bus.write_read(ADDRESS, &[TEMP_FROM_PREVIOUS_RH], &mut t)?;
    let rh = u16::from_be_bytes([rh[0], rh[1]]);
    let t = u16::from_be_bytes(t);
    Ok((humidity_mpct(rh), temperature_mc(t)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tca9548a::fake::Bus;
    use std::vec;

    #[test]
    fn crc_matches_the_data_sheet_example() {
        // Si7006 data sheet: 0xDC yields 0x79; 0x68 0x3A yields 0x7C.
        assert_eq!(crc8(&[0xDC]), 0x79);
        assert_eq!(crc8(&[0x68, 0x3A]), 0x7C);
    }

    #[test]
    fn conversions() {
        assert_eq!(temperature_mc(0x683A), 24_691);
        assert_eq!(humidity_mpct(0x7C80), 54_791);
        assert_eq!(humidity_mpct(0), 0);
        assert_eq!(humidity_mpct(0xFFFF), 100_000);
    }

    #[test]
    fn start_then_read_with_checksum() {
        let mut bus = Bus::default();
        start(&mut bus).unwrap();
        let c = crc8(&[0x7C, 0x80]);
        bus.reads.push_back(vec![0x7C, 0x80, c]);
        bus.reads.push_back(vec![0x68, 0x3A]);
        assert_eq!(read(&mut bus), Ok((54_791, 24_691)));
        assert_eq!(bus.writes, vec![(0x40, vec![0xF5]), (0x40, vec![0xE0])]);
        bus.reads.push_back(vec![0x7C, 0x80, c ^ 1]);
        assert_eq!(read(&mut bus), Err(Th06Error::Checksum));
    }
}
