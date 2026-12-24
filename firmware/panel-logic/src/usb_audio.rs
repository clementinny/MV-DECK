//! The panel as a USB sound card, Audio Device Class 1.0, which Linux and
//! Windows know without a driver: one speaker and one microphone, 48 kHz,
//! 16 bit, mono. Volume is the computer's business.
use embassy_usb::descriptor::{SynchronizationType, UsageType};
use embassy_usb::driver::{Driver, Endpoint, EndpointType};
use embassy_usb::Builder;

use crate::audio::RATE;

const AUDIO: u8 = 0x01;
const CONTROL: u8 = 0x01;
const STREAMING: u8 = 0x02;
const CS_INTERFACE: u8 = 0x24;
const CS_ENDPOINT: u8 = 0x25;

/// Interfaces of the sound card: control, speaker, microphone.
pub const INTERFACES: u8 = 3;
/// Samples in one packet at most. One millisecond has 48; the rest lets
/// either side catch up.
pub const SPEAKER_SAMPLES: usize = 50;
pub const MICROPHONE_SAMPLES: usize = 56;

// Units: the numbers are only names.
const FROM_COMPUTER: u8 = 1;
const SPEAKER: u8 = 2;
const MICROPHONE: u8 = 3;
const TO_COMPUTER: u8 = 4;

/// The endpoints of the sound card.
pub struct SoundCard<'d, D: Driver<'d>> {
    pub speaker: D::EndpointOut,
    pub microphone: D::EndpointIn,
}

fn input(id: u8, kind: u16) -> [u8; 10] {
    let [a, b] = kind.to_le_bytes();
    // One channel, without a place in the room.
    [0x02, id, a, b, 0, 1, 0, 0, 0, 0]
}

fn output(id: u8, kind: u16, source: u8) -> [u8; 7] {
    let [a, b] = kind.to_le_bytes();
    [0x03, id, a, b, 0, source, 0]
}

/// PCM, one channel, two bytes with 16 bits, one rate.
fn format() -> [u8; 9] {
    let [a, b, c, _] = RATE.to_le_bytes();
    [0x02, 0x01, 1, 2, 16, 1, a, b, c]
}

impl<'d, D: Driver<'d>> SoundCard<'d, D> {
    pub fn new(builder: &mut Builder<'d, D>) -> Self {
        let mut card = builder.function(AUDIO, CONTROL, 0);
        let mut i = card.interface();
        let first = u8::from(i.interface_number());
        let mut alt = i.alt_setting(AUDIO, CONTROL, 0, None);
        // Version 1.0, the length of all six, and the two streams.
        let total = 10 + 2 * (12 + 9);
        let head = [0x01, 0x00, 0x01, total, 0, 2, first + 1, first + 2];
        alt.descriptor(CS_INTERFACE, &head);
        alt.descriptor(CS_INTERFACE, &input(FROM_COMPUTER, 0x0101));
        alt.descriptor(CS_INTERFACE, &output(SPEAKER, 0x0301, FROM_COMPUTER));
        alt.descriptor(CS_INTERFACE, &input(MICROPHONE, 0x0201));
        alt.descriptor(CS_INTERFACE, &output(TO_COMPUTER, 0x0101, MICROPHONE));

        // Each stream has a setting without an endpoint, for silence.
        let mut i = card.interface();
        i.alt_setting(AUDIO, STREAMING, 0, None);
        let mut alt = i.alt_setting(AUDIO, STREAMING, 0, None);
        alt.descriptor(CS_INTERFACE, &[0x01, FROM_COMPUTER, 1, 1, 0]);
        alt.descriptor(CS_INTERFACE, &format());
        let size = 2 * SPEAKER_SAMPLES as u16;
        let speaker = alt.alloc_endpoint_out(EndpointType::Isochronous, None, size, 1);
        // Adaptive: the amplifier's clock follows the computer's.
        alt.endpoint_descriptor(
            speaker.info(),
            SynchronizationType::Adaptive,
            UsageType::DataEndpoint,
            &[0, 0],
        );
        alt.descriptor(CS_ENDPOINT, &[0x01, 0, 0, 0, 0]);

        let mut i = card.interface();
        i.alt_setting(AUDIO, STREAMING, 0, None);
        let mut alt = i.alt_setting(AUDIO, STREAMING, 0, None);
        alt.descriptor(CS_INTERFACE, &[0x01, TO_COMPUTER, 1, 1, 0]);
        alt.descriptor(CS_INTERFACE, &format());
        let size = 2 * MICROPHONE_SAMPLES as u16;
        let microphone = alt.alloc_endpoint_in(EndpointType::Isochronous, None, size, 1);
        // Asynchronous: packets vary by a sample, as our clock has it.
        alt.endpoint_descriptor(
            microphone.info(),
            SynchronizationType::Asynchronous,
            UsageType::DataEndpoint,
            &[0, 0],
        );
        alt.descriptor(CS_ENDPOINT, &[0x01, 0, 0, 0, 0]);
        drop(card);
        Self {
            speaker,
            microphone,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use embassy_usb::driver::{
        Bus, ControlPipe, Direction, EndpointAddress, EndpointAllocError, EndpointError,
        EndpointIn, EndpointInfo, EndpointOut, Event, Unsupported,
    };

    /// A USB controller that only gives out endpoints.
    #[derive(Default)]
    struct Paper {
        ins: usize,
        outs: usize,
    }
    struct End(EndpointInfo);
    struct Nothing;

    impl Paper {
        fn end(n: &mut usize, dir: Direction, t: EndpointType, size: u16, ms: u8) -> End {
            *n += 1;
            assert!(*n < 16, "the RP2040 has 15 of each");
            End(EndpointInfo {
                addr: EndpointAddress::from_parts(*n, dir),
                ep_type: t,
                max_packet_size: size,
                interval_ms: ms,
            })
        }
    }

    impl<'d> Driver<'d> for Paper {
        type EndpointOut = End;
        type EndpointIn = End;
        type ControlPipe = Nothing;
        type Bus = Nothing;

        fn alloc_endpoint_out(
            &mut self,
            t: EndpointType,
            _: Option<EndpointAddress>,
            size: u16,
            ms: u8,
        ) -> Result<End, EndpointAllocError> {
            Ok(Self::end(&mut self.outs, Direction::Out, t, size, ms))
        }

        fn alloc_endpoint_in(
            &mut self,
            t: EndpointType,
            _: Option<EndpointAddress>,
            size: u16,
            ms: u8,
        ) -> Result<End, EndpointAllocError> {
            Ok(Self::end(&mut self.ins, Direction::In, t, size, ms))
        }

        fn start(self, _: u16) -> (Nothing, Nothing) {
            (Nothing, Nothing)
        }
    }

    impl Endpoint for End {
        fn info(&self) -> &EndpointInfo {
            &self.0
        }
        async fn wait_enabled(&mut self) {}
    }
    impl EndpointOut for End {
        async fn read(&mut self, _: &mut [u8]) -> Result<usize, EndpointError> {
            Err(EndpointError::Disabled)
        }
    }
    impl EndpointIn for End {
        async fn write(&mut self, _: &[u8]) -> Result<(), EndpointError> {
            Err(EndpointError::Disabled)
        }
    }
    impl Bus for Nothing {
        async fn enable(&mut self) {}
        async fn disable(&mut self) {}
        async fn poll(&mut self) -> Event {
            Event::Reset
        }
        fn endpoint_set_enabled(&mut self, _: EndpointAddress, _: bool) {}
        fn endpoint_set_stalled(&mut self, _: EndpointAddress, _: bool) {}
        fn endpoint_is_stalled(&mut self, _: EndpointAddress) -> bool {
            false
        }
        async fn remote_wakeup(&mut self) -> Result<(), Unsupported> {
            Err(Unsupported)
        }
    }
    impl ControlPipe for Nothing {
        fn max_packet_size(&self) -> usize {
            64
        }
        async fn setup(&mut self) -> [u8; 8] {
            [0; 8]
        }
        async fn data_out(
            &mut self,
            _: &mut [u8],
            _: bool,
            _: bool,
        ) -> Result<usize, EndpointError> {
            Err(EndpointError::Disabled)
        }
        async fn data_in(&mut self, _: &[u8], _: bool, _: bool) -> Result<(), EndpointError> {
            Ok(())
        }
        async fn accept(&mut self) {}
        async fn reject(&mut self) {}
        async fn accept_set_address(&mut self, _: u8) {}
    }

    /// The configuration as a computer reads it.
    fn descriptor() -> Vec<u8> {
        let mut config = embassy_usb::Config::new(0x1209, 0x0001);
        config.composite_with_iads = true;
        (config.device_class, config.device_sub_class) = (0xEF, 2);
        config.device_protocol = 1;
        let (mut c, mut b, mut o) = ([0xAA; 512], [0; 64], [0; 64]);
        let mut builder = Builder::new(Paper::default(), config, &mut c, &mut b, &mut [], &mut o);
        let card = SoundCard::new(&mut builder);
        assert_eq!(card.speaker.0.max_packet_size, 100);
        let used = builder.build().buffer_usage().config_descriptor_used;
        c[..used].to_vec()
    }

    #[test]
    fn the_descriptor_follows_the_audio_class() {
        let d = descriptor();
        // For checking it with other tools.
        if let Some(path) = std::env::var_os("MV_DECK_DESCRIPTOR") {
            std::fs::write(path, &d).unwrap();
        }
        let total = usize::from(u16::from_le_bytes([d[2], d[3]]));
        assert_eq!(total, d.len());
        assert_eq!(d[4], INTERFACES);
        let (mut at, mut parts) = (0, Vec::new());
        while at < d.len() {
            let n = usize::from(d[at]);
            assert!(n >= 2 && at + n <= d.len());
            parts.push(&d[at..at + n]);
            at += n;
        }
        // The class descriptors of the control interface add up.
        let head = parts
            .iter()
            .position(|p| p[1] == CS_INTERFACE && p[2] == 1)
            .unwrap();
        let length: usize = parts[head..head + 5].iter().map(|p| p.len()).sum();
        assert_eq!(length, usize::from(parts[head][5]));
        assert_eq!(parts[head][3..5], [0, 1], "version 1.0");
        assert_eq!(parts[head][7..], [2, 1, 2], "two streams: 1 and 2");
        assert_eq!(parts[head + 5][1], 4, "then the next interface");
        // Isochronous endpoints of the class have nine bytes.
        let ends: Vec<_> = parts.iter().filter(|p| p[1] == 5).collect();
        assert_eq!(ends.len(), 2);
        for (e, (addr, kind, size)) in ends.iter().zip([(1, 0b1001, 100), (0x81, 0b0101, 112)]) {
            assert_eq!(e[..], [9, 5, addr, kind, size, 0, 1, 0, 0]);
        }
        // Alternate setting 0 of both streams takes no time on the bus.
        let faces: Vec<_> = parts
            .iter()
            .filter(|p| p[1] == 4)
            .map(|p| (p[2], p[3], p[4], p[6]))
            .collect();
        assert_eq!(
            faces,
            [
                (0, 0, 0, CONTROL),
                (1, 0, 0, STREAMING),
                (1, 1, 1, STREAMING),
                (2, 0, 0, STREAMING),
                (2, 1, 1, STREAMING)
            ]
        );
    }
}
