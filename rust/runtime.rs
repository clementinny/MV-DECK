//! Estimate runtime from a usable fraction and one or more DC output rails.
#![forbid(unsafe_code)]
use std::process::ExitCode;
const USAGE: &str = "runtime <nominal_Wh> <usable_fraction> <volts:amps:efficiency> [...]";

fn positive(s: &str) -> Result<f64, &'static str> {
    s.parse::<f64>()
        .ok()
        .filter(|x| x.is_finite() && *x > 0.0)
        .ok_or("expected a positive, finite number")
}

fn fraction(s: &str) -> Result<f64, &'static str> {
    let value = positive(s)?;
    if value > 1.0 {
        return Err("fractions must be in (0, 1]");
    }
    Ok(value)
}

#[derive(Debug)]
struct Budget {
    load: f64,
    draw: f64,
    hours: f64,
}

fn estimate<'a>(mut args: impl Iterator<Item = &'a str>) -> Result<Budget, &'static str> {
    let energy = positive(args.next().ok_or(USAGE)?)? * fraction(args.next().ok_or(USAGE)?)?;
    let (mut load, mut draw) = (0.0, 0.0);
    for rail in args {
        let mut fields = rail.split(':');
        let watts = positive(fields.next().ok_or(USAGE)?)? * positive(fields.next().ok_or(USAGE)?)?;
        let efficiency = fraction(fields.next().ok_or(USAGE)?)?;
        if fields.next().is_some() {
            return Err(USAGE);
        }
        load += watts;
        draw += watts / efficiency;
    }
    if draw == 0.0 {
        return Err(USAGE);
    }
    let hours = energy / draw;
    if !hours.is_finite() || hours <= 0.0 {
        return Err("out of range");
    }
    Ok(Budget { load, draw, hours })
}
fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match estimate(args.iter().map(String::as_str)) {
        Ok(b) => {
            println!(
                "Delivered {:.2} W | Source {:.2} W | Loss {:.2} W | Estimate {:.2} h",
                b.load,
                b.draw,
                b.draw - b.load,
                b.hours
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("runtime: {e}");
            ExitCode::FAILURE
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sums_rail_input_power() {
        let b = estimate(["24", "0.75", "5:1:0.8", "3.3:0.5:0.6"].into_iter()).unwrap();
        assert_eq!(b.draw, 9.0);
        assert_eq!(b.hours, 2.0);
    }
    #[test]
    fn agrees_with_single_load_model() {
        let b = estimate(["26.64", "0.85", "5:2.4:0.9"].into_iter()).unwrap();
        assert!((b.hours - 1.6983).abs() < 1e-8);
    }
    #[test]
    fn rejects_invalid_rails() {
        for value in ["5:0:1", "5:1:95", "5:NaN:1", "5:1", "5:1:1:2", "5:1:0"] {
            assert!(estimate(["1", "1", value].into_iter()).is_err());
        }
    }
}
