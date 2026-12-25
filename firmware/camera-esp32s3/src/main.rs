//! MV-DECK ZERO camera: the ESP32-S3-CAM as a USB camera (UVC, Motion JPEG).
//!
//! The image sensor works only while a computer reads pictures. Messages for
//! a person go to UART0, 115200 baud, the board's other USB socket.
#![no_std]
#![no_main]

use core::cell::{Cell, RefCell};
use core::fmt::Write as _;
use core::future::Future;
use core::panic::PanicInfo;
use core::task::Waker;

use embassy_futures::select::{select, Either};
use embassy_futures::{block_on, join::join3, yield_now};
use embassy_usb::class::uvc::device::{self as uvc, Format, Frame, PixelFormat};
use embassy_usb::{Builder, UsbDeviceSpeed};
use esp_hal::clock::CpuClock;
use esp_hal::dma::DmaRxBuf;
use esp_hal::i2c::master::{Config as I2cConfig, I2c, SoftwareTimeout};
use esp_hal::lcd_cam::cam::{Camera, Config as CamConfig, EofMode, VsyncFilterThreshold};
use esp_hal::lcd_cam::LcdCam;
use esp_hal::time::{Duration, Instant, Rate};
use esp_hal::uart::{Config as UartConfig, Uart};
use esp_hal::usb::otg::{embassy_usb_device, Usb};
use esp_hal::{dma_rx_buffer, main, Async, Blocking};
use mv_deck_camera_logic::picture::{jpeg, Compression};
use mv_deck_camera_logic::sensor::{Sensor, Size, Step};
use static_cell::StaticCell;

esp_bootloader_esp_idf::esp_app_desc!();

/// Memory for one picture. There are two: one is filled while the other goes
/// to the computer.
const PICTURE: usize = 112 * 1024;
/// The clock that the register tables were recorded for.
const SENSOR_CLOCK: Rate = Rate::from_mhz(20);
/// The computer took nothing for this long: nobody looks any more.
const NOBODY: Duration = Duration::from_millis(3000);
/// No picture for this long: the sensor is started anew.
const SENSOR_STUCK: Duration = Duration::from_millis(2500);

const fn frame(size: Size, fps: &'static [u32]) -> Frame<'static> {
    let (w, h) = size.pixels();
    Frame::new(w, h, fps).with_max_frame_size(PICTURE as u32)
}

// What is promised; the sensor and full-speed USB decide what is reached.
static FRAMES: [Frame<'static>; 3] = [
    frame(Size::Small, &[Frame::interval_for_fps(15)]),
    frame(Size::Middle, &[Frame::interval_for_fps(8)]),
    frame(Size::Large, &[Frame::interval_for_fps(3)]),
];
static FORMATS: [Format<'static>; 1] = [Format::new(PixelFormat::Mjpeg, &FRAMES)];

#[panic_handler]
fn panic(_: &PanicInfo<'_>) -> ! {
    esp_hal::system::software_reset()
}

/// The clock that the USB library asks for. It wakes nobody: `block_on` asks
/// everybody again and again.
struct Clock;

impl embassy_time_driver::Driver for Clock {
    fn now(&self) -> u64 {
        Instant::now().duration_since_epoch().as_micros()
    }
    fn schedule_wake(&self, _: u64, _: &Waker) {}
}

embassy_time_driver::time_driver_impl!(static CLOCK: Clock = Clock);

async fn wait(time: Duration) {
    let begun = Instant::now();
    while begun.elapsed() < time {
        yield_now().await;
    }
}

/// `None` if it takes longer than `time`.
async fn within<T>(time: Duration, f: impl Future<Output = T>) -> Option<T> {
    match select(f, wait(time)).await {
        Either::First(x) => Some(x),
        Either::Second(()) => None,
    }
}

/// Where the two halves meet: the sensor fills, the USB side empties.
struct Desk {
    /// What the computer wants, while it reads.
    wanted: Cell<Option<Size>>,
    empty: RefCell<[Option<DmaRxBuf>; 2]>,
    /// The newest picture that nobody took, the length of its frame, and the
    /// size it was taken in.
    ready: RefCell<Option<(DmaRxBuf, usize, Size)>>,
}

impl Desk {
    fn give_back(&self, buffer: DmaRxBuf) {
        if let Some(place) = self.empty.borrow_mut().iter_mut().find(|p| p.is_none()) {
            *place = Some(buffer);
        }
    }

    /// An empty buffer, or the one with a picture that is outdated now.
    fn take_empty(&self) -> Option<DmaRxBuf> {
        let empty = self.empty.borrow_mut().iter_mut().find_map(Option::take);
        empty.or_else(|| self.ready.borrow_mut().take().map(|r| r.0))
    }
}

struct Bench<'d> {
    bus: I2c<'d, Blocking>,
    log: Uart<'d, Blocking>,
}

impl Bench<'_> {
    /// True if the sensor took everything. USB is served in between.
    async fn play(&mut self, sensor: Sensor, steps: impl Iterator<Item = Step>) -> bool {
        for step in steps {
            match step {
                Step::WaitMs(ms) => wait(Duration::from_millis(ms.into())).await,
                Step::Write { bytes, length } => {
                    if let Err(e) = self.bus.write(sensor.address(), &bytes[..length]) {
                        let _ = writeln!(self.log, "sensor: {bytes:02X?} refused, {e:?}\r");
                        return false;
                    }
                    yield_now().await;
                }
            }
        }
        true
    }
}

/// Takes pictures while somebody wants them.
async fn take_pictures(
    mut bench: Bench<'_>,
    sensor: Option<Sensor>,
    mut camera: Camera<'_, Async>,
    desk: &Desk,
) {
    let Some(sensor) = sensor else {
        return;
    };
    bench.play(sensor, sensor.sleep()).await;
    // The size that the sensor is set to, and its compression.
    let mut running: Option<(Size, Compression)> = None;
    let mut last = Instant::now();
    loop {
        let Some(size) = desk.wanted.get() else {
            if running.take().is_some() {
                bench.play(sensor, sensor.sleep()).await;
                let _ = writeln!(bench.log, "Nobody looks: the sensor sleeps.\r");
            }
            yield_now().await;
            continue;
        };
        if running.is_none_or(|r| r.0 != size) {
            if !bench.play(sensor, sensor.start(size)).await {
                wait(Duration::from_millis(500)).await;
                continue;
            }
            let _ = writeln!(bench.log, "Pictures of {:?}\r", size.pixels());
            running = Some((size, Compression::new(size.quality())));
            last = Instant::now();
        }
        if last.elapsed() > SENSOR_STUCK {
            let _ = writeln!(bench.log, "No picture: the sensor is started anew.\r");
            running = None;
            continue;
        }
        let Some(buffer) = desk.take_empty() else {
            yield_now().await;
            continue;
        };
        // From now to the end of the frame. The first is mostly half a frame.
        let mut transfer = match camera.receive(buffer) {
            Ok(t) => t,
            Err((e, c, b)) => {
                let _ = writeln!(bench.log, "receive: {e:?}\r");
                camera = c;
                desk.give_back(b);
                yield_now().await;
                continue;
            }
        };
        let end = within(SENSOR_STUCK, transfer.wait_for_dma_eof()).await;
        let buffer;
        (camera, buffer) = transfer.stop();
        let length = buffer.number_of_received_bytes().min(PICTURE);
        match end {
            Some(Ok(())) if jpeg(&buffer.as_slice()[..length]).is_some() => {
                last = Instant::now();
                let old = desk.ready.borrow_mut().replace((buffer, length, size));
                if let Some((old, ..)) = old {
                    desk.give_back(old);
                }
            }
            // The memory was full before the frame ended.
            Some(Err(_)) => {
                desk.give_back(buffer);
                let stronger = running.as_mut().and_then(|r| r.1.stronger());
                if let Some(quality) = stronger {
                    let _ = writeln!(bench.log, "Too large: compression {quality}\r");
                    bench.play(sensor, sensor.compress(quality)).await;
                }
            }
            _ => desk.give_back(buffer),
        }
    }
}

/// Sends pictures while the computer takes them.
async fn send_pictures<'d>(mut uvc: uvc::Camera<'d, embassy_usb_device::Driver<'d>>, desk: &Desk) {
    loop {
        let settings = uvc.wait_streaming().await;
        let size = Size::of(settings.frame.width, settings.frame.height);
        desk.wanted.set(size);
        let Some((buffer, length, taken)) = desk.ready.borrow_mut().take() else {
            yield_now().await;
            continue;
        };
        // One from before the computer asked for another size is dropped.
        let sent = match jpeg(&buffer.as_slice()[..length]) {
            Some(picture) if Some(taken) == size => {
                within(NOBODY, uvc.write_frame(picture)).await.is_some()
            }
            _ => true,
        };
        desk.give_back(buffer);
        if !sent {
            // A bulk stream has no end that the computer would announce. The
            // sensor rests until a part of a picture, marked as broken, is
            // taken: then somebody reads again.
            desk.wanted.set(None);
            let _ = uvc.start_frame().abort().await;
            // What was taken before the rest is old by now.
            if let Some((old, ..)) = desk.ready.borrow_mut().take() {
                desk.give_back(old);
            }
        }
    }
}

#[main]
fn start() -> ! {
    let p = esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::_160MHz));
    let log = Uart::new(p.UART0, UartConfig::default())
        .expect("UART0")
        .with_tx(p.GPIO43)
        .with_rx(p.GPIO44);
    let bus = I2c::new(
        p.I2C0,
        I2cConfig::default()
            .with_frequency(Rate::from_khz(100))
            // A bus that hangs must not keep the camera off USB.
            .with_software_timeout(SoftwareTimeout::Transaction(Duration::from_millis(20))),
    )
    .expect("I2C0")
    .with_sda(p.GPIO4)
    .with_scl(p.GPIO5);

    // The pins of the ESP32-S3-EYE, which the boards sold as ESP32-S3-CAM
    // share. Check B42 confirms them on this one.
    let config = CamConfig::default()
        .with_frequency(SENSOR_CLOCK)
        .with_eof_mode(EofMode::VsyncSignal)
        .with_vsync_filter_threshold(VsyncFilterThreshold::Four);
    let camera = Camera::new(LcdCam::new(p.LCD_CAM).cam, p.DMA_CH0, config)
        .expect("camera")
        .with_master_clock(p.GPIO15)
        .with_pixel_clock(p.GPIO13)
        .with_vsync(p.GPIO6)
        .with_h_enable(p.GPIO7)
        .with_data0(p.GPIO11)
        .with_data1(p.GPIO9)
        .with_data2(p.GPIO8)
        .with_data3(p.GPIO10)
        .with_data4(p.GPIO12)
        .with_data5(p.GPIO18)
        .with_data6(p.GPIO17)
        .with_data7(p.GPIO16)
        .into_async();

    let mut bench = Bench { bus, log };
    // The sensor answers only after it has had its clock for a while.
    block_on(wait(Duration::from_millis(50)));
    let sensor = Sensor::find(&mut bench.bus);
    let name = sensor.map_or("MV-DECK Camera, no sensor", Sensor::name);
    let _ = writeln!(bench.log, "{name}\r");

    static RECEIVED: StaticCell<[u8; 256]> = StaticCell::new();
    let usb = Usb::new_fs(p.USB_FS, p.GPIO20, p.GPIO19);
    let driver = embassy_usb_device::Driver::new(
        usb,
        RECEIVED.init([0; 256]),
        embassy_usb_device::Config::default(),
    );
    // A test number of pid.codes, for a device that is not sold. The panel
    // has 0x0001.
    let mut config = embassy_usb::Config::new(0x1209, 0x0002);
    config.manufacturer = Some("MV-DECK ZERO");
    config.product = Some(name);
    config.max_power = 400;
    static CONFIGURATION: StaticCell<[u8; 512]> = StaticCell::new();
    static BOS: StaticCell<[u8; 64]> = StaticCell::new();
    static CONTROL: StaticCell<[u8; 128]> = StaticCell::new();
    static STATE: StaticCell<uvc::State<'static>> = StaticCell::new();
    let mut builder = Builder::new(
        driver,
        config,
        CONFIGURATION.init([0; 512]),
        BOS.init([0; 64]),
        &mut [],
        CONTROL.init([0; 128]),
    );
    let uvc = uvc::Camera::new(
        &mut builder,
        STATE.init(uvc::State::new()),
        uvc::Config::bulk(&FORMATS, UsbDeviceSpeed::Full),
    );
    let mut usb = builder.build();

    let desk = Desk {
        wanted: Cell::new(None),
        empty: RefCell::new([
            Some(dma_rx_buffer!(PICTURE).expect("memory")),
            Some(dma_rx_buffer!(PICTURE).expect("memory")),
        ]),
        ready: RefCell::new(None),
    };
    block_on(join3(
        usb.run(),
        send_pictures(uvc, &desk),
        take_pictures(bench, sensor, camera, &desk),
    ));
    unreachable!()
}
