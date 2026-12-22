# Power planning · sensitivity to load

For the loads of the whole device, battery current and heat, see the [power and heat budget](hardware/power.md).

How much runtime could an extra 4 W cost? This first calculation uses a stated pack energy of 26.64 Wh, an **assumed** usable fraction of 85% and an **assumed** aggregate conversion efficiency of 90%. The loads are illustrative. No device consumption or battery capacity has been measured.

```sh
python tools/power.py --wh 26.64 --efficiency 0.90 --usable 0.85 8 12 16
```

| Average delivered load | Estimated runtime |
| ---: | ---: |
| 8 W | 153 min |
| 12 W | 102 min |
| 16 W | 76 min |

At these assumptions, moving from 8 to 12 W costs about 51 minutes. That makes backlight power and idle peripheral draw worth measuring early.

Estimated hours = nominal Wh × usable fraction × conversion efficiency ÷ average delivered W.

## Replacing assumptions with measurements

1. Measure the host, display, hub and auxiliary rails under idle, SDR receive and camera workloads. Count each load once. A peripheral powered by the measured hub is already included in that branch.
2. Measure regulator input and output power simultaneously. Use the ratio of total output to total input. If using battery-side load directly, set efficiency to 1 to avoid counting losses twice.
3. Record startup peaks separately from average load. The model does not size wiring, converters or fuses.
4. Replace nominal energy with verified usable energy when known and set the usable fraction to 1.

Pack topology, protection, charging and isolation are unresolved. This calculation assumes a single energy source and makes no provision for connecting packs together.
