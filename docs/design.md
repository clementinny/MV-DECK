# Design decisions · P03

[Overview](../README.md) · [System drawing](system.pdf) · [Panel drawing](panel.pdf)

## Partitioning the hardware

```mermaid
flowchart TD
    host["NanoPi R76S · Linux"]
    hub["Four-port USB hub"]
    host -->|HDMI| display["7-inch display"]
    host -->|USB| hub
    host <-->|UART6| esp["ESP32-WROOM-32UE"]
    hub --> touch["Touch controller"]
    hub --> rp["RP2040-Zero"]
    hub --> sdr["RTL-SDR"]
    hub --> cam["S3 camera · UVC target"]
    rp -->|I2C| keys["MCP23017 · 10 switches"]
    rp -->|GPIO and ADC| inputs["Encoder and joystick"]
    rp --> serial["RS232 and RS485"]
    esp -->|SPI| radio["Radio modules and DDS"]
    esp -->|I2C| mux["TCA9548A · 8 branches"]
    esp --> can["CAN transceiver"]
```

All four downstream USB ports have planned users. The separate UART link avoids adding a second hub. The host connector revision and Linux UART configuration still need confirmation. The camera path depends on compatible sensor wiring and working UVC firmware.

## Design log

### Keeping the front-panel harness stable

The switch bank includes five navigation contacts, two function keys, two mouse buttons and the encoder push switch. The expander can read these together. A 5 ms polling interval is the initial design target. Debounce time and worst-case latency will be measured separately.

Moving these inputs changes **15 of the 27 destinations** in the [P01 to P03 comparison](../hardware/harness.csv). The connector order stays fixed. For example, J3 pin 2 now terminates at GP12. Reusing the earlier GP11 assignment would conflict with the audio output. A [regression test](../tests/test_design.py) reproduces this mistake.

J1 is the analog joystick. J6 reserves space for an alternative touchpad. Only one can be populated because GP28 is shared between the switch and interrupt signal. J2 is a separate digital navigation control.

### Resolving I²C conflicts

The proposed TCA9548A isolates modules that may respond at the same address. Select a single downstream channel at a time. The MCP23017 sits on the RP2040 bus so sensor polling on the ESP32 does not block the keypad.

| Channel | Candidate devices | Review item |
| --- | --- | --- |
| 0 / 1 | TH06 / INA226 | Possible shared address 0x40 |
| 2 / 3 | DS3231 / MPU6500 | Possible shared address 0x68 |
| 4 | ADS1115 and MCP4725 | Confirm both addresses and pull-ups |
| 5 | DRV2605L | Coin motor with a turning weight; measure it first (B39) |
| 6 | PN532 | Confirm interrupt and reset requirements |
| 7 | VL53L0X | Compare readings with and without the enclosure mask |

### Timing and signal integrity

- Reserve hardware UARTs for RS232 and RS485. PIO reception for GPS and RFID still needs a simultaneous load test alongside I²S and USB.
- The panel assumes a 3.3 V MAX3485 interface. A 5 V MAX485 module needs a separate logic-level review before connection.
- Check AD9833 FSYNC bias during ESP32 reset. Leave optional LoRa enable lines disconnected until the RF switch routing is known.
- Test USB reconnection and hub isolation before using an independent hub supply. Check the SDR noise floor with display and switching regulators active.
- The KiCad symbols model interfaces with passive pins. ERC cannot verify the selected voltages or prove that firmware timing will work.

## Validation plan

All physical tests are pending. Record the board revision and firmware version with each result.

| Test | Method | Initial acceptance target |
| --- | --- | --- |
| Linux startup | Repeat cold boots with display connected | 10/10 boots, no display dropout |
| Controls | Press each key 50 times and disconnect the expander while holding a key | No duplicate events, missed releases or stuck keys |
| Encoder | Count 100 known detents in each direction during key polling | Count matches reference after detent calibration |
| Distance | Use a matte target at 100, 300, 500 and 1,000 mm, 20 samples per position, with and without the mask | Report valid counts and change in median before choosing the aperture |
| Shared interfaces | Exercise USB, serial reception and audio together for 10 minutes | Record dropped frames, serial errors and USB resets |
| Power | Log startup peaks and steady-state rail power by mode | No resets, each rail within its component limits |

## Reading the drawings

Each PDF is a functional view. References U11, U14, U15 and U49 appear in both. The PDFs use logical symbol numbers, so use the named GPIOs for review. Individual power paths, bus termination and protection components are pending.
