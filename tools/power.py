"""Estimate runtime from delivered load power, without assuming pack topology."""
import argparse
import math


def hours(energy_wh, load_w, efficiency, usable):
    values = (energy_wh, load_w, efficiency, usable)
    if not all(math.isfinite(x) and x > 0 for x in values):
        raise ValueError("Energy, power and fractions must be positive finite numbers")
    if efficiency > 1 or usable > 1:
        raise ValueError("Efficiency and usable fraction cannot exceed one")
    return energy_wh * usable * efficiency / load_w


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--wh", type=float, required=True, help="nominal energy in Wh")
    parser.add_argument("--efficiency", type=float, required=True)
    parser.add_argument("--usable", type=float, required=True, help="usable energy fraction")
    parser.add_argument("watts", nargs="+", type=float, help="average loads in W")
    args = parser.parse_args()
    try:
        for watts in args.watts:
            result = hours(args.wh, watts, args.efficiency, args.usable)
            print(f"{watts:6.2f} W | {result:5.2f} h | {result * 60:4.0f} min")
    except ValueError as exc:
        parser.error(str(exc))
