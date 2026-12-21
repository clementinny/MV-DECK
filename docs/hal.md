# MV-DECK ZERO · Hardware abstraction layer

How data gets from a controller, or the simulator, to the applications, and how a new hardware backend gets added without touching the applications. Code: [`rust/hal.rs`](../rust/hal.rs), [`desktop/src/live.rs`](../desktop/src/live.rs).

## Layers

```
 applications    Power · DC supply · Sensors · Generator · Diagnostics       Spectrum
       ▲               reads Devices, sends SETs through Live                    ▲
       │                                                                          │
 Devices          identity, STATE fields, sensor series, logs,            SpectrumSource
 (hal.rs)         requests with outcome and timeout, host-side checks    (hal.rs)
       ▲                                                                          ▲
 Session          epochs, sequence gaps, clock alignment (link.rs)        SyntheticSpectrum
       ▲                                                                   (RTL-SDR: not written)
 Deframer         COBS, CRC, version, lengths (protocol crate)
       ▲  bytes                                    │ bytes (REQUEST frames)
 Transport ───────────────────────────────────────┘
   SimTransport (hal.rs)      SerialTransport (desktop/live.rs)
   simulated controller       USB CDC or /dev/ttyS6
```

- **One worker loop, any transport.** `live.rs` runs the same loop for every `Transport`: read bytes, queue them for the UI thread, and write queued requests. The simulator and a serial port differ only in which `Transport` the loop gets.
- **Same path after the transport.** Simulated bytes go through the same deframer, session, recorder and `Devices` as real ones. The raw session log records them the same way.
- **The simulator speaks the wire format.** `SimDevice` produces real frames and parses real REQUEST frames. It answers SET and GET_STATE, models a DC supply and a generator, and sends synthetic distance, temperature and humidity. Every value it sends is marked `Calibration::Synthetic`.
- **Fault injection is simulator-only.** `Transport::simulate` accepts reboots, corrupt and dropped frames, an unplugged cable and an over-current trip. Real transports refuse it, and the UI hides those buttons for hardware.

## What `Devices` guarantees

- **Only what the controller reports.** A STATE field exists only after the controller reports it. A control is offered only for a field marked writable. A setpoint is accepted only inside the minimum, maximum and step the controller reports (`Devices::check_set`). Nothing is assumed about the DC supply board or the generator's output stage.
- **A reboot clears everything.** A HELLO with a new boot id voids all reported state, and the host asks again with GET_STATE.
- **Every request has an outcome:** accepted, refused with the controller's status, or "no answer" after 1 s. Nothing is retried automatically.
- **Bounded memory:** 600 points per sensor series, 50 log lines and 20 request outcomes.

## Where data is labelled

| Origin | How it is marked |
| --- | --- |
| Simulator | Badge **SIMULATED STREAM**; launcher tiles **SIMULATED**; every value **SYNTHETIC**; simulator limits are called the simulator's, not the board's |
| Serial port | Badge **HARDWARE · state · port**; values carry the controller's own calibration label (UNCAL, FACTORY, USER) |
| Spectrum | Badge **SYNTHETIC SPECTRUM**, a watermark on the plot, and a note under the waterfall |
| Diagnostics | Read from this computer's `/proc`, `/sys`, `/dev` and `/etc`, or counted by the app |

## Adding a real backend

- **A controller on a new link** (for example a separate DC supply microcontroller): implement `Transport` with `read`, `write` and `origin`. If its firmware speaks the protocol and reports capability bit 4 with its STATE fields, the DC supply application works unchanged.
- **The ESP32 or RP2040 gaining a subsystem:** answer GET_STATE and SET for it in firmware, set the capability bit, and send STATE when a value changes. No host change is needed for the fields already defined.
- **An RTL-SDR:** implement `SpectrumSource` on top of librtlsdr (`origin` returns `Hardware`), and offer it beside `SyntheticSpectrum`. This needs the receiver model and the tuning range, which are hardware decisions (HW-10).
