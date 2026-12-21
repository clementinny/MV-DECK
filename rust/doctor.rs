//! `mv-deck-doctor`: a bring-up report for MV-DECK ZERO on Linux.
//!
//! Usage: `doctor [--root DIR]`. The checks live in
//! [`mv_deck::hostcheck`]; see there for what they read.
use mv_deck::hostcheck::{report, Host};
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let mut root = PathBuf::from("/");
    while let Some(a) = args.next() {
        match a.as_str() {
            "--root" => match args.next() {
                Some(r) => root = PathBuf::from(r),
                None => {
                    eprintln!("--root needs a folder");
                    return ExitCode::from(2);
                }
            },
            "-h" | "--help" => {
                println!("usage: mv-deck-doctor [--root DIR]\nRead-only bring-up checks for MV-DECK ZERO. Exit status 1 if any check fails.");
                return ExitCode::SUCCESS;
            }
            "--version" => {
                println!("mv-deck-doctor {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("unknown argument {other}; try --help");
                return ExitCode::from(2);
            }
        }
    }
    let host = Host::here(root);
    let (text, ok) = report(&host);
    print!("{text}");
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
