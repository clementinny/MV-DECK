#!/usr/bin/env python3
"""Write firmware/camera-logic/src/tables.rs from Espressif's camera drivers.

The drivers are not translated. They are compiled for this computer against an
image sensor made of memory, and every register they write is recorded.

  git clone https://github.com/espressif/esp32-camera
  python3 tools/camera_tables.py esp32-camera
"""

import pathlib
import subprocess
import sys
import tempfile

OUT = pathlib.Path(__file__).parents[1] / "firmware/camera-logic/src/tables.rs"
SENSORS = {"OV2640": 0x30, "OV3660": 0x3C, "OV5640": 0x3C}
# Name in the drivers, and the quality it begins with (lower is better).
SIZES = {"VGA": 10, "XGA": 12, "UXGA": 14}

# The parts of ESP-IDF that the drivers name. Nothing here comes from them.
STUBS = {
    "esp_attr.h": "#define DRAM_ATTR\n",
    "esp_log.h": "".join(f"#define ESP_LOG{x}(...) ((void)0)\n" for x in "EWIDV"),
    "esp_err.h": "typedef int esp_err_t;\n",
    "sdkconfig.h": "#define CONFIG_IDF_TARGET_ESP32S3 1\n",
    "freertos/FreeRTOS.h": "#define portTICK_PERIOD_MS 1\n",
    "freertos/task.h": "void vTaskDelay(int ms);\n",
    "xclk.h": "int xclk_timer_conf(int timer, int hz);\n",
    "sccb.h": """#include <stdint.h>
uint8_t SCCB_Read(uint8_t a, uint8_t r);
int SCCB_Write(uint8_t a, uint8_t r, uint8_t v);
int SCCB_Read16(uint8_t a, uint16_t r);
int SCCB_Write16(uint8_t a, uint16_t r, uint8_t v);
""",
}

MAIN = """
#include <stdio.h>
#include <stdlib.h>
#include "sdkconfig.h"
#include "%(driver)s.c"
static uint8_t memory[2][65536], known[2][65536];
/* A value that nobody wrote would be a guess. */
static uint8_t get(int b, int r) { if (!known[b][r]) { fprintf(stderr, "unknown %%X\\n", r); exit(2); } return memory[b][r]; }
static int bank;
static void put(int r, int v) { printf("%%d %%d\\n", r, v); }
void vTaskDelay(int ms) { put(0xFFFF, ms); }
int xclk_timer_conf(int t, int hz) { return 0; }
uint8_t SCCB_Read(uint8_t a, uint8_t r) { return get(bank, r); }
int SCCB_Write(uint8_t a, uint8_t r, uint8_t v) {
  if (r == 0xFF) bank = v & 1; else { memory[bank][r] = v; known[bank][r] = 1; }
  put(r, v); return 0;
}
int SCCB_Read16(uint8_t a, uint16_t r) { return get(0, r); }
int SCCB_Write16(uint8_t a, uint16_t r, uint8_t v) { memory[0][r] = v; known[0][r] = 1; put(r, v); return 0; }
int main(void) {
  static sensor_t s;
  s.slv_addr = %(address)d;
  s.xclk_freq_hz = 20000000;
  esp32_camera_%(driver)s_init(&s);
  if (s.reset(&s)) return 1;
  puts("MODE");
  s.pixformat = PIXFORMAT_JPEG;
#ifdef OV2640
  reg_bank = BANK_MAX; /* so that the second part names its bank */
#endif
  /* The order of esp_camera_init(). */
  if (s.set_framesize(&s, FRAMESIZE_%(size)s)) return 1;
  if (s.set_pixformat(&s, PIXFORMAT_JPEG)) return 1;
#ifdef OV2640
  s.set_gainceiling(&s, GAINCEILING_2X);
  s.set_bpc(&s, 0);
  s.set_wpc(&s, 1);
  s.set_lenc(&s, 1);
#endif
  return s.set_quality(&s, %(quality)d);
}
"""


def record(camera, sensor, size, quality):
    driver = sensor.lower()
    with tempfile.TemporaryDirectory() as d:
        d = pathlib.Path(d)
        for name, text in STUBS.items():
            (d / name).parent.mkdir(exist_ok=True)
            (d / name).write_text(text)
        (d / "table.c").write_text((camera / "driver/sensor.c").read_text())
        fill = {"driver": driver, "address": SENSORS[sensor], "size": size, "quality": quality}
        (d / "main.c").write_text(MAIN % fill)
        folders = [d, camera / "driver/include", camera / "sensors", camera / "sensors/private_include"]
        command = ["cc", "-w", f"-D{sensor}", "main.c", "table.c", "-o", "run"]
        subprocess.run(command + [f"-I{p}" for p in folders], cwd=d, check=True)
        text = subprocess.run([d / "run"], check=True, capture_output=True, text=True).stdout
    return [[tuple(map(int, w.split())) for w in part.split("\n") if w] for part in text.split("MODE\n")]


def table(name, rows):
    digits = [f"(0x{r:04X}, 0x{v:02X})," if r != 0xFFFF else f"(WAIT, {v})," for r, v in rows]
    return f"pub const {name}: Writes = &[\n" + "\n".join(digits) + "\n];\n"


def main():
    camera = pathlib.Path(sys.argv[1]).resolve()
    commit = subprocess.run(
        ["git", "-C", camera, "rev-parse", "HEAD"], check=True, capture_output=True, text=True
    ).stdout.strip()
    text = f"""// Written by tools/camera_tables.py. Do not edit.
//! What Espressif's camera drivers write into each image sensor, recorded from
//! <https://github.com/espressif/esp32-camera> at {commit[:12]}, with a 20 MHz
//! clock. See THIRD-PARTY.md for its authors and licences.
use crate::sensor::{{Writes, WAIT}};
"""
    for sensor in SENSORS:
        starts = set()
        for size, quality in SIZES.items():
            start, mode = record(camera, sensor, size, quality)
            starts.add(tuple(start))
            text += table(f"{sensor}_{size}", mode)
        assert len(starts) == 1, "the start depends on the size"
        text += table(f"{sensor}_START", starts.pop())
    OUT.write_text(text)
    subprocess.run(["rustfmt", "--edition", "2021", OUT], check=True)


if __name__ == "__main__":
    main()
