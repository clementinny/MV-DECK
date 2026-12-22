"""Check that the cables between the boards join the same signals on both ends."""
import dmm
import p04
import psu
import pwr
import rf

# (board, connector) pairs joined by a straight cable.
CABLES = [((p04, "J150"), (psu, "J3")), ((p04, "J151"), (dmm, "J1")),
          ((p04, "J152"), (pwr, "J9")), ((p04, "J10"), (pwr, "J7")), ((psu, "J1"), (pwr, "J8")), ((p04, "J126"), (rf, "J1"))]

# Rails that have another name on the board that makes them.
SAME = {"+5V_MAIN": "+5V", "VSW": "VBAT"}


def order(project, ref):
    pins = {int(n): net for net, members in project.netlist.items() for r, n in members if r == ref}
    return [SAME.get(pins[k], pins[k]) for k in sorted(pins)]


if __name__ == "__main__":
    built = {m: m.build() for pair in CABLES for m, _ in pair}
    for (a, ra), (b, rb) in CABLES:
        left, right = order(built[a], ra), order(built[b], rb)
        if left != right:
            raise SystemExit(f"{a.__name__} {ra} {left}\ndiffers from {b.__name__} {rb} {right}")
        print(f"Cable OK | {a.__name__} {ra} to {b.__name__} {rb} | {len(left)} wires")
