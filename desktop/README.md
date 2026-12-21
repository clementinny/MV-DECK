# MV-DECK ZERO · Desktop replay

The replay application of **MV-DECK ZERO**, a native Rust program for the handheld's 1024 × 600 display. It also runs as an ordinary Linux window and needs no hardware. It opens on a **synthetic** capture, always labelled DEMO, in which four expected wireless reports go missing. Turn the dial or scrub back and the supply voltage can be seen falling 100 ms before the first miss. The records show timing. They do not prove that power caused the fault.

![Replay view at 1024 × 600 with the synthetic demo](screenshots/replay-1024x600.png)

<sub>Real screenshots of the running app at 1024 × 600, rendered by Mesa llvmpipe under Xvfb. The data is the bundled synthetic sample.</sub>

## Run it

From this directory, with a recent stable Rust toolchain:

```sh
cargo run --release
```

Open a capture, start full screen or choose the first view:

```sh
cargo run --release -- ../rust/demo.csv
cargo run --release -- --fullscreen --view replay
```

`mv-deck --help` lists the options. A capture can also be dropped onto the window or opened with **Open CSV…**, which uses a built-in touch-friendly picker. The CSV contract is the same one the [CLI](../rust/README.md#replay-a-capture) reads.

**Runtime libraries.** The binary links only to libc. The windowing and OpenGL libraries load at start-up: an X11 or Wayland session, `libxkbcommon` (for X11 also `libxkbcommon-x11`) and an OpenGL ES 2.0 or OpenGL 3 driver. On Debian or Ubuntu this is typically `libxkbcommon-x11-0` and `libgl1-mesa-dri`. Without a display the program exits with a clear error.

## What it does

| View | Purpose |
| --- | --- |
| Dashboard | The headline fault, three key numbers, the active source and honest link status. No device readings are shown until a controller is connected. |
| Replay | Supply trace, one mark per expected report, the dip limit, the dip that leads the first miss, the selected record and window versus whole-file statistics. |
| Sources | Demo and CSV sources, recent load errors with line numbers, and the capability registry with what this build really provides. |

Recorded misses are orange crossed squares and shaded bands. Intervals with no record at all are hatched and labelled *no record*. Shape and text carry the meaning, not colour alone.

**Dip detection.** The dip limit is the median supply voltage of the loaded window minus 150 mV. A dip leads a miss episode if it started at or before the first miss and was still below the limit on the record before it. The rule lives in [`rust/analysis.rs`](../rust/analysis.rs) and is not tuned to the demo.

**Long files.** The reader streams the file once on a worker thread. It keeps the latest 256 records for display and computes whole-file counts, misses and extremes in constant memory. The view states which numbers belong to which. Earlier rows remain in the file and are not implied to be on screen.

**Errors.** A failed load keeps the current capture on screen and reports the file, line and a hint. The app never replaces a failed source with demo data.

## Controls

| Key | Action |
| --- | --- |
| Space or Enter | Play or pause (from the end, replays from the start) |
| ← → | Step one report |
| `[` `]`, `,` `.` or mouse wheel over the chart | Dial: scrub one report per detent |
| C | Dial: ×1 or ×10 reports per detent |
| N, P | Next or previous miss episode |
| Home, End | Start, end |
| ↑ ↓ | Faster, slower (0.25× to 10× capture time) |
| O | Open CSV |
| 1 2 3 | Dashboard, Replay, Sources |
| F11 | Full screen. *Exit full screen* and *Quit* stay on screen. |
| H | Help |
| Tab | Focus controls. Arrows then move focus and Enter presses, like the five-way pad. |
| Esc | Back: closes help or the picker, pauses, returns to the dashboard, leaves full screen |

Touch: tap or drag the chart or timeline to seek. All controls are at least 46 px tall. Every input maps to one `Action` in [`model.rs`](src/model.rs), so the panel controller can drive the same actions later. Touchpad scrolling is accumulated into whole detents so one notch fires once.

## Verify

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
```

The tests run without a display or GPU. They cover playback (every record reached once across pause and resume), seeking and clamping, miss navigation, coarse dial mode, failed and stale loads, 257 and 1,000-record windows, background loading, the file picker, wheel detents, and UI tests at exactly 1024 × 600 with [egui_kittest](https://crates.io/crates/egui_kittest): controls on screen and touch-sized, keyboard-only operation, Tab reaching every replay control, and error banners with line numbers.

## Measurements

On x86-64 Linux under Xvfb with Mesa llvmpipe (software OpenGL), release build:

| Input | Peak resident memory |
| --- | ---: |
| Bundled demo, 31 rows | 113 MiB |
| 1,000,000 rows, 15.9 MB | 117 MiB |

One run each, read from `/proc/<pid>/status` VmHWM about six seconds after start. Most of the figure is the software renderer. The large file adds a few MiB because only 256 records are held. A hardware OpenGL driver on the NanoPi will differ and still needs measuring.

## ARM64

The application cross-compiles for the NanoPi R76S:

```sh
rustup target add aarch64-unknown-linux-gnu
CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc \
  cargo build --release --locked --target aarch64-unknown-linux-gnu
```

This produces a 7.2 MB stripped binary that needs only libc, libm and libgcc_s. It has not yet run on the target. Display, GPU driver and touch input on the R76S image are unverified.

## Layout

| File | Role |
| --- | --- |
| `src/model.rs` | Application state, actions and playback clock. No GUI types. |
| `src/loader.rs` | Worker-thread CSV loading with progress and cancellation |
| `src/input.rs` | Keyboard and wheel mapping |
| `src/browser.rs` | File picker listing, capped at 500 entries |
| `src/ui/` | Shell, dashboard, replay, sources, chart and drawing helpers |
| `src/theme.rs` | Palette and type scale |
| `assets/fonts/` | Inter subset with tabular digits, [SIL OFL 1.1](assets/fonts/LICENSE-OFL.md) |

Parsing and analysis come from the dependency-free `mv-deck` library in [`../rust`](../rust/). The GUI dependencies stay in this package, so the CLI keeps building offline with the standard library only.
