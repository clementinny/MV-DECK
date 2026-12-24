//! The infrared thermometer: from what it sees to the temperature of a
//! surface, and how large the spot is that it sees.

/// Most surfaces that are not bare metal.
pub const USUAL: f64 = 0.95;
/// Below this too much of what the sensor sees is a reflection.
pub const LEAST: f64 = 0.50;

const KELVIN: f64 = 273.15;
/// The angle in which the MLX90614-BCC sees, degrees.
const VIEW: f64 = 35.0;

/// Temperature of a surface in °C. `seen` is the sensor's value for a
/// perfectly black surface. A surface sends out only a part of that, its
/// emissivity, and mirrors the rest from its surroundings, which are taken
/// to be as warm as the sensor itself.
pub fn temperature(seen: f64, own: f64, emissivity: f64) -> Option<f64> {
    let fourth = |c: f64| (c + KELVIN).powi(4);
    let e = emissivity.clamp(LEAST, 1.0);
    let t = (fourth(seen) - fourth(own)) / e + fourth(own);
    // Colder than anything can be: the emissivity is not that of this
    // surface.
    (t > 0.0).then(|| t.powf(0.25) - KELVIN)
}

/// Width of the spot at this distance, both in mm.
pub fn spot(distance: f64) -> f64 {
    2.0 * distance * (VIEW / 2.0).to_radians().tan()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_surface_is_farther_from_the_sensor_than_what_is_seen() {
        let t = |seen, own, e| temperature(seen, own, e).unwrap();
        assert!((t(70.0, 25.0, 1.0) - 70.0).abs() < 1e-9);
        // The same surface, worked out the other way round.
        for (true_t, own, e) in [(100.0, 25.0, 0.95), (60.0, 30.0, 0.8), (-10.0, 20.0, 0.9)] {
            let k = |c: f64| (c + 273.15f64).powi(4);
            let seen = (e * k(true_t) + (1.0 - e) * k(own)).powf(0.25) - 273.15;
            assert!((t(seen, own, e) - true_t).abs() < 1e-9);
            assert!((seen - own).abs() < (true_t - own).abs());
        }
        // As warm as the sensor: the surface does not matter.
        assert!((t(25.0, 25.0, 0.5) - 25.0).abs() < 1e-9);
        assert_eq!(temperature(-70.0, 60.0, 0.5), None);
    }

    #[test]
    fn the_spot_grows_with_the_distance() {
        assert!((spot(100.0) - 63.1).abs() < 0.1);
        assert_eq!(spot(0.0), 0.0);
    }
}
