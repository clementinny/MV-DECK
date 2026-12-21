#!/usr/bin/env python3
"""Convert an RP2040 ELF file to UF2 for drag-and-drop flashing.

Usage: python3 tools/uf2.py firmware.elf firmware.uf2

Hold BOOT while plugging in the RP2040-Zero; it appears as a USB drive
named RPI-RP2. Copy the .uf2 file onto it. Only the loadable segments in
flash (0x10000000..0x11000000) are written, in 256-byte UF2 blocks.
"""
import struct
import sys

UF2_MAGIC_START0 = 0x0A324655
UF2_MAGIC_START1 = 0x9E5D5157
UF2_MAGIC_END = 0x0AB16F30
FLAG_FAMILY_ID = 0x00002000
RP2040_FAMILY = 0xE48BFF56
FLASH_START = 0x10000000
FLASH_END = 0x11000000
PAYLOAD = 256


def flash_image(elf: bytes) -> dict:
    """Map flash address to byte for every PT_LOAD segment in flash."""
    if elf[:4] != b"\x7fELF" or elf[4] != 1 or elf[5] != 1:
        raise ValueError("expected a 32-bit little-endian ELF file")
    phoff = struct.unpack_from("<I", elf, 28)[0]
    phentsize, phnum = struct.unpack_from("<HH", elf, 42)
    image = {}
    for i in range(phnum):
        p_type, offset, _vaddr, paddr, filesz, _memsz, _flags, _align = struct.unpack_from(
            "<IIIIIIII", elf, phoff + i * phentsize
        )
        if p_type != 1 or filesz == 0:
            continue
        if not (FLASH_START <= paddr and paddr + filesz <= FLASH_END):
            raise ValueError(f"segment at {paddr:#x} is outside flash")
        for k in range(filesz):
            image[paddr + k] = elf[offset + k]
    if not image:
        raise ValueError("no loadable segments in flash")
    return image


def to_uf2(image: dict) -> bytes:
    pages = sorted({addr & ~(PAYLOAD - 1) for addr in image})
    blocks = []
    for n, page in enumerate(pages):
        data = bytes(image.get(page + k, 0) for k in range(PAYLOAD))
        header = struct.pack(
            "<IIIIIIII",
            UF2_MAGIC_START0,
            UF2_MAGIC_START1,
            FLAG_FAMILY_ID,
            page,
            PAYLOAD,
            n,
            len(pages),
            RP2040_FAMILY,
        )
        block = header + data + bytes(476 - PAYLOAD) + struct.pack("<I", UF2_MAGIC_END)
        assert len(block) == 512
        blocks.append(block)
    return b"".join(blocks)


def main(argv):
    if len(argv) != 3:
        print(__doc__.strip().splitlines()[2], file=sys.stderr)
        return 2
    with open(argv[1], "rb") as f:
        uf2 = to_uf2(flash_image(f.read()))
    with open(argv[2], "wb") as f:
        f.write(uf2)
    print(f"{argv[2]}: {len(uf2) // 512} blocks, {len(uf2) // 512 * PAYLOAD} bytes of flash")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
