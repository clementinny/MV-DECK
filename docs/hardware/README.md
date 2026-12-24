# Hardware design

KiCad 9 projects for MV-DECK ZERO. They start from the P03 drawings and the decisions in [architecture.md](../architecture.md).

**No board is ready for manufacture.** Each one needs an independent review and its bench checks first. ERC proves that the drawing is consistent. It does not prove that the circuit works.

| Stage | Board | Content | State |
| --- | --- | --- | --- |
| 1 | [MVZ-MAIN, P04](p04.md) | Controllers, buses, expanders, module connectors, RS232, RS485 and CAN. [Power and heat budget](power.md) | schematic and board drawn, no ERC or DRC errors, for review |
| 2 | [MVZ-PSU, A3](psu.md) | 1 to 12 V supply with watchdog, latch and disconnect | schematic and board drawn, ERC and DRC clean, for review |
| 3 | [MVZ-DMM, A2](dmm.md) | Isolated low-voltage multimeter | schematic and board drawn, ERC and DRC clean, for review |
| 4 | [MVZ-PWR, A2](pwr.md) | Battery, charging over USB-C, 5 V rails | schematic and board drawn, no ERC or DRC errors, for review |
| 5 | [MVZ-RF, A1](rf.md) | Bypass for the RF amplifier, attenuation, SDR guard, shielding | schematic and board drawn, ERC and DRC clean, for review |
| 6 | [Case and cables](mechanics.md) | Internal layout, wall connectors, cables, parts of all boards | proposal, most sizes are estimates |

Start an independent review with [review.md](review.md). The problems found so far are in [problems.md](problems.md). What to buy, and what not, is in the [shopping list](shopping-list.md). [Building](build.md) and [first power-on](bring-up.md) describe one prototype; its [files](../../hardware/fab) are not approved for manufacture.

## Working with the files

Open `hardware/p04/mvz-main.kicad_pro` in KiCad 9. It is an ordinary project and can be edited by hand.

The first version was written by the scripts in `tools/kicad`. They require a net or an explicit "unconnected" for every pin, and refuse wires of different nets that touch. `ratings.py` adds what ERC cannot know: the highest voltage each chip pin takes and the capacitors each regulator needs, from the makers' data sheets. `check.sh` then compares the connections that KiCad reads with the intended ones and runs ERC:

```sh
tools/kicad/check.sh p04 hardware/p04 mvz-main
tools/kicad/pcb.sh p04 hardware/p04 mvz-main
tools/kicad/check.sh psu hardware/psu mvz-psu
tools/kicad/pcb.sh psu hardware/psu mvz-psu    # DRC, and the board against its schematic
tools/kicad/check.sh dmm hardware/dmm mvz-dmm
tools/kicad/pcb.sh dmm hardware/dmm mvz-dmm
tools/kicad/check.sh pwr hardware/pwr mvz-pwr
tools/kicad/pcb.sh pwr hardware/pwr mvz-pwr
tools/kicad/check.sh rf hardware/rf mvz-rf
tools/kicad/pcb.sh rf hardware/rf mvz-rf
python3 tools/kicad/boards.py    # cables between the boards
```

**After a change by hand**, make the same change in that board's script, or the comparison fails. Adding `write` to the command overwrites the KiCad files.
