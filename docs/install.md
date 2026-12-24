# MV-DECK ZERO · First start on the NanoPi R76S

This is the guide for the day the boards arrive: from a blank NanoPi R76S to MV-DECK ZERO reading real controllers, in order. Nothing here has been tried on the board yet. Each step says what a good result looks like and what to send back if it does not happen. Write down where reality differs and update this page.

## 0. What to have on the desk

- NanoPi R76S, a 5 V / 3 A USB-C supply, and the 7-inch display with its touch cable.
- A microSD card of 32 GB or more, preferably an A2 or "High Endurance" card. This deck's board has 64 GB of eMMC, so the card is needed only to install the system.
- A USB keyboard for the first boot.
- The RP2040-Zero and the ESP32 board, each with a USB data cable.
- For UART6: a 0.5 mm, 8-pin FPC breakout for CON7, and a few jumper wires.
- A multimeter, for the loopback test and the calibration.

## 1. Linux image

Use the official FriendlyELEC **Ubuntu 24.04 LXQt desktop** image for the RK3576 (`rk3576-*-ubuntu-noble-lxqt-desktop-*`). The [wiki](https://wiki.friendlyelec.com/wiki/index.php/NanoPi_R76S) describes it as an X11 desktop with hardware acceleration. The Mali-G52 GPU supports OpenGL ES 3.2, which MV-DECK ZERO uses.

1. Write the image to the microSD card, for example with balenaEtcher or Raspberry Pi Imager on Windows, using the "custom image" option.
2. Insert the card, connect the display, keyboard and power, and boot.
3. Move the system to the eMMC with FriendlyELEC's eflasher image: it starts from the card and copies the system by itself. **This erases the eMMC.**

**Good:** the LXQt desktop appears and the touch screen moves the pointer. **If not:** send a photo of the screen.

## 2. Download the files

Every CI run on GitHub publishes ready-made files. Open the repository, then **Actions → Design checks → the latest green run**, and download from **Artifacts**:

| Artifact | Contains | For |
| --- | --- | --- |
| `mv-deck-arm64` | `mv-deck_<version>_arm64.deb` | the NanoPi |
| `mv-deck-panel-uf2` | `mv-deck-panel.uf2` | the RP2040 panel controller |
| `mv-deck-sensor-esp32` | `mv-deck-sensor-merged.bin` for the first programming, `mv-deck-sensor.bin` for later ones, `mv-deck-sensor.elf` | the ESP32 |
| `mv-deck-amd64` | the same package for an x86-64 Linux PC | optional |

Each artifact downloads as a `.zip`; unzip it first.

## 3. Install the package

Copy the `.deb` to the board, for example on a USB stick, and install it from a terminal:

```bash
sudo apt install ./mv-deck_0.1.0_arm64.deb
```

`apt` pulls in the few libraries the package needs.

**What it installs:**
- `mv-deck`: the application, also listed in the menu as **MV-DECK ZERO**;
- `mv-deck-doctor`: read-only checks of the board for MV-DECK ZERO (step 5);
- `mv-deck-linkmon`: decodes a controller link on the terminal;
- `mv-deck-simstream`: a synthetic stream for tests without hardware;
- the menu entry, the icon and the autostart entry that Settings can switch on;
- the programs of the two controllers that belong to this version, in `/usr/share/mv-deck/firmware`. **Modules → Programs** installs them once the controllers have been programmed for the first time (steps 7 and 9).

## Wi-Fi and Bluetooth

The M.2 module is sold as "AC200". FriendlyELEC lists the RTL8822CS as its SDIO module, with Wi-Fi on SDIO and Bluetooth on a serial line. **Neither has been tried on this deck yet.** Use FriendlyELEC's image first, because it carries the drivers. `mv-deck-doctor` then says whether the module is seen, whether a driver uses it, and whether Bluetooth is blocked. The app's Bluetooth page, under Diagnostics, uses BlueZ, which `apt` installs with the package. The Wi-Fi page asks NetworkManager. If another program manages the network, it says that NetworkManager is not running; joining networks stays the business of the Linux desktop.

## 4. Serial port access

Serial ports belong to the `dialout` group. Add your user once, then log out and back in:

```bash
sudo usermod -aG dialout $USER
```

Without this, MV-DECK ZERO shows **HARDWARE · NO PORT** with a hint about `dialout`.

A camera needs the group `video`. Most systems give it to the person at the screen by themselves; if the Camera page says that Linux does not let it read the camera:

```bash
sudo usermod -aG video $USER
```

## The screen's brightness

**Screen** in the application sets it. If the screen takes its brightness over the HDMI cable, its own light changes; `ddcutil`, which `apt` installs with the package, talks to it. Many 7-inch screens do not, and then only the picture gets darker. To find out:

```bash
ddcutil detect
```

**Good:** it names the screen and says `VCP version`. If it says that it has no permission, send the output of the next command: the rule in the package gives the group `dialout` only the wires in the HDMI cable, and their name on this board is a guess.

```bash
cat /sys/class/i2c-dev/i2c-*/name
```

Do not add your user to the group `i2c`: it could then also reach the board's power chip.

## 5. Run the doctor

Open a terminal **on the board's own desktop**, not over SSH, and run:

```bash
mv-deck-doctor
```

It checks the system, the display session, the GPU, memory, temperature, `dialout`, `/dev/ttyS6`, USB controllers, the touch screen and the app's folders. It prints one line per check, with an arrow and a hint wherever something needs action. It changes nothing; it only writes and removes one probe file in the captures folder. The report prints home folders as `~` and contains no user or host name.

**Good:** only `OK` and `INFO` lines, except the ones for controllers you have not plugged in yet. **Always:** send the whole report. It answers most of the open hardware questions (HW-01, HW-02, HW-05) in one go.

## 6. First run of the application

1. Open **MV-DECK ZERO** from the menu. It should look like the screenshots in [desktop/README.md](../desktop/README.md), with the DEMO label.
2. **Sources → Simulated live stream → Start.** The Live view should scroll smoothly.
3. Check that the GPU draws it, not the processor:

   ```bash
   sudo apt install mesa-utils
   glxinfo -B | grep -i renderer
   ```

   The renderer should name Mali or Panfrost, not `llvmpipe`.

**Send:** a photo of the Live view, the `glxinfo` line, and whether the motion looks smooth.

## 7. Panel controller (RP2040)

1. Hold **BOOT** on the RP2040-Zero while plugging it into the NanoPi. A drive named `RPI-RP2` appears.
2. Copy `mv-deck-panel.uf2` onto it. The board restarts by itself.
3. Run `mv-deck-doctor` again: it should report `1209:0001 MV-DECK panel controller` and `/dev/ttyACM0 opens`.
4. In MV-DECK ZERO: **Sources → Refresh → Connect** on `/dev/ttyACM0`. In Live, **LINK** should show HELLO and HEARTBEAT frames rising, with zero CRC errors.

This is bench check B1 in [firmware.md](firmware.md#bench-checklist); open **Bench tests** in the app to record it as you go, and **Save report** at the end of each session. Checks B2–B5 (keys, expander unplug, dial, joystick) follow once the panel is wired. **Send:** the doctor output and a photo of the LINK card.

## 8. UART6 loopback, before connecting the ESP32

UART6 is on CON7, the 0.5 mm FPC connector: pin 4 is TX and pin 6 is RX, at 3.3 V. Through the FPC breakout, join pins 4 and 6 with one wire, then:

```bash
stty -F /dev/ttyS6 115200 raw -echo
cat /dev/ttyS6 &
echo hello-uart6 > /dev/ttyS6
```

`hello-uart6` must come back. Stop the reader with `kill %1`. This is check B6. **Never connect a 5 V signal to CON7.**

## 9. Sensor controller (ESP32)

**Flash it**, either way:
- **From Windows, in Chrome or Edge:** open the Espressif web flasher at `https://espressif.github.io/esptool-js/`, connect the ESP32 over USB, and write `mv-deck-sensor-merged.bin` at address **0x0**.
- **From the NanoPi:**

  ```bash
  sudo apt install python3-venv
  python3 -m venv ~/esptool
  ~/esptool/bin/pip install esptool
  ~/esptool/bin/python -m esptool --chip esp32 write_flash 0x0 mv-deck-sensor-merged.bin
  ```

  Ubuntu 24.04 refuses `pip install` outside a virtual environment, hence the `venv`. The ESP32 appears as `/dev/ttyUSB0` or `/dev/ttyACM0`; add `--port` if esptool does not find it.

**Wire it:** ESP32 IO17 (TX) to CON7 pin 6 (R76S RX), ESP32 IO16 (RX) to CON7 pin 4 (R76S TX), and ground to ground.

**Watch it:**

```bash
mv-deck-linkmon /dev/ttyS6
```

HELLO, then a HEARTBEAT every 0.5 s, LOG lines naming the INA226 and the VL53L0X, and zero CRC and framing errors. That is check B7. Then connect it in the app: **Sources → Connect** on `/dev/ttyS6`. **Send:** the first 30 lines of `linkmon`.

## Time without a network

Set the time zone once; the clocks themselves keep UTC:

```bash
sudo timedatectl set-timezone Europe/Bucharest
```

With a network, Linux gets the time by itself. Without one there are two ways to keep it, and either is enough:

- **The DS3231 on the ESP32** (J133), accurate to about a minute a year. The package runs `mv-deck-clock` at every start, before the desktop. It gives the clock's time to Linux unless the network has already done so. The **Clock** application shows and sets it. To see what happened at the last start:

  ```bash
  journalctl -b -u mv-deck-clock
  ```

- **The NanoPi's own clock chip**, an HYM8563, which Linux reads by itself. It only needs a 3 V battery with a 2-pin 1.25 mm plug on the board's RTC socket (Molex 53398-0271). Check the polarity against the board's markings before plugging it in. A chip with an ordinary crystal like this one can drift by about a minute a month.

## 10. Calibration

In MV-DECK ZERO, open **Settings** (the gear button, or key 6) while the ESP32 is streaming:

1. **Supply voltage:** measure the same point with the multimeter, set its reading with the ±0.01 V and ±0.10 V buttons, and press **Apply correction**.
2. **Load current:** pick the shunt resistor printed on the board, for example 10 for an R010 part.
3. In Live, the labels should now read **USER** beside the corrected values.

This is check B8. **Send:** the multimeter reading, the app's reading before and after, and the shunt value used.

## 11. RTL-SDR receiver (optional)

```bash
sudo apt install librtlsdr2
echo 'blacklist dvb_usb_rtl28xxu' | sudo tee /etc/modprobe.d/rtl-sdr.conf
```

Unplug and replug the receiver, run `mv-deck-doctor` (the `rtl-sdr` lines should be OK), then open **Spectrum → RTL-SDR**. For the FM radio, `sudo apt install pulseaudio-utils`, open **FM radio → RTL-SDR → Listen** and press **Search**. **Send:** a photo of the spectrum at 433.92 MHz and the receiver name shown in the badge.

## 12. Language and recordings

- **Settings → Language → Română** switches the whole interface to Romanian.
- Every live session is saved under `~/.local/share/mv-deck/captures/sessions/`. **Sources → Recorded session → Play…** plays one back in every application, read-only. Send me a session folder zipped when something looks wrong: it holds what the controller sent and what the app asked.

## 13. Start full screen at login

**Settings → Start-up → Full screen at login → On.** It writes `~/.config/autostart/mv-deck.desktop`; **Off** removes it. The Linux desktop stays underneath. **Windowed**, **Quit**, F11 or Esc on the dashboard returns to it.

**Low battery.** With MVZ-PWR fitted, the app shuts Linux down before the battery is empty. That works only while the app is running, so start it at login, and from the deck's own screen: a session over SSH may not be allowed to switch the computer off. The package also installs `/usr/lib/systemd/system-shutdown/mv-deck-poweroff`. After every power-off, not a restart, it asks the ESP32 on `/dev/ttyS6` to cut the deck's power 10 s later. Nothing happens without MVZ-PWR.

**Processor speed.** Below 7.5 V the app lowers the processor's top speed to at most 60 %, because full speed could then overload the deck's main switch. Above 7.7 V for a minute it is raised again. The package's `mv-deck-cpufreq` gives the group `dialout` the right to write this one setting at every start, and only on a NanoPi R76S. If Battery (key S) says that the processor could not be slowed, look at:

```sh
ls -l /sys/devices/system/cpu/cpufreq/policy*/scaling_max_freq
systemctl status mv-deck-cpufreq
```

## 14. Small-screen comfort

At 1024 × 600 the LXQt panel and other applications are small for touch. In **Preferences → LXQt Settings → Appearance** raise the font size, and in the panel settings raise its height. MV-DECK ZERO itself is already laid out for this resolution.

## Where things are kept

| What | Where |
| --- | --- |
| Settings | `~/.config/mv-deck/settings.conf` |
| Multimeter calibration | `~/.config/mv-deck/meter-calibration.csv` |
| Bench checklist verdicts | `~/.config/mv-deck/bench.conf` |
| Bench reports | `~/.local/share/mv-deck/captures/bench/bench-<unix time>.md`, or `bench/` in the folder chosen in Settings |
| Session logs (raw bytes and receive times) | `~/.local/share/mv-deck/captures/sessions/`, or the folder chosen in Settings |
| Saved CSV captures | the session folder they were recorded in |
| Reports | `~/.local/share/mv-deck/captures/reports/` |
| Program files | `/usr/bin/mv-deck*`, `/usr/share/mv-deck/` |

Uninstall with `sudo apt remove mv-deck`. Your settings and captures stay in your home folder.
