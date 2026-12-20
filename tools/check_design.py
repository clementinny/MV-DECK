"""Check P03 exports for inconsistent nets, duplicate pins and harness drift."""
import csv
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1] / "hardware"


def read(path):
    with path.open(encoding="utf-8-sig", newline="") as stream:
        return list(csv.DictReader(stream))


def require(condition, message):
    if not condition:
        raise ValueError(message)


def verify(root=ROOT):
    nets, expected = {}, set()
    for view in ("system", "panel"):
        groups = defaultdict(list)
        for row in read(root / view / "signals.csv"):
            ref, pin, net = row["ref"], row["pin"], row["net"]
            key = view, ref, pin
            require(key not in nets, f"Repeated contact {key}")
            require(all(key) and net, f"Empty field {key}")
            nets[key] = net
            groups[net].append(f"{ref} {pin}")
            if (view == "system" and ref == "U20") or (
                view == "panel" and ref in {"U14", "U25"} and pin.startswith("GP")
            ):
                expected.add(key)
        for net, members in groups.items():
            require(len(members) >= 2, f"{view} has an open signal {net}")

    assigned = set()
    for row in read(root / "pinmap.csv"):
        key = row["view"], row["ref"], row["pin"]
        require(key not in assigned, f"Duplicate assignment {key}")
        assigned.add(key)
        require(nets.get(key) == row["net"], f"Wrong signal on {key}")
        peers = {f"{ref} {pin}" for (view, ref, pin), name in nets.items()
                 if view == key[0] and ref != key[1] and name == row["net"]}
        require(peers == set(row["connects_to"].split(" + ")), f"Wrong peers on {key}")
    require(assigned == expected, f"Check pin coverage {assigned ^ expected}")

    # The system view abbreviates the RP2040 GPS input and USB function.
    for ref, system_pin, panel_pin in [
        ("U11", "P2", "P2"), ("U14", "HID_CDC", "USB"),
        ("U14", "GP14_RX", "GP14"), ("U15", "TX", "TX"),
        ("U49", "IN", "IN"), ("U49", "OUT", "OUT"),
    ]:
        require(nets["system", ref, system_pin] == nets["panel", ref, panel_pin],
                f"Views disagree on {ref} {system_pin}")

    wires, contacts = set(), set()
    for row in read(root / "harness.csv"):
        connector, number = row["connector"], int(row["wire"])
        contact = row["contact"]
        if connector == "J6" and contact == "3V3":
            contact = "VCC"
        position = connector, number
        require(position not in wires, f"Duplicate wire {position}")
        wires.add(position)
        key = "panel", connector, contact
        require(key not in contacts, f"Repeated harness contact {key}")
        contacts.add(key)
        require(nets.get(key) == row["net"], f"Wrong harness signal {position}")
        owner, _, pin = row["P03"].rpartition(" ")
        target = "panel", owner or "U14", pin
        require(nets.get(target) == row["net"], f"Wrong endpoint {position}")
    require(contacts == {k for k in nets if k[0] == "panel" and k[1].startswith("J")},
            "Incomplete connector coverage")
    for idx, width in enumerate((5, 6, 4, 3, 3, 6), 1):
        require({n for j, n in wires if j == f"J{idx}"} == set(range(1, width + 1)),
                f"Check wire order on J{idx}")
    return len(assigned), len(wires)


if __name__ == "__main__":
    pins, wires = verify()
    print(f"P03 OK | {pins} assigned pins | {wires} harness positions")
