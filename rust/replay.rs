//! Replay an aligned log of independent voltage samples and packet arrivals.
//! The caller supplies one record per expected transmission opportunity.
#![forbid(unsafe_code)]
mod plot;
use mv_deck::{Window, DEMO_CSV as DEMO};
use std::fs::File;
use std::io::{self, Write};
use std::process::ExitCode;

fn run() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let source = args.next();
    if args.next().is_some() {
        return Err("usage: replay [capture.csv|-]".into());
    }
    let window = match &source {
        None => Window::read(DEMO).map_err(|e| e.to_string())?,
        Some(path) if path == "-" => Window::read(io::stdin().lock()).map_err(|e| e.to_string())?,
        Some(path) => {
            let file = File::open(path).map_err(|e| format!("open input: {e}"))?;
            Window::read(io::BufReader::new(file)).map_err(|e| e.to_string())?
        }
    };
    let mut out = io::BufWriter::new(io::stdout().lock());
    plot::render(&mut out, &window, source.is_none())
        .and_then(|_| out.flush())
        .map_err(|e| e.to_string())
}

fn main() -> ExitCode {
    if let Err(e) = run() {
        eprintln!("replay: {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn demo_finds_four_missed_reports() {
        let w = Window::read(DEMO).unwrap();
        assert_eq!(w.seen(), 31);
        assert_eq!(w.missed(), 4);
        assert_eq!(
            w.iter()
                .filter(|s| !s.received)
                .map(|s| s.ms)
                .collect::<Vec<_>>(),
            [1400, 1500, 1600, 1700]
        );
        assert_eq!(w.iter().map(|s| s.mv).min(), Some(2810));
    }
    #[test]
    fn retains_the_newest_samples_in_order() {
        let mut data = String::from("ms,mv,received\n");
        for i in 0..1025 {
            data.push_str(&format!("{i},3333,{}\n", u8::from(i > 768)));
        }
        let w = Window::read(data.as_bytes()).unwrap();
        assert_eq!(w.seen(), 1025);
        assert_eq!(
            w.iter().map(|s| s.ms).collect::<Vec<_>>(),
            (769..1025).collect::<Vec<_>>()
        );
        assert_eq!(w.missed(), 0);
        assert_eq!(w.size_of_slots(), 2048);
    }
    #[test]
    fn rejects_bad_records() {
        for line in [
            "",
            "20,65000,2",
            "30,65536,0",
            "20,3300,1,1",
            "5,3300,0",
            "4,3300,1",
            "30,-1,1",
        ] {
            let data = format!("ms,mv,received\n5,3300,1\n{line}\n");
            assert!(Window::read(data.as_bytes()).is_err(), "{line}");
        }
    }
    #[test]
    fn limits_long_lines_before_parsing() {
        let data = format!("ms,mv,received\n{}", "0".repeat(200_000));
        let mut input = data.as_bytes();
        assert!(Window::read(&mut input).is_err());
        assert_eq!(input.len(), 200_000 - (mv_deck::LINE_LIMIT as usize + 1));
    }
    #[test]
    fn validates_header_and_minimum_length() {
        for data in ["", "wrong\n", "ms,mv,received\n0,3300,1\n"] {
            assert!(Window::read(data.as_bytes()).is_err());
        }
    }
    #[test]
    fn flat_trace_at_late_timestamps_is_finite() {
        let w = Window::read(&b"ms,mv,received\r\n4294967294,0,1\r\n4294967295,0,1"[..]).unwrap();
        let mut bytes = Vec::new();
        plot::render(&mut bytes, &w, false).unwrap();
        let svg = String::from_utf8(bytes).unwrap();
        assert!(!svg.contains("NaN") && !svg.contains("inf"));
        assert!(!svg.contains("SYNTHETIC"));
        assert!(svg.contains("0 missed"));
    }
}
