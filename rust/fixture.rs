//! Produce a deterministic long capture without holding it in memory.
#![forbid(unsafe_code)]
use std::io::{self, Write};

fn generate(mut stream: impl Write, rows: u32) -> io::Result<()> {
    if rows < 2 || (rows - 1).checked_mul(100).is_none() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected 2 to 42949673 samples",
        ));
    }
    writeln!(stream, "ms,mv,received")?;
    for i in 0..rows {
        let record = if (14..=17).contains(&(i % 31)) {
            "2850,0"
        } else {
            "3300,1"
        };
        writeln!(stream, "{},{record}", i * 100)?;
    }
    stream.flush()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let count = args.next().ok_or("usage: fixture <rows>")?.parse()?;
    if args.next().is_some() {
        return Err("usage: fixture <rows>".into());
    }
    generate(io::BufWriter::new(io::stdout().lock()), count)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_timestamp_overflow() {
        assert!(generate(io::sink(), 42_949_674).is_err());
    }
    #[test]
    fn four_drops_per_cycle() {
        let mut bytes = Vec::new();
        generate(&mut bytes, 62).unwrap();
        let log = String::from_utf8(bytes).unwrap();
        assert_eq!(log.lines().count(), 63);
        assert_eq!(log.lines().filter(|l| l.ends_with(",0")).count(), 8);
    }
}
