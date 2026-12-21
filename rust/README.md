# MV-DECK ZERO · Rust tools

Five small binaries share one Cargo package with the `mv_deck` library. All forbid unsafe code and depend only on the standard library and the in-repository [wire-format crate](../protocol/). The library ([`lib.rs`](lib.rs)) holds the streaming CSV reader, the 256-record window, whole-file statistics, timing analysis, and the [controller protocol](../docs/protocol.md) codec with its link session, simulator and recorder. The [desktop replay app](../desktop/) reuses it. Run these commands from this directory with a recent stable Rust toolchain. The examples below use a POSIX shell.

## Replay a capture

```sh
cargo run --locked --offline --quiet > report.svg
```

Open `report.svg` in a browser. Hover over the individual samples for their timestamps and values. The default [demo](demo.csv) is synthetic. Two independent observations share a clock. A supply monitor reports millivolts while a receiver records whether the expected message arrived.

![Synthetic supply dip and four missing messages](replay.svg)

For your own file, use `cargo run --quiet -- capture.csv > report.svg`. Pass `-` to read standard input. The program writes the report at end of input. It accepts a simple numeric CSV with exactly this header and one row per expected transmission opportunity.

```csv
ms,mv,received
0,3300,1
100,3120,1
200,2870,0
300,3280,1
```

| Column | Meaning |
| --- | --- |
| ms | Strictly increasing elapsed milliseconds, unsigned 32-bit integer |
| mv | Millivolts sampled independently of the radio link, unsigned 16-bit integer |
| received | 1 for a received message, 0 for an explicitly recorded miss |

A skipped timestamp alone does not count as a missed message. Align the two streams first. The reader rejects malformed rows, invalid UTF-8, duplicate timestamps, fewer than two samples and lines longer than 96 bytes including the line ending. The chart and summary cover the **latest 256 rows**. Archive the source file to retain earlier events.

## Memory experiment

A long session should not require keeping the whole log in RAM. The [reader](replay.rs) reuses one line buffer and rotates through 256 slots. The [renderer](plot.rs) streams SVG to the output writer. The slots occupy 2,048 bytes on the tested x86-64 build. Process memory also includes the runtime, stack and I/O buffers.

| Synthetic input | CSV size | Rows retained | Median peak RSS | Range |
| ---: | ---: | ---: | ---: | ---: |
| 1,000 rows | 12,903 B | 256 | 1,184 KiB | 1,136–1,196 KiB |
| 1,000,000 rows | 15,888,903 B | 256 | 1,192 KiB | 1,136–1,196 KiB |

Five fresh processes per file on x86-64 Linux, rustc 1.85.1, release profile. Peak resident memory comes from the child process via Linux wait4. The file generator ran separately. The observed ranges overlap. These numbers describe this host. A NanoPi measurement is still needed.

To repeat on Linux with GNU time, run each file five times and compare maximum resident set size in KiB.

```sh
cargo build --release --offline --locked
for n in 1000 1000000; do
  target/release/fixture "$n" > target/capture.csv
  for i in 1 2 3 4 5; do
    /usr/bin/time -f '%M KiB' target/release/replay target/capture.csv > report.svg
  done
done
```

To exercise the streaming path without a large file, run the following command.

```sh
target/release/fixture 1000000 | target/release/replay - > report.svg
```

## Estimate runtime across supply rails

```sh
cargo run --quiet --bin runtime -- 26.64 0.85 5:1:0.90 3.3:0.5:0.85
```

The first two numbers are nominal watt-hours and the usable fraction. Each additional argument gives volts, average amps and conversion efficiency for one independent output rail, separated by colons. Sum the input watts for each rail and divide usable watt-hours by that total.

The illustrative inputs above deliver 6.65 W and draw about 7.50 W, for an estimated 3.02 hours. Actual loads and regulator efficiencies remain unmeasured. Count downstream devices once. See [power planning](../docs/power.md) for the measurement procedure.

## Watch a controller link

`linkmon` decodes the [controller protocol](../docs/protocol.md) from a serial device, a file or standard input and prints one line per frame with the link counters. `simstream` writes the simulated controller's bytes, so the pair works without hardware:

```sh
cargo build --release
target/release/simstream 15 | target/release/linkmon -
stty -F /dev/ttyS6 115200 raw -echo && target/release/linkmon /dev/ttyS6
```

`linkmon --frames FILE` prints every frame without the session rules, which is how to read the requests a host sent: `tx-NNNN.bin` in a session folder carries no HELLO.

See [firmware.md](../docs/firmware.md) for the bench checklist.

## Check a board

`doctor` (installed as `mv-deck-doctor`) runs read-only checks for MV-DECK ZERO: system and board model, display session, GPU device nodes, memory, temperature, `dialout` membership, `/dev/ttyS6` and USB serial ports, known controllers on USB, the touch screen, and the app's folders. Each problem comes with a hint, and the exit status is 1 if any check fails. Home folders are printed as `~` and no user or host name appears, so the report can be pasted as it is.

```sh
target/release/doctor
```

## Verify the tools

```sh
cargo fmt --check
cargo test --offline --locked
```

The test suite covers buffer wraparound, input limits, malformed records, timestamp boundaries and energy calculations. CI also regenerates the chart and runs a million-row pipeline.
