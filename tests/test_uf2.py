"""Checks for the ELF to UF2 converter used to flash the RP2040."""
import struct
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "tools"))
import uf2  # noqa: E402


def tiny_elf(segments):
    """A minimal 32-bit ELF with PT_LOAD segments (paddr, bytes)."""
    header_size, ph_size = 52, 32
    data_off = header_size + ph_size * len(segments)
    ehdr = bytearray(header_size)
    ehdr[:6] = b"\x7fELF\x01\x01"
    struct.pack_into("<I", ehdr, 28, header_size)
    struct.pack_into("<HH", ehdr, 42, ph_size, len(segments))
    phdrs, blobs = b"", b""
    for paddr, blob in segments:
        phdrs += struct.pack("<IIIIIIII", 1, data_off + len(blobs), paddr, paddr, len(blob), len(blob), 5, 4)
        blobs += blob
    return bytes(ehdr) + phdrs + blobs


class Uf2Tests(unittest.TestCase):
    def test_blocks_cover_segments_with_rp2040_family(self):
        elf = tiny_elf([(0x10000000, b"\xAA" * 256), (0x10000100, b"\xBB" * 10)])
        out = uf2.to_uf2(uf2.flash_image(elf))
        self.assertEqual(len(out), 2 * 512)
        for n in range(2):
            block = out[n * 512:(n + 1) * 512]
            magic0, magic1, flags, addr, size, index, total, family = struct.unpack_from("<IIIIIIII", block)
            self.assertEqual((magic0, magic1), (uf2.UF2_MAGIC_START0, uf2.UF2_MAGIC_START1))
            self.assertEqual(family, uf2.RP2040_FAMILY)
            self.assertEqual(flags, uf2.FLAG_FAMILY_ID)
            self.assertEqual((addr, size, index, total), (0x10000000 + n * 256, 256, n, 2))
            self.assertEqual(struct.unpack_from("<I", block, 508)[0], uf2.UF2_MAGIC_END)
        self.assertEqual(out[32], 0xAA)
        self.assertEqual(out[512 + 32 + 9], 0xBB)
        self.assertEqual(out[512 + 32 + 10], 0)

    def test_rejects_ram_segments_and_non_elf(self):
        with self.assertRaises(ValueError):
            uf2.flash_image(tiny_elf([(0x20000000, b"\x00")]))
        with self.assertRaises(ValueError):
            uf2.flash_image(b"not an elf at all" + bytes(64))


if __name__ == "__main__":
    unittest.main()
