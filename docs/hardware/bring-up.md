# First power-on, tests and calibration

Written before anything was built. The expected values are calculated. **Stop at the first value outside its limits**, switch off, and find the reason. Write every result down with date and board number.

Rules for all boards:

- Never start with the battery. Use a bench supply with a current limit. The battery comes last, after its own [test](power.md).
- Wear eye protection, and have nothing that can burn nearby.
- Measure resistance between supply and ground before each first power-on. Below 100 Ω: do not switch on.
- Few boards have test pads. The tables name a pad, a connector pin or a part to touch.

## Order

| Step | Setup | Go on when |
| --- | --- | --- |
| 1 | MVZ-PWR alone, bench supply on J3 | Every row of its table passes |
| 2 | MVZ-MAIN alone, 5 V on J10 | Every row passes, ESP32 can be programmed |
| 3 | Purchased modules on MVZ-MAIN, one at a time | Device Manager finds each one |
| 4 | PWR with MAIN, then the NanoPi and the screen | 30 minutes at full load without a restart |
| 5 | MVZ-PSU | All trips work, without a load first |
| 6 | MVZ-DMM | Calibrated |
| 7 | Battery in place of the bench supply | Its test has passed |
| 8 | RF, on cables only | See below |

## 1. MVZ-PWR

Bench supply 7.4 V, limit 0.1 A, at J3. Connect a 10 kΩ resistor to J2 as the temperature sensor. Buttons at J5: pins 1 and 2 switch on, pins 3 and 2 force off.

| Test | Where | Pass |
| --- | --- | --- |
| Current while off | Bench supply | Below 1 mA |
| Always-on supply | TP2 | 3.2 to 3.4 V |
| Main switch before the button | TP1 | Below 0.3 V |
| Main switch after the button. Raise the limit to 0.5 A | TP1 | Within 0.1 V of the input |
| 5 V outputs, no load | J6.1, J7.1 | 5.0 to 5.2 V |
| Force off | TP1 | Falls, and stays off |
| Low voltage: lower the input slowly | TP1 | Switches off between 6.1 and 6.3 V. On again above 6.5 to 6.8 V only if the latch is still on |
| 5 V under load: 1, then 2 A, one output at a time. Limit 3 A | J6.1, J7.1 | At least 5.0 V, ripple below 50 mV peak to peak |
| Current limit: raise the load slowly | Bench supply | Limits between 2.2 and 2.6 A |
| Heat after 10 minutes at 2 A from the input | U5, U8, U9, L2, L3 | Below 85 °C |
| USB, bench supply in place of the battery **with 5 Ω, 25 W across it**, limit 3 A | J3 | Charging starts: the supply gives 0.9 to 1.1 A less than before |
| Remove the sensor from J2 | D2 | Charging stops |
| Pull the USB plug at 1 A load | J6.1, oscilloscope | Never below 4.75 V |
| Remove the pack or bench supply while USB is present | TP1, oscilloscope | Stays between 6.6 and 9.6 V. Write down what you see |

The resistor takes the charging current, because a bench supply must not be charged. The end of charging at 8.4 V is checked later, with the tested battery.

## 2. MVZ-MAIN

5 V at J10 pins 1 and 2, ground at 3 and 4, limit 0.2 A.

| Test | Where | Pass |
| --- | --- | --- |
| 3.3 V | J131.2 | 3.25 to 3.40 V, ripple below 30 mV |
| Current without modules, ESP32 empty | Bench supply | Below 0.15 A |
| Safe levels with an empty ESP32: watchdog, latch reset, switch off | J150.7, J150.8, J152.6 | Below 0.4 V |
| Latch lines without the PSU | J150.9, J150.10 | Above 2.9 V, which means tripped |
| Program the ESP32 over J120, adapter set to 3.3 V | | Version is shown |
| Hold the reset button line low | J120.3 | Watchdog and latch reset stay below 0.4 V |
| I²C edges at 100 kHz, all cables connected | J133.3, J152.3 | Rise time below 1 µs, low below 0.4 V |
| Panel | Keys, dial, joystick | Every key once, no wrong ones |

## 3. Modules

For each: photo of both sides, compare pin names with the cable, measure 3.3 V on the cable **before** plugging in, then look at Device Manager. Measure the current and put it into `hardware/loads.csv`. For the radios, connect the antenna first.

Bus terminals: RS232 with TX joined to RX, then CAN and RS485 with a second device. No transmission before the other end is known.

## 5. MVZ-PSU

Bench supply 7.4 V at J1, limit 0.3 A. MVZ-MAIN on J3 with the firmware built with `dc-output-unlocked`, only for this test. Afterwards the default firmware goes back on.

| Test | Where | Pass |
| --- | --- | --- |
| Power on in every order: battery first, then 3.3 V, and the reverse, ten times | J2.1 | Never above 0.1 V |
| Default firmware, which sends no watchdog pulses | J3.9 | Stays high |
| Test firmware: clear protection in the app | J3.9 | Goes low. J3.7 pulses every 100 ms |
| Hold the ESP32 in reset, J120.3 to ground | J3.9, J2.1 | Trips after 400 to 580 ms, output below 0.5 V within 0.1 s without a load capacitor |
| Setting 1.0, 5.0, 12.0 V, no load | J2 | Within 2 % |
| Load 0.1, 0.5, 1.0 A at each | J2 | Falls less than 2 %, ripple below 50 mV |
| Gate of Q1 against its source, at 12 V out | U2.5 to U2.4 | At least 5 V |
| Load step 0.1 to 1 A and back, 12 V | J2, oscilloscope | Below 12.5 V, no trip |
| Over-voltage: with the output off and Q2 open, feed 12.0 to 13.0 V through 100 Ω into C15, limit 0.05 A | J3.10 | Trips between 12.55 and 12.95 V |
| Alert: output off, set 1 V, then feed 2 V through 100 Ω into J2, limit 0.02 A | J3.10 | Goes high within 3 ms |
| Short at the output, 5 V then 12 V, through the 1.6 A fuse | J2 | No damage. Write down which fuse opens, if any |
| Outside source 9 V, limit 0.2 A, while off, then while set to 5 V | Bench supply | Below 5 mA goes in |
| Unplug J3 at 5 V and 0.1 A | J2.1 | Off within 0.1 s |
| Heat after 15 minutes at 12 V and 1 A | U1, L1, R6 | Below 90 °C |

**The output stays locked in the software until every row has passed.**

**Calibration:** at 1, 5 and 12 V and at 0.1, 0.5 and 1 A, write down the deck's reading and that of a reference meter. Voltage and current each get one offset and one factor. Expect about 0.27 % too low in voltage before that. Pass: within 0.5 % + 10 mV and 1 % + 3 mA.

## 6. MVZ-DMM

MVZ-MAIN on J1. Keep the terminals free at first.

| Test | Where | Pass |
| --- | --- | --- |
| Resistance between both sides, unpowered | J1.1 to J2.2 | Above 20 MΩ, or "open" |
| Isolated 5 V | C3 | 4.7 to 5.3 V |
| 3.3 V, reference, bias, negative rail against COM | C8, TP2, TP3, TP4 | 3.25 to 3.35, 2.99 to 3.01, 1.49 to 1.51 and −0.21 to −0.25 V |
| I²C low levels, floating side | R1, R2, oscilloscope against COM | Below 0.8 V, never below −0.25 V |
| Relay | Resistance mode on and off | Clicks. V to COM open in voltage mode, about 10 MΩ |
| 12 V at the V terminal in resistance mode, 0.05 A limit | Bench supply | Below 6 mA, still works afterwards |
| 30 V, only after that | Bench supply | Below 15 mA, still works afterwards |
| 0.6 A at the mA terminal for one minute | | No damage. The fuse may stay whole |
| 2 A at the mA terminal | | The 630 mA fuse opens, F1 does not |

**Calibration**, against a meter that is at least three times better. In the Multimeter press **Calibrate**, save the zero with the leads shorted (open for current), then for each point connect it, set the reference to what the better meter shows and press **Save this point**. The list shows the error left at each point:

| Function | Points | Fitted | Aim, not promised |
| --- | --- | --- | --- |
| DC voltage | Shorted, ±1, ±5, ±12 V | Offset and factor | 0.3 % + 5 mV |
| AC voltage | 1, 3 and 6 V RMS at 50 Hz | Factor, on top of the calculated 0.55 % | 1.5 % + 10 mV |
| Current | Open, ±10, ±100, ±500 mA | Offset and factor | 0.5 % + 0.1 mA |
| Resistance | Leads shorted, then 100 Ω, 1, 10, 100 kΩ and 1 MΩ, 0.1 % types; 1 kΩ and 100 Ω share a range | Lead resistance, one factor per range | 0.5 %, and 2 % in the 1 MΩ range |
| Capacitance | 100 nF, 1, 10 and 1000 µF, measured by a reference | One factor per range | 5 % |
| Continuity | 20 Ω and 40 Ω | None: uses the lowest resistance range | Sounds at 20, silent at 40, within 100 ms ([B23](../firmware.md#bench-checklist) for the deck's speaker) |
| Diode | A 1N4148 against the reference | None | 1 % |

A resistor of 0.1 % is a good reference without another meter.

## 7. Battery

After its test: check the polarity at the plug with a meter **before** connecting. Full load for ten minutes with a hand near the pack, which must stay below 45 °C. Then discharge until Linux shuts down by itself, which the software does at the voltages in check B18; it has not been tried on a board. Then a full charge under supervision: it has to end at 8.35 to 8.45 V.

## 8. RF, on cables only

1. The amplifier stays without power. Wire the ADF4351 board as in [rf.md](rf.md#the-adf4351-board), 5 V only to its round plug. Before its first signal, check that CE and PDR stay below 0.4 V at rest. The firmware needs `rf-output-unlocked` for any signal; the whole test is [B22](../firmware.md#bench-checklist).
2. Generator → 30 dB → 20 dB → SDR, lowest power, no antenna anywhere. **Both attenuators, always.** The generator alone then reaches −45 dBm at most, and −25 dBm if the amplifier adds 20 dB.
3. Terminate free ports with 50 Ω. With the amplifier, the first attenuator has to take 0.3 W.
4. Never connect the generator or the amplifier to an antenna. Transmitting on most of these frequencies is forbidden, and it can disturb emergency services.
5. Compare the level at one frequency with a power meter or a borrowed analyser before trusting any number in dBm.

## Release

A board counts as **hardware validated** only when all its rows have passed, the results are in the repository, and a second person has read them. Until then the applications call its data simulated or not validated.
