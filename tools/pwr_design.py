"""Design calculations for MVZ-PWR A2."""
R_ILIM = 7.5                                 # kohm at the electronic fuse. 5.1 only after the battery has been tested
R_UV, R_OV = (45.3, 10.0), (73.2, 10.0)      # kohm, dividers from SYS
R_FB = (75.0, 10.0)                          # kohm, 5 V converters
R_HIZ = (127.0, 100.0)                       # kohm, input limit of the charger
L, F_SW, T_OFF = 3.3e-6, 500e3, 300e-9       # 5 V converters
CELL_AH, CHARGE = 3.6, 1.0                   # battery capacity, charger's default current for two cells
SHUNT = 0.010


def load_limit(r=R_ILIM):
    """Total current for all loads in A, TPS1663: 18 / R(kohm), with the 7 % tolerance of the 4.02 k row."""
    i = 18 / r
    return i * .93, i, i * 1.07


def window():
    """(on, off, over-voltage) of the electronic fuse in V."""
    k = 1 + R_UV[0] / R_UV[1]
    return 1.2 * k, 1.122 * k, 1.2 * (1 + R_OV[0] / R_OV[1])


def output_voltage():
    return 0.6 * (1 + R_FB[0] / R_FB[1])


def dropout():
    """Lowest input in V at which the converter can still hold its output, without losses."""
    return output_voltage() / (1 - T_OFF * F_SW)


def ripple(vin):
    v = output_voltage()
    return v * (1 - v / vin) / (L * F_SW)


def usb_limit(regn=5.0):
    """Input current limit in A, BQ25798: V = 1 V + 0.8 ohm x I."""
    return (regn * R_HIZ[1] / sum(R_HIZ) - 1) / .8


def available(vbat, efficiency=.92):
    """Power in W for the 5 V rails when only the battery supplies it."""
    return load_limit()[1] * vbat * efficiency


if __name__ == "__main__":
    print("Limit for all loads: %.2f / %.2f / %.2f A" % load_limit(), f"= {load_limit()[2] / CELL_AH:.2f} C at most")
    print("Electronic fuse: on %.2f V, off %.2f V, over-voltage %.2f V" % window())
    print(f"5 V converters: {output_voltage():.2f} V, need at least {dropout():.2f} V, ripple {ripple(8.4):.2f} A at 8.4 V")
    print(f"USB input limit: {usb_limit():.2f} A = {usb_limit() * 5:.1f} W at 5 V, {usb_limit() * 9:.1f} W at 9 V, {usb_limit() * 15:.1f} W at 15 V")
    print(f"Charging: {CHARGE:.1f} A = {CHARGE / CELL_AH:.2f} C, about {CELL_AH / CHARGE:.1f} h or more")
    print("Power for the loads from the battery: " + ", ".join(f"{available(v):.1f} W at {v} V" for v in (6.4, 7.4, 8.4)))
    print(f"Losses at {load_limit()[1]:.1f} A: fuse chip {load_limit()[1] ** 2 * .035:.2f} W, reverse protection {load_limit()[1] ** 2 * .0077:.2f} W, shunt {load_limit()[1] ** 2 * SHUNT:.2f} W")
