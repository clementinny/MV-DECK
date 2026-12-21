//! A sparse index of a capture file in pages of [`CAPACITY`] records, so a
//! viewer can show any part of a long file while holding one page. The
//! index costs a few dozen bytes per page: about 120 KiB for a million
//! records.
use crate::capture::{ParseError, Reader, Sample, CAPACITY};
use std::io::BufRead;

/// Records per page, the same as the replay window.
pub const PAGE: usize = CAPACITY;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Page {
    /// Byte offset of the page's first record line.
    pub offset: u64,
    /// 1-based line number of that line, for error messages.
    pub line: usize,
    /// 0-based index of the first record in the whole file.
    pub first_record: u64,
    /// Timestamp of the record before the page, to keep the order check.
    pub prev_ms: Option<u32>,
    pub first_ms: u32,
    pub last_ms: u32,
    pub records: u32,
    pub missed: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageIndex {
    pub pages: Vec<Page>,
    records: u64,
    last_ms: Option<u32>,
}

impl PageIndex {
    /// Add the next record, with the byte offset and line number of the
    /// line it came from.
    pub fn push(&mut self, s: Sample, offset: u64, line: usize) {
        if self.records.is_multiple_of(PAGE as u64) {
            self.pages.push(Page {
                offset,
                line,
                first_record: self.records,
                prev_ms: self.last_ms,
                first_ms: s.ms,
                last_ms: s.ms,
                records: 0,
                missed: 0,
            });
        }
        let p = self.pages.last_mut().expect("a page exists");
        p.last_ms = s.ms;
        p.records += 1;
        p.missed += u32::from(!s.received);
        self.records += 1;
        self.last_ms = Some(s.ms);
    }

    pub fn len(&self) -> usize {
        self.pages.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }

    /// The first page after `page` with a recorded miss.
    pub fn next_with_misses(&self, page: usize) -> Option<usize> {
        (page + 1..self.pages.len()).find(|&k| self.pages[k].missed > 0)
    }

    /// The last page before `page` with a recorded miss.
    pub fn prev_with_misses(&self, page: usize) -> Option<usize> {
        (0..page.min(self.pages.len()))
            .rev()
            .find(|&k| self.pages[k].missed > 0)
    }
}

/// Read one page from `input`, which must be positioned at `page.offset`.
/// The records are validated again, so a file changed since indexing is
/// reported with a line number instead of shown wrongly.
pub fn read_page(input: impl BufRead, page: &Page) -> Result<Vec<Sample>, ParseError> {
    let mut out = Vec::with_capacity(page.records as usize);
    for row in Reader::resume(input, page.line, page.prev_ms).take(page.records as usize) {
        out.push(row?);
    }
    if out.len() != page.records as usize || out.first().map(|s| s.ms) != Some(page.first_ms) {
        return Err(ParseError::Io {
            line: page.line,
            message: "file changed since it was opened".into(),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Seek, SeekFrom};

    fn file(n: usize, crlf: bool) -> Vec<u8> {
        let nl = if crlf { "\r\n" } else { "\n" };
        let mut s = format!("ms,mv,received{nl}");
        for i in 0..n {
            s.push_str(&format!(
                "{},{},{}{nl}",
                i * 10,
                3000 + i % 500,
                u8::from(i % 300 != 7)
            ));
        }
        s.into_bytes()
    }

    fn index(bytes: &[u8]) -> PageIndex {
        let mut idx = PageIndex::default();
        let mut r = Reader::new(bytes);
        while let Some(row) = r.next() {
            let s = row.unwrap();
            let line = r.lines();
            idx.push(s, r.record_offset(), line);
        }
        idx
    }

    #[test]
    fn every_page_reads_back_exactly() {
        for crlf in [false, true] {
            let bytes = file(1000, crlf);
            let idx = index(&bytes);
            assert_eq!(idx.len(), 4);
            assert_eq!(idx.pages[3].records, 1000 - 3 * 256);
            let all = crate::Window::read(&bytes[..]).unwrap();
            let mut cur = Cursor::new(&bytes);
            let mut every = Vec::new();
            for p in &idx.pages {
                cur.seek(SeekFrom::Start(p.offset)).unwrap();
                every.extend(read_page(&mut cur, p).unwrap());
            }
            assert_eq!(every.len(), 1000);
            assert_eq!(every[999].ms, 9990);
            // The last page equals the tail window the viewer opens on.
            assert_eq!(&every[744..], &all.iter().copied().collect::<Vec<_>>()[..]);
            assert!(every.windows(2).all(|w| w[1].ms > w[0].ms));
        }
    }

    #[test]
    fn misses_are_counted_per_page_and_navigable() {
        let idx = index(&file(1000, false));
        // Misses at records 7, 307, 607, 907: pages 0, 1, 2 and 3.
        assert_eq!(
            idx.pages.iter().map(|p| p.missed).collect::<Vec<_>>(),
            [1, 1, 1, 1]
        );
        assert_eq!(idx.next_with_misses(1), Some(2));
        assert_eq!(idx.next_with_misses(3), None);
        assert_eq!(idx.prev_with_misses(2), Some(1));
        assert_eq!(idx.prev_with_misses(0), None);
        assert_eq!(idx.pages[1].first_record, 256);
        assert_eq!(idx.pages[1].prev_ms, Some(2550));
    }

    #[test]
    fn a_changed_file_is_reported_with_its_line() {
        let bytes = file(600, false);
        let idx = index(&bytes);
        let p = idx.pages[1];
        // Corrupt the first record of page 1.
        let mut changed = bytes.clone();
        let at = p.offset as usize;
        changed[at] = b'x';
        let mut cur = Cursor::new(&changed);
        cur.seek(SeekFrom::Start(p.offset)).unwrap();
        let e = read_page(&mut cur, &p).unwrap_err();
        assert_eq!(e.line(), Some(258));
        // A truncated file is caught too.
        let short = &bytes[..p.offset as usize + 20];
        let mut cur = Cursor::new(short);
        cur.seek(SeekFrom::Start(p.offset)).unwrap();
        assert!(read_page(&mut cur, &p).is_err());
    }

    #[test]
    fn index_memory_stays_small() {
        assert!(std::mem::size_of::<Page>() <= 48);
    }
}
