# MV-DECK ZERO · Software status

Maintained on the software branch. Hardware status lives in `docs/hardware-status.md` on the hardware branch. Last updated 21 December 2026: M1 complete, M2 protocol draft and simulator.

## Working now

| Feature | Where | Evidence |
| --- | --- | --- |
| Desktop replay app at 1024 × 600, windowed or full screen, no hardware needed | [`desktop/`](../desktop/) | [Screenshots](../desktop/screenshots/), 40 tests |
| Bundled synthetic demo, always labelled DEMO | `desktop/src/model.rs` | Opens on the first miss at 1400 ms |
| Dashboard, Replay, Live and Sources views with honest capability status | `desktop/src/ui/` | Only Replay is marked available; power is marked simulated |
| Play, pause, step, dial scrub, coarse dial, seek by chart or timeline, next/previous miss, speed 0.25×–10× | `desktop/src/model.rs` | Model and UI tests |
| CSV loading on a worker thread with progress, cancellation and line-numbered errors | `desktop/src/loader.rs` | A failed load keeps the previous capture |
| Bounded memory: latest 256 records plus constant-size whole-file statistics | `rust/capture.rs` | 1,000,000-row file adds a few MiB |
| Shared dependency-free core: streaming reader, window, summary, miss runs, dips, gaps | `rust/lib.rs` | CLI SVG still byte-identical |
| Controller protocol draft 0.1, wire version 1: COBS, CRC-16, typed messages, golden vectors | [`docs/protocol.md`](protocol.md), `rust/protocol.rs` | Golden vectors and COBS reference vectors in tests |
| Link session: epochs per boot, sequence-gap loss, tick wrap versus clock reset, time alignment with spread, stale detection | `rust/link.rs` | Unit tests |
| Synthetic controller over the real wire format with corruption, drops, reboot | `rust/sim.rs` | Every injected corruption is rejected (200 seeds) |
| Live view: rolling supply and load, energy over valid samples only, link counters, fault buttons, Save and replay | `desktop/src/live.rs`, `desktop/src/ui/live_view.rs` | End-to-end UI test |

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
| `python3 -m unittest discover -s tests -v` | 8 passed |
| `cd rust && cargo fmt --check` | clean |
| `cd rust && cargo clippy --locked --offline --all-targets -- -D warnings` | clean |
| `cd rust && cargo test --locked --offline` | 50 passed (39 library, 2 fixture, 6 replay, 3 runtime) |
| `cd rust && cargo build --release --locked --offline` | built |
| `target/release/replay \| diff -u replay.svg -` | identical |
| `target/release/fixture 1000000 \| target/release/replay - > report.svg` and grep | `256 of 1000000 samples shown` found |
| `cd desktop && cargo fmt --check` | clean |
| `cd desktop && cargo clippy --locked --all-targets -- -D warnings` | clean |
| `cd desktop && cargo test --locked` | 40 passed, headless, stable across 6 consecutive runs |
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

- Only the latest 256 records of a file are viewable. Whole-file statistics are shown separately and labelled. Paging through earlier windows with a seekable index is still to do.
- The only live source is the simulator. No serial or USB reader exists yet; the simulator thread stands in for one and uses the same bounded queue.
- Live history is kept in memory for about five minutes per series and is not written to disk continuously. Rotated on-disk logs and raw-stream capture belong to M4.
- Protocol requests and acknowledgements are specified but the host does not send them yet. Clock drift is not corrected within an epoch.
- The dip rule is a fixed median minus 150 mV over the loaded window. It is not configurable in the UI yet.
- Not run on the NanoPi R76S. GPU driver, display mode, touch device and DPI on the real image are unknown.
- Screenshots come from software rendering under Xvfb, not the target panel.
- Root `README.md` is unchanged. A link to the desktop app is proposed for review with Vasi and Codex.

## Next step

M3: firmware skeletons that speak wire version 1. RP2040: HID input plus a CDC status link. ESP32: HELLO, HEARTBEAT and one SAMPLE channel over UART. Both build for the real targets with the board variants and toolchains recorded. Then a host serial reader replaces the simulator thread behind the same queue.

## For Codex

| ID | Question | Software impact | State |
| --- | --- | --- | --- |
| HW-01 | NanoPi R76S OS image, GPU driver (Panfrost or vendor), and whether the session is X11, Wayland or bare KMS | Decides whether the glow/OpenGL backend runs as is | simulator unblocked · waiting for target |
| HW-02 | U12 touch controller: USB HID multitouch or single-touch, and its reported resolution | Touch mapping and DPI at 1024 × 600 | waiting for bench |
| HW-03 | J3 EC11: detents per revolution and pulses per detent | One detent must fire exactly one scrub action | firmware M3 |
| HW-04 | Which interface carries each panel action: HID keyboard, HID mouse wheel or CDC | Prevents a detent or click arriving twice | proposal: dial as HID wheel, J2 as arrows and Enter, J5 ESC as Escape, all over HID; CDC for status only |
| HW-05 | UART6 path, logic levels and console conflicts for U20 ↔ U10 | Transport for the ESP32 protocol | simulator unblocked · waiting for bench |
| HW-06 | Supply monitor for real captures: INA226 on CH1 or the DC board | Source of the `mv` column in live sessions | waiting for decision |
| P-01…P-04 | UART6 baud and flow control, RP2040 USB and PIO budget, tick source, no input events on CDC | See [protocol.md](protocol.md#open-questions-for-codex) | please review the draft |

The product name is **MV-DECK ZERO** from 21 December 2026. Software now shows it in the window title, top bar, `--version` and documentation. Technical identifiers stay `mv-deck` (binary, Cargo packages, app id) so scripts and CI keep working. The root README, hardware documents and published PDFs are left for you.

Please review [`docs/protocol.md`](protocol.md), especially the transport assumptions. The golden vectors are what firmware must produce byte for byte.

Desktop CI was added as a separate `desktop` job in `.github/workflows/design.yml`. The existing hardware and Rust jobs are unchanged. Nothing under `hardware/`, KiCad files, published PDFs or enclosure assets was touched.
