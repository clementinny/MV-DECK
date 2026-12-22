"""Design calculations for MVZ-DMM A1. Voltages are relative to COM, the isolated ground."""
import math

VREF, AVDD, VNEG = 3.0, 3.3, -0.23
R_TOP, R_BOTTOM = 3 * 3.01e6, 1.0e6          # divider from the V terminal to the bias
R_RANGE = (499.0, 10e3, 100e3, 1e6)          # range resistors to the reference
R_PROTECT = 2 * 1.1e3                        # between the source node and the relay
R_SENSE = 10e3
SHUNT, INA_LSB = 0.100, 2.5e-6
FULL_SCALE = (0.256, 0.512, 1.024, 2.048, 4.096)


def lsb(full_scale):
    return full_scale / 32768


def divider(v):
    """Voltage at the ADC's input for `v` at the terminal."""
    bias = VREF / 2
    return bias + (v - bias) * R_BOTTOM / (R_TOP + R_BOTTOM)


def voltage_limits():
    """Terminal voltages at which the divider reaches the supply rails of the ADC."""
    ratio, bias = (R_TOP + R_BOTTOM) / R_BOTTOM, VREF / 2
    return bias - bias * ratio, bias + (AVDD - bias) * ratio


def voltage_step(v):
    """Resolution in volts at the smallest suitable range of the ADC."""
    d = abs(divider(v) - VREF / 2)
    return lsb(min(f for f in FULL_SCALE if f > d * 1.02)) * (R_TOP + R_BOTTOM) / R_BOTTOM


def ohms(rx, k):
    """(current, voltage across rx, relative resolution) with range resistor k. The 10 M divider loads rx."""
    loaded = 1 / (1 / rx + 1 / (R_TOP + R_BOTTOM))
    i = VREF / (R_RANGE[k] + R_PROTECT + loaded)
    v = i * loaded
    fs = min(f for f in FULL_SCALE if f > v * 1.02)
    return i, v, lsb(fs) / v


def diode_current(vf):
    return (VREF - vf) / (R_RANGE[0] + R_PROTECT)


def capacitor(c, k, samples_per_second=860):
    """(time constant in s, samples within one time constant)."""
    tau = c * (R_RANGE[k] + R_PROTECT)
    return tau, tau * samples_per_second


def source_fault(v):
    """Current in mA and power per protection resistor in W with `v` on the terminal in resistance mode."""
    i = (v - AVDD - 0.7 if v > 0 else -v - 0.7) / R_PROTECT
    return i * 1e3, i * i * R_PROTECT / 2


def shunt_rail():
    """Voltage at which the shunt regulator starts to take that current away from the supply."""
    return 1.24 * (1 + 18 / 10)


def ac_samples(frequency, rate=860):
    return rate / frequency


if __name__ == "__main__":
    print("Voltage limits: %.1f to %.1f V" % voltage_limits())
    for v in (0.1, 1, 5, 12, 6 * math.sqrt(2)):
        print(f"  {v:5.2f} V: step {voltage_step(v) * 1e3:.3f} mV, ADC input {divider(v):.3f} V and {divider(-v):.3f} V")
    print("Resistance:")
    for rx in (1, 30, 1e3, 10e3, 100e3, 1e6):
        k = min(range(4), key=lambda n: abs(math.log((R_RANGE[n] + (R_PROTECT if n < 1 else 0)) / rx)))
        i, v, r = ohms(rx, k)
        print(f"  {rx:9.0f} ohm with {R_RANGE[k]:7.0f}: {i * 1e6:7.1f} uA, {v:.4f} V, resolution {r * 100:.3f} %")
    print("Diode test: " + ", ".join(f"{vf} V {diode_current(vf) * 1e3:.2f} mA" for vf in (0, .3, .7, 1.8, 2.5)))
    for c, k in ((100e-9, 3), (1e-6, 2), (100e-6, 0), (1e-3, 0)):
        tau, n = capacitor(c, k)
        print(f"  {c * 1e6:7.1f} uF with {R_RANGE[k]:7.0f}: tau {tau:.3f} s, {n:.0f} samples, discharge to 1 % {4.6 * c * (499 + R_PROTECT):.2f} s")
    print("Fault in resistance mode: " + ", ".join("%g V %.1f mA %.2f W" % (v, *source_fault(v)) for v in (12, -12, 24, 30)))
    print(f"Rail shunt starts at {shunt_rail():.2f} V")
    print(f"Current: 500 mA gives {500 * SHUNT:.0f} mV, step {INA_LSB / SHUNT * 1e6:.0f} uA, {0.25 * SHUNT * 1e3:.0f} mW")
    print(f"Samples per cycle: {ac_samples(50):.1f} at 50 Hz, {ac_samples(60):.1f} at 60 Hz")
