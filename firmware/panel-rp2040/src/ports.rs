//! Serial ports passed through USB: RS232, RS485, GPS and the tag reader.
//!
//! A port works only while a program holds it open (DTR). At rest the RS485
//! driver is off and the RS232 output sits at its idle level, so nothing is
//! ever sent on a line that no program is using.
use core::cell::Cell;

use embassy_futures::select::{select, select3, Either, Either3};
use embassy_rp::gpio::{Level, Output};
use embassy_rp::interrupt::typelevel::Binding;
use embassy_rp::peripherals::USB;
use embassy_rp::pio::Instance as PioInstance;
use embassy_rp::pio_programs::uart::PioUartRx;
use embassy_rp::uart::{
    self, BufferedInterruptHandler, BufferedUart, BufferedUartRx, BufferedUartTx,
};
use embassy_rp::usb::Driver;
use embassy_rp::Peri;
use embassy_time::{with_timeout, Duration, Instant, Timer};
use embassy_usb::class::cdc_acm::{CdcAcmClass, ControlChanged, Receiver, Sender};
use embedded_io_async::{Read, Write};
use mv_deck_panel_logic::serial::{Chunk, Faults, Line, Parity};

type Usb<'d> = Driver<'d, USB>;

/// Line data is dropped for this long after a program opens the port. Until
/// the program has set the terminal mode, Linux would echo it to the line.
const SETTLE: Duration = Duration::from_millis(20);
/// Longest wait for data that is still on its way out when the port closes.
const FINISH: Duration = Duration::from_secs(3);

/// The RS485 driver. It is off unless bytes are going out, and it goes off
/// when this value is dropped.
struct Direction<'d> {
    pin: Option<Output<'d>>,
    sending: bool,
}

impl Direction<'_> {
    fn send(&mut self) {
        if let Some(p) = &mut self.pin {
            p.set_high();
        }
        self.sending = true;
    }

    fn listen(&mut self) {
        if let Some(p) = &mut self.pin {
            p.set_low();
        }
        self.sending = false;
    }
}

fn count(faults: &Cell<Faults>, add: impl FnOnce(&mut Faults)) {
    let mut f = faults.get();
    add(&mut f);
    faults.set(f);
}

fn line_settings<'d>(tx: &Sender<'d, Usb<'d>>) -> Option<Line> {
    let c = tx.line_coding();
    Line::from_cdc(
        c.data_rate(),
        c.stop_bits() as u8,
        c.parity_type() as u8,
        c.data_bits(),
    )
}

fn uart_config(line: Line) -> uart::Config {
    let mut c = uart::Config::default();
    c.baudrate = line.baud;
    c.data_bits = match line.data_bits {
        5 => uart::DataBits::DataBits5,
        6 => uart::DataBits::DataBits6,
        7 => uart::DataBits::DataBits7,
        _ => uart::DataBits::DataBits8,
    };
    c.parity = match line.parity {
        Parity::None => uart::Parity::ParityNone,
        Parity::Odd => uart::Parity::ParityOdd,
        Parity::Even => uart::Parity::ParityEven,
    };
    c.stop_bits = if line.two_stop_bits {
        uart::StopBits::STOP2
    } else {
        uart::StopBits::STOP1
    };
    c
}

/// Send what `q` holds as one short packet, so the host gets it at once.
async fn packet_to_host<'d>(usb: &mut Sender<'d, Usb<'d>>, q: &mut Chunk) {
    if usb.write_packet(q.rest()).await.is_err() {
        usb.wait_connection().await;
    }
    q.filled(0);
}

/// Line to computer.
async fn to_host<'d>(
    uart: &mut BufferedUartRx,
    usb: &mut Sender<'d, Usb<'d>>,
    q: &mut Chunk,
    faults: &Cell<Faults>,
    drop_until: Instant,
) {
    loop {
        if q.is_empty() {
            // 63 bytes at most: a full packet would make the host wait.
            match uart.read(&mut q.buf[..63]).await {
                Ok(_) if Instant::now() < drop_until => continue,
                Ok(n) => q.filled(n),
                Err(e) => {
                    count(faults, |f| {
                        let n = match e {
                            uart::Error::Overrun => &mut f.overruns,
                            uart::Error::Framing => &mut f.framing,
                            uart::Error::Parity => &mut f.parity,
                            uart::Error::Break => &mut f.breaks,
                            _ => return,
                        };
                        *n = n.saturating_add(1);
                    });
                    continue;
                }
            }
        }
        packet_to_host(usb, q).await;
    }
}

/// Wait until the last stop bit has left the pin.
async fn sent(uart: &mut BufferedUartTx) {
    let _ = uart.flush().await;
    while uart.busy() {
        Timer::after_micros(50).await;
    }
}

/// Computer to line.
async fn to_line<'d>(
    uart: &mut BufferedUartTx,
    usb: &mut Receiver<'d, Usb<'d>>,
    q: &mut Chunk,
    dir: &mut Direction<'_>,
) {
    loop {
        if q.is_empty() {
            let packet = if dir.sending {
                match select(usb.read_packet(&mut q.buf), sent(uart)).await {
                    Either::First(p) => p,
                    Either::Second(()) => {
                        dir.listen();
                        continue;
                    }
                }
            } else {
                usb.read_packet(&mut q.buf).await
            };
            match packet {
                Ok(n) => q.filled(n),
                Err(_) => {
                    usb.wait_connection().await;
                    continue;
                }
            }
        }
        if !q.is_empty() {
            dir.send();
        }
        while !q.is_empty() {
            let n = uart.write(q.rest()).await.unwrap_or(0);
            q.used(n);
        }
    }
}

/// Send what the program wrote just before it closed the port.
async fn finish<'d>(
    uart: &mut BufferedUartTx,
    usb: &mut Receiver<'d, Usb<'d>>,
    q: &mut Chunk,
    dir: &mut Direction<'_>,
) {
    loop {
        if !q.is_empty() {
            dir.send();
        }
        while !q.is_empty() {
            let n = uart.write(q.rest()).await.unwrap_or(0);
            q.used(n);
        }
        match with_timeout(Duration::from_millis(5), usb.read_packet(&mut q.buf)).await {
            Ok(Ok(n)) => q.filled(n),
            _ => break,
        }
    }
    sent(uart).await;
}

/// One UART behind one USB serial port, for ever.
#[allow(clippy::too_many_arguments)]
pub async fn uart_port<'d, T: uart::Instance>(
    mut uart: Peri<'d, T>,
    mut tx_pin: Peri<'d, impl uart::TxPin<T>>,
    mut rx_pin: Peri<'d, impl uart::RxPin<T>>,
    irq: impl Binding<T::Interrupt, BufferedInterruptHandler<T>>,
    direction: Option<Output<'d>>,
    class: CdcAcmClass<'d, Usb<'d>>,
    faults: &Cell<Faults>,
) {
    let (mut usb_tx, mut usb_rx, control) = class.split_with_control();
    let mut dir = Direction {
        pin: direction,
        sending: false,
    };
    let (mut tx_buf, mut rx_buf) = ([0u8; 256], [0u8; 1024]);
    loop {
        let line = {
            // The idle level of the line, while the UART is off.
            let _idle = Output::new(tx_pin.reborrow(), Level::High);
            closed(&control, &usb_tx, &mut usb_rx, faults).await
        };
        let mut port = BufferedUart::new(
            uart.reborrow(),
            tx_pin.reborrow(),
            rx_pin.reborrow(),
            irq,
            &mut tx_buf,
            &mut rx_buf,
            uart_config(line),
        );
        let (tx, rx) = port.split_ref();
        let (mut up, mut down) = (Chunk::default(), Chunk::default());
        let drop_until = Instant::now() + SETTLE;
        while control.dtr() && line_settings(&usb_tx) == Some(line) {
            let _: Either3<(), (), ()> = select3(
                control.control_changed(),
                to_host(rx, &mut usb_tx, &mut up, faults, drop_until),
                to_line(tx, &mut usb_rx, &mut down, &mut dir),
            )
            .await;
        }
        let _ = with_timeout(FINISH, finish(tx, &mut usb_rx, &mut down, &mut dir)).await;
        dir.listen();
    }
}

/// Wait for a program to open the port with settings the UART can do. What
/// arrives from the computer meanwhile has nowhere to go and is dropped.
async fn closed<'d>(
    control: &ControlChanged<'d>,
    tx: &Sender<'d, Usb<'d>>,
    rx: &mut Receiver<'d, Usb<'d>>,
    faults: &Cell<Faults>,
) -> Line {
    let mut told = None;
    loop {
        if control.dtr() {
            if let Some(line) = line_settings(tx) {
                return line;
            }
            let baud = tx.line_coding().data_rate();
            if told.replace(baud) != Some(baud) {
                count(faults, |f| f.refused = true);
            }
            let mut dropped = [0; 64];
            let _ = select(control.control_changed(), async {
                loop {
                    if rx.read_packet(&mut dropped).await.is_err() {
                        rx.wait_connection().await;
                    }
                }
            })
            .await;
        } else {
            control.control_changed().await;
        }
    }
}

/// A module that only talks, at 9600 baud 8N1, behind one USB serial port.
pub async fn listen_port<'d, P: PioInstance, const SM: usize>(
    mut uart: PioUartRx<'d, P, SM>,
    class: CdcAcmClass<'d, Usb<'d>>,
) {
    let (mut tx, mut rx, control) = class.split_with_control();
    let mut q = Chunk::default();
    let up = async {
        let mut open_since = None;
        loop {
            // The first byte starts a packet. Bytes that follow closely join it.
            let mut n = 0;
            q.buf[0] = uart.read_u8().await;
            n += 1;
            while n < 63 {
                match with_timeout(Duration::from_millis(3), uart.read_u8()).await {
                    Ok(b) => q.buf[n] = b,
                    Err(_) => break,
                }
                n += 1;
            }
            if !control.dtr() {
                open_since = None;
                continue;
            }
            let since = *open_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= SETTLE {
                q.filled(n);
                // A program that stops reading must not stop this loop.
                let _ = with_timeout(Duration::from_millis(100), tx.write_packet(q.rest())).await;
            }
        }
    };
    // Nothing goes to these modules: their inputs are not connected.
    let down = async {
        let mut dropped = [0; 64];
        loop {
            if rx.read_packet(&mut dropped).await.is_err() {
                rx.wait_connection().await;
            }
        }
    };
    embassy_futures::join::join(up, down).await;
}
