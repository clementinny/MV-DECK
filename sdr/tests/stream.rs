//! The streaming part of the binding against a stand-in for librtlsdr,
//! built from `fake_rtlsdr.c`. No receiver is needed.
#![cfg(target_os = "linux")]
use mv_deck_sdr::{load, SdrError};
use std::process::Command;
use std::sync::mpsc::channel;
use std::time::Duration;

#[test]
fn blocks_arrive_without_gaps_and_dropping_the_stream_frees_the_receiver() {
    let dir = env!("CARGO_TARGET_TMPDIR");
    let so = format!("{dir}/libfake_rtlsdr.so");
    let src = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake_rtlsdr.c");
    let built = Command::new("cc")
        .args(["-shared", "-fPIC", "-Wall", "-Werror", "-o", &so, src])
        .status()
        .expect("a C compiler is needed for this test");
    assert!(built.success());
    let open = || load(&[&so]).unwrap().open(0, 1_200_000);

    let sdr = open().unwrap();
    assert_eq!((sdr.name.as_str(), sdr.tuner()), ("Fake receiver", "R820T"));
    let (tx, rx) = channel::<Vec<u8>>();
    let sink = Box::new(move |b: &[u8]| {
        let _ = tx.send(b.to_vec());
    });
    let mut s = sdr.stream(1_024, sink).unwrap();
    let got: Vec<u8> = (0..20)
        .flat_map(|_| rx.recv_timeout(Duration::from_secs(2)).unwrap())
        .collect();
    assert!(got.iter().enumerate().all(|(i, b)| *b == i as u8));
    s.set_center_freq(98_800_000).unwrap();
    assert!(s.set_center_freq(2_000_000_000).is_err());
    assert!(!s.ended());
    assert_eq!(open().err(), Some(SdrError::Call("rtlsdr_open", -6)));
    drop(s);

    // Stopped before the library began to read, and unplugged while it does.
    drop(open().unwrap().stream(1_024, Box::new(|_| {})).unwrap());
    let mut s = open().unwrap().stream(1_024, Box::new(|_| {})).unwrap();
    s.set_center_freq(99_000_000).unwrap();
    for _ in 0..200 {
        if s.ended() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(s.ended());
}
