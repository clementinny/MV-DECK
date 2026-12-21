# MV-DECK ZERO · Installing on the NanoPi R76S

How to get from a blank NanoPi R76S to MV-DECK ZERO running on the 7-inch screen. Nothing here has been tried on the board yet. Write down where reality differs and update this page.

## 1. Linux image

Use the official FriendlyELEC **Ubuntu 24.04 LXQt desktop** image for the RK3576 (`rk3576-*-ubuntu-noble-lxqt-desktop-*`). The [wiki](https://wiki.friendlyelec.com/wiki/index.php/NanoPi_R76S) describes it as an X11 desktop with hardware acceleration. The Mali-G52 GPU supports OpenGL ES 3.2, which MV-DECK ZERO uses.

1. Write the image to a microSD card, for example with balenaEtcher or Raspberry Pi Imager on Windows, using the "custom image" option.
2. Insert the card, connect HDMI, USB and power, and boot.
3. On the eMMC variant you can later flash the eMMC instead with FriendlyELEC's eflasher image.

## 2. Install the package

Each CI run builds `mv-deck_<version>_arm64.deb`. Download it from the run's **Artifacts** on GitHub (Actions → Design checks → latest run → `mv-deck-arm64`), copy it to the board and install it:

```bash
sudo apt install ./mv-deck_0.1.0_arm64.deb
```

`apt` pulls in the few libraries the package needs.

**What it installs:**
- `mv-deck`: the application, also listed in the menu as **MV-DECK ZERO**;
- `mv-deck-linkmon`: decodes a controller link on the terminal;
- `mv-deck-simstream`: a synthetic stream for tests without hardware;
- the menu entry, the icon, and a full-screen autostart entry that is not enabled until you copy it (step 5).

## 3. Serial port access

Serial ports belong to the `dialout` group. Add your user once, then log out and back in:

```bash
sudo usermod -aG dialout $USER
```

Without this, MV-DECK ZERO shows **HARDWARE · NO PORT** with the hint about `dialout`.

## 4. First checks

1. Open **MV-DECK ZERO** from the menu. It should look like the screenshots in [desktop/README.md](../desktop/README.md), with the DEMO label.
2. **Sources → Simulated live stream → Start**. The Live view should scroll smoothly. If it is slow, check that hardware acceleration is active: `glxinfo -B` should name the Mali GPU, not `llvmpipe`.
3. Plug in the RP2040 panel controller. Press **Sources → Refresh**: `/dev/ttyACM0` should appear. Press **Connect**; the Live view should show HELLO and HEARTBEAT counts rising in **LINK**. This is bench check B1 in [firmware.md](firmware.md).
4. For the ESP32 on UART6 (CON7 pins 4 and 6), check the port with a loopback first (B6), then connect `/dev/ttyS6`.

The terminal tools work the same way:

```bash
mv-deck-simstream 15 | mv-deck-linkmon -
stty -F /dev/ttyS6 115200 raw -echo && mv-deck-linkmon /dev/ttyS6
```

## 5. Start full screen at login (optional)

```bash
mkdir -p ~/.config/autostart
cp /usr/share/mv-deck/mv-deck-autostart.desktop ~/.config/autostart/
```

The Linux desktop stays underneath. **Windowed**, **Quit**, F11 or Esc on the dashboard returns to it. Delete the file to stop autostart.

## 6. Small-screen comfort

At 1024 × 600 the LXQt panel and other applications are small for touch. In **Preferences → LXQt Settings → Appearance** raise the font size, and in the panel settings raise its height. MV-DECK ZERO itself is already laid out for this resolution.

## Where things are kept

| What | Where |
| --- | --- |
| Session logs (raw bytes and receive times) | `~/.local/share/mv-deck/captures/sessions/` |
| Saved CSV captures | the session folder they were recorded in |
| Program files | `/usr/bin/mv-deck*`, `/usr/share/mv-deck/` |

Uninstall with `sudo apt remove mv-deck`. Your captures stay in your home folder.
