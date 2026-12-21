#!/usr/bin/env python3
"""Expose a byte stream as a pseudo-terminal, to test serial readers.

Usage: python3 tools/ptyfeed.py SECONDS < stream.bin

Prints the pty path on the first line, waits half a second for a reader to
open it, then writes standard input in 512-byte pieces every 50 ms until it
ends, and keeps the pty open until SECONDS pass. Linux and macOS only.
"""
import os
import pty
import sys
import time
import tty


def main():
    seconds = float(sys.argv[1]) if len(sys.argv) > 1 else 5.0
    data = sys.stdin.buffer.read()
    master, slave = pty.openpty()
    tty.setraw(slave)
    print(os.ttyname(slave), flush=True)
    time.sleep(0.5)
    end = time.time() + seconds
    pos = 0
    while time.time() < end:
        if pos < len(data):
            pos += os.write(master, data[pos:pos + 512])
        time.sleep(0.05)
    os.close(master)


if __name__ == "__main__":
    main()
