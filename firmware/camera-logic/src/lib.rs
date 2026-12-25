//! The part of the camera's program that needs no camera: which image sensor
//! is fitted, what it has to be told, and whether a picture arrived whole.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

pub mod picture;
pub mod sensor;
mod tables;
