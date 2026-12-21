# MV-DECK ZERO · Software status

Maintained on the software branch. Hardware status lives in `docs/hardware-status.md` on the hardware branch. Last updated 21 December 2026: M1 complete, M2 protocol and simulator, M3 firmware for both controllers, M4 serial source, session logs and VL53L0X ranging, M5 Debian packages for the NanoPi, M6 compare, report export and session replay, M7 paging through long files, M8 settings and calibration, M9 bring-up kit. Nothing has run on the target hardware yet.

## Working now

| Feature | Where | Evidence |
| --- | --- | --- |
| Desktop replay app at 1024 × 600, windowed or full screen, no hardware needed | [`desktop/`](../desktop/) | [Screenshots](../desktop/screenshots/), 61 tests |
| Bundled synthetic demo, always labelled DEMO | `desktop/src/model.rs` | Opens on the first miss at 1400 ms |
| Dashboard, Replay, Compare, Live, Sources and Settings views with honest capability status | `desktop/src/ui/` | Only Replay is marked available; power, distance and panel input are marked "not on hardware yet" |
| Play, pause, step, dial scrub, coarse dial, seek by chart or timeline, next/previous miss, speed 0.25×–10× | `desktop/src/model.rs` | Model and UI tests |
| CSV loading on a worker thread with progress, cancellation and line-numbered errors | `desktop/src/loader.rs` | A failed load keeps the previous capture |
| Bounded memory: latest 256 records plus constant-size whole-file statistics | `rust/capture.rs` | 1,000,000-row file adds a few MiB |
| Paging through long files: a seekable index of 256-record pages (byte offset, line, first record, miss count); Earlier/Later, a clickable file map and next/previous miss across pages; each page is re-read and re-validated on demand | `rust/pages.rs`, `desktop/src/ui/replay.rs` | 1,000,000 rows give 3,907 pages, about 160 KB of index; a file changed after opening is reported, not shown |
| Shared dependency-free core: streaming reader, window, summary, miss runs, dips, gaps | `rust/lib.rs` | CLI SVG still byte-identical |
| Controller protocol draft 0.1, wire version 1: COBS, CRC-16, typed messages, golden vectors | [`docs/protocol.md`](protocol.md), `rust/protocol.rs` | Golden vectors and COBS reference vectors in tests |
| Link session: epochs per boot, sequence-gap loss, tick wrap versus clock reset, time alignment with spread, stale detection | `rust/link.rs` | Unit tests |
| Synthetic controller over the real wire format with corruption, drops, reboot | `rust/sim.rs` | Every injected corruption is rejected (200 seeds) |
| Live view: rolling supply and load, energy over valid samples only, link counters, fault buttons, Save and replay | `desktop/src/live.rs`, `desktop/src/ui/live_view.rs` | End-to-end UI test |
| Shared `no_std` wire crate used by firmware and Linux | [`protocol/`](../protocol/) | Golden vectors checked in the crate and in the host tests; builds for thumbv6m |
| RP2040 panel firmware: HID keyboard and mouse, CDC status, expander-loss release, watchdog | [`firmware/panel-rp2040`](../firmware/panel-rp2040/), [`firmware/panel-logic`](../firmware/panel-logic/) | Builds to a 24 KB UF2; 8 logic tests. **Not run on hardware.** |
| ESP32 sensor firmware: UART link, HELLO/HEARTBEAT, INA226 bus and shunt voltage, VL53L0X identity | [`firmware/sensor-esp32`](../firmware/sensor-esp32/) | Builds; `espflash save-image` accepts it. **Not run on hardware.** |
| Serial source in the desktop app: port list, baud toggle, `--serial`, reconnect, honest NO PORT state | `desktop/src/live.rs` | End-to-end test through a real pseudo-terminal (`tools/ptyfeed.py`) |
| Raw session log on disk with rotation and drop counters | `rust/rawlog.rs` | Round trip, rotation limits and corrupt-index tests |
| VL53L0X ranging on the ESP32 (SAMPLE channel 2, µm, device validity) | [`firmware/vl53l0x`](../firmware/vl53l0x/) | 4 tests against a register-level sensor model. **Not run on hardware.** |
| Debian packages (arm64 and amd64) with menu entry, icon, optional full-screen autostart and the bench tools | `desktop/packaging/`, [install.md](install.md) | The amd64 package installs and runs `mv-deck --version`, `linkmon` and `mv-deck-doctor` in CI; arm64 is built as an artifact |
| Distance in the Live view (lower plot and latest reading) when a controller sends it | `desktop/src/ui/live_view.rs` | Recorder test for channel and unit matching |
| Compare view: two captures, nine measures with changes, overlaid traces, careful verdict | `desktop/src/ui/compare.rs`, `rust/analysis.rs` | Metrics and verdict tests; end-to-end UI test |
| Shareable SVG report from the app, same renderer as the CLI, no file names | `rust/plot.rs` (now in the library) | CLI SVG still byte-identical; UI test checks the file |
| Open a raw session log (`link-NNNN.bin`) in Replay | `rust/rawlog.rs`, `desktop/src/loader.rs` | Session-to-capture test; UI test opens a logged session as RECORDED |
| Bench link monitor and simulated byte stream | `rust/linkmon.rs`, `rust/simstream.rs` | `simstream 13 \| linkmon -` decodes with zero errors in CI |
| Settings view (gear button or key 6), saved at once to `settings.conf` in the user's config folder: serial speed, captures folder, start view, full-screen autostart at login | `desktop/src/settings.rs`, `desktop/src/ui/settings.rs` | Round-trip and bad-line tests; UI test saves, restarts and reads back; text fields do not trigger shortcuts |
| Calibration: one-point supply correction against a multimeter (limited to ±10 %), shunt resistance turning channel 3 shunt voltage into current; synthetic values are never corrected | `rust/record.rs`, [protocol.md](protocol.md) channel 3 | Recorder tests; end-to-end test through a pseudo-terminal with an uncalibrated controller |
| Bring-up checks: `mv-deck-doctor` reports system, display, GPU, memory, temperature, `dialout`, `/dev/ttyS6`, USB controllers, touch and folders, with a hint per problem and no user or host names | [`rust/doctor.rs`](../rust/doctor.rs), [install.md](install.md) | 4 tests against fake `/proc`, `/sys`, `/dev` trees, including touch detection by capability bits; installed and run in CI |
| Ready-to-flash firmware from CI: `mv-deck-panel-uf2` and `mv-deck-sensor-esp32` (merged image for address 0x0, plus the ELF) | `.github/workflows/design.yml` | CI checks the bootloader, partition table and application magic bytes in the merged image |
| First-start guide in order, from blank board to calibrated readings, with what to send back at each step | [install.md](install.md) | Written from the wiki; not yet followed on a board |
| Receive path robustness: 40,000 random frames with valid CRCs and noise through deframer, session and recorder with corrections on | `rust/record.rs` | No panic, bounded history |
| Calibration label beside every live value: UNCAL, FACTORY, USER or SYNTHETIC | `desktop/src/ui/live_view.rs` | Checked in the pseudo-terminal test |

## Launch

```sh
cd desktop
cargo run --release                       # demo
cargo run --release -- capture.csv        # your file
cargo run --release -- --fullscreen       # instrument view
cargo run --release -- --simulate         # simulated live stream
```

Runtime needs an X11 or Wayland session, `libxkbcommon` (plus `libxkbcommon-x11` on X11) and an OpenGL ES 2.0 or OpenGL 3 driver.

## Tests run for this milestone

Environment: x86-64 Linux container, rustc 1.97.0, Python 3.13.18, Xvfb with Mesa llvmpipe for screenshots. All commands from the repository root unless noted.

| Command | Result |
| --- | --- |
| `python3 tools/check_design.py` | `P03 OK \| 51 assigned pins \| 27 harness positions` |
| `python3 -m unittest discover -s tests -v` | 10 passed, including the UF2 converter |
| `cd rust && cargo fmt --check` | clean |
| `cd rust && cargo clippy --locked --offline --all-targets -- -D warnings` | clean |
| `cd rust && cargo test --locked --offline` | 73 passed (57 library, 4 doctor, 2 fixture, 1 linkmon, 6 replay, 3 runtime) |
| `cd protocol && cargo test --locked` and `cargo build --target thumbv6m-none-eabi` | 5 passed; builds without std |
| `cd firmware/panel-logic && cargo test --locked` | 8 passed |
| `cd firmware/panel-rp2040 && cargo build --locked --release`, then `tools/uf2.py` | 24 KB, 95 UF2 blocks |
| `cd firmware/sensor-esp32 && cargo build --locked --release` (esp toolchain 1.100.0.0) | builds; `espflash save-image --chip esp32` writes a 96.5 KB image |
| `cd rust && cargo build --release --locked --offline` | built |
| `target/release/replay \| diff -u replay.svg -` | identical |
| `target/release/fixture 1000000 \| target/release/replay - > report.svg` and grep | `256 of 1000000 samples shown` found |
| `cd desktop && cargo fmt --check` | clean |
| `cd desktop && cargo clippy --locked --all-targets -- -D warnings` | clean |
| `cd desktop && cargo test --locked` | 61 passed, headless, including the pseudo-terminal tests |
| `cd desktop && cargo build --release --locked` | built, 8.5 MB |
| `cargo build --release --locked --target aarch64-unknown-linux-gnu` with `aarch64-linux-gnu-gcc` | built, 7.3 MB, needs only libc, libm, libgcc_s. Not run on the target. |
| `cargo check --release --locked --target x86_64-pc-windows-msvc` | type-checks. Vasi ran an M1 build on Windows and it opened correctly. |

CLI peak memory on this host, five runs via `wait4`, against a baseline build of P03 commit `7339502` on the same host:

| Rows | This branch, median | P03 baseline, median |
| ---: | ---: | ---: |
| 1,000 | 2,256 KiB | 2,176 KiB |
| 1,000,000 | 2,268 KiB | 2,176 KiB |

The README's 1,184/1,192 KiB figures came from a different host and toolchain. Input size still does not change memory.

Desktop peak memory, one run each, Xvfb and llvmpipe: 113 MiB with the demo, 117 MiB with a 1,000,000-row file, 114 MiB after 20 s of the simulated live stream. Mostly the software renderer. The Live view used about 37 % of one core with software rendering at roughly 20 redraws per second.

## Limitations

- Paging works for files on disk only. Captures held in memory (demo, the live stream before it is saved) show their latest 256 records.
- A page is re-read from the file when shown. If the file changes after it was opened, the page is refused with a message; reopen the file.
- The serial path is tested through a pseudo-terminal, not a real board. The Live view shows distance only when there is no load current, in the lower plot.
- Both firmware images are untested on hardware. Constants that need the bench are named in [firmware.md](firmware.md): the MCP23017 address, encoder edges per detent and joystick direction.
- Live history keeps about five minutes per series in memory; the raw session log on disk keeps everything.
- Corrections apply to new samples. Points already on screen keep the values they arrived with, and the raw log always keeps the controller's own values. A CSV saved from Live holds the corrected supply.
- The supply correction is a gain from one point. An offset or a second point needs a bench comparison first (B8).
- Protocol requests and acknowledgements are specified but the host does not send them yet. Clock drift is not corrected within an epoch.
- The dip rule is a fixed median minus 150 mV over the loaded window. It is not configurable in the UI yet.
- Not run on the NanoPi R76S. The wiki says the GPU and official desktop images should support the app, but the display mode, touch device and DPI are unverified on the board.
- Screenshots come from software rendering under Xvfb, not the target panel.
- Root `README.md` uses the name MV-DECK ZERO and links to the desktop app, at Vasi's request.

## Next step

Follow [install.md](install.md) on the board, step by step, and send back the `mv-deck-doctor` report first. Then the bench checklist B1–B10 in [firmware.md](firmware.md#bench-checklist), starting with B1 (RP2040 enumerates) and B6 (R76S UART6 loopback).

## For Codex

Codex was not available, so the software session reviewed the transport questions itself. The decisions and their basis are in [protocol.md](protocol.md#transport-decisions). Codex can overturn any of them.

| ID | Question | Software impact | State |
| --- | --- | --- | --- |
| HW-01 | NanoPi R76S OS image, GPU driver, and whether the session is X11, Wayland or bare KMS | Decides whether the glow/OpenGL backend runs as is, and whether a full desktop with a browser is available | **answered on paper** from the [wiki](https://wiki.friendlyelec.com/wiki/index.php/NanoPi_R76S). Mali-G52 MC3 with OpenGL ES up to 3.2. Official images with hardware acceleration include Ubuntu 24.04 LXQt (X11), Debian 13 GNOME (Wayland) and Debian 11 Xfce with Chromium. Proposal: start with Ubuntu 24.04 LXQt. Still to run on the board. |
| HW-02 | U12 touch controller: USB HID multitouch or single-touch, and its reported resolution | Touch mapping and DPI at 1024 × 600 | open · waiting for bench |
| HW-03 | J3 EC11: detents per revolution and pulses per detent | One detent must fire exactly one scrub action | decided in software: firmware divides edges by 4 or 2 per detent, set by counting 100 detents (P-04) |
| HW-04 | Which interface carries each panel action | Prevents a detent or click arriving twice | decided: all input over HID, CDC for status only, mapping in [protocol.md](protocol.md#scope) |
| HW-05 | UART6 path, logic levels and console conflicts for U20 ↔ U10 | Transport for the ESP32 protocol | **answered on paper** from the [wiki](https://wiki.friendlyelec.com/wiki/index.php/NanoPi_R76S): `/dev/ttyS6` on the CON7 0.5 mm FPC, pin 4 TX and pin 6 RX, 3.3 V. The console is on a separate header. Needs an FPC breakout and a loopback test (P-01). |
| HW-06 | Supply monitor for real captures: INA226 on CH1 or the DC board | Source of the `mv` column in live sessions | open · Vasi's decision |
| P-01…P-04 | Baud rate and flow control, RP2040 resource budget, tick source, no input on CDC | Firmware design for M3 | proposed in [protocol.md](protocol.md#transport-decisions); bench checks listed there |

The product name is **MV-DECK ZERO** from 21 December 2026. Software shows it in the window title, top bar, `--version` and documentation. Technical identifiers stay `mv-deck` (binary, Cargo packages, app id) so scripts and CI keep working. The root README uses the new name too. Hardware documents and published PDFs are left for you.

Nothing under `hardware/`, KiCad files, published PDFs or enclosure assets was touched. Desktop CI is a separate `desktop` job in `.github/workflows/design.yml`; the existing hardware and Rust jobs are unchanged.
