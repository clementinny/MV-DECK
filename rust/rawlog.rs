//! Raw link log on disk with rotation.
//!
//! A session folder holds numbered segments. Each `link-NNNN.bin` is the
//! received bytes exactly as they arrived, so `linkmon` reads it directly.
//! The matching `link-NNNN.idx` has one line per chunk:
//! `host_us,offset,length`, the host monotonic receive time and where the
//! chunk sits in the `.bin` file. Segments rotate at a fixed size and the
//! oldest are deleted beyond a fixed count, so disk use is bounded.
//!
//! What the host sent goes beside it as `tx-NNNN.bin` and `tx-NNNN.idx`,
//! in the same format, so a session keeps both directions. The received
//! log alone is what Replay and recorded playback read.
use crate::link::{LinkStats, Session};
use crate::protocol::Deframer;
use crate::record::Recorder;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub segment_bytes: u64,
    pub max_segments: u32,
}

impl Default for Limits {
    /// 8 MiB per segment, 32 segments: at most 256 MiB per session.
    fn default() -> Self {
        Self {
            segment_bytes: 8 << 20,
            max_segments: 32,
        }
    }
}

/// Received bytes.
pub const RX: &str = "link";
/// Bytes the host sent.
pub const TX: &str = "tx";

pub fn segment_paths(dir: &Path, n: u32) -> (PathBuf, PathBuf) {
    named_paths(dir, RX, n)
}

pub fn named_paths(dir: &Path, prefix: &str, n: u32) -> (PathBuf, PathBuf) {
    (
        dir.join(format!("{prefix}-{n:04}.bin")),
        dir.join(format!("{prefix}-{n:04}.idx")),
    )
}

pub struct RawLog {
    dir: PathBuf,
    prefix: &'static str,
    limits: Limits,
    segment: u32,
    bin: BufWriter<File>,
    idx: BufWriter<File>,
    in_segment: u64,
    /// Bytes written in this session, including removed segments.
    pub written: u64,
    /// Oldest segments deleted to stay within the limit.
    pub segments_removed: u32,
}

impl RawLog {
    /// Create `dir` and the first segment. `about` is written to
    /// `session.txt` to say what the log holds.
    pub fn create(dir: impl Into<PathBuf>, limits: Limits, about: &str) -> io::Result<Self> {
        let dir = dir.into();
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("session.txt"), about)?;
        Self::create_named(dir, RX, limits)
    }

    /// Another log in an existing session folder, such as [`TX`].
    pub fn create_named(
        dir: impl Into<PathBuf>,
        prefix: &'static str,
        limits: Limits,
    ) -> io::Result<Self> {
        let dir = dir.into();
        fs::create_dir_all(&dir)?;
        let (bin, idx) = Self::open(&dir, prefix, 0)?;
        Ok(Self {
            dir,
            prefix,
            limits: Limits {
                segment_bytes: limits.segment_bytes.max(1),
                max_segments: limits.max_segments.max(1),
            },
            segment: 0,
            bin,
            idx,
            in_segment: 0,
            written: 0,
            segments_removed: 0,
        })
    }

    fn open(dir: &Path, prefix: &str, n: u32) -> io::Result<(BufWriter<File>, BufWriter<File>)> {
        let (b, i) = named_paths(dir, prefix, n);
        Ok((
            BufWriter::new(File::create(b)?),
            BufWriter::new(File::create(i)?),
        ))
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn segment(&self) -> u32 {
        self.segment
    }

    /// Append one received chunk. A chunk is never split across segments.
    pub fn write(&mut self, host_us: u64, bytes: &[u8]) -> io::Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        if self.in_segment > 0 && self.in_segment + bytes.len() as u64 > self.limits.segment_bytes {
            self.rotate()?;
        }
        writeln!(self.idx, "{host_us},{},{}", self.in_segment, bytes.len())?;
        self.bin.write_all(bytes)?;
        self.in_segment += bytes.len() as u64;
        self.written += bytes.len() as u64;
        Ok(())
    }

    fn rotate(&mut self) -> io::Result<()> {
        self.flush()?;
        self.segment += 1;
        let (bin, idx) = Self::open(&self.dir, self.prefix, self.segment)?;
        self.bin = bin;
        self.idx = idx;
        self.in_segment = 0;
        if self.segment >= self.limits.max_segments {
            let old = self.segment - self.limits.max_segments;
            let (b, i) = named_paths(&self.dir, self.prefix, old);
            if b.exists() {
                fs::remove_file(b)?;
                let _ = fs::remove_file(i);
                self.segments_removed += 1;
            }
        }
        Ok(())
    }

    pub fn flush(&mut self) -> io::Result<()> {
        self.bin.flush()?;
        self.idx.flush()
    }
}

impl Drop for RawLog {
    fn drop(&mut self) {
        let _ = self.flush();
    }
}

/// Read every chunk still on disk, oldest first. Lines that do not parse,
/// or point past the end of a segment, are reported as errors.
pub fn read_session(dir: &Path) -> io::Result<Vec<(u64, Vec<u8>)>> {
    read_named(dir, RX)
}

/// Read every chunk of one log in a session folder, oldest first.
pub fn read_named(dir: &Path, prefix: &str) -> io::Result<Vec<(u64, Vec<u8>)>> {
    let lead = format!("{prefix}-");
    let mut segments: Vec<u32> = fs::read_dir(dir)?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            name.strip_prefix(lead.as_str())?
                .strip_suffix(".idx")?
                .parse()
                .ok()
        })
        .collect();
    segments.sort_unstable();
    let mut out = Vec::new();
    for n in segments {
        let (b, i) = named_paths(dir, prefix, n);
        let mut data = Vec::new();
        File::open(&b)?.read_to_end(&mut data)?;
        // No byte belongs to two chunks. A forged index could otherwise turn a
        // small folder into more than the memory holds.
        let mut left = data.len() as u64;
        for (k, line) in BufReader::new(File::open(&i)?).lines().enumerate() {
            let line = line?;
            let bad = || {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("{}:{}", i.display(), k + 1),
                )
            };
            let mut f = line.split(',').map(|x| x.parse::<u64>());
            let (Some(Ok(t)), Some(Ok(off)), Some(Ok(len)), None) =
                (f.next(), f.next(), f.next(), f.next())
            else {
                return Err(bad());
            };
            left = left.checked_sub(len).ok_or_else(bad)?;
            let end = off.checked_add(len).ok_or_else(bad)?;
            let chunk = data.get(off as usize..end as usize).ok_or_else(bad)?;
            out.push((t, chunk.to_vec()));
        }
    }
    Ok(out)
}

/// Decode a whole session folder through the same deframer, session and
/// recorder as live data. Returns the aligned CSV (with the number of
/// reports skipped for lack of a supply reading) and the link counters.
/// The CSV is `None` when the session has fewer than two pairable reports.
///
/// The recorder keeps a bounded history, so a very long session yields its
/// latest part.
pub fn session_csv(dir: &Path) -> io::Result<(Option<(String, usize)>, LinkStats)> {
    let mut deframer = Deframer::default();
    let mut session = Session::default();
    let mut recorder = Recorder::default();
    for (t, bytes) in read_session(dir)? {
        deframer.push(&bytes, |r| match r {
            Ok(f) => session.frame(f, t, |e| recorder.ingest(&e)),
            Err(e) => session.error(e),
        });
    }
    Ok((recorder.to_csv(), session.stats))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mv-deck-rawlog-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn round_trips_chunks_with_receive_times() {
        let dir = temp("round");
        {
            let mut log = RawLog::create(&dir, Limits::default(), "test").unwrap();
            log.write(10, b"abc").unwrap();
            log.write(20, b"").unwrap();
            log.write(30, &[0, 1, 2, 0]).unwrap();
            assert_eq!(log.written, 7);
        }
        let got = read_session(&dir).unwrap();
        assert_eq!(got, vec![(10, b"abc".to_vec()), (30, vec![0, 1, 2, 0])]);
        assert_eq!(
            fs::read(dir.join("link-0000.bin")).unwrap(),
            b"abc\x00\x01\x02\x00"
        );
        assert_eq!(fs::read_to_string(dir.join("session.txt")).unwrap(), "test");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rotates_and_bounds_disk_use() {
        let dir = temp("rotate");
        let limits = Limits {
            segment_bytes: 10,
            max_segments: 3,
        };
        {
            let mut log = RawLog::create(&dir, limits, "").unwrap();
            for t in 0..20u64 {
                log.write(t, &[t as u8 + 1; 4]).unwrap();
            }
            // Two 4-byte chunks fit per 10-byte segment: 10 segments made.
            assert_eq!(log.segment(), 9);
            assert_eq!(log.segments_removed, 7);
            assert_eq!(log.written, 80);
        }
        let bins = fs::read_dir(&dir)
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .ends_with(".bin")
            })
            .count();
        assert_eq!(bins, 3);
        let got = read_session(&dir).unwrap();
        // The newest six chunks survive, in order.
        assert_eq!(
            got.iter().map(|c| c.0).collect::<Vec<_>>(),
            (14..20).collect::<Vec<_>>()
        );
        assert_eq!(got[0].1, vec![15; 4]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn oversized_chunk_gets_its_own_segment() {
        let dir = temp("big");
        let limits = Limits {
            segment_bytes: 4,
            max_segments: 8,
        };
        let mut log = RawLog::create(&dir, limits, "").unwrap();
        log.write(1, &[1; 10]).unwrap();
        log.write(2, &[2; 1]).unwrap();
        drop(log);
        let got = read_session(&dir).unwrap();
        assert_eq!(got, vec![(1, vec![1; 10]), (2, vec![2])]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_logged_simulated_session_becomes_a_valid_capture() {
        let dir = temp("csv");
        let mut dev = crate::sim::SimDevice::new(9);
        {
            let mut log = RawLog::create(&dir, Limits::default(), "sim").unwrap();
            for step in 1..=130u64 {
                let mut bytes = Vec::new();
                dev.advance(step * 100_000, &mut bytes);
                log.write(step * 100_000, &bytes).unwrap();
            }
        }
        let (csv, stats) = session_csv(&dir).unwrap();
        let (csv, skipped) = csv.expect("enough reports");
        assert_eq!(skipped, 0);
        assert_eq!(
            stats.crc_errors + stats.framing_errors + stats.lost_frames,
            0
        );
        let w = crate::Window::read(csv.as_bytes()).unwrap();
        assert_eq!(w.seen(), 130);
        assert!(w.missed() > 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_index_is_an_error_with_location() {
        let dir = temp("corrupt");
        drop(RawLog::create(&dir, Limits::default(), "").unwrap());
        fs::write(dir.join("link-0000.idx"), "5,0,99\n").unwrap();
        let e = read_session(&dir).unwrap_err();
        assert!(e.to_string().ends_with("link-0000.idx:1"), "{e}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_forged_index_is_refused() {
        let dir = temp("forged");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("link-0000.bin"), [7u8; 1_000]).unwrap();
        let read = |index: &str| {
            fs::write(dir.join("link-0000.idx"), index).unwrap();
            read_session(&dir)
        };
        assert_eq!(read("1,0,400\n2,400,600\n").unwrap().len(), 2);
        for index in [
            "1,0,1000\n2,0,1000\n".to_owned(),
            format!("1,{},2\n", u64::MAX),
            format!("1,1,{}\n", u64::MAX),
            "1,900,200\n".to_owned(),
        ] {
            assert!(read(&index).is_err(), "{index}");
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
