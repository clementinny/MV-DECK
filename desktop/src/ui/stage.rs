//! What the launcher's stage shows for each application: figures and traces
//! the shell already holds, or the reason there are none.
use super::{generator, home::Art, home::Stage, Shell};
use crate::i18n::t as tr;
use crate::live::Live;
use crate::model::View;
use crate::theme::*;
use egui::{pos2, Pos2};
use mv_deck::protocol::{capability, channel, field, subsystem, Unit};

/// Time shown by a live trace.
const SPAN_US: u64 = 20_000_000;

/// Scale `(time, value)` points of the last [`SPAN_US`] before `now` into the
/// unit square. A flat trace is drawn at mid height, unless `from_zero` puts
/// 0 at the foot, for an output that can be off.
fn scale(
    points: impl Iterator<Item = (u64, i32)>,
    now: u64,
    floor_span: f64,
    from_zero: bool,
) -> Vec<Pos2> {
    let start = now.saturating_sub(SPAN_US);
    let pts: Vec<(u64, f64)> = points
        .filter(|(t, _)| *t >= start && *t <= now)
        .map(|(t, v)| (t, f64::from(v)))
        .collect();
    let lo = pts.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    let hi = pts.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
    let lo = if from_zero { lo.min(0.0) } else { lo };
    let mid = if from_zero {
        lo + (hi - lo).max(floor_span) / 2.0
    } else {
        (lo + hi) / 2.0
    };
    let span = (hi - lo).max(floor_span);
    // The window always ends at `now`, even before it has filled.
    let origin = now as f64 - SPAN_US as f64;
    pts.iter()
        .map(|(t, v)| {
            pos2(
                ((*t as f64 - origin) / SPAN_US as f64) as f32,
                (0.5 + (v - mid) / span * 0.9) as f32,
            )
        })
        .collect()
}

fn empty(why: &str) -> Stage {
    Stage {
        seam: String::new(),
        value: None,
        color: TEXT,
        art: Art::NoSignal(why.to_owned()),
    }
}

impl Shell {
    pub(crate) fn stage(&self, view: View) -> Stage {
        Stage {
            seam: self.seam(),
            ..self.stage_art(view)
        }
    }

    /// The main link's identity and counters, or that there is none.
    fn seam(&self) -> String {
        let l = &self.live;
        let Some(e) = l.session.epoch().filter(|_| l.running()) else {
            return tr("NO LINK").to_owned();
        };
        let s = &l.session.stats;
        crate::tf!(
            "BOOT {}  /  {} FRAMES  /  CRC {}  /  FRAMING {}  /  LOST {}  /  {} KB",
            format!("{:08X}", e.boot_id),
            s.frames,
            s.crc_errors,
            s.framing_errors,
            s.lost_frames,
            l.bytes / 1024
        )
    }

    fn stage_art(&self, view: View) -> Stage {
        let any = self.links().any(Live::running);
        let none =
            tr("No controller is streaming. Open Sources to connect one or start the simulator.");
        let sensor = |link: &Live, ch: u8, unit: Unit, floor: f64, color| {
            let now = link.now_us();
            link.devices.sensor(ch, unit).map(|s| Art::Trace {
                pts: scale(
                    s.points
                        .iter()
                        .filter(|p| p.valid)
                        .map(|p| (p.t_us, p.value)),
                    now,
                    floor,
                    ch == channel::DC_VOLTAGE,
                ),
                missed: Vec::new(),
                color,
            })
        };
        match view {
            View::Dashboard => {
                let c = &self.app.capture;
                let (Some(a), Some(b)) = (c.samples.first(), c.samples.last()) else {
                    return empty(tr("No capture is loaded."));
                };
                let (t0, span) = (f64::from(a.ms), f64::from((b.ms - a.ms).max(1)));
                let lo = c.samples.iter().map(|s| s.mv).min().unwrap_or(0);
                let hi = c.samples.iter().map(|s| s.mv).max().unwrap_or(1);
                let x = |ms: u32| ((f64::from(ms) - t0) / span) as f32;
                Stage {
                    seam: String::new(),
                    value: Some((c.total.missed.to_string(), tr("missed").into())),
                    color: if c.total.missed > 0 { ORANGE } else { MINT },
                    art: Art::Trace {
                        pts: c
                            .samples
                            .iter()
                            .map(|s| {
                                pos2(
                                    x(s.ms),
                                    f32::from(s.mv - lo) / f32::from((hi - lo).max(1)) * 0.95,
                                )
                            })
                            .collect(),
                        missed: c
                            .analysis
                            .runs
                            .iter()
                            .map(|r| (x(r.start_ms), x(r.end_ms)))
                            .collect(),
                        color: MINT,
                    },
                }
            }
            View::Bench => {
                use crate::bench::{Verdict, CHECKS};
                let b = &self.bench;
                Stage {
                    seam: String::new(),
                    value: Some((
                        b.count(Verdict::Pass).to_string(),
                        crate::tf!("of {} passed", CHECKS.len()),
                    )),
                    color: TEXT,
                    art: Art::Blocks(
                        CHECKS
                            .iter()
                            .zip(&b.entries)
                            .map(|(c, e)| {
                                let color = match e.verdict {
                                    Verdict::Untested => None,
                                    v => Some(super::bench::verdict_color(v)),
                                };
                                (c.id.to_owned(), color)
                            })
                            .collect(),
                    ),
                }
            }
            View::Live => {
                if !self.live.running() {
                    return empty(none);
                }
                let r = &self.live.recorder;
                let now = self.live.now_us();
                Stage {
                    seam: String::new(),
                    value: r
                        .supply
                        .last()
                        .filter(|p| p.valid)
                        .map(|p| (format!("{:.3}", f64::from(p.value) / 1e6), "V".into())),
                    color: TEXT,
                    art: Art::Trace {
                        pts: scale(
                            r.supply
                                .iter()
                                .filter(|p| p.valid)
                                .map(|p| (p.t_us, p.value)),
                            now,
                            60_000.0,
                            false,
                        ),
                        missed: Vec::new(),
                        color: MINT,
                    },
                }
            }
            View::Supply => {
                let link = self.link_for(capability::DC_SUPPLY);
                if !any {
                    return empty(none);
                }
                let Some(art) = sensor(
                    link,
                    channel::DC_VOLTAGE,
                    Unit::Microvolt,
                    1_000_000.0,
                    MINT,
                ) else {
                    return empty(tr("The connected controller does not report a DC supply."));
                };
                let value = link
                    .devices
                    .sensor(channel::DC_VOLTAGE, Unit::Microvolt)
                    .and_then(|s| s.last_valid())
                    .map(|p| (format!("{:.2}", f64::from(p.value) / 1e6), "V".into()));
                Stage {
                    seam: String::new(),
                    value,
                    color: TEXT,
                    art,
                }
            }
            View::Sensors => {
                if !any {
                    return empty(none);
                }
                let link = &self.live;
                let Some(art) = sensor(link, channel::TEMPERATURE, Unit::MilliCelsius, 500.0, CYAN)
                else {
                    return empty(tr("The connected controller reports no temperature."));
                };
                let value = link
                    .devices
                    .sensor(channel::TEMPERATURE, Unit::MilliCelsius)
                    .and_then(|s| s.last_valid())
                    .map(|p| (format!("{:.1}", f64::from(p.value) / 1000.0), "°C".into()));
                Stage {
                    seam: String::new(),
                    value,
                    color: TEXT,
                    art,
                }
            }
            View::Generator => {
                let link = self.link_for(capability::GENERATOR);
                if !any {
                    return empty(none);
                }
                let get = |f| link.devices.value(subsystem::GENERATOR, f);
                let (Some(w), Some(f)) = (
                    get(field::generator::WAVEFORM),
                    get(field::generator::FREQUENCY),
                ) else {
                    return empty(tr("The connected controller does not report a generator."));
                };
                let on = get(field::generator::OUTPUT) == Some(1);
                let text = generator::freq(f);
                let (value, unit) = text.split_once(' ').unwrap_or((&text, ""));
                let n = 240;
                Stage {
                    seam: String::new(),
                    value: Some((value.to_owned(), unit.to_owned())),
                    color: if on { MINT } else { MUTED },
                    art: Art::Trace {
                        pts: (0..=n)
                            .map(|i| {
                                let x = i as f32 / n as f32;
                                let y = generator::shape(w, (x * 3.0).fract());
                                pos2(x, 0.5 + y * 0.45)
                            })
                            .collect(),
                        missed: Vec::new(),
                        color: if on { MINT } else { FAINT },
                    },
                }
            }
            View::Meter => {
                let link = self.link_for(capability::MULTIMETER);
                if !any {
                    return empty(none);
                }
                if !link.devices.has(capability::MULTIMETER) {
                    return empty(tr("The connected controller does not report a multimeter."));
                }
                let f = link
                    .devices
                    .value(subsystem::MULTIMETER, field::meter::FUNCTION)
                    .unwrap_or(0);
                let Some(unit) = mv_deck::meter::unit(f) else {
                    return empty(tr("The multimeter is off. Open it and choose a function."));
                };
                let value = self.meter.stats.shown().map(|r| {
                    if r.quality == mv_deck::protocol::Quality::Valid {
                        let (v, u) = mv_deck::meter::format(unit, r.value);
                        (v, u.to_owned())
                    } else {
                        (
                            tr(super::meter::outside(&link.devices, f)).to_owned(),
                            String::new(),
                        )
                    }
                });
                Stage {
                    seam: String::new(),
                    value,
                    color: TEXT,
                    art: sensor(link, channel::METER, unit, 1.0, MINT)
                        .unwrap_or_else(|| Art::Rows(Vec::new())),
                }
            }
            View::Lights => {
                let w = self.prefs.settings.lights;
                Stage {
                    seam: tr("BRIGHTNESS").into(),
                    value: Some((w.brightness.to_string(), "%".into())),
                    color: TEXT,
                    art: Art::Rows(vec![
                        (tr("Effect").to_owned(), super::lights::name(w).to_owned()),
                        (tr("Speed").to_owned(), format!("{} / 10", w.speed)),
                    ]),
                }
            }
            View::Camera => empty(tr("The camera is on only while its page is open.")),
            View::Screen => {
                let s = &self.prefs.settings;
                let after = |m: u16| match m {
                    0 => tr("Never").to_owned(),
                    m => format!("{m} min"),
                };
                Stage {
                    seam: tr("BRIGHTNESS").into(),
                    value: Some((s.screen_percent.to_string(), "%".into())),
                    color: TEXT,
                    art: Art::Rows(vec![
                        (tr("Darker after").to_owned(), after(s.screen_darker_after)),
                        (tr("Off after").to_owned(), after(s.screen_off_after)),
                    ]),
                }
            }
            View::Lock => {
                let set = self.lock.is_set();
                let word = if set { tr("PIN SET") } else { tr("NO PIN") };
                Stage {
                    seam: word.into(),
                    value: None,
                    color: TEXT,
                    art: Art::Rows(vec![(
                        tr("Locks by itself").to_owned(),
                        match self.prefs.settings.lock_after {
                            _ if !set => "—".into(),
                            0 => tr("Never").into(),
                            m => format!("{m} min"),
                        },
                    )]),
                }
            }
            View::CalBook => {
                let book = &self.calbook.book;
                if book.is_empty() {
                    return empty(tr("Nothing calibrated yet"));
                }
                let row = |i: &mv_deck::calbook::Item| {
                    let last = book.latest(*i).map(|e| crate::bench::utc(e.at));
                    let last = last.map_or_else(|| "—".into(), |d| d[..10].to_owned());
                    (super::calbook::item_name(*i), last)
                };
                Stage {
                    seam: tr("CALIBRATED SO FAR").into(),
                    value: None,
                    color: TEXT,
                    art: Art::Rows(book.items().iter().take(5).map(row).collect()),
                }
            }
            View::Wifi => {
                let all = self.wifi.networks();
                let Some(n) = all.first() else {
                    return empty(match &self.wifi.report {
                        Some(Err(e)) => e,
                        _ => tr("The list appears when you open it."),
                    });
                };
                Stage {
                    seam: super::wifi::word(&self.wifi).0,
                    value: Some((n.signal.to_string(), "%".into())),
                    color: TEXT,
                    art: Art::Rows(
                        all.iter()
                            .take(4)
                            .map(|n| (super::wifi::shown_name(n), format!("{} %", n.signal)))
                            .collect(),
                    ),
                }
            }
            View::LinkTest => {
                let Some(t) = &self.link_test.test else {
                    return empty(tr("Nothing counted yet."));
                };
                Stage {
                    seam: tr("LOST PACKETS").into(),
                    value: super::linktest::loss(t).map(|v| (v, "%".into())),
                    color: TEXT,
                    art: Art::Rows(vec![
                        (tr("Arrived").to_owned(), t.received.to_string()),
                        (tr("Lost").to_owned(), t.lost.to_string()),
                    ]),
                }
            }
            View::Curve => {
                if !any {
                    return empty(none);
                }
                let Some(t) = &self.curve.trace else {
                    return empty(tr("Nothing measured yet."));
                };
                let points = t.points.len().to_string();
                Stage {
                    seam: super::curve::describe(t),
                    value: None,
                    color: TEXT,
                    art: Art::Rows(vec![(tr("Points").to_owned(), points)]),
                }
            }
            View::Rf => {
                let link = self.link_for(capability::RF_GENERATOR);
                if !any {
                    return empty(none);
                }
                let get = |f| link.devices.value(subsystem::RF_GENERATOR, f);
                let Some(khz) = get(field::rf::FREQUENCY) else {
                    return empty(tr(
                        "The connected controller does not report an RF generator.",
                    ));
                };
                let on = get(field::rf::OUTPUT) == Some(1);
                let state = |b: bool| if b { tr("ON") } else { tr("OFF") }.to_owned();
                let mut rows = vec![(tr("RF output").to_owned(), state(on))];
                if let Some(l) = crate::rfbench::level_cdbm(link) {
                    rows.push((
                        tr("Nominal level").into(),
                        format!("{:+.0} dBm", f64::from(l) / 100.0).replace('-', "−"),
                    ));
                }
                rows.push((
                    tr("Attenuator").into(),
                    format!("{} dB", self.rf.path.attenuation_db),
                ));
                Stage {
                    seam: String::new(),
                    value: Some((super::rf::mhz(khz), "MHz".into())),
                    color: if on { TEXT } else { MUTED },
                    art: Art::Rows(rows),
                }
            }
            View::Spectrum => match &self.spectrum.latest {
                Some(s) => Stage {
                    seam: String::new(),
                    value: Some((format!("{:.2}", s.center_hz as f64 / 1e6), "MHz".into())),
                    color: TEXT,
                    art: Art::Levels(s.db.clone()),
                },
                None => empty(tr("No sweep has been received yet.")),
            },
            View::Diagnostics => {
                let f = &self.diag.findings;
                if f.is_empty() {
                    return empty(tr(
                        "The checks have not run yet. Open Diagnostics to run them.",
                    ));
                }
                use mv_deck::hostcheck::Level;
                let ok = f.iter().filter(|x| x.level == Level::Ok).count();
                Stage {
                    seam: String::new(),
                    value: Some((ok.to_string(), crate::tf!("of {} OK", f.len()))),
                    color: TEXT,
                    art: Art::Blocks(
                        f.iter()
                            .take(20)
                            .map(|x| {
                                let c = (x.level != Level::Info)
                                    .then(|| super::diagnostics::level_color(x.level));
                                (x.topic.to_uppercase(), c)
                            })
                            .collect(),
                    ),
                }
            }
            View::Terminal => {
                let t = &self.terminal.term;
                if t.lines.is_empty() {
                    return empty(tr(
                        "Text, hexadecimal, NMEA and Modbus from a serial port of this computer.",
                    ));
                }
                let from = t.lines.len().saturating_sub(5);
                let rows = t
                    .lines
                    .range(from..)
                    .map(|l| (String::new(), l.text.chars().take(52).collect()))
                    .collect();
                Stage {
                    seam: String::new(),
                    value: Some((t.received.to_string(), tr("bytes").into())),
                    color: TEXT,
                    art: Art::Rows(rows),
                }
            }
            View::Jobs => {
                let j = &self.jobs;
                if j.list.is_empty() {
                    return empty(tr("There are no jobs yet."));
                }
                // The open job with its last notes, or else the newest jobs.
                let shown = j.selected.as_ref() == self.prefs.settings.job.as_ref();
                let rows = match (&j.selected, &j.record) {
                    (Some(name), Some(Ok(r))) if shown => {
                        let notes = r.notes.iter().rev().take(4);
                        let notes = notes.map(|n| {
                            let day = n.at.get(5..16).unwrap_or_default().to_owned();
                            (day, super::truncate(&n.text, 44))
                        });
                        let first = (String::new(), super::truncate(name, 44));
                        std::iter::once(first).chain(notes).collect()
                    }
                    _ => {
                        let e = j.list.iter().take(5);
                        e.map(|e| (String::new(), super::truncate(&e.name, 44)))
                            .collect()
                    }
                };
                Stage {
                    seam: String::new(),
                    value: Some((j.list.len().to_string(), tr("jobs").into())),
                    color: TEXT,
                    art: Art::Rows(rows),
                }
            }
            View::Files => {
                let f = &self.files;
                if f.items.is_empty() {
                    return empty(tr(
                        "Nothing has been saved yet. Sessions, exports and saved events appear here.",
                    ));
                }
                let size = |i: &crate::files::Item| {
                    if i.dir {
                        tr("folder").to_owned()
                    } else {
                        crate::browser::human_bytes(i.bytes)
                    }
                };
                let rows = f.items.iter().take(5);
                let rows = rows.map(|i| (size(i), super::truncate(&i.name, 44)));
                let free = f.place().and_then(|p| p.space).map(|(free, _)| {
                    let text = crate::browser::human_bytes(free);
                    let (n, unit) = text.split_once(' ').unwrap_or((&text, ""));
                    (n.to_owned(), crate::tf!("{} free", unit))
                });
                Stage {
                    seam: String::new(),
                    value: free,
                    color: TEXT,
                    art: Art::Rows(rows.collect()),
                }
            }
            View::Timeline => {
                let (tl, now) = self.timeline_data();
                if tl.range().is_none() {
                    return empty(tr("Start a source, or open a port in Terminal."));
                }
                let mut rows = Vec::new();
                let mut at = now + 1;
                while let Some(i) = tl
                    .step(at, false, Some(mv_deck::timeline::Lane::Controller), false)
                    .filter(|_| rows.len() < 5)
                {
                    let (what, value) = super::timeline::words(&i);
                    rows.push((what, value.chars().take(40).collect()));
                    at = i.t_us;
                }
                Stage {
                    seam: String::new(),
                    value: Some((tl.problems().to_string(), tr("problems").into())),
                    color: TEXT,
                    art: Art::Rows(rows),
                }
            }
            View::Battery => {
                let (word, _) = super::battery::word(&self.power);
                let Some(b) = self.power.shown else {
                    return empty(word);
                };
                let left = super::battery::time_left(&self.power);
                Stage {
                    seam: word.into(),
                    value: Some((format!("{:.2}", f64::from(b.reading.uv) / 1e6), "V".into())),
                    color: TEXT,
                    art: Art::Rows(vec![(
                        tr("Time left, estimated").to_owned(),
                        left.unwrap_or_else(|| "—".into()),
                    )]),
                }
            }
            View::Surface => {
                if !any {
                    return empty(none);
                }
                let link = self.surface_link();
                let e = self.prefs.settings.emissivity;
                let t = |r: Option<crate::surface::Raw>| r.and_then(|r| r.surface(e));
                let Some(now) = t(self.surface.shown(link).map(|r| r.raw)) else {
                    return empty(super::surface::word(&self.surface, link).0);
                };
                let say = |v: Option<f64>| {
                    v.map_or("—".into(), |v| {
                        format!("{} °C", super::surface::degrees(v))
                    })
                };
                Stage {
                    seam: super::surface::word(&self.surface, link).0.into(),
                    value: Some((super::surface::degrees(now), "°C".into())),
                    color: TEXT,
                    art: Art::Rows(vec![
                        (tr("Warmest").to_owned(), say(t(self.surface.warmest))),
                        (tr("Coldest").to_owned(), say(t(self.surface.coldest))),
                    ]),
                }
            }
            View::Tags => {
                let link = self.link_for(capability::NFC);
                let seen = self.tags.seen(link);
                match seen.first() {
                    None => empty(tr(
                        "Shows what is on NFC tags and the numbers of 125 kHz cards.",
                    )),
                    Some((_, s)) => Stage {
                        seam: String::new(),
                        value: None,
                        color: TEXT,
                        art: Art::Rows(vec![(tr("Last tag").to_owned(), s.what.number())]),
                    },
                }
            }
            View::Remote => empty(tr(
                "Learns the keys of your remote controls and sends them.",
            )),
            View::Clock => {
                if !any {
                    return empty(none);
                }
                let link = self.link_for(capability::CLOCK);
                let word = super::clock::word(link).0;
                let Some(t) = super::clock::time(link) else {
                    return empty(word);
                };
                let (day, time, _) = super::gps::clock(t);
                Stage {
                    seam: word.into(),
                    value: Some((time, String::new())),
                    color: TEXT,
                    art: Art::Rows(vec![(tr("Date").to_owned(), day)]),
                }
            }
            View::OnAir => {
                use mv_deck::protocol::field::fm as f;
                if !any {
                    return empty(none);
                }
                let link = self.link_for(capability::FM_TRANSMITTER);
                let get = |x| link.devices.value(subsystem::FM_TRANSMITTER, x);
                let Some(khz) = get(f::FREQUENCY) else {
                    return empty(tr("This controller has no FM transmitter"));
                };
                let on = get(f::ON) == Some(1);
                let percent = get(f::PERCENT).unwrap_or(0);
                Stage {
                    seam: String::new(),
                    value: Some((format!("{:.1}", f64::from(khz) / 1e3), "MHz".into())),
                    color: if on { ORANGE } else { TEXT },
                    art: Art::Rows(vec![
                        (
                            tr("Transmitter").into(),
                            if on { tr("ON AIR") } else { tr("OFF") }.into(),
                        ),
                        (tr("Power").into(), format!("{percent} %")),
                    ]),
                }
            }
            View::Tilt => {
                if !any {
                    return empty(none);
                }
                let link = self.link_for(capability::MOTION);
                let s = self.tilt.shown(link, &self.prefs.settings);
                let Some(t) = &s.tilt else {
                    return empty(tr("The motion sensor sends nothing"));
                };
                let mut rows: Vec<(String, String)> = super::tilt::sides(t)
                    .into_iter()
                    .map(|(l, v)| (l.to_owned(), v))
                    .collect();
                if let Some(v) = s.turned {
                    rows.push((tr("Turned").into(), super::tilt::turn_text(v)));
                }
                Stage {
                    seam: s.word.into(),
                    value: Some((format!("{:.1}°", t.total), String::new())),
                    color: TEXT,
                    art: Art::Rows(rows),
                }
            }
            View::Gps => {
                let Some(f) = self.gps.fix() else {
                    return empty(tr(
                        "Position, height, speed and exact time from satellites.",
                    ));
                };
                let sats = self.gps.satellites();
                let mut rows = Vec::new();
                match super::gps::place(f) {
                    Some([(lat, ns), (lon, ew)]) => {
                        rows.push((tr("Position").to_owned(), format!("{lat}° {ns}")));
                        rows.push((String::new(), format!("{lon}° {ew}")));
                    }
                    None => rows.push((tr("Position").to_owned(), tr("No position").to_owned())),
                }
                if let Some(u) = f.unix() {
                    let (day, time, local) = super::gps::clock(u);
                    let zone = if local { "" } else { " UTC" };
                    rows.push((tr("Time").to_owned(), format!("{time}{zone}")));
                    rows.push((String::new(), day));
                }
                Stage {
                    seam: super::gps::word(&self.gps).0.into(),
                    value: Some((
                        sats.iter().filter(|s| s.used).count().to_string(),
                        tr("satellites").into(),
                    )),
                    color: TEXT,
                    art: Art::Rows(rows),
                }
            }
            View::Fm => {
                let st = &self.fm;
                let (word, _) = super::fm::reception(st);
                let levels = &st.status.levels;
                Stage {
                    seam: word.into(),
                    value: Some((super::fm::mhz(st.khz), "MHz".into())),
                    color: if st.on() { TEXT } else { MUTED },
                    art: if levels.is_empty() {
                        Art::Rows(
                            st.favourites
                                .iter()
                                .map(|f| (tr("Kept").into(), format!("{} MHz", super::fm::mhz(*f))))
                                .collect(),
                        )
                    } else {
                        Art::Levels(levels.clone())
                    },
                }
            }
            View::Radio => {
                let link = self.link_for(capability::RADIO);
                if !any {
                    return empty(none);
                }
                let logs = &link.devices.radios;
                let total: u64 = logs.iter().map(|l| l.total).sum();
                if total == 0 {
                    return empty(tr("Open it and press Listen or Scan."));
                }
                let mut heard: Vec<_> = mv_deck::protocol::radio::Radio::ALL
                    .into_iter()
                    .zip(logs)
                    .flat_map(|(r, l)| l.packets.iter().rev().take(6).map(move |p| (r, p)))
                    .collect();
                heard.sort_by_key(|(_, p)| std::cmp::Reverse(p.t_us));
                Stage {
                    seam: String::new(),
                    value: Some((total.to_string(), tr("packets").into())),
                    color: TEXT,
                    art: Art::Rows(
                        heard
                            .iter()
                            .take(6)
                            .map(|(r, p)| {
                                let text = p.text().unwrap_or_else(|| p.hex());
                                let text = text.chars().take(24).collect();
                                (mv_deck::radio::name(*r).to_owned(), text)
                            })
                            .collect(),
                    ),
                }
            }
            View::Can => {
                let link = self.link_for(capability::CAN);
                if !any {
                    return empty(none);
                }
                let t = &link.devices.can;
                if t.total == 0 {
                    return empty(tr("Open it and press Listen to hear the bus."));
                }
                let mut rows: Vec<_> = t.rows().collect();
                rows.sort_by_key(|r| std::cmp::Reverse(r.last_us));
                Stage {
                    seam: String::new(),
                    value: Some((t.rows().len().to_string(), tr("identifiers").into())),
                    color: TEXT,
                    art: Art::Rows(
                        rows.iter()
                            .take(6)
                            .map(|r| {
                                let data: Vec<String> =
                                    r.last.bytes().iter().map(|b| format!("{b:02X}")).collect();
                                (mv_deck::can::id_text(&r.last), data.join(" "))
                            })
                            .collect(),
                    ),
                }
            }
            View::Sources => {
                let mut rows: Vec<(String, String)> = self
                    .links()
                    .filter(|l| l.running())
                    .map(|l| (tr("Link").into(), l.source.label()))
                    .collect();
                rows.extend(
                    self.ports
                        .iter()
                        .take(5)
                        .map(|p| (tr("Port").into(), p.clone())),
                );
                rows.push((tr("Capture").into(), self.app.capture.source.label()));
                Stage {
                    seam: String::new(),
                    value: Some((
                        self.links().filter(|l| l.running()).count().to_string(),
                        tr("streaming").into(),
                    )),
                    color: TEXT,
                    art: Art::Rows(rows),
                }
            }
            View::Settings => {
                let s = &self.prefs.settings;
                Stage {
                    seam: String::new(),
                    value: None,
                    color: TEXT,
                    art: Art::Rows(vec![
                        (tr("Language").into(), s.language.name().into()),
                        (tr("Serial speed").into(), format!("{} baud", s.baud)),
                        (tr("Opens on").into(), s.start_view.title().into()),
                        (
                            tr("Supply correction").into(),
                            s.correction
                                .supply_gain
                                .map_or_else(|| tr("none").into(), |g| format!("×{g:.4}")),
                        ),
                        (
                            tr("Shunt").into(),
                            s.correction
                                .shunt_milliohm
                                .map_or_else(|| tr("not set").into(), |r| format!("{r} mΩ")),
                        ),
                        (
                            tr("Animations").into(),
                            if s.motion { tr("Full") } else { tr("None") }.into(),
                        ),
                    ]),
                }
            }
            _ => empty(""),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traces_scale_into_the_unit_square() {
        let now = 30_000_000;
        let pts = scale(
            [(1, 9), (12_000_000, 0), (20_000_000, 100), (now, 50)].into_iter(),
            now,
            10.0,
            false,
        );
        assert_eq!(pts.len(), 3, "points before the window are left out");
        assert!(pts
            .iter()
            .all(|p| (0.0..=1.0).contains(&p.x) && (0.0..=1.0).contains(&p.y)));
        assert_eq!(pts[2].x, 1.0);
        // Noise far below the floor stays a nearly flat line.
        let flat = scale([(now - 5, 1), (now, 2)].into_iter(), now, 1000.0, false);
        assert!((flat[0].y - flat[1].y).abs() < 0.01);
        // An output that is off lies on the foot.
        let off = scale([(now - 5, 0), (now, 0)].into_iter(), now, 1e6, true);
        assert!(off[1].y < 0.1);
    }
}
