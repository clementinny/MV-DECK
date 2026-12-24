//! Replacing a controller's program over its own link.
//!
//! The ESP32 has room for two programs. A new one is written beside the
//! running one, checked, and started on trial. Unless the host confirms it,
//! the controller goes back to the previous one. The RP2040 restarts into
//! the loader in its ROM instead, which no program can damage.

/// Data bytes in one [`crate::command::UPDATE_DATA`], a multiple of 4.
pub const BLOCK: usize = 108;
/// Argument of [`crate::command::ENTER_LOADER`], so that no other request
/// can be mistaken for it.
pub const LOADER_KEY: [u8; 4] = *b"LOAD";
/// Without another block for this long, the controller gives up.
pub const IDLE_US: u64 = 5_000_000;
/// A new program that is not confirmed in this time is given up.
pub const TRIAL_US: u64 = 60_000_000;

/// What the ESP32's program calls itself in its description.
pub const SENSOR_NAME: &str = "mv-deck-sensor";
/// The RP2040's program carries this text, then its version and a zero.
pub const PANEL_MARK: &str = "mv-deck-panel firmware ";

/// Values of [`crate::field::update::STATUS`].
pub mod state {
    pub const IDLE: i32 = 0;
    pub const RECEIVING: i32 = 1;
    /// The new program is written and checked, and the controller restarts.
    pub const RESTARTING: i32 = 2;
    /// This program is new and waits for [`crate::command::UPDATE_CONFIRM`].
    pub const TRIAL: i32 = 3;
    /// All of it has arrived and is read back.
    pub const CHECKING: i32 = 4;
}

/// CRC-32 as in Ethernet and zip. Start with 0 and pass the result on.
pub fn crc32(before: u32, data: &[u8]) -> u32 {
    let mut crc = !before;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}

/// Bytes at the start of a program for the ESP32 that say what it is.
pub const HEAD: usize = 112;

/// Is this the start of the sensor controller's program for the ESP32?
/// Checked by the host before sending and by the controller before starting.
pub fn sensor_program(head: &[u8; HEAD]) -> bool {
    let name = &head[80..112];
    let n = SENSOR_NAME.len();
    // Magic byte, chip number 0 for the ESP32, and the description that
    // follows the first segment's header.
    head[0] == 0xE9
        && head[12..14] == [0, 0]
        && head[32..36] == 0xABCD_5432u32.to_le_bytes()
        && name[..n] == *SENSOR_NAME.as_bytes()
        && name[n] == 0
}

/// A version such as 0.8.0, as in HELLO.
pub const fn version(text: &str) -> [u8; 3] {
    let b = text.as_bytes();
    let (mut out, mut part, mut i) = ([0u8; 3], 0, 0);
    while i < b.len() && part < 3 {
        match b[i] {
            c @ b'0'..=b'9' => out[part] = out[part].wrapping_mul(10).wrapping_add(c - b'0'),
            b'.' => part += 1,
            _ => break,
        }
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_checksum_agrees_with_the_published_value() {
        assert_eq!(crc32(0, b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(crc32(0, b"1234"), b"56789"), 0xCBF4_3926);
    }

    #[test]
    fn a_block_fits_one_request() {
        // Correlation, command and offset stand before the data.
        const { assert!(2 + 1 + 4 + BLOCK <= crate::MAX_PAYLOAD) };
        const { assert!(BLOCK.is_multiple_of(4)) };
    }

    #[test]
    fn only_the_sensor_controllers_program_is_recognised() {
        let mut h = [0u8; HEAD];
        h[0] = 0xE9;
        h[32..36].copy_from_slice(&0xABCD_5432u32.to_le_bytes());
        h[80..80 + SENSOR_NAME.len()].copy_from_slice(SENSOR_NAME.as_bytes());
        assert!(sensor_program(&h));
        for (at, v) in [(0, 0), (12, 9), (32, 0), (80, b'x'), (80 + 14, b'2')] {
            let mut bad = h;
            bad[at] = v;
            assert!(!sensor_program(&bad), "byte {at}");
        }
    }

    #[test]
    fn versions_are_read_from_text() {
        assert_eq!(version("0.8.0"), [0, 8, 0]);
        assert_eq!(version("1.12.3-rc1"), [1, 12, 3]);
        assert_eq!(version("junk"), [0, 0, 0]);
    }
}
