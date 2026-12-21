//! Shared, dependency-free core for MV-DECK ZERO captures.
//!
//! `capture` parses the aligned `ms,mv,received` CSV contract one record at a
//! time and keeps a fixed tail window. `analysis` derives facts from records
//! (miss runs, supply dips, timestamp gaps) without inferring causation.
#![forbid(unsafe_code)]

pub mod analysis;
pub mod capture;

pub use capture::{
    ParseError, Reader, Sample, Summary, Window, CAPACITY, DEMO_CSV, HEADER, LINE_LIMIT,
};
