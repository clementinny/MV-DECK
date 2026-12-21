# MV-DECK ZERO · Controller link protocol

**Status: draft 0.1, wire version 1. Not frozen.** Firmware and Linux must speak the same wire version. Any incompatible change increments the version byte and is recorded in the change log at the end. Pins, baud rates and transport paths belong to the hardware notes and are not decided here.

The reference codec is [`rust/protocol.rs`](../rust/protocol.rs). The session rules are in [`rust/link.rs`](../rust/link.rs). A synthetic controller that speaks this protocol is [`rust/sim.rs`](../rust/sim.rs). The golden vectors below are checked by `cargo test` in `rust/`.

The host side currently implements framing, the session rules and time alignment, and the desktop app runs them against the simulator. REQUEST and ACK are specified but the host does not send requests yet. No firmware implements the protocol yet.

## Scope

| Link | Transport | Direction |
| --- | --- | --- |
| U14 RP2040 panel controller → NanoPi | USB CDC interface, alongside HID | both |
| U20 ESP32 radio and sensor controller → NanoPi | UART, proposed UART6 | both |

Both links carry the same frames and message types. The protocol is for low-rate control and telemetry, up to a few hundred frames per second. Camera video, SDR samples and raw audio never travel on it.

User input from the panel goes over **HID only**: the dial as a mouse wheel, the five-way pad as arrow keys and Enter, ESC as Escape. The CDC link reports panel status and never repeats an input event, so a single detent or click cannot arrive twice. This split is a proposal for Codex to confirm (HW-04 in [software-status.md](software-status.md)).

## Framing

```
wire  = COBS(body) 0x00
body  = version u8 | type u8 | seq u16 | ticks u32 | payload | crc u16
```

- **COBS** (Consistent Overhead Byte Stuffing) removes every 0x00 from the body, so 0x00 only ever marks the end of a frame. A receiver that joins mid-stream, or loses bytes, resynchronises at the next 0x00. Repeated 0x00 bytes are idle fill and are ignored. A sender may emit one 0x00 before its first frame.
- **Byte order:** little-endian everywhere. Both the RP2040 and the ESP32 are little-endian.
- **Length:** the body is at most 128 bytes, header and CRC included, so the payload is at most 118 bytes. An encoded frame is at most 129 bytes before its delimiter. A receiver drops anything longer up to the next 0x00 and counts a framing error. The receive buffer is fixed at 129 bytes.
- **Integrity:** CRC-16/CCITT-FALSE (polynomial 0x1021, initial value 0xFFFF, no reflection, no final XOR) over `version` through the end of the payload. The check value for `"123456789"` is `0x29B1`.
- **version** is 1. A receiver rejects any other value and counts a framing error.
- **seq** increments by one per frame sent, per sender, and wraps at 65535 to 0.
- **ticks** is the sender's free-running monotonic clock at the moment the frame is queued. The tick rate is announced in HELLO. Frames from the host carry ticks 0.

## Messages

All values are integers. Physical values are in micro-units, so no floating point is needed on the controllers.

| Type | Name | Payload | Bytes |
| --- | --- | --- | ---: |
| 0x01 | HELLO | device u8, hw_rev u8, firmware major u8, minor u8, patch u8, reserved u8 (0), boot_id u32, tick_hz u32, capabilities u32 | 18 |
| 0x02 | HEARTBEAT | flags u8, dropped u32 | 5 |
| 0x10 | SAMPLE | channel u8, unit u8, quality u8, calibration u8, value i32 | 8 |
| 0x11 | REPORT | link u8, outcome u8 (0 missed, 1 received), node_seq u16 (0xFFFF unknown) | 4 |
| 0x20 | REQUEST | correlation u16, command u8, arguments | 3 + n |
| 0x21 | ACK | correlation u16, status u8 | 3 |
| 0x30 | LOG | level u8, UTF-8 text | 1 + n |

A receiver counts and ignores unknown types, so new types can be added without a version change. A known type with the wrong payload length, or an out-of-range outcome, is a framing error.

**Device codes:** 1 panel controller (RP2040), 2 radio and sensor controller (ESP32), 0x7F simulator.

**Units:** 1 µV, 2 µA, 3 µm, 4 m°C. Other codes are shown raw.

**Quality:** 0 valid, 1 out of range, 2 sensor error, 3 not ready. Only valid values are plotted or used in calculations. A missing or invalid value is never treated as zero.

**Calibration:** 0 uncalibrated, 1 factory, 2 user, 3 synthetic. The user interface shows this state next to every measurement.

**Capabilities:** a bit field reserved for the capability registry. Bit assignments will be defined together with the firmware skeletons in M3.

**REPORT** stands for one expected report opportunity on a radio link. The controller decides when one was due, for example when a node's period elapsed. `outcome 0` is an **explicit radio miss**. It is not the same as a frame lost on the serial link, which shows up as a sequence gap.

**Commands** (REQUEST): 0x01 PING and 0x02 GET_HELLO only. Commands that drive outputs, such as RF transmission, the signal generator, the DAC or RS485 transmit, are deliberately not defined in wire version 1.

**ACK status:** 0 ok, 1 unsupported, 2 invalid arguments, 3 busy, 4 refused as unsafe.

## Session rules

1. **Epochs.** A controller sends HELLO first after boot, then every 5 seconds and in answer to GET_HELLO. A HELLO with a new `boot_id` (random per boot) starts a new epoch. Device time is only comparable within one epoch. Data frames received before any HELLO are counted as unsynced and discarded.
2. **Sequence.** Within an epoch, a forward jump of *n* in `seq` means *n − 1* frames were lost on the link. A repeated or older `seq` is counted as out of order and discarded.
3. **Tick wrap versus clock reset.** `ticks` going backwards from the top quarter of the u32 range to the bottom quarter is a wrap, and the host extends the clock by 2³². Any other backward jump is a clock reset: the host ends the epoch and holds data until the next HELLO. At 1 MHz the counter wraps every 71.6 minutes, so a heartbeat every 500 ms keeps wraps unambiguous.
4. **Heartbeat.** A controller sends HEARTBEAT at least every 500 ms. `dropped` counts frames the controller could not queue since boot.
5. **Health.** The host marks a link **stale** after 1.5 s without a valid frame. A stale link shows its last values as not current. The host never substitutes demo data or zeros.
6. **Requests.** Every REQUEST carries a fresh correlation id and expects an ACK within 250 ms. The host retries a read-only request at most twice. It never repeats a command after a reconnect without the user confirming again. When the link drops, the controller returns its outputs to a safe idle state on its own.

## Time alignment

The host records its own monotonic receive time for every chunk of bytes, as close to the read as possible, separately from the device time.

Within an epoch, device ticks convert to microseconds. The host estimates the offset to its own clock as the smallest observed `host_rx − device_time`, which comes from the least-delayed frame. An aligned time is `device_time + offset`. The spread is the largest observed delay above that floor, and the UI shows it as the alignment uncertainty. With the simulator and a 20 ms reader loop it reads about ±20 ms.

Limits of this draft:
- clock drift between controller and host is not corrected (a 50 ppm crystal drifts about 3 ms per minute);
- the offset is never re-estimated within an epoch, so a long session can accumulate error.

A sliding-window estimate is planned with the first real hardware. Two events that line up in aligned time are a lead to investigate, not evidence of cause.

## Golden vectors

Wire bytes in hex, delimiter included. Firmware must produce these bytes exactly for the same field values.

| Frame | Bytes |
| --- | --- |
| HELLO, seq 0, ticks 0: simulator, hw_rev 3, firmware 0.1.0, boot_id 0x12345678, tick_hz 1 000 000, capabilities 0x3 | `03 01 01 01 01 01 01 01 03 7f 03 02 01 01 08 78 56 34 12 40 42 0f 02 03 01 01 03 77 44 00` |
| SAMPLE, seq 1, ticks 100 000: channel 0, µV, valid, synthetic, 3 300 000 | `04 01 10 01 04 a0 86 01 01 02 01 05 03 a0 5a 32 03 e2 62 00` |
| REPORT, seq 2, ticks 1 400 000: link 0, missed, node_seq unknown | `04 01 11 02 04 c0 5c 15 01 01 05 ff ff 55 23 00` |

Worked decode of the SAMPLE:
- **COBS blocks:** `04 [01 10 01]` `04 [a0 86 01]` `01 []` `02 [01]` `05 [03 a0 5a 32]` `03 [e2 62]`, then the delimiter.
- **Decoded body:** `01 10 01 00 a0 86 01 00 00 01 00 03 a0 5a 32 00 e2 62`.
- **Fields:** version 1, type 0x10, seq 1, ticks 0x000186a0, channel 0, unit 1, quality 0, calibration 3, value 0x00325aa0, CRC 0x62e2.

The same tests also cover:
- published COBS reference vectors;
- byte-at-a-time and concatenated delivery, and idle delimiters;
- a corrupted frame between two good ones;
- 5 000 bytes of garbage without a delimiter;
- short frames, a wrong version, and a bad length or outcome;
- the largest payload;
- sequence wrap, duplicates and stale frames;
- tick wrap and clock reset;
- reboot with a new boot id;
- stale-link timing.

## Open questions for Codex

| ID | Question |
| --- | --- |
| P-01 | UART6 baud rate and whether hardware flow control is wired. 921 600 baud is proposed if the path is clean; frames are small at any rate. |
| P-02 | Whether the RP2040 can sustain HID plus CDC with I²S, IR and GPS receive in PIO without starving USB. |
| P-03 | Tick source on each controller: a 1 MHz free-running timer on both is assumed. |
| P-04 | Confirm that no input event is ever sent on CDC (see HW-04). |

## Change log

| Version | Date | Change |
| --- | --- | --- |
| draft 0.1, wire 1 | 21 Dec 2026 | First draft with reference codec, session rules, simulator and golden vectors. |
