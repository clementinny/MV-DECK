//! Reads captures on a worker thread so the render loop never blocks on I/O.
use crate::model::{Capture, LoadError, SourceKind};
use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

pub enum Event {
    Progress {
        generation: u64,
        records: u64,
    },
    Done {
        generation: u64,
        result: Box<Result<Capture, LoadError>>,
    },
}

pub struct Loader {
    tx: Sender<Event>,
    rx: Receiver<Event>,
    /// The generation that may still run. Older workers stop early.
    current: Arc<AtomicU64>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Loader {
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        let (tx, rx) = channel();
        Self {
            tx,
            rx,
            current: Arc::new(AtomicU64::new(0)),
            wake: Arc::new(wake),
        }
    }

    /// Run any capture-producing job on a worker thread, for example
    /// reading one page of a long file.
    pub fn run(
        &self,
        generation: u64,
        job: impl FnOnce() -> Result<Capture, LoadError> + Send + 'static,
    ) {
        self.current.store(generation, Ordering::Relaxed);
        let tx = self.tx.clone();
        let wake = Arc::clone(&self.wake);
        std::thread::Builder::new()
            .name("capture-page".into())
            .spawn(move || {
                let _ = tx.send(Event::Done {
                    generation,
                    result: Box::new(job()),
                });
                wake();
            })
            .expect("spawn page thread");
    }

    pub fn load(&self, generation: u64, path: PathBuf, kind: fn(PathBuf) -> SourceKind) {
        self.current.store(generation, Ordering::Relaxed);
        let tx = self.tx.clone();
        let current = Arc::clone(&self.current);
        let wake = Arc::clone(&self.wake);
        std::thread::Builder::new()
            .name("capture-loader".into())
            .spawn(move || {
                let source = kind(path.clone());
                let result = if crate::model::is_session_log(&path) {
                    // Decode the whole session folder, then read the
                    // aligned CSV it produces like any other capture.
                    let dir = path.parent().map(PathBuf::from).unwrap_or_default();
                    match mv_deck::rawlog::session_csv(&dir) {
                        Err(e) => Err(LoadError::open(&source, &e)),
                        Ok((None, _)) => Err(LoadError {
                            source: source.label(),
                            kind: crate::model::LoadErrorKind::Open(
                                "the session has fewer than two reports with a supply reading"
                                    .into(),
                            ),
                        }),
                        Ok((Some((csv, _)), _)) => Capture::read(source, csv.as_bytes(), |_| true),
                    }
                } else {
                    match File::open(&path) {
                        Err(e) => Err(LoadError::open(&source, &e)),
                        Ok(file) => Capture::read(
                            source,
                            BufReader::with_capacity(64 * 1024, file),
                            |records| {
                                let _ = tx.send(Event::Progress {
                                    generation,
                                    records,
                                });
                                wake();
                                current.load(Ordering::Relaxed) == generation
                            },
                        ),
                    }
                };
                let _ = tx.send(Event::Done {
                    generation,
                    result: Box::new(result),
                });
                wake();
            })
            .expect("spawn loader thread");
    }

    /// Mark every running worker as stale.
    pub fn cancel(&self, generation: u64) {
        self.current.store(generation, Ordering::Relaxed);
    }

    pub fn poll(&self) -> impl Iterator<Item = Event> + '_ {
        self.rx.try_iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn wait(loader: &Loader) -> (u64, Result<Capture, LoadError>) {
        let start = Instant::now();
        loop {
            for e in loader.poll() {
                if let Event::Done { generation, result } = e {
                    return (generation, *result);
                }
            }
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "loader timed out"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn temp(name: &str, body: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mv-deck-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(name);
        std::fs::write(&p, body).unwrap();
        p
    }

    #[test]
    fn loads_file_in_background() {
        let l = Loader::new(|| {});
        let mut body = String::from("ms,mv,received\n");
        for i in 0..20_000 {
            body.push_str(&format!("{i},3300,1\n"));
        }
        l.load(3, temp("big.csv", &body), SourceKind::Imported);
        let (g, r) = wait(&l);
        assert_eq!(g, 3);
        let c = r.unwrap();
        assert_eq!(c.total.records, 20_000);
        assert_eq!(c.samples.len(), 256);
    }

    #[test]
    fn reports_missing_file_and_parse_line() {
        let l = Loader::new(|| {});
        l.load(
            1,
            PathBuf::from("/nonexistent/mv-deck.csv"),
            SourceKind::Imported,
        );
        let (_, r) = wait(&l);
        assert!(r.unwrap_err().to_string().contains("cannot open"));
        l.load(
            2,
            temp("bad.csv", "ms,mv,received\n0,1,1\n1,1,7\n"),
            SourceKind::Imported,
        );
        let (_, r) = wait(&l);
        let e = r.unwrap_err();
        assert_eq!(e.line(), Some(3));
        assert_eq!(e.to_string(), "bad.csv: line 3: invalid sample");
    }
}
