//! Device drivers for the MV-DECK ZERO radio and sensor controller, and the
//! logic that decides what the DC supply and the generator may do.
//!
//! Everything here is `no_std` and generic over `embedded-hal` 1.0, so it is
//! tested on the host against register-level fakes. Register maps follow the
//! manufacturers' data sheets as read for HW-07 to HW-10 in
//! `docs/software-status.md`; none of it has run on the real parts yet.
#![no_std]

pub mod ad9833;
pub mod adf4351;
pub mod ads1115;
pub mod bq25798;
pub mod can;
pub mod cutoff;
pub mod dmm;
pub mod drv2605l;
pub mod ds3231;
pub mod expander;
pub mod ina226;
pub mod mlx90614;
pub mod modules;
pub mod mpu;
pub mod outputs;
pub mod pn532;
pub mod power;
pub mod radio;
pub mod rf;
pub mod screen;
pub mod si4713;
pub mod tca9548a;
pub mod th06;
pub mod tps55289;
pub mod update;

#[cfg(test)]
extern crate std;
