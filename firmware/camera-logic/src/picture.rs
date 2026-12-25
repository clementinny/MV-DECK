//! Whether a picture arrived whole, and how strongly the next is compressed.

/// The JPEG picture in what one frame of the sensor brought. `None` if its
/// beginning or its end is missing. Sensors fill the last line with zeros.
pub fn jpeg(frame: &[u8]) -> Option<&[u8]> {
    if !frame.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return None;
    }
    let end = frame.windows(2).rposition(|w| w == [0xFF, 0xD9])?;
    Some(&frame[..end + 2])
}

/// No sensor is told to compress more strongly than this.
const WORST: u8 = 50;

/// A picture that does not fit into the memory is lost. The next is made
/// smaller, until pictures fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Compression(u8);

impl Compression {
    pub const fn new(quality: u8) -> Self {
        Self(quality)
    }

    /// After a picture that did not fit: the value to set, if a stronger one
    /// is left.
    pub fn stronger(&mut self) -> Option<u8> {
        let next = (self.0 + self.0 / 4 + 1).min(WORST);
        (next > self.0).then(|| {
            self.0 = next;
            next
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_whole_picture_passes() {
        let whole = [0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 0xFF, 0xD9];
        assert_eq!(jpeg(&whole), Some(&whole[..]));
        let mut padded = whole.to_vec();
        padded.extend([0; 30]);
        assert_eq!(jpeg(&padded), Some(&whole[..]));
        // A small picture inside the first bytes ends earlier than the frame.
        let mut inner = whole.to_vec();
        inner.extend([5, 6, 0xFF, 0xD9, 0]);
        assert_eq!(jpeg(&inner), Some(&inner[..12]));
        assert_eq!(jpeg(&whole[1..]), None, "began in the middle");
        assert_eq!(jpeg(&whole[..7]), None, "cut off");
        assert_eq!(jpeg(&[]), None);
        assert_eq!(jpeg(&[0xFF, 0xD8]), None);
    }

    #[test]
    fn compression_grows_to_a_limit() {
        let mut c = Compression::new(10);
        let steps: Vec<u8> = std::iter::from_fn(|| c.stronger()).collect();
        assert_eq!(steps[0], 13);
        assert!(steps.windows(2).all(|w| w[0] < w[1]) && steps.len() < 9);
        assert_eq!(steps.last(), Some(&WORST));
        assert_eq!(c.stronger(), None);
    }
}
