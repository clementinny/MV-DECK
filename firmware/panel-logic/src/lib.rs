//! Logic of the MV-DECK ZERO panel controller, independent of any hardware
//! so it can be tested on a workstation.
//!
//! The firmware samples the switches, the encoder and the joystick, feeds
//! them through these types and sends the resulting HID reports. Every
//! physical control maps to exactly one HID usage (protocol P-04), so a
//! detent or click cannot arrive twice.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

pub mod audio;
pub mod infrared;
pub mod lights;
pub mod serial;
pub mod sound;
pub mod usb_audio;

/// MCP23017 inputs as bit positions: GPA0..7 are bits 0..7, GPB0..7 are
/// bits 8..15. Switches pull to ground, so a pressed switch reads 0.
pub mod bit {
    pub const NAV_UP: u16 = 1 << 0;
    pub const NAV_DOWN: u16 = 1 << 1;
    pub const NAV_LEFT: u16 = 1 << 2;
    pub const NAV_RIGHT: u16 = 1 << 3;
    pub const NAV_OK: u16 = 1 << 4;
    pub const KEY_FN: u16 = 1 << 5;
    pub const KEY_ESC: u16 = 1 << 6;
    /// GPA7 is the touchpad reset output, not a switch.
    pub const TP_RST: u16 = 1 << 7;
    pub const CLICK_L: u16 = 1 << 8;
    pub const CLICK_R: u16 = 1 << 9;
    pub const ENC_SW: u16 = 1 << 10;
    /// Every bit wired to a switch.
    pub const SWITCHES: u16 = 0x007F | CLICK_L | CLICK_R | ENC_SW;
}

/// HID keyboard usage codes.
pub mod usage {
    pub const ENTER: u8 = 0x28;
    pub const ESCAPE: u8 = 0x29;
    pub const RIGHT: u8 = 0x4F;
    pub const LEFT: u8 = 0x50;
    pub const DOWN: u8 = 0x51;
    pub const UP: u8 = 0x52;
    pub const F13: u8 = 0x68;
    pub const F14: u8 = 0x69;
}

/// Switch-to-key mapping from docs/protocol.md.
pub const KEYMAP: [(u16, u8); 8] = [
    (bit::NAV_UP, usage::UP),
    (bit::NAV_DOWN, usage::DOWN),
    (bit::NAV_LEFT, usage::LEFT),
    (bit::NAV_RIGHT, usage::RIGHT),
    (bit::NAV_OK, usage::ENTER),
    (bit::KEY_ESC, usage::ESCAPE),
    (bit::KEY_FN, usage::F13),
    (bit::ENC_SW, usage::F14),
];

/// Convert MCP23017 port readings (active low) to a pressed mask.
pub fn pressed_from_ports(gpioa: u8, gpiob: u8) -> u16 {
    !u16::from_le_bytes([gpioa, gpiob]) & bit::SWITCHES
}

/// Accepts a change only after it is seen on two consecutive samples. At a
/// 5 ms poll this rejects bounce shorter than 5 ms and adds at most 10 ms.
#[derive(Default, Clone, Copy, Debug)]
pub struct Debouncer {
    last_raw: u16,
    stable: u16,
}

impl Debouncer {
    pub fn update(&mut self, raw: u16) -> u16 {
        let agreed = !(raw ^ self.last_raw);
        self.stable = (self.stable & !agreed) | (raw & agreed);
        self.last_raw = raw;
        self.stable
    }

    /// Forget everything, for example after the expander stopped answering.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Boot-protocol keyboard report: modifiers, reserved, six key codes.
pub fn keyboard_report(pressed: u16) -> [u8; 8] {
    let mut r = [0u8; 8];
    let mut n = 2;
    for (mask, code) in KEYMAP {
        if pressed & mask != 0 && n < 8 {
            r[n] = code;
            n += 1;
        }
    }
    r
}

/// Mouse report matching [`MOUSE_DESCRIPTOR`]: buttons, x, y, wheel.
pub fn mouse_report(buttons: u8, dx: i8, dy: i8, wheel: i8) -> [u8; 4] {
    [buttons & 0x07, dx as u8, dy as u8, wheel as u8]
}

/// Mouse buttons from the pressed mask and the joystick push.
pub fn mouse_buttons(pressed: u16, joystick_push: bool) -> u8 {
    let mut b = 0;
    if pressed & bit::CLICK_L != 0 || joystick_push {
        b |= 1;
    }
    if pressed & bit::CLICK_R != 0 {
        b |= 2;
    }
    b
}

/// Quadrature decoder. Counts valid Gray-code transitions and ignores
/// invalid jumps, which come from bounce or a missed edge.
#[derive(Default, Clone, Copy, Debug)]
pub struct Quadrature {
    state: u8,
    edges: i16,
    /// Edges that make one mechanical detent: 4 for encoders with one full
    /// cycle per detent, 2 for half-cycle types. Set after bench counting.
    pub edges_per_detent: i16,
}

impl Quadrature {
    pub fn new(edges_per_detent: i16, a: bool, b: bool) -> Self {
        Self {
            state: u8::from(a) << 1 | u8::from(b),
            edges: 0,
            edges_per_detent: edges_per_detent.max(1),
        }
    }

    /// Feed the current pin levels. Returns whole detents completed:
    /// positive for clockwise (A leads B).
    pub fn update(&mut self, a: bool, b: bool) -> i8 {
        const TABLE: [i8; 16] = [0, -1, 1, 0, 1, 0, 0, -1, -1, 0, 0, 1, 0, 1, -1, 0];
        let next = u8::from(a) << 1 | u8::from(b);
        let step = TABLE[usize::from(self.state << 2 | next)];
        self.state = next;
        self.edges += i16::from(step);
        let detents = self.edges / self.edges_per_detent;
        self.edges -= detents * self.edges_per_detent;
        detents as i8
    }
}

/// Wheel notches for detents: clockwise moves later in time, which the app
/// reads as wheel down, so clockwise sends negative wheel.
pub fn wheel_for_detents(detents: i8) -> i8 {
    detents.saturating_neg()
}

/// Analog joystick to pointer motion with a dead zone and a quadratic curve.
#[derive(Clone, Copy, Debug)]
pub struct Joystick {
    pub center: [u16; 2],
    /// Counts around the center treated as zero.
    pub dead_zone: u16,
    /// Largest step per report, in mouse counts.
    pub max_step: i8,
}

impl Joystick {
    /// 12-bit ADC defaults; the center comes from samples at boot.
    pub fn calibrated(center: [u16; 2]) -> Self {
        Self {
            center,
            dead_zone: 160,
            max_step: 12,
        }
    }

    fn axis(&self, raw: u16, center: u16) -> i8 {
        let d = i32::from(raw) - i32::from(center);
        let mag = d.unsigned_abs() as i32 - i32::from(self.dead_zone);
        if mag <= 0 {
            return 0;
        }
        // Each side spans from the dead zone to its own end of the 12-bit
        // range, so full deflection reaches full speed even off-center.
        let end = if d > 0 {
            4095 - i32::from(center)
        } else {
            i32::from(center)
        };
        let span = (end - i32::from(self.dead_zone)).max(1);
        let mag = mag.min(span);
        let m = i32::from(self.max_step);
        // Quadratic: fine control near the center, speed at the edges.
        let step = (mag * mag * m / (span * span)).clamp(1, m);
        (step * d.signum()) as i8
    }

    pub fn motion(&self, raw_x: u16, raw_y: u16) -> (i8, i8) {
        (
            self.axis(raw_x, self.center[0]),
            self.axis(raw_y, self.center[1]),
        )
    }
}

/// HID report descriptor: boot keyboard, no LEDs.
pub const KEYBOARD_DESCRIPTOR: &[u8] = &[
    0x05, 0x01, // Usage Page (Generic Desktop)
    0x09, 0x06, // Usage (Keyboard)
    0xA1, 0x01, // Collection (Application)
    0x05, 0x07, //   Usage Page (Keyboard/Keypad)
    0x19, 0xE0, //   Usage Minimum (Left Control)
    0x29, 0xE7, //   Usage Maximum (Right GUI)
    0x15, 0x00, //   Logical Minimum (0)
    0x25, 0x01, //   Logical Maximum (1)
    0x75, 0x01, //   Report Size (1)
    0x95, 0x08, //   Report Count (8)
    0x81, 0x02, //   Input (Data, Variable, Absolute): modifiers
    0x95, 0x01, //   Report Count (1)
    0x75, 0x08, //   Report Size (8)
    0x81, 0x01, //   Input (Constant): reserved
    0x95, 0x06, //   Report Count (6)
    0x75, 0x08, //   Report Size (8)
    0x15, 0x00, //   Logical Minimum (0)
    0x25, 0x73, //   Logical Maximum (0x73, F24)
    0x05, 0x07, //   Usage Page (Keyboard/Keypad)
    0x19, 0x00, //   Usage Minimum (0)
    0x29, 0x73, //   Usage Maximum (0x73)
    0x81, 0x00, //   Input (Data, Array): key codes
    0xC0, // End Collection
];

/// HID report descriptor: three-button mouse with relative X, Y and wheel.
pub const MOUSE_DESCRIPTOR: &[u8] = &[
    0x05, 0x01, // Usage Page (Generic Desktop)
    0x09, 0x02, // Usage (Mouse)
    0xA1, 0x01, // Collection (Application)
    0x09, 0x01, //   Usage (Pointer)
    0xA1, 0x00, //   Collection (Physical)
    0x05, 0x09, //     Usage Page (Buttons)
    0x19, 0x01, //     Usage Minimum (1)
    0x29, 0x03, //     Usage Maximum (3)
    0x15, 0x00, //     Logical Minimum (0)
    0x25, 0x01, //     Logical Maximum (1)
    0x95, 0x03, //     Report Count (3)
    0x75, 0x01, //     Report Size (1)
    0x81, 0x02, //     Input (Data, Variable, Absolute)
    0x95, 0x01, //     Report Count (1)
    0x75, 0x05, //     Report Size (5)
    0x81, 0x01, //     Input (Constant): padding
    0x05, 0x01, //     Usage Page (Generic Desktop)
    0x09, 0x30, //     Usage (X)
    0x09, 0x31, //     Usage (Y)
    0x09, 0x38, //     Usage (Wheel)
    0x15, 0x81, //     Logical Minimum (-127)
    0x25, 0x7F, //     Logical Maximum (127)
    0x75, 0x08, //     Report Size (8)
    0x95, 0x03, //     Report Count (3)
    0x81, 0x06, //     Input (Data, Variable, Relative)
    0xC0, //   End Collection
    0xC0, // End Collection
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports_are_active_low_and_masked() {
        // Nothing pressed: all inputs high.
        assert_eq!(pressed_from_ports(0xFF, 0xFF), 0);
        // UP and ESC pressed, TP_RST low must be ignored.
        assert_eq!(
            pressed_from_ports(!(0x01 | 0x40 | 0x80), 0xFF),
            bit::NAV_UP | bit::KEY_ESC
        );
        assert_eq!(pressed_from_ports(0xFF, !0x04), bit::ENC_SW);
    }

    #[test]
    fn debounce_needs_two_agreeing_samples() {
        let mut d = Debouncer::default();
        assert_eq!(d.update(bit::NAV_OK), 0, "first sample is not trusted");
        assert_eq!(d.update(0), 0, "bounce back is rejected");
        assert_eq!(d.update(bit::NAV_OK), 0);
        assert_eq!(d.update(bit::NAV_OK), bit::NAV_OK);
        assert_eq!(d.update(0), bit::NAV_OK, "release also needs two samples");
        assert_eq!(d.update(0), 0);
        d.update(bit::NAV_UP);
        d.update(bit::NAV_UP);
        d.reset();
        assert_eq!(d.update(0), 0);
    }

    #[test]
    fn keyboard_report_follows_the_mapping() {
        assert_eq!(keyboard_report(0), [0; 8]);
        let r = keyboard_report(bit::NAV_UP | bit::ENC_SW | bit::KEY_FN);
        assert_eq!(r, [0, 0, usage::UP, usage::F13, usage::F14, 0, 0, 0]);
        // Mouse buttons never appear as keys.
        assert_eq!(keyboard_report(bit::CLICK_L | bit::CLICK_R), [0; 8]);
        // Every switch pressed still fits in six slots and drops nothing
        // that is mapped (eight keys, six slots: the last two are dropped).
        let all = keyboard_report(bit::SWITCHES);
        assert_eq!(
            &all[2..],
            &[
                usage::UP,
                usage::DOWN,
                usage::LEFT,
                usage::RIGHT,
                usage::ENTER,
                usage::ESCAPE
            ]
        );
    }

    #[test]
    fn mouse_buttons_and_report() {
        assert_eq!(mouse_buttons(bit::CLICK_L, false), 1);
        assert_eq!(mouse_buttons(bit::CLICK_R, true), 3);
        assert_eq!(mouse_report(3, -5, 7, -1), [3, 0xFB, 7, 0xFF]);
    }

    fn turn(q: &mut Quadrature, seq: &[(bool, bool)]) -> i32 {
        seq.iter().map(|&(a, b)| i32::from(q.update(a, b))).sum()
    }

    const CW: [(bool, bool); 4] = [(true, false), (true, true), (false, true), (false, false)];

    #[test]
    fn quadrature_counts_detents_in_both_directions() {
        let mut q = Quadrature::new(4, false, false);
        assert_eq!(turn(&mut q, &CW), 1);
        assert_eq!(turn(&mut q, &CW), 1);
        let ccw: Vec<_> = CW
            .iter()
            .rev()
            .skip(1)
            .chain([(false, false)].iter())
            .copied()
            .collect();
        assert_eq!(turn(&mut q, &ccw), -1);
        // Half-cycle encoders: two edges per detent.
        let mut h = Quadrature::new(2, false, false);
        assert_eq!(turn(&mut h, &CW), 2);
    }

    #[test]
    fn quadrature_ignores_bounce_and_invalid_jumps() {
        let mut q = Quadrature::new(4, false, false);
        // Bounce on A at the first edge: forward, back, forward.
        let bouncy = [
            (true, false),
            (false, false),
            (true, false),
            (true, true),
            (false, true),
            (false, false),
        ];
        assert_eq!(turn(&mut q, &bouncy), 1);
        // A double jump (both pins change) counts nothing.
        assert_eq!(q.update(true, true), 0);
        assert_eq!(wheel_for_detents(1), -1);
        assert_eq!(wheel_for_detents(i8::MIN), i8::MAX);
    }

    #[test]
    fn joystick_has_dead_zone_and_bounded_speed() {
        let j = Joystick::calibrated([2048, 2000]);
        assert_eq!(j.motion(2048, 2000), (0, 0));
        assert_eq!(j.motion(2048 + 150, 2000 - 150), (0, 0), "inside dead zone");
        let (x, _) = j.motion(2048 + 300, 2000);
        assert_eq!(x, 1, "just outside the dead zone moves slowly");
        assert_eq!(j.motion(4095, 0), (12, -12));
        let (mid, _) = j.motion(2048 + 1100, 2000);
        assert!(mid > 1 && mid < 12, "{mid}");
    }

    #[test]
    fn descriptors_are_balanced() {
        for d in [KEYBOARD_DESCRIPTOR, MOUSE_DESCRIPTOR] {
            let open = d.windows(2).filter(|w| w[0] == 0xA1).count();
            let close = d.iter().filter(|&&b| b == 0xC0).count();
            assert_eq!(open, close);
        }
    }
}
