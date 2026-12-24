<div align="center">

<img src="docs/cover.png" width="100%" alt="MV-DECK ZERO. A handheld lab for connected devices. Concept render with a touchscreen, navigation pad, joystick and tuning dial.">

[**See a fault**](#four-missing-messages)　 · 　[**Open the desktop app**](desktop/)　 · 　[**Run the Rust demo**](rust/)　 · 　[**Explore the hardware**](docs/design.md)　 · 　[**View the design checks**](https://github.com/clementinny/MV-DECK/actions/workflows/design.yml)

</div>

## What happened just before the sensor went quiet?

A wireless sensor misses four updates, then starts working again. By the time you open a laptop, the fault is gone.

I'm building **MV-DECK ZERO** to capture those few seconds in the field. The idea is to hold one device, turn a dial to rewind, and see what happened to power, radio activity and device messages at the same moment.

**Available today** · A desktop replay app, offline Rust tools, a reproducible demo and two KiCad signal diagrams.<br>
**In development** · The handheld, live capture from real hardware and the on-device build of the interface.

## Four missing messages

Orange marks the moments a receiver expected an update and got nothing. The green line comes from an independent voltage monitor. In this **simulated example**, the supply starts falling 100 ms before the first missed message.

[![Rust replay showing voltage falling to 2.810 V and four missed reports between 1.4 and 1.7 seconds](rust/replay.svg)](rust/)

**What would I check next?** Repeat the test with a stable supply and the same radio setup. The timing makes power a good lead. A controlled repeat can tell us whether the dropouts follow the voltage dip.

The graphic above is the actual output of the [Rust program](rust/replay.rs). With Rust installed, run this from a clone in a POSIX shell and open `report.svg` in a browser.

```sh
cd rust
cargo run --quiet --locked --offline > report.svg
```

[Sample data](rust/demo.csv) · [Use your own capture](rust/#replay-a-capture) · [How the graph is drawn](rust/plot.rs)

The same capture opens in the [desktop app](desktop/), sized for the handheld's 1024 × 600 screen. You can scrub to any report, step between misses and compare the window with the whole file.

## What I want to carry into the field

| Field question | Planned workflow |
| --- | --- |
| **Did the sensor transmit?** | Turn the tuning dial to inspect activity on the sensor's radio channel. Compare that activity with received messages. |
| **Why did the controller restart?** | Line up supply readings with the controller's serial log. Rewind to the last message before reboot. |
| **Where does the link get weak?** | Pair GPS positions with signal readings while walking a route. Repeat the walk after changing the antenna. |
| **Did the repair help?** | Save before-and-after traces with the same settings. Compare missed updates and power draw on site. |

## Keeping a long recording small in memory

The first Rust tool reads one row at a time and keeps the latest **256 samples**. Older entries roll out of the window. The original log stays on disk for later review.

| Input size | Median peak memory | Samples shown |
| ---: | ---: | ---: |
| 1,000 rows | 1,184 KiB | 256 |
| 1,000,000 rows | 1,192 KiB | 256 |

Five runs per input on x86-64 Linux. The measured ranges overlap. [Reproduce the experiment](rust/#memory-experiment) or [estimate battery life across multiple supply rails](rust/#estimate-runtime-across-supply-rails).

Rust is the primary language for the Linux tools. The next step is to reuse the replay code for live input and the on-device display. The current programs use the standard library, forbid unsafe code and build offline. Python checks the wiring tables. A small C++ probe is ready for the first sensor test.

## Inside the handheld

The proposed NanoPi R76S runs Linux and drives the 7-inch touchscreen. An RP2040 reads the controls and handles serial interfaces. An ESP32 manages the sensor and radio buses.

One design decision freed **eight GPIOs**. Ten button contacts moved to a two-wire expander, leaving the rotary encoder directly connected for responsive tuning. The trade-off is that the firmware must release held keys if the expander stops responding.

| Design artifact | What to look for |
| --- | --- |
| [System schematic](docs/system.pdf) · [Panel schematic](docs/panel.pdf) | How the processors divide the work |
| [Pin map](hardware/pinmap.csv) · [Wiring changes](hardware/harness.csv) | 51 pin assignments and 27 connector positions |
| [Architecture and plan](docs/architecture.md) · [Feature inventory](docs/inventory.md) | What works, what is simulated, what is planned and which decisions are open |
| [Security](docs/security.md) | What outsiders could try, what the software does about it, and what it does not |
| [Design decisions](docs/design.md) · [Validation plan](docs/design.md#validation-plan) | I²C address conflicts, timing risks and bench tests |
| [Enclosure render](docs/concept.png) · [Power plan](docs/power.md) | Physical controls and the measurements needed before fabrication |

**Next milestone** · Capture a real sensor dropout on the bench, compare the trace with an independent measurement and repeat the memory test on the NanoPi.

---

**Vasile Miron** · MV-DECK ZERO · Hardware revision P03 · Independent engineering project
