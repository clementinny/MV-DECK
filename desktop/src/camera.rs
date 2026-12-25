//! The deck's camera: any USB camera that Linux knows, normally the
//! ESP32-S3-CAM in the second hub.
//!
//! `ffmpeg` reads the camera and writes plain pictures, so nothing here has
//! to decode what a USB device sends. It runs only while somebody looks at
//! the camera's page. No picture leaves the memory unless it is saved.
use crate::i18n::t as tr;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Width and height of a picture. The camera is asked for this size, and what
/// comes in another is fitted into it.
pub type Size = [usize; 2];
/// Quick, and always possible over a full-speed USB port.
pub const PLAIN: Size = [640, 480];
/// Few pictures a second, but a solder joint stays sharp when enlarged. The
/// largest that the deck's own module can do.
pub const DETAILED: Size = [1600, 1200];
/// Of the invented picture.
const W: usize = PLAIN[0];
const H: usize = PLAIN[1];
/// Between two looks for cameras, and before a camera is tried again.
const LOOK_EVERY: Duration = Duration::from_secs(2);
/// A picture older than this is not live any more.
const STALE: Duration = Duration::from_secs(2);
/// The first picture may take this long.
const PATIENCE: Duration = Duration::from_secs(6);
pub const ZOOMS: [f32; 6] = [1.0, 1.5, 2.0, 3.0, 4.0, 6.0];
const DEVICES: &str = "/sys/class/video4linux";

/// One picture, three bytes for each point.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub rgb: Vec<u8>,
    pub size: Size,
    pub taken: Instant,
    pub example: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub name: String,
    pub device: PathBuf,
}

/// Cameras on USB. The deck's processor has a dozen video devices of its own,
/// none of them a camera, and every USB camera has a second one without
/// pictures (index 1).
fn find(devices: &Path) -> Vec<Found> {
    let read = |p: PathBuf| std::fs::read_to_string(p).unwrap_or_default();
    let mut all: Vec<(u32, Found)> = std::fs::read_dir(devices)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let file = e.file_name().into_string().ok()?;
            let number = file.strip_prefix("video")?.parse().ok()?;
            let usb = std::fs::canonicalize(e.path().join("device"))
                .is_ok_and(|p| p.iter().any(|d| d.to_string_lossy().starts_with("usb")));
            let first = read(e.path().join("index")).trim() == "0";
            // The name comes from the device itself.
            let name: String = read(e.path().join("name"))
                .chars()
                .filter(|c| !c.is_control())
                .take(40)
                .collect();
            (usb && first).then(|| {
                let device = Path::new("/dev").join(file);
                (number, Found { name, device })
            })
        })
        .collect();
    all.sort_by_key(|x| x.0);
    all.into_iter().map(|x| x.1).collect()
}

/// What ffmpeg is asked to do with this input.
fn arguments(input: &[&str], [w, h]: Size) -> Vec<String> {
    let fit = format!(
        "scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2"
    );
    ["-v", "error", "-nostdin", "-fflags", "nobuffer"]
        .iter()
        .chain(input)
        .chain(&["-an", "-vf", &fit, "-fps_mode", "passthrough"])
        .chain(&["-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
        .map(|s| (*s).to_owned())
        .collect()
}

#[derive(Default)]
struct Shared {
    newest: Option<Picture>,
    /// The last thing ffmpeg complained about.
    said: String,
    ended: bool,
}

struct Stream {
    child: Child,
    shared: Arc<Mutex<Shared>>,
    threads: Vec<JoinHandle<()>>,
    begun: Instant,
}

fn open(m: &Mutex<Shared>) -> std::sync::MutexGuard<'_, Shared> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Stream {
    fn start(program: &str, args: &[String], size: Size) -> std::io::Result<Self> {
        let mut child = Command::new(program)
            .args(args)
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let shared = Arc::new(Mutex::new(Shared::default()));
        let mut threads = Vec::new();
        if let Some(mut out) = child.stdout.take() {
            let shared = Arc::clone(&shared);
            threads.push(std::thread::spawn(move || {
                let bytes = size[0] * size[1] * 3;
                let mut rgb = vec![0u8; bytes];
                while out.read_exact(&mut rgb).is_ok() {
                    let next = Picture {
                        rgb,
                        size,
                        taken: Instant::now(),
                        example: false,
                    };
                    // The one nobody fetched gives its memory back.
                    rgb = match open(&shared).newest.replace(next) {
                        Some(old) => old.rgb,
                        None => vec![0u8; bytes],
                    };
                }
                open(&shared).ended = true;
            }));
        }
        if let Some(err) = child.stderr.take() {
            let shared = Arc::clone(&shared);
            threads.push(std::thread::spawn(move || {
                // Read to the end, or a full pipe would stop the pictures.
                let mut lines = BufReader::new(err);
                let mut line = Vec::new();
                while matches!(lines.by_ref().take(4096).read_until(b'\n', &mut line), Ok(n) if n > 0)
                {
                    let text = String::from_utf8_lossy(&line).trim().to_owned();
                    if !text.is_empty() {
                        open(&shared).said = text;
                    }
                    line.clear();
                }
            }));
        }
        Ok(Self {
            child,
            shared,
            threads,
            begun: Instant::now(),
        })
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// Nobody looks.
    Off,
    NoCamera,
    Starting,
    Live,
    /// It was live and nothing comes any more.
    Silent,
    Failed(String),
    Example,
}

pub struct Camera {
    pub found: Vec<Found>,
    /// The chosen camera's place in `found`.
    pub chosen: usize,
    pub example: bool,
    /// The picture stands still.
    pub held: bool,
    /// [`DETAILED`] pictures instead of [`PLAIN`] ones.
    pub detailed: bool,
    pub picture: Option<Picture>,
    /// Counts the pictures shown, for the drawing.
    pub count: u64,
    /// Index into [`ZOOMS`].
    pub zoom: usize,
    /// The middle of what is shown, 0 to 1 of the turned picture.
    pub middle: [f32; 2],
    /// Quarter turns clockwise.
    pub turn: u8,
    stream: Option<Stream>,
    failure: Option<String>,
    looked: Option<Instant>,
    drawn: Option<Instant>,
    program: &'static str,
    devices: &'static str,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            found: Vec::new(),
            chosen: 0,
            example: false,
            held: false,
            detailed: false,
            picture: None,
            count: 0,
            zoom: 0,
            middle: [0.5; 2],
            turn: 0,
            stream: None,
            failure: None,
            looked: None,
            drawn: None,
            program: "ffmpeg",
            devices: DEVICES,
        }
    }
}

/// ffmpeg's complaint in the person's words.
fn explain(said: &str) -> String {
    if said.contains("Permission denied") {
        tr("Linux does not let this user read the camera. Add the user to the group video.").into()
    } else if said.contains("Device or resource busy") {
        tr("Another program uses the camera.").into()
    } else if said.is_empty() {
        tr("The camera stopped without a reason.").into()
    } else {
        let said: String = said.chars().take(160).collect();
        crate::tf!("The camera cannot be read: {}", said)
    }
}

impl Camera {
    /// Called while somebody looks.
    pub fn poll(&mut self, now: Instant) {
        if self.example {
            let due = self
                .drawn
                .is_none_or(|d| now.saturating_duration_since(d).as_millis() >= 60);
            if due && !self.held {
                self.drawn = Some(now);
                self.show(example(self.count));
            }
            return;
        }
        let ended = self.stream.as_ref().and_then(|s| {
            let s = open(&s.shared);
            s.ended.then(|| explain(&s.said))
        });
        if let Some(why) = ended {
            self.stream = None;
            self.failure = Some(why);
            self.looked = Some(now);
        }
        let due = self
            .looked
            .is_none_or(|t| now.saturating_duration_since(t) >= LOOK_EVERY);
        if self.stream.is_none() && due {
            self.looked = Some(now);
            self.found = find(Path::new(self.devices));
            self.chosen = self.chosen.min(self.found.len().saturating_sub(1));
            match self.found.get(self.chosen) {
                Some(f) => {
                    let device = f.device.to_string_lossy().into_owned();
                    let [w, h] = self.size();
                    let size = format!("{w}x{h}");
                    self.start(&["-f", "v4l2", "-video_size", &size, "-i", &device]);
                }
                None => self.failure = None,
            }
        }
        if self.held {
            return;
        }
        let next = self
            .stream
            .as_ref()
            .and_then(|s| open(&s.shared).newest.take());
        if let Some(p) = next {
            self.failure = None;
            self.show(p);
        }
    }

    fn start(&mut self, input: &[&str]) {
        match Stream::start(self.program, &arguments(input, self.size()), self.size()) {
            Ok(s) => self.stream = Some(s),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.failure = Some(tr("The program ffmpeg is not installed.").into());
            }
            Err(e) => self.failure = Some(e.to_string()),
        }
    }

    fn show(&mut self, p: Picture) {
        self.picture = Some(p);
        self.count += 1;
    }

    /// Nobody looks any more: the camera is let go, and its last picture is
    /// forgotten.
    pub fn stop(&mut self) {
        if self.stream.is_some() || self.picture.is_some() {
            self.stream = None;
            self.picture = None;
            self.held = false;
        }
        self.looked = None;
        self.failure = None;
    }

    pub fn state(&self, now: Instant) -> State {
        if self.example {
            return State::Example;
        }
        let fresh = |t: Instant, d| now.saturating_duration_since(t) < d;
        match (&self.stream, &self.failure, &self.picture) {
            (Some(_), _, Some(p)) if self.held || fresh(p.taken, STALE) => State::Live,
            (Some(s), ..) if fresh(s.begun, PATIENCE) => State::Starting,
            (Some(_), ..) => State::Silent,
            (None, Some(why), _) => State::Failed(why.clone()),
            (None, None, _) if self.looked.is_none() => State::Off,
            (None, None, _) => State::NoCamera,
        }
    }

    pub fn show_example(&mut self, on: bool) {
        self.stop();
        self.example = on;
    }

    pub fn next(&mut self) {
        if self.found.len() > 1 {
            let next = (self.chosen + 1) % self.found.len();
            self.stop();
            self.chosen = next;
        }
    }

    fn size(&self) -> Size {
        if self.detailed {
            DETAILED
        } else {
            PLAIN
        }
    }

    /// The camera begins anew in the other size. The last picture stays until
    /// the first new one.
    pub fn detail(&mut self) {
        self.detailed = !self.detailed;
        self.held = false;
        self.stream = None;
        self.looked = None;
    }

    pub fn hold(&mut self) {
        self.held = !self.held && self.picture.is_some();
    }

    pub fn zoom_by(&mut self, steps: i32) {
        let z = self.zoom as i32;
        self.zoom_to(z.saturating_add(steps).clamp(0, ZOOMS.len() as i32 - 1) as usize);
    }

    pub fn zoom_to(&mut self, zoom: usize) {
        self.zoom = zoom.min(ZOOMS.len() - 1);
        self.move_by([0.0; 2]);
    }

    /// Move the part shown, in parts of the whole picture, and never past
    /// its edge.
    pub fn move_by(&mut self, d: [f32; 2]) {
        let half = 0.5 / ZOOMS[self.zoom];
        for (m, d) in self.middle.iter_mut().zip(d) {
            *m = (*m + d).clamp(half, 1.0 - half);
        }
    }

    /// The four corners of what is shown, as places in the camera's own
    /// picture: top left, top right, bottom right, bottom left.
    pub fn corners(&self) -> [[f32; 2]; 4] {
        let half = 0.5 / ZOOMS[self.zoom];
        let [x, y] = self.middle;
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .map(|(a, b)| turned_back([x + a * half, y + b * half], self.turn))
    }

    /// The whole picture as a PNG file, turned as it is shown.
    pub fn png(&self) -> Option<Result<Vec<u8>, String>> {
        use eframe::icon_data::IconDataExt;
        let p = self.picture.as_ref()?;
        let sideways = self.turn % 2 == 1;
        let [pw, ph] = p.size;
        let (w, h) = if sideways { (ph, pw) } else { (pw, ph) };
        let mut rgba = Vec::with_capacity(pw * ph * 4);
        for y in 0..h {
            for x in 0..w {
                let at = [(x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32];
                let [u, v] = turned_back(at, self.turn);
                let k = ((v * ph as f32) as usize * pw + (u * pw as f32) as usize) * 3;
                rgba.extend_from_slice(&p.rgb[k..k + 3]);
                rgba.push(255);
            }
        }
        let icon = egui::IconData {
            rgba,
            width: w as u32,
            height: h as u32,
        };
        Some(icon.to_png_bytes())
    }
}

/// A place in the turned picture, in the picture as the camera sent it.
fn turned_back([x, y]: [f32; 2], turn: u8) -> [f32; 2] {
    match turn % 4 {
        0 => [x, y],
        1 => [y, 1.0 - x],
        2 => [1.0 - x, 1.0 - y],
        _ => [1.0 - y, x],
    }
}

/// An invented picture for the simulator: a circuit board with a chip whose
/// light blinks and a finger's shadow that moves.
fn example(count: u64) -> Picture {
    let mut rgb = vec![0u8; W * H * 3];
    let shadow = 320.0 + 210.0 * (count as f32 / 40.0).sin();
    for (k, c) in rgb.as_chunks_mut::<3>().0.iter_mut().enumerate() {
        let (x, y) = ((k % W) as i32, (k / W) as i32);
        let within = |x0: i32, y0: i32, w: i32, h: i32| {
            (x0..x0 + w).contains(&x) && (y0..y0 + h).contains(&y)
        };
        let mut color = [24, 74, 58];
        // Tracks from the pins to the edge.
        if (x % 40 < 5) && !(130..350).contains(&y) {
            color = [36, 104, 80];
        }
        // Pins and their pads.
        if (180..460).contains(&x) && (x - 180) % 28 < 12 {
            if within(180, 128, 280, 26) || within(180, 326, 280, 26) {
                color = [186, 160, 96];
            }
            if within(180, 140, 280, 20) || within(180, 320, 280, 20) {
                color = [176, 180, 182];
            }
        }
        if within(170, 160, 300, 160) {
            color = [26, 28, 30];
            let (dx, dy) = (x - 196, y - 292);
            if dx * dx + dy * dy < 90 {
                color = [58, 61, 63];
            }
        }
        // A light beside it.
        if within(520, 216, 44, 26) {
            let on = (count / 16).is_multiple_of(2);
            color = if on { [236, 120, 92] } else { [92, 44, 38] };
        }
        let dark = 1.0 - 0.35 * (1.0 - ((x as f32 - shadow).abs() / 90.0).min(1.0));
        // Grain, as from a small sensor.
        let grain = ((k as u64)
            .wrapping_mul(2_654_435_761)
            .wrapping_add(count.wrapping_mul(40_503))
            >> 13)
            % 9;
        for (out, v) in c.iter_mut().zip(color) {
            *out = (v as f32 * dark + grain as f32) as u8;
        }
    }
    Picture {
        rgb,
        size: PLAIN,
        taken: Instant::now(),
        example: true,
    }
}

#[cfg(test)]
impl Camera {
    pub fn with(program: &'static str, devices: &'static str) -> Self {
        Self {
            program,
            devices,
            ..Self::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(p: &Picture, x: usize, y: usize) -> [u8; 3] {
        let k = (y * W + x) * 3;
        [p.rgb[k], p.rgb[k + 1], p.rgb[k + 2]]
    }

    #[cfg(unix)]
    fn leak(p: &Path) -> &'static str {
        Box::leak(p.to_string_lossy().into_owned().into_boxed_str())
    }

    #[cfg(unix)]
    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mvdeck-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// As in /sys: the processor's own video devices, and a USB camera with
    /// its second device.
    #[cfg(unix)]
    fn devices(dir: &Path, camera: &str) -> PathBuf {
        let class = dir.join("class");
        for (n, bus, index, name) in [
            (0, "platform/rkvdec", "0", "rockchip-vdec"),
            (10, "platform/xhci/usb1/1-1/1-1.4.1", "0", camera),
            (11, "platform/xhci/usb1/1-1/1-1.4.1", "1", camera),
        ] {
            let real = dir.join("devices").join(bus);
            let v = class.join(format!("video{n}"));
            std::fs::create_dir_all(&real).unwrap();
            std::fs::create_dir_all(&v).unwrap();
            std::os::unix::fs::symlink(&real, v.join("device")).unwrap();
            std::fs::write(v.join("index"), format!("{index}\n")).unwrap();
            std::fs::write(v.join("name"), format!("{name}\n")).unwrap();
        }
        class
    }

    #[cfg(unix)]
    fn program(dir: &Path, script: &str) -> &'static str {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.join("camera.sh");
        std::fs::write(&p, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        leak(&p)
    }

    fn until(c: &mut Camera, done: impl Fn(&Camera) -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !done(c) {
            assert!(Instant::now() < end, "{:?}", c.state(Instant::now()));
            c.poll(Instant::now());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[cfg(unix)]
    #[test]
    fn only_usb_cameras_are_offered() {
        let dir = folder("camera-list");
        let class = devices(&dir, "MV-DECK\u{1b}[31m camera");
        let found = find(&class);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].device, Path::new("/dev/video10"));
        assert_eq!(found[0].name, "MV-DECK[31m camera");
        assert!(find(&dir.join("nothing")).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn pictures_arrive_and_the_program_is_stopped() {
        let dir = folder("camera-stream");
        let class = devices(&dir, "Cam");
        // Much complaint first: it must not stop the pictures.
        let run = program(
            &dir,
            "echo $$ > \"${0%/*}/pid\"; echo \"$@\" > \"${0%/*}/args\"\n\
             head -c 300000 /dev/zero | tr '\\0' 'x' >&2; echo >&2\n\
             head -c 921600 /dev/zero | tr '\\0' 'a'\n\
             head -c 921600 /dev/zero | tr '\\0' 'b'\n\
             case \"$*\" in *1600x1200*) head -c 5760000 /dev/zero;; esac\nexec sleep 60",
        );
        let mut c = Camera::with(run, leak(&class));
        assert_eq!(c.state(Instant::now()), State::Off);
        until(&mut c, |c| {
            c.picture.as_ref().is_some_and(|p| p.rgb[0] == b'b')
        });
        assert_eq!(c.state(Instant::now()), State::Live);
        let args = std::fs::read_to_string(dir.join("args")).unwrap();
        assert!(args.contains("-video_size 640x480 -i /dev/video10 -an"));
        let later = Instant::now() + Duration::from_secs(20);
        assert_eq!(c.state(later), State::Silent);
        // In detail the camera begins anew, and larger pictures come.
        c.detail();
        assert!(c.picture.is_some(), "the last one stays meanwhile");
        until(&mut c, |c| {
            c.picture.as_ref().is_some_and(|p| p.size == DETAILED)
        });
        let args = std::fs::read_to_string(dir.join("args")).unwrap();
        assert!(args.contains("-video_size 1600x1200 ") && args.contains("pad=1600:1200:"));
        assert_eq!(
            c.png().unwrap().unwrap()[16..24],
            [0, 0, 6, 64, 0, 0, 4, 176]
        );
        // Held, the same picture stays.
        c.hold();
        assert_eq!(c.state(later), State::Live);
        c.stop();
        assert!(c.picture.is_none() && !c.held);
        let pid = std::fs::read_to_string(dir.join("pid")).unwrap();
        let alive = Path::new("/proc").join(pid.trim());
        assert!(!alive.exists() || !Path::new("/proc/self").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_camera_that_fails_says_why_and_is_tried_again() {
        let dir = folder("camera-fails");
        let class = leak(&devices(&dir, "Cam"));
        let run = program(
            &dir,
            "echo x >> \"${0%/*}/runs\"; echo '/dev/video10: Permission denied' >&2; exit 1",
        );
        let mut c = Camera::with(run, class);
        until(&mut c, |c| {
            matches!(c.state(Instant::now()), State::Failed(_))
        });
        let State::Failed(why) = c.state(Instant::now()) else {
            unreachable!()
        };
        assert!(why.contains("group video"), "{why}");
        let runs = || std::fs::read_to_string(dir.join("runs")).unwrap().len() / 2;
        c.poll(Instant::now());
        assert_eq!(runs(), 1, "not at once");
        c.poll(Instant::now() + LOOK_EVERY);
        until(&mut c, |c| {
            matches!(c.state(Instant::now()), State::Failed(_))
        });
        assert_eq!(runs(), 2);
        let mut c = Camera::with("/nonexistent/ffmpeg", class);
        c.poll(Instant::now());
        assert!(matches!(c.state(Instant::now()), State::Failed(w) if w.contains("ffmpeg")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The real program with a picture of its own, where it is installed.
    #[test]
    fn ffmpeg_understands_what_it_is_asked() {
        if Command::new("ffmpeg").arg("-version").output().is_err() {
            return;
        }
        let mut c = Camera::with("ffmpeg", "/nonexistent");
        c.poll(Instant::now());
        assert_eq!(c.state(Instant::now()), State::NoCamera);
        // Wide pictures get bars above and below.
        c.start(&[
            "-re",
            "-f",
            "lavfi",
            "-i",
            "color=red:size=1280x720:rate=20",
        ]);
        until(&mut c, |c| c.picture.is_some());
        let p = c.picture.as_ref().unwrap();
        assert!(pixel(p, 320, 20).iter().all(|v| *v < 20));
        let [r, g, b] = pixel(p, 320, 240);
        assert!(r > 230 && g < 25 && b < 25, "{r} {g} {b}");
    }

    #[test]
    fn a_turned_picture_is_saved_as_it_is_shown() {
        let mut c = Camera::default();
        c.show_example(true);
        c.poll(Instant::now());
        let p = c.picture.as_mut().unwrap();
        p.rgb.fill(0);
        // White in the camera's top left corner.
        p.rgb[..3].fill(255);
        for (turn, size, at) in [
            (0, (640, 480), 0),
            (1, (480, 640), 479),
            (2, (640, 480), 640 * 480 - 1),
            (3, (480, 640), 480 * 639),
        ] {
            c.turn = turn;
            let png = c.png().unwrap().unwrap();
            let back = eframe::icon_data::from_png_bytes(&png).unwrap();
            assert_eq!((back.width, back.height), size);
            let white = back.rgba.chunks(4).position(|p| p[0] == 255);
            assert_eq!(white, Some(at), "turn {turn}");
        }
        // Shown: the camera's top left corner is at the top right.
        c.turn = 1;
        assert_eq!(c.corners()[1], [0.0, 0.0]);
    }

    #[test]
    fn the_part_shown_stays_inside_the_picture() {
        let mut c = Camera::default();
        c.move_by([0.3, 0.3]);
        assert_eq!(c.middle, [0.5; 2], "nothing to move at 1×");
        c.zoom_by(2);
        assert_eq!(ZOOMS[c.zoom], 2.0);
        c.move_by([9.0, -9.0]);
        assert_eq!(c.middle, [0.75, 0.25]);
        assert_eq!(c.corners()[0], [0.5, 0.0]);
        c.zoom_by(-50);
        assert_eq!((c.zoom, c.middle), (0, [0.5; 2]));
        c.zoom_by(i32::MAX);
        assert_eq!(c.zoom, ZOOMS.len() - 1);
    }
}
