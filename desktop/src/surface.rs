//! The infrared thermometer: the reading now, a held one, and the warmest
//! and coldest since the last reset.
use crate::live::Live;
use crate::model::SurfaceCommand as Cmd;
use mv_deck::hal::SensorPoint;
use mv_deck::protocol::{channel, Unit};
use mv_deck::surface::{temperature, LEAST, USUAL};

/// An older reading is not shown as the present one.
const FRESH_US: u64 = 1_500_000;

/// What the sensor sees and how warm it is itself, °C. Kept uncorrected, so
/// that another surface can be chosen afterwards.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Raw {
    pub seen: f64,
    pub own: f64,
}

impl Raw {
    pub fn surface(&self, emissivity: f64) -> Option<f64> {
        temperature(self.seen, self.own, emissivity)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    pub raw: Raw,
    /// To the surface, mm, if the distance sensor sees it.
    pub distance: Option<f64>,
}

#[derive(Default)]
pub struct Surface {
    pub held: Option<Reading>,
    pub warmest: Option<Raw>,
    pub coldest: Option<Raw>,
    /// Time of the newest reading taken in.
    until_us: u64,
}

fn fresh(link: &Live, ch: u8, unit: Unit) -> Option<f64> {
    let p = link.devices.sensor(ch, unit)?.last()?;
    let young = link.now_us().saturating_sub(p.t_us) < FRESH_US;
    (p.valid && young).then(|| f64::from(p.value) / 1e3)
}

/// Has this link ever reported a thermometer?
pub fn reports(link: &Live) -> bool {
    link.devices
        .sensor(channel::SURFACE, Unit::MilliCelsius)
        .is_some()
}

pub fn now(link: &Live) -> Option<Reading> {
    if !link.running() {
        return None;
    }
    Some(Reading {
        raw: Raw {
            seen: fresh(link, channel::SURFACE, Unit::MilliCelsius)?,
            own: fresh(link, channel::SURFACE_SENSOR, Unit::MilliCelsius)?,
        },
        distance: fresh(link, channel::DISTANCE, Unit::Micrometre),
    })
}

/// The recent readings, corrected, in m°C.
pub fn trace(link: &Live, emissivity: f64) -> Vec<SensorPoint> {
    let get = |ch| link.devices.sensor(ch, Unit::MilliCelsius);
    let (Some(seen), Some(own)) = (get(channel::SURFACE), get(channel::SURFACE_SENSOR)) else {
        return Vec::new();
    };
    // The sensor's own temperature moves slowly: the latest does for all.
    let Some(own) = own.last_valid().map(|p| f64::from(p.value) / 1e3) else {
        return Vec::new();
    };
    let one = |p: &SensorPoint| {
        let t = temperature(f64::from(p.value) / 1e3, own, emissivity);
        SensorPoint {
            valid: p.valid && t.is_some(),
            value: t.map_or(0, |t| (t * 1e3) as i32),
            ..*p
        }
    };
    seen.points.iter().map(one).collect()
}

impl Surface {
    /// Call every frame: no warm spot is missed while another application is
    /// on screen.
    pub fn update(&mut self, link: &Live) {
        let get = |ch| link.devices.sensor(ch, Unit::MilliCelsius);
        let (Some(seen), Some(own)) = (get(channel::SURFACE), get(channel::SURFACE_SENSOR)) else {
            // Another controller begins anew.
            self.until_us = 0;
            return;
        };
        let Some(own) = own.last_valid().map(|p| f64::from(p.value) / 1e3) else {
            return;
        };
        let newest = seen.last().map_or(0, |p| p.t_us);
        if newest < self.until_us {
            self.until_us = 0;
        }
        for p in seen.points.iter().rev() {
            if p.t_us <= self.until_us {
                break;
            }
            if !p.valid {
                continue;
            }
            let raw = Raw {
                seen: f64::from(p.value) / 1e3,
                own,
            };
            if self.warmest.is_none_or(|w| raw.seen > w.seen) {
                self.warmest = Some(raw);
            }
            if self.coldest.is_none_or(|c| raw.seen < c.seen) {
                self.coldest = Some(raw);
            }
        }
        self.until_us = newest;
    }

    /// The held reading, or the present one.
    pub fn shown(&self, link: &Live) -> Option<Reading> {
        self.held.or_else(|| now(link))
    }

    /// Returns true when the emissivity has changed.
    pub fn command(&mut self, c: Cmd, link: &Live, emissivity: &mut f64) -> bool {
        match c {
            Cmd::Hold => {
                self.held = match self.held {
                    Some(_) => None,
                    None => now(link),
                }
            }
            Cmd::Reset => (self.warmest, self.coldest) = (None, None),
            Cmd::Emissivity(n) => {
                let steps = (*emissivity * 100.0).round() + f64::from(n);
                *emissivity = (steps / 100.0).clamp(LEAST, 1.0);
                return true;
            }
            Cmd::Usual => {
                *emissivity = USUAL;
                return true;
            }
        }
        false
    }
}
