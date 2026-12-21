//! Write the simulated controller's wire bytes to standard output, for
//! exercising linkmon and other readers without hardware:
//!   simstream 15 | linkmon -
#![forbid(unsafe_code)]
use mv_deck::sim::SimDevice;
use std::io::{self, Write};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let seconds: u64 = args.next().ok_or("usage: simstream <seconds>")?.parse()?;
    if args.next().is_some() || seconds == 0 || seconds > 86_400 {
        return Err("usage: simstream <seconds>, 1 to 86400".into());
    }
    let mut dev = SimDevice::new(1);
    let mut out = io::BufWriter::new(io::stdout().lock());
    let mut bytes = Vec::new();
    for t in 1..=seconds * 10 {
        bytes.clear();
        dev.advance(t * 100_000, &mut bytes);
        out.write_all(&bytes)?;
    }
    out.flush()?;
    Ok(())
}
