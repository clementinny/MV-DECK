# Third-party values

`src/tables.rs` holds the register values that the camera drivers of [espressif/esp32-camera](https://github.com/espressif/esp32-camera) write. `tools/camera_tables.py` records them by running those drivers; no code of theirs is here.

- Copyright 2015-2016 Espressif Systems (Shanghai) PTE LTD, under the [Apache License 2.0](https://www.apache.org/licenses/LICENSE-2.0). Changed: only the values for JPEG pictures of three sizes were kept, as lists of writes.
- The sensor drivers come from the OpenMV project: Copyright (c) 2013/2014 Ibrahim Abdelkader, under the [MIT license](https://opensource.org/license/mit).
