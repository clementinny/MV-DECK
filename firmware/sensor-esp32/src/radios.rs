//! The SPI bus with its three radios and the AD9833, and the radios' own
//! lines, as drawn in revision P04.
use esp_hal::delay::Delay;
use esp_hal::gpio::{Input, Level, Output, OutputConfig};
use esp_hal::spi::master::{Config, Spi};
use esp_hal::spi::Mode;
use esp_hal::time::Rate;
use esp_hal::Blocking;
use mv_deck_drivers::radio::{self, Lines};
use mv_deck_protocol::radio::Radio;

/// Well below the 6.5 MHz of the slowest radio, for cables of 15 cm.
pub fn config() -> Config {
    Config::default()
        .with_frequency(Rate::from_mhz(2))
        .with_mode(Mode::_0)
}

/// An output that starts at its resting level.
pub fn resting(pin: impl esp_hal::gpio::OutputPin + 'static, high: bool) -> Output<'static> {
    let level = if high { Level::High } else { Level::Low };
    Output::new(pin, level, OutputConfig::default())
}

pub struct Wires {
    pub spi: Spi<'static, Blocking>,
    /// Chip selects in the order of [`Radio`].
    pub select: [Output<'static>; 3],
    /// Chip select of the AD9833, held high in builds without it.
    #[cfg_attr(not(feature = "generator"), allow(dead_code))]
    pub fsync: Output<'static>,
    pub reset: Output<'static>,
    pub receive: Output<'static>,
    /// TXEN, which connects the antenna to the LoRa transmitter. Low, and
    /// only a build with `radio-transmit` can raise it.
    #[cfg_attr(not(feature = "radio-transmit"), allow(dead_code))]
    pub transmit: Output<'static>,
    pub enable: Output<'static>,
    pub busy: Input<'static>,
    pub lora_event: Input<'static>,
    pub cc1101_event: Input<'static>,
    pub delay: Delay,
}

impl Wires {
    /// Use the bus for the AD9833, which needs another clock polarity. No
    /// device is selected while it changes.
    #[cfg(feature = "generator")]
    pub fn generator(
        &mut self,
        run: impl FnOnce(&mut Spi<'static, Blocking>, &mut Output<'static>) -> bool,
    ) -> bool {
        let other = Config::default()
            .with_frequency(Rate::from_mhz(1))
            .with_mode(Mode::_2);
        let ok = self.spi.apply_config(&other).is_ok() && run(&mut self.spi, &mut self.fsync);
        self.spi.apply_config(&config()).is_ok() && ok
    }
}

impl Lines for Wires {
    fn transfer(&mut self, radio: Radio, buf: &mut [u8]) -> bool {
        use embedded_hal::spi::SpiBus;
        let select = &mut self.select[radio as usize];
        select.set_low();
        let ok = self.spi.transfer_in_place(buf).is_ok() && SpiBus::flush(&mut self.spi).is_ok();
        select.set_high();
        ok
    }

    fn set(&mut self, line: radio::Output, high: bool) {
        let pin = match line {
            radio::Output::LoraReset => &mut self.reset,
            radio::Output::LoraReceive => &mut self.receive,
            radio::Output::Nrf24Enable => &mut self.enable,
            #[cfg(feature = "radio-transmit")]
            radio::Output::LoraTransmit => &mut self.transmit,
        };
        pin.set_level(if high { Level::High } else { Level::Low });
    }

    fn get(&mut self, line: radio::Input) -> bool {
        match line {
            radio::Input::LoraBusy => &self.busy,
            radio::Input::LoraEvent => &self.lora_event,
            radio::Input::Cc1101Event => &self.cc1101_event,
        }
        .is_high()
    }

    fn wait_us(&mut self, us: u32) {
        self.delay.delay_micros(us);
    }
}
