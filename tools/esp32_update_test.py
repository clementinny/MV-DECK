"""Run the ESP32's real program in Espressif's emulator and replace it over its link.

python3 tools/esp32_update_test.py QEMU MERGED.bin PROGRAM.bin

QEMU is qemu-system-xtensa from github.com/espressif/qemu. The emulator stands in for a chip of revision 3; no sensor
or radio is connected to it. A real board may still behave differently.
"""
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import time
import zlib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HELLO, STATE, REQUEST, ACK, LOG = 0x01, 0x12, 0x20, 0x21, 0x30
GET_STATE, BEGIN, DATA, END, CONFIRM = 0x11, 0x14, 0x15, 0x16, 0x17
UPDATE, STATUS, PLACE = 16, 1, 3
IDLE, TRIAL = 0, 3
BLOCK = 108


def crc16(data):
    crc = 0xFFFF
    for b in data:
        crc ^= b << 8
        for _ in range(8):
            crc = ((crc << 1) ^ 0x1021 if crc & 0x8000 else crc << 1) & 0xFFFF
    return crc


def stuff(body):
    """COBS for bodies below 254 bytes, with the delimiter."""
    return b"".join(bytes([len(p) + 1]) + p for p in body.split(b"\0")) + b"\0"


def unstuff(data):
    out, i = b"", 0
    while i < len(data):
        code = data[i]
        out += data[i + 1:i + code]
        i += code
        if i < len(data):
            out += b"\0"
    return out


class Deck:
    """The deck's computer at one end, the emulated ESP32 at the other."""

    def __init__(self, qemu, flash, folder):
        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            port = s.getsockname()[1]
        fuses = bytearray(124)
        fuses[13], fuses[22] = 0x80, 0x10  # chip revision 3
        (folder / "fuses.bin").write_bytes(fuses)
        self.boot = folder / "boot.log"
        self.process = subprocess.Popen(
            [qemu, "-nographic", "-machine", "esp32", "-m", "4M", "-monitor", "none",
             "-drive", f"file={flash},if=mtd,format=raw",
             "-drive", f"file={folder}/fuses.bin,if=none,format=raw,id=fuses",
             "-global", "driver=nvram.esp32.efuse,property=drive,value=fuses",
             "-serial", f"file:{self.boot}", "-serial", "null",
             "-serial", f"tcp:127.0.0.1:{port},server=on,wait=off,nodelay=on"],
            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        for _ in range(100):
            try:
                self.link = socket.create_connection(("127.0.0.1", port), 1)
                break
            except OSError:
                time.sleep(.1)
        else:
            raise SystemExit("the emulator did not start")
        self.link.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self.link.settimeout(.02)
        self.buffer, self.number, self.state, self.logs, self.hellos = b"", 0, {}, [], []

    def frames(self):
        try:
            self.buffer += self.link.recv(65536)
        except TimeoutError:
            pass
        while b"\0" in self.buffer:
            frame, self.buffer = self.buffer.split(b"\0", 1)
            body = unstuff(frame)
            if len(body) < 10 or crc16(body[:-2]) != struct.unpack("<H", body[-2:])[0]:
                continue
            kind, payload = body[1], body[8:-2]
            if kind == STATE and payload[0] == UPDATE:
                self.state[payload[1]] = struct.unpack("<i", payload[-4:])[0]
            elif kind == LOG:
                self.logs.append(payload[1:].decode("utf8", "replace"))
            elif kind == HELLO:
                self.hellos.append(payload[6:10])
            yield kind, payload

    def ask(self, command, args=b"", wait=2.0):
        self.number = (self.number + 1) & 0xFFFF
        body = struct.pack("<BBHIHB", 1, REQUEST, self.number, 0, self.number, command) + args
        self.link.sendall(stuff(body + struct.pack("<H", crc16(body))))
        return self.until(lambda k, p: k == ACK and p[:2] == struct.pack("<H", self.number), wait)

    def ok(self, command, args=b""):
        for _ in range(5):
            answer = self.ask(command, args)
            if answer is not None:
                assert answer[2] == 0, f"command {command:#x} refused with {answer[2]}"
                return
        raise AssertionError(f"no answer to command {command:#x}")

    def until(self, test, wait):
        end, found = time.time() + wait, None
        while time.time() < end and found is None:
            for kind, payload in self.frames():
                if found is None and test(kind, payload):
                    found = payload
        return found

    def log(self, text, wait):
        if not any(text in t for t in self.logs):
            self.until(lambda k, p: any(text in t for t in self.logs), wait)
        assert any(text in t for t in self.logs), f"no LOG with {text!r}, only {self.logs}; {self.boot.read_text()[-600:]}"

    def restarted(self, wait):
        """A greeting with another boot number."""
        last = self.hellos[-1]
        assert self.until(lambda k, p: k == HELLO and p[6:10] != last, wait), "it did not come back"
        self.ok(GET_STATE, bytes([UPDATE]))

    def send(self, program, crc=None):
        self.ok(BEGIN, struct.pack("<II", len(program), zlib.crc32(program) if crc is None else crc))
        for at in range(0, len(program), BLOCK):
            self.ok(DATA, struct.pack("<I", at) + program[at:at + BLOCK])
        self.logs.clear()
        self.ok(END)


def kept(deck, program):
    """A confirmed program stays, also after a damaged one was sent."""
    deck.send(program)
    deck.restarted(60)
    assert deck.state[STATUS] == TRIAL and deck.state[PLACE] == 1, deck.state
    deck.ok(CONFIRM)
    assert deck.state[STATUS] == IDLE, deck.state
    deck.send(program[:20_000], crc=1)
    deck.log("Update refused", 30)
    deck.ok(GET_STATE, bytes([UPDATE]))
    assert deck.state[STATUS] == IDLE and deck.state[PLACE] == 1, deck.state


def given_back(deck, program):
    """Without a confirmation the previous program runs again."""
    deck.send(program)
    deck.restarted(60)
    assert deck.state[STATUS] == TRIAL and deck.state[PLACE] == 1, deck.state
    deck.log("going back", 90)
    deck.restarted(60)
    assert deck.state[STATUS] == IDLE and deck.state[PLACE] == 0, deck.state


def run(case, qemu, merged, program):
    with tempfile.TemporaryDirectory() as folder:
        folder = Path(folder)
        flash = folder / "flash.bin"
        shutil.copy(merged, flash)
        with flash.open("ab") as f:  # the emulator wants the whole chip
            f.write(b"\xff" * (4 * 1024 * 1024 - flash.stat().st_size))
        deck = Deck(qemu, flash, folder)
        try:
            assert deck.until(lambda k, p: k == HELLO, 30), f"no greeting; {deck.boot.read_text()[-900:]}"
            deck.ok(GET_STATE, bytes([UPDATE]))
            assert deck.state[STATUS] == IDLE and deck.state[PLACE] == 0, deck.state
            case(deck, program)
        finally:
            deck.link.close()
            deck.process.kill()
            deck.process.wait()
    return f"{case.__doc__.strip()} OK"


def main(argv):
    if len(argv) != 4:
        print(__doc__, file=sys.stderr)
        return 2
    program = Path(argv[3]).read_bytes()
    # The bootloader refuses a program that asks for a newer chip: the development board on the bench usually carries revision 1.
    least = struct.unpack_from("<H", program, 15)[0]
    assert least == 100, f"the program asks for chip revision {least / 100}"
    with ThreadPoolExecutor() as pool:
        for line in pool.map(lambda case: run(case, argv[1], argv[2], program), (kept, given_back)):
            print(line)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
