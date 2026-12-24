//! Shared, dependency-free core for MV-DECK ZERO captures.
//!
//! `capture` parses the aligned `ms,mv,received` CSV contract one record at a
//! time and keeps a fixed tail window. `analysis` derives facts from records
//! (miss runs, supply dips, timestamp gaps) without inferring causation.
//! `protocol` is the controller wire format, `link` tracks one link's
//! session, `sim` is a synthetic controller and `record` keeps bounded live
//! history and exports it back to the CSV contract.
#![forbid(unsafe_code)]

pub mod analysis;
pub mod battery;
pub mod calbook;
pub mod can;
pub mod capture;
pub mod curve;
pub mod dsp;
pub mod events;
pub mod fm;
pub mod gnss;
pub mod hal;
pub mod hostcheck;
pub mod infrared;
pub mod link;
pub mod linktest;
pub mod lock;
pub mod meter;
pub mod meter_cal;
pub mod modbus;
pub mod motion;
pub mod nmea;
pub mod pages;
pub mod plot;
pub mod protocol;
pub mod radio;
pub mod rawlog;
pub mod record;
pub mod rf;
pub mod sim;
mod simupdate;
pub mod surface;
pub mod table;
pub mod tags;
pub mod terminal;
pub mod timeline;
pub mod update;
pub mod wifi;

#[cfg(test)]
mod hostile;

pub use capture::{
    ParseError, Reader, Sample, Summary, Window, CAPACITY, DEMO_CSV, HEADER, LINE_LIMIT,
};
