# Security

What could go wrong when somebody else has a hand in it, what the software does about it, and what it does not. Reviewed on 24 December 2026 by reading the code and with the tests named here. Nobody outside the project has reviewed it.

## What comes from outside

| Way in | What could be tried | What happens |
| --- | --- | --- |
| Radio packets (LoRa, CC1101, nRF24, FM), CAN, RS232, RS485, GPS | Malformed data that crashes the app | Every parser is fed with random and damaged data in [`hostile.rs`](../rust/hostile.rs), with overflow checks on. Lists have fixed limits |
| NFC and 125 kHz tags | A link or app that opens by itself | Tags are only shown. Nothing on them is opened or run |
| Text of tags and serial lines in exported tables | A cell that a spreadsheet runs as a formula | Such cells get an apostrophe in front ([`table.rs`](../rust/table.rs)) |
| Names of Bluetooth devices and Wi-Fi networks | Text that is taken for a command | Outside programs are started directly, never through a shell, and outside names are not passed to them |
| A song on a USB stick | A playlist called `.mp3` that makes ffmpeg read, and the FM transmitter send, another file of the deck | **Was possible, now refused:** ffmpeg may only open that file, and only as one of a few kinds of song |
| A session folder on a USB stick | A forged index that fills the memory | **Was possible, now refused:** no byte belongs to two chunks |
| A remote's `.ir` file | A huge file that freezes the app | Files over 2 MB are left out |
| Links on a USB stick that point elsewhere | Reading or deleting other files | Neither shown nor followed |
| A picture on a USB stick | A small PNG that claims to be huge and fills the memory | Its size is read first; over 2048 pixels a side or 16 MB it is not opened |
| A USB camera | Its name or its pictures as an attack | Its name is only shown. `ffmpeg` decodes the pictures in a process of its own, with the rights of the user |
| The deck's camera | Being filmed without noticing | It is on only while its page is open, and off behind the lock |
| A controller with foreign firmware | Wild values and frames | In the same test. Outputs still need their own confirmation, and their limits are in the ESP32 |

## The screen lock

**Lock**, in the launcher, sets a PIN of 4 to 8 digits. The deck is then locked after every start, with the padlock at the top, and after 5, 15 or 60 minutes without a touch.

- While it is locked, the screens are not drawn, and keys, touches and dropped files reach only the number keys. Recording and a running output go on. An output can be switched off without the PIN, and the warning of an empty battery still appears. It does not lock by itself while an output or transmitter is on.
- After five wrong PINs each further try has to wait 30 s, then twice as long each time, up to 15 minutes. A restart gives no fresh tries. The owner is told how many there were.
- Stored is a salted PBKDF2-HMAC-SHA-256 hash with 60 000 rounds in `~/.config/mv-deck/lock.conf`, which only the owner's account can read. The hash is checked against the published values of FIPS 180-4 and RFC 7914.
- **It is no encryption.** Who reads the storage does not need the PIN, and a PIN of a few digits can be tried out from its hash within hours at most. On the Linux desktop another program can be opened beside the app: use the app in full screen, started at login, and do not leave a keyboard connected.
- Forgotten: `rm ~/.config/mv-deck/lock.conf`. A damaged file also means no PIN, and the app says so. Who can damage it could also delete it, so staying locked would only shut out the owner.

## On the deck

- The app runs as the ordinary user. Three small programs run as root: the clock at the start, the permission for the processor's speed, and the request to cut the power. None of them reads the network, and each acts only on the deck. The first two run with most rights taken away.
- **The files are not encrypted.** Whoever takes the storage out, or logs in to Linux, can read the captures. They may hold places where you were (GPS, link test), radio traffic and tag numbers. For real protection the Linux system itself has to be encrypted when it is installed.
- Nothing is sent to the internet. The app opens no network connection and no port.
- A keyboard or another device plugged into USB is trusted by Linux, as on any computer.

## On the air

- The deck's own packets are neither encrypted nor signed. Anyone with the same radio can read and imitate them. Do not steer anything with them that must not be steered by others.
- 125 kHz cards and simple NFC tags can be copied by anyone who holds them for a moment. The deck reads them and does not copy them.

## In the controllers

- The ESP32 and RP2040 hold no passwords or keys. Whoever opens the case can read and replace their programs.
- Dangerous outputs are locked in the firmware's build, not by a setting that could be changed over the link. Since programs can be replaced from the deck, whoever controls its computer can also install a build with the locks open. The controllers check that a program is whole and carries the right name, not who made it. Signed programs would need a key in the chip and are not planned.
- The programs in the Debian package have every output locked. Installing them over a build with an output unlocked locks it again.

## Libraries

`cargo audit` with the RustSec list of 24 December 2026 found **no known vulnerability** in any of the lock files. It names four parts that nobody maintains any more, all in the firmware's build or its frameworks: `paste`, `proc-macro-error2`, `bare-metal` 0.2 and `unsafe-libyaml`. No replacement is available yet. To repeat it:

```sh
cargo install cargo-audit --locked
for f in $(git ls-files | grep Cargo.lock); do cargo audit -f "$f"; done
```

## Not done

- The build service uses its actions by version and not by checksum.
- The hardening of the two system services was checked with `systemd-analyze`, not on the deck. If the clock is not set at the start, look at `journalctl -b -u mv-deck-clock` (checks B27 and B32).
