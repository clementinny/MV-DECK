# Power and heat budget

The loads are in [`hardware/loads.csv`](../../hardware/loads.csv). `python3 tools/hw_budget.py` adds them up. **Nothing here has been measured.** A *limit* comes from a switch on the board or a stated rating, and an *estimate* has to be replaced by a measurement.

<!-- budget:start -->
| Load | Rail | Typical | Largest | Basis |
| --- | --- | ---: | ---: | --- |
| NanoPi R76S without its USB port | 5V | 0.8 A | 2.5 A | limit: Schematic: 5 V at 4 A input less the 1.5 A USB port. Typical is an estimate |
| 7 inch screen | 5V | 0.6 A | 1.5 A | limit: Switch U52 limits it to 1.5 A. Typical is an estimate |
| USB hub with SDR and RP2040 and touch | 5V | 0.5 A | 1.5 A | limit: Switch U51 limits it to 1.5 A. Typical is an estimate |
| Speaker amplifier | 5V | 0.05 A | 0.7 A | estimate: About 3.2 W into 4 ohm |
| Running lights | 5V | 0.15 A | 0.4 A | limit: The panel's firmware keeps the 48 lights below 0.4 A. Switch U54 limits them to 0.5 A |
| ADF4351 board | 5V | 0 A | 0.2 A | estimate: Board not measured |
| RF amplifier | 5V | 0 A | 0.5 A | limit: Switch U53 limits it to 0.5 A |
| Isolated multimeter | 5V | 0 A | 0.25 A | estimate: Budget given to the MVZ-DMM design |
| 125 kHz tag reader | 5V | 0.03 A | 0.05 A | estimate: Module not measured |
| Infrared LED | 5V | 0 A | 0.09 A | calculated: (5 - 1.35) V / 41 ohm while sending |
| ESP32 | 3V3 | 0.1 A | 0.5 A | estimate: Allowance for Wi-Fi peaks. This firmware does not use Wi-Fi |
| LoRa transmitter | 3V3 | 0.01 A | 0.12 A | estimate: One radio sends at a time |
| CC1101 and nRF24L01+ listening | 3V3 | 0.03 A | 0.05 A | estimate: Modules not measured |
| PN532 tag reader | 3V3 | 0 A | 0.15 A | estimate: Module not measured |
| Vibration motor | 3V3 | 0 A | 0.1 A | estimate: 3 V over about 30 ohm for a moment. Motor not measured |
| Sensors and GPS | 3V3 | 0.05 A | 0.1 A | estimate: Modules not measured |
| CAN transceiver and logic | 3V3 | 0.02 A | 0.07 A | estimate: Sending into 60 ohm |
| DC supply output 12 V at 1 A | BATT | 0 W | 12 W | target: Watts and not amperes. The design target of MVZ-PSU |

| Result | Typical | Everything at its largest |
| --- | ---: | ---: |
| 3.3 V rail | 0.2 A | 1.1 A |
| 5 V rail, all of it | 2.3 A | 8.5 A |
| Into the DC supply | 0.0 W | 13.6 W |
| From the battery | 12.4 W | 59.8 W |
| Heat inside the case | 12.4 W | 47.8 W |

| Battery | Typical | Largest | Largest, as a multiple of capacity |
| --- | ---: | ---: | ---: |
| full, 8.4 V | 1.5 A | 7.1 A | 2.0 C |
| nominal, 7.4 V | 1.7 A | 8.1 A | 2.2 C |
| nearly empty, 6.4 V | 1.9 A | 9.3 A | 2.6 C |

At the typical load, 85 % of 26.64 Wh lasts about 1.8 hours.
<!-- budget:end -->

Assumed efficiency: 92 % for the 5 V converter, 90 % for the 3.3 V converter and 88 % for the DC supply. The 12 W of the DC supply's load leaves the case and is not counted as heat.

## Six ways of using it

These are the realistic loads of [`hardware/scenarios.csv`](../../hardware/scenarios.csv), not the limits above. Almost all of them are estimates. MVZ-RF and its amplifier are left out, because they are not built yet.

<!-- cases:start -->
| Scenario | From the battery | At 7.4 V | At 6.6 V | Within 2.23 A | Runtime, one pack | Two packs | Heat in the case |
| --- | ---: | ---: | ---: | --- | ---: | ---: | ---: |
| Idle, screen dimmed | 5.9 W | 0.8 A | 0.9 A | yes | 2.5 to 3.6 h | 5.0 to 7.2 h | 5.9 W |
| Normal use | 10.2 W | 1.4 A | 1.5 A | yes | 1.4 to 2.1 h | 2.9 to 4.2 h | 10.2 W |
| NanoPi at full load | 16.8 W | 2.3 A | 2.6 A | only above 7.5 V | 0.9 to 1.3 h | 1.7 to 2.5 h | 16.8 W |
| DC supply at 12 W | 24.1 W | 3.3 A | 3.7 A | **no** | not possible | not possible | 12.1 W |
| SDR running | 14.3 W | 1.9 A | 2.2 A | yes | 1.0 to 1.5 h | 2.0 to 3.0 h | 14.3 W |
| All subsystems working | 38.1 W | 5.1 A | 5.8 A | **no** | not possible | not possible | 26.1 W |

| Pack voltage | DC supply beside normal use, now | With the 3.5 A limit, after a passed battery test |
| ---: | ---: | ---: |
| 8.4 V | 7.7 W | 12.0 W |
| 7.8 V | 6.5 W | 12.0 W |
| 7.4 V | 5.8 W | 12.0 W |
| 7.0 V | 5.0 W | 11.4 W |
| 6.6 V | 4.2 W | 10.3 W |

| USB charger | Into the deck | Left for charging in normal use | With the DC supply at 12 W |
| --- | ---: | ---: | ---: |
| 5 V | 6.8 W | none, the battery adds 3.4 W | none, the battery adds 17.3 W |
| 9 V | 12.2 W | 2.0 W | none, the battery adds 11.9 W |
| 15 V | 20.3 W | 10.1 W | none, the battery adds 3.8 W |
<!-- cases:end -->

- **Runtime** assumes that each pack still gives 55 to 80 % of its printed 26.64 Wh. The real figure needs a test.
- **2.23 A** is the lowest value at which U5 may start to limit, with R24 = 7.5 kΩ.
- Below 6.6 V Linux has to shut down. U5 opens at 6.2 V.

## What this means

1. **Now, 12 W from the DC supply does not fit beside normal use at any battery voltage.** The second table shows what does. 5 V at 1 A fits down to about 7.0 V. The firmware refuses more, by the same formula and with the deck's measured use when that is above normal ([`power.rs`](../../protocol/src/power.rs)). Not yet run on hardware (check B32).
2. **After a passed battery test**, R24 = 5.1 kΩ gives 3.5 A. Then 12 W works down to about 7.3 V.
3. **A USB charger does not raise the limit of U5.** It only saves the battery.
4. **Everything at once does not fit**, and is not a goal.
5. **The NanoPi at full load needs up to 2.6 A from a nearly empty pack**, by the estimate of 10 W. Until R24 is changed, the application lowers the processor's top speed to 60 % when the battery is below 7.5 V. Whether 60 % is low enough has to be measured (check B32). It works only while the application runs. The application also closes an SDR receiver that nobody uses, 1.5 W in this budget.
6. **The NanoPi needs its own 5 V path.** Its schematic is drawn for 5 V at 4 A on USB-C. It does not take 12 V. MVZ-PWR therefore has two 5 V converters: one for the NanoPi and one for MVZ-MAIN.
7. **MVZ-MAIN takes up to 5.5 A.** Its connector has two contacts for 5 V and two for ground.

## Charging

| Question | Answer from the data sheets |
| --- | --- |
| USB PD | U1 asks for up to 15 V and accepts any charger from 5 V. Nothing has to be programmed |
| Using the deck while it charges | Yes. U2 feeds the deck first and charges with the rest. If the charger is too weak, the battery helps |
| Charging current and voltage | 1 A and 8.4 V without firmware. That is 0.28 C, moderate for an old pack |
| Charger removed under load | U2 switches to the battery by itself. Watch 5 V on an oscilloscope, because the NanoPi may restart |
| Battery removed, or cut off by its BMS, with USB present | **Not safe to rely on.** With charging enabled, the data sheet describes a supply that may swing between about 7.2 V and 9.4 V. Every part accepts that on paper. The firmware should stop charging when the pack disappears. Test it on the bench, and do not use the deck without a pack |
| BMS cuts off without USB | Everything goes dark at once, and the DC supply's output with it. Many BMS boards stay off until a charger is connected |
| Will this BMS fit? | **Unknown.** It needs a cut-off above 3 A for discharge and 1 A for charge, over-voltage at about 4.25 to 4.30 V for each cell, and balancing or a separate check of both groups |

## Two packs

The owner has two equal packs from lanterns, each with a red and a black wire, and wants to use both. They lie one behind the other in one cassette and go together to J3. No board changes.

1. **One fuse for each pack:** 4 A slow, 5 x 20 mm, in the red wire and close to the pack. If one pack fails, the other cannot feed it without limit. F1 on the board stays.
2. **Before joining them for the first time:** charge both, let them rest for an hour, and join them only if their voltages differ by less than 0.05 V. After that they stay together. Never join a full pack with an empty one.
3. **Current:** each pack gives about half. The limit of 2.4 A means about 1.2 A each, and 3.5 A about 1.75 A each. The charge of 1 A becomes about 0.5 A each.
4. **Temperature:** MVZ-PWR reads one sensor. Put it between the two packs, touching both.
5. **Protection:** a separate 2S protection board needs a wire to the middle of the pack. These packs have only two wires, so it cannot be added without opening them. **Not known yet: whether protection is inside.** Look for a small board under the wrap at the end where the wires come out. Do not charge them in the deck before this is clear.
6. **Place:** one cassette behind the cover in the back holds both, with their fuses and one plug. They are taken out, charged outside and put back only as a pair.

The owner reports that the packs work well. The test below is still needed for one thing: how much current they give today. Test each pack by itself.

## Test the battery first

The pack is more than three years old and has no known data sheet. **Its printed capacity does not show that it can give 3.5 A.** Do this outside, or on a surface that cannot burn, and stay with it.

1. **Look.** Swollen, dented, leaking, rusty or smelling sweet: do not use it, and hand it in for recycling.
2. **Measure both cell groups.** Below 2.5 V for either group, or more than 0.1 V between them: do not use it.
3. **Charge at 0.5 A** with a 2S charger, up to 8.4 V. It must stay below 40 °C. Afterwards both groups must be within 0.03 V.
4. **Rest one hour, then a day.** It should not lose more than 0.05 V on the second day.
5. **Resistance:** note the voltage without load and after 10 s at 1 A. The difference in volts is the resistance in ohm. Aim for less than 0.2 Ω with its BMS and cable.
6. **Capacity:** discharge at 1 A to 6.4 V and count the ampere hours. Below 2.2 Ah, about 60 %, buy a new pack.
7. **Only then 2.4 A for ten minutes**, and later 3.5 A. Stop at 50 °C.

Steps 3, 5, 6 and 7 are our own cautious limits, not the maker's. If the cells' data sheet turns up, its limits count.

If the pack fails, choose a new 2S pack with a known cell, a stated continuous current of at least 5 A, and a BMS that balances.

## Heat

A closed plastic case loses heat at roughly 8 to 10 W per square metre and degree. This is a rule of thumb.

| Case | Outside area | Typical load | Everything at its largest |
| --- | ---: | ---: | ---: |
| 190 × 120 × 40 mm, an example size | 0.070 m² | 17 to 21 °C warmer inside | 64 to 80 °C warmer inside |

So the case needs vents, or metal plates against the NanoPi and the converters. Running everything at its largest is not a continuous mode. The board temperature should limit the load. [Case and cables](mechanics.md) has the numbers for the proposed case.
