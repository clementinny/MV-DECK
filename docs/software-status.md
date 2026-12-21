# MV-DECK ZERO · Software status

Maintained on the software branch. Hardware status lives in `docs/hardware-status.md` on the hardware branch. Last updated 21 December 2026, milestone M1.

## Working now

| Feature | Where | Evidence |
| --- | --- | --- |
| Desktop replay app at 1024 × 600, windowed or full screen, no hardware needed | [`desktop/`](../desktop/) | [Screenshots](../desktop/screenshots/), 37 tests |
| Bundled synthetic demo, always labelled DEMO | `desktop/src/model.rs` | Opens on the first miss at 1400 ms |
| Dashboard, Replay and Sources views with honest capability status | `desktop/src/ui/` | Only Replay is marked available |
| Play, pause, step, dial scrub, coarse dial, seek by chart or timeline, next/previous miss, speed 0.25×–10× | `desktop/src/model.rs` | Model and UI tests |
| CSV loading on a worker thread with progress, cancellation and line-numbered errors | `desktop/src/loader.rs` | A failed load keeps the previous capture |
| Bounded memory: latest 256 records plus constant-size whole-file statistics | `rust/capture.rs` | 1,000,000-row file adds a few MiB |
| Shared dependency-free core: streaming reader, window, summary, miss runs, dips, gaps | `rust/lib.rs` | CLI SVG still byte-identical |

## Launch

```sh
cd desktop
cargo run --release                       # demo
cargo run --release -- capture.csv        # your file
cargo run --release -- --fullscreen       # instrument view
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
| `cd rust && cargo test --locked --offline` | 25 passed (14 library, 2 fixture, 6 replay, 3 runtime) |
| `cd rust && cargo build --release --locked --offline` | built |
| `target/release/replay \| diff -u replay.svg -` | identical |
| `target/release/fixture 1000000 \| target/release/replay - > report.svg` and grep | `256 of 1000000 samples shown` found |
| `cd desktop && cargo fmt --check` | clean |
| `cd desktop && cargo clippy --locked --all-targets -- -D warnings` | clean |
| `cd desktop && cargo test --locked` | 37 passed, headless |
| `cd desktop && cargo build --release --locked` | built, 8.4 MB |
| `cargo build --release --locked --target aarch64-unknown-linux-gnu` with `aarch64-linux-gnu-gcc` | built, 7.2 MB, needs only libc, libm, libgcc_s. Not run on the target. |

CLI peak memory on this host, five runs via `wait4`, against a baseline build of P03 commit `7339502` on the same host:

| Rows | This branch, median | P03 baseline, median |
| ---: | ---: | ---: |
| 1,000 | 2,256 KiB | 2,176 KiB |
| 1,000,000 | 2,268 KiB | 2,176 KiB |

The README's 1,184/1,192 KiB figures came from a different host and toolchain. Input size still does not change memory.

Desktop peak memory, one run each, Xvfb and llvmpipe: 113 MiB with the demo, 117 MiB with a 1,000,000-row file. Mostly the software renderer.

## Limitations

- Only the latest 256 records of a file are viewable. Whole-file statistics are shown separately and labelled. Paging through earlier windows with a seekable index is a candidate for M2.
- No live sources yet. Simulated streams, the RP2040 CDC link and the ESP32 UART link are listed as not available.
- The dip rule is a fixed median minus 150 mV over the loaded window. It is not configurable in the UI yet.
- Not run on the NanoPi R76S. GPU driver, display mode, touch device and DPI on the real image are unknown.
- Screenshots come from software rendering under Xvfb, not the target panel.
- Root `README.md` uses the name MV-DECK ZERO and links to the desktop app, at Vasi's request.

## Next step

M2: draft `docs/protocol.md` with golden frames, a simulator source behind the same `Capture` interface, a power view with clearly synthetic data, and replay export.

## For Codex

| ID | Question | Software impact | State |
| --- | --- | --- | --- |
| HW-01 | NanoPi R76S OS image, GPU driver (Panfrost or vendor), and whether the session is X11, Wayland or bare KMS | Decides whether the glow/OpenGL backend runs as is | simulator unblocked · waiting for target |
| HW-02 | U12 touch controller: USB HID multitouch or single-touch, and its reported resolution | Touch mapping and DPI at 1024 × 600 | waiting for bench |
| HW-03 | J3 EC11: detents per revolution and pulses per detent | One detent must fire exactly one scrub action | firmware M3 |
| HW-04 | Which interface carries each panel action: HID keyboard, HID mouse wheel or CDC | Prevents a detent or click arriving twice | proposal: dial as HID wheel, J2 as arrows and Enter, J5 ESC as Escape, all over HID; CDC for status only |
| HW-05 | UART6 path, logic levels and console conflicts for U20 ↔ U10 | Transport for the ESP32 protocol | simulator unblocked · waiting for bench |
| HW-06 | Supply monitor for real captures: INA226 on CH1 or the DC board | Source of the `mv` column in live sessions | waiting for decision |

The product name is **MV-DECK ZERO** from 21 December 2026. Software now shows it in the window title, top bar, `--version` and documentation. Technical identifiers stay `mv-deck` (binary, Cargo packages, app id) so scripts and CI keep working. The root README now uses the new name too. Hardware documents and published PDFs are left for you.

Desktop CI was added as a separate `desktop` job in `.github/workflows/design.yml`. The existing hardware and Rust jobs are unchanged. Nothing under `hardware/`, KiCad files, published PDFs or enclosure assets was touched.
