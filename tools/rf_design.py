"""Design calculations for MVZ-RF A1."""
import math

SHUNT, SERIES = 191 / 2, 2 * 35.7     # ohm, each made of two resistors
LINE, HEIGHT, ER = .36, .21, 4.4      # mm, mm, relative permittivity: the assumed layer stack
GENERATOR, GAIN, DAMAGE, LIMIT = 5, 20, 10, -20  # dBm, dB, dBm (from a third party), dBm


def pad():
    """(attenuation in dB, input resistance in ohm) of one pad into 50 ohm."""
    out = 1 / (1 / SHUNT + 1 / 50)
    return 20 * math.log10((out + SERIES) / out), 1 / (1 / SHUNT + 1 / (SERIES + out))


def heat(dbm):
    """Power in W in the hardest-working resistor of a pad."""
    volts2 = 10 ** (dbm / 10) / 1000 * 50
    out = 1 / (1 / SHUNT + 1 / 50)
    return max(volts2 / 191, volts2 * (SERIES / (SERIES + out)) ** 2 / SERIES / 2)


def impedance(width=LINE, height=HEIGHT, er=ER, thick=.035):
    """Microstrip by Hammerstad's equations."""
    u = (width + thick / math.pi * (1 + math.log(2 * height / thick))) / height
    f = 1 / math.sqrt(1 + 12 / u) + (.04 * (1 - u) ** 2 if u < 1 else 0)
    e = (er + 1) / 2 + (er - 1) / 2 * f
    if u < 1:
        return 60 / math.sqrt(e) * math.log(8 / u + u / 4)
    return 120 * math.pi / math.sqrt(e) / (u + 1.393 + .667 * math.log(u + 1.444))


def levels(outside=0):
    """(bypassed, amplified) level in dBm behind the guard, with `outside` dB of external attenuation."""
    one = pad()[0]
    return GENERATOR - 2 * one - outside, GENERATOR + GAIN - 3 * one - outside


if __name__ == "__main__":
    print("One pad: %.2f dB, %.1f ohm" % pad(), f"| hardest resistor at +25 dBm: {heat(25) * 1000:.0f} mW of 100 mW")
    print(f"Line {LINE} mm over {HEIGHT} mm: {impedance():.1f} ohm")
    print("At the receiver behind the guard, bypassed and amplified: %.0f and %.0f dBm" % levels())
    print("With the 30 dB attenuator as well: %.0f and %.0f dBm" % levels(30))
