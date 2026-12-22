"""Design calculations for MVZ-PSU A2, from the formulas in the TPS55289, TPS3431 and TPS3700 data sheets."""
import cmath
import math

FSW, L, RSENSE, GEA = 400e3, 4.7e-6, 0.055, 190e-6
RC, CC, CP = 24.9e3, 10e-9, 100e-12
REA = 10e6  # not published; only affects gain far below crossover
ESR = 3e-3  # estimate for four ceramic capacitors
VREF_PER_VOLT = 1.129 / 20


def loop(vin, vout, iout, cout):
    """Return crossover in Hz and phase margin in degrees, from equations 19 to 23."""
    load, d1 = vout / iout, min(1.0, vin / vout)

    def gain(f):
        s = 2j * math.pi * f
        zero = 1 + s * ESR * cout
        rhp = 1 - s * L / (load * d1 ** 2) if d1 < 1 else 1
        power = load * d1 / (2 * RSENSE) * zero * rhp / (1 + s * load * cout / 2)
        control = GEA * REA * VREF_PER_VOLT * (1 + s * RC * CC) / ((1 + s * REA * CC) * (1 + s * RC * CP))
        return power * control
    f = 10.0
    while abs(gain(f)) > 1:
        f *= 1.005
    return f, 180 + math.degrees(cmath.phase(gain(f)))


def inductor_peak(vin, vout, iout, efficiency=0.88):
    average = vout * iout / vin / efficiency if vout > vin else iout
    ripple = (vin * (vout - vin) / (L * FSW * vout) if vout > vin else (vin - vout) * vout / (L * FSW * vin))
    return average + ripple / 2


def watchdog(nf=5.6):
    """Lowest, nominal and highest timeout in ms: 9.5 % for the part and 5 % for the capacitor."""
    def t(c):
        return 77.4 * c + 55
    return t(nf * .95) * .905, t(nf), t(nf * 1.05) * 1.095


def over_voltage():
    """Lowest, nominal and highest trip in volts: 396 to 404 mV, and 0.1 % resistors."""
    top, bottom = 301.0, 10.0
    return (.396 * (1 + top * .999 / (bottom * 1.001)), .4 * (1 + top / bottom),
            .404 * (1 + top * 1.001 / (bottom * .999)))


def undervoltage():
    on = 1.23 * (1 + 100 / 25.5)
    return on, on - 5e-6 * 100e3


if __name__ == "__main__":
    print("Vin   Vout  Iout  Cout   crossover  margin")
    for vin, vout, iout in ((6, 12, 1), (6, 12, .1), (8.4, 12, 1), (8.4, 5, 1), (8.4, 1, 1)):
        for cout in (30e-6, 60e-6):
            f, pm = loop(vin, vout, iout, cout)
            print(f"{vin:<5} {vout:<5} {iout:<5} {cout * 1e6:.0f} uF  {f / 1e3:6.1f} kHz  {pm:4.0f} deg")
    print(f"Inductor peak at 6 V in, 12 V 1 A out: {inductor_peak(6, 12, 1):.2f} A")
    print("Watchdog ms: %.0f / %.0f / %.0f" % watchdog())
    print("Over-voltage V: %.2f / %.2f / %.2f" % over_voltage())
    print("Input on and off V: %.2f / %.2f" % undervoltage())
    print("Shunt 50 mOhm: %.0f mW, 10 mOhm: %.0f mW at 1 A" % (50, 10))
