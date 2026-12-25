# MV-DECK ZERO · Desktop application

The handheld's software: a native Rust program for its 1024 × 600 touch display, with no browser or Electron underneath. It also runs as an ordinary Linux window and needs no hardware. It opens on a **launcher** with nineteen applications: Replay (with its Compare tab), Bench tests, Power monitor, DC supply, Multimeter, Generator, RF bench, Spectrum, FM radio, Sensors, Terminal, CAN bus, Radio, Timeline, Files, Jobs, Diagnostics and Sources. The list shows eleven at a time and follows the pad, a finger or the wheel. Settings opens from the gear.

![The launcher at 1024 × 600 with the simulated controller streaming](screenshots/home-1024x600.png)

Each entry says where its data comes from: **SIMULATED**, **DEMO**, **SYNTHETIC**, **NO CONTROLLER** or **HARDWARE**. An entry shows a value only while a source is really streaming it. Move with the arrows, the dial or touch, open with OK, come back with Esc or the panel's FN key.

The Replay application opens on a **synthetic** capture, always labelled DEMO, in which four expected wireless reports go missing. Turn the dial or scrub back and the supply voltage can be seen falling 100 ms before the first miss. The records show timing. They do not prove that power caused the fault.

![Replay view at 1024 × 600 with the synthetic demo](screenshots/replay-1024x600.png)

<sub>Real screenshots of the running app at 1024 × 600, rendered by Mesa llvmpipe under Xvfb. The data is the bundled synthetic sample.</sub>

## Look

Graphite and bone, close to monochrome, with light condensed type. The rules, so new screens stay in character:

- **The interface has no colour.** Selection and the main action are told apart by light: bone on graphite.
- **Colour carries meaning only**: verdigris for supply and received, steel blue for load current, ochre for synthetic data and attention, cinnabar for misses and alarms. An active alarm is the only solid block of colour. Shape and text always say the same thing as the colour.
- **The selected entry is the projector.** It opens into the stage and throws a beam of light through the fog, with dust drifting in it. The beam moves with the selection. This atmosphere stays on the launcher; applications are plain.
- **Decoration is data.** The text along the launcher's seam is the link's boot id and counters, the bars under a trace are the trace, and the character on each entry is its key. With no source the stage says NO SIGNAL and why.
- **Motion never touches a measurement.** Names decode and surfaces slide; values appear exactly as reported. The header tears for 0.3 s only when the link counts a new error.

The launcher keeps the dust moving at 24 frames per second. **Settings → Animations → None** stops it and every transition to save CPU; the beam stays, without dust. Everything is flat painter geometry, with no shaders or images. The vocabulary is in [`plate.rs`](src/ui/plate.rs) and the palette in [`theme.rs`](src/theme.rs).

![The launcher on Spectrum](screenshots/home-spectrum-1024x600.png)

**Two looks.** Settings has *Graphite*, described above, and *Neon*: night blue with cyan, magenta and yellow, like the deck itself. The colours are exchanged in the finished picture ([`neon.rs`](src/neon.rs)), so every screen has both looks and each colour keeps its meaning. Pictures from the camera and from files keep their own.

![The launcher in the neon look](screenshots/home-neon-1024x600.png)

## Run it

On Windows, without installing Rust: open the latest [CI run on `main`](https://github.com/clementinny/MV-DECK-ZERO/actions?query=branch%3Amain), sign in to GitHub, download **MV-DECK-ZERO-windows** under *Artifacts*, unzip it and double-click `MV-DECK-ZERO.exe`. It is not signed, so Windows may ask first. Release builds on Windows have no console, so command-line messages are not shown there.

From this directory, with a recent stable Rust toolchain:

```sh
cargo run --release
```

Open a capture, start full screen or choose the first view:

```sh
cargo run --release -- ../rust/demo.csv
cargo run --release -- --fullscreen --view replay
cargo run --release -- --simulate
cargo run --release -- --serial /dev/ttyACM0          # a real controller
cargo run --release -- --serial /dev/ttyS6@921600     # ESP32 on the R76S UART6
cargo run --release -- --serial COM5                  # Windows
cargo run --release -- --compare after.csv            # demo as A, after.csv as B
```

`mv-deck --help` lists the options. A capture can also be dropped onto the window or opened with **Open CSV…**, which uses a built-in touch-friendly picker. The CSV contract is the same one the [CLI](../rust/README.md#replay-a-capture) reads.

## What does this button do?

Press **i** in the top bar, or the I key. Every control on the screen gets a small "i", and a touch explains it instead of pressing it: what it does, what happens when it is pressed or changed, and whether it reaches a board. Red marks a control with a real effect outside, such as a voltage on the terminals or a radio packet. A key that switches an output off keeps working while you read. The pad moves between the controls, and **Close**, I or Esc returns to normal use.

![Explanations over the DC supply](screenshots/explain-1024x600.png)

The controls are found in the accessibility tree of the last frame and the texts are in `src/ui/explain.rs`, in English, with the Romanian ones in `src/i18n_ro.rs`. A test opens every application in its states and fails when a control has no text.

**Runtime libraries.** The binary links only to libc. The windowing and OpenGL libraries load at start-up: an X11 or Wayland session, `libxkbcommon` (for X11 also `libxkbcommon-x11`) and an OpenGL ES 2.0 or OpenGL 3 driver. On Debian or Ubuntu this is typically `libxkbcommon-x11-0` and `libgl1-mesa-dri`. Without a display the program exits with a clear error.

## What it does

| Application | Purpose |
| --- | --- |
| Launcher | One list of applications, each with its honest status or live figure, and a stage that shows what the selected one is doing right now. Tap an entry to open it; the pad or dial moves the selection and OK opens. Home screen, key FN (F13) or the grid button. |
| Dashboard | Replay's first tab. The headline fault, three key numbers, the active source and honest link status. No device readings are shown until a controller is connected. |
| Replay | Supply trace, one mark per expected report, the dip limit, the dip that leads the first miss, the selected record and window versus whole-file statistics. |
| Compare | Capture A (before) against capture B (after): reports, misses, delivery, longest episode, lowest and median supply, dips and misses after a dip, with the change for each, both traces on one scale, and a careful verdict that never claims a cause from one pair. **Export report** saves a shareable SVG of A with no file names in it. |
| Power monitor | Key 4. Rolling supply and load from the simulator or a real controller, latest reading with a calibration label on every value, 30 s statistics, session energy, link health counters and, for the simulator, fault injection. |
| Sources | Demo, CSV, simulated and serial sources, recent load errors with line numbers, and the capability registry with what this build really provides. |
| DC supply | Key 7. The programmable DC supply as its controller reports it: measured voltage, current and power, output state, regulation mode and protection, setpoints and output switch. Details below. |
| I–V curve | Key Z. Raises the DC supply's voltage step by step and draws the current that a part takes, up to a limit you choose. It says what the curve looks like (resistor, lamp, LED, open, short), keeps one curve in grey for comparison and saves CSV. The output needs a confirmation, and goes off at the end, at the limit and when you leave the screen. Below 100 mA the converter's own limit is rough, so put a resistor in series with a small part |
| Link test | From the launcher (every letter is taken). Another device sends text that ends in a number which rises by one, such as `node 41`; the deck counts how many are lost while you walk away. With the GPS running, a map shows the strength along the way and where packets were lost. The deck sends nothing. The CSV holds the places where you were, so think before sharing it |
| Wi-Fi | From the launcher. The networks nearby with channel, protection and strength, drawn over the channels they fill, and the least crowded of channels 1, 6 and 11 for a router. Press a network to follow its signal while you walk. It searches only while the screen is open, joins nothing and keeps nothing. It needs NetworkManager on Linux; **Show an example** has invented networks for any computer |
| Calibrations | From the launcher. A diary that fills itself when you calibrate in Multimeter or Settings: date, reference, what you compared with, and how far off the reading was just before. That is the drift since the last time, drawn over the years. After a year an entry is marked. Write the name of your trusted instrument once. The book is `calibration-book.csv` beside the settings; it is only ever added to and changes no reading |
| Camera | From the launcher. The live picture of a USB camera, enlarged up to 6 times by key or dial, turned, held still, or saved as a photo |
| Lights | From the launcher. The strip of 48 lights round the deck's edge: effect, colour, brightness and speed, drawn as they run |
| Lock | From the launcher. A PIN of 4 to 8 digits, asked after every start, after the padlock at the top is pressed, and after 5, 15 or 60 minutes without a touch. Outputs can be switched off without it. It keeps others from using the deck, and it is no encryption: [what it does and does not do](../docs/security.md#the-screen-lock) |
| Sensors | Key 8. Every sensor channel the controller sends, with calibration, quality, age and a 60 s sparkline. |
| Generator | Key 9. The AD9833 waveform generator, separate from the DC supply: waveform, frequency, step and output switch, with a calculated preview of the shape. |
| Spectrum | Key 0. Spectrum with peak hold and a waterfall, from a **synthetic** source or an RTL-SDR receiver. |
| FM radio | Key F. Listens to broadcast stations from 87.5 to 108 MHz through the RTL-SDR, in mono, and plays them on this computer's sound output. Touch the scale to tune, or let **Search** stop at the next station; the dial moves by 0.1 MHz. Up to eight stations are kept, with the volume, for the next start. The sound goes on while another application is open. The simulated band has four made-up stations. It only receives. |
| GPS | Key G. Position, height, speed, direction and exact time from a satellite receiver, with the satellites it hears and the way so far. The deck's own module is chosen by itself; any serial receiver works, and a simulated one. It only listens. A position disappears when the receiver loses it or is silent for 3 s: an old one is never shown as the present. Time is shown for the time zone of this computer (on the deck: `sudo timedatectl set-timezone Europe/Bucharest`), and the computer's own clock is compared with it. **Save track** writes the last four hours as a GPX file for map programs; such a file shows where you were and when. There is no map in the application. |
| Tilt | Key V. A spirit level: how the deck lies, in degrees, which side is lower, and the fall in millimetres per metre. The bubble goes to the higher side. **Set level** keeps the present position as level; do it once on a surface that is surely flat, because without it the angle can be up to 5° wrong. **Measure from here** shows the angle from any position, for example between two surfaces. A press waits until the deck lies still, for touching it moves it. **Turned** counts turns around the vertical and slowly drifts, so start it at 0 just before use. **Turn the picture 90°** is for a module that sits turned in the deck. |
| Clock | Key W. The time the deck keeps with a small battery of its own (DS3231), compared with this computer, with the satellites and with the computer's own clock chip. **From this computer** and **From the satellites** set it, as the next second begins. On a deck with a network it is set by itself, once it is more than 1.5 s wrong. Without a network the deck takes its time from it at every start: the package runs `mv-deck-clock` before the desktop. A clock whose battery was empty shows **TIME LOST** and is not believed until it is set |
| Thermometer | Key Y. How warm a surface is, without touching it, for finding parts that run hot. **Warmest** and **Coldest** go on behind other applications, **Hold** (Space) keeps a reading. The sensor sees a spot, not a point: about 13 mm wide from 2 cm away and 63 mm from 10 cm, worked out from the distance sensor beside it. 0.95 fits most surfaces; bare shiny metal mirrors the room and needs a piece of matt tape. No clinical thermometer |
| Battery | Key S. Voltage, current, average use and the time left, as a wide range because the packs are old and untested. Choose one or two packs. It also shows what is held back so that the main switch does not cut the deck off: how much the DC supply may give now, and whether the processor is slowed (below 7.5 V, on the deck only). While a charger is connected it shows the charging, the estimated time to full, and in words why it charges slowly or not at all: too cold, too hot, a weak charger, a fault. In the simulator, **Battery** in Power monitor steps through these states. **Save battery** lets unused parts rest: the SDR receiver a minute after its screens are left and, on battery, listening radios after ten minutes and the fast redrawing of an untouched screen after two. They wake with their screens. A link test, the timeline and a radio that is ready to send are left alone |
| Remote control | Key Q. Learns the keys of your infrared remotes and sends them. **New remote**, then **Learn a key**: choose or type its name, press the key on your own remote, **Save key**, and the next one follows. Touch a key to send it; a held key repeats. Each remote is a `.ir` file in the folder `remotes` of the captures folder, in the form the Flipper Zero uses, so files from collections work: drop one on the window. A file with keys of a kind the deck does not know is never changed |
| Tags | Key U. Reads NFC tags (PN532) and 125 kHz cards and fobs (RDM6300). **Start reading** switches both readers on until you stop them or leave the screen. NFC tags without protection show what is written on them: links, text, the name of a Wi-Fi network. Other cards show their kind and number, 125 kHz cards also the number as it is printed on them. The deck only reads: it tries no keys, writes nothing, copies nothing and opens no links. **Save the list** writes a CSV file; the numbers of cards can identify people |
| FM transmitter | Key X. **Only for use inside a closed shielded box.** Sends the microphone or a song on a frequency you choose, 76 to 107.9 MHz, with 1 to 100 % of the power of an Si4713 module. The screen always says how far above the licence-free limit the level can be. **Transmit…** asks whether the transmitter is in its box, at every start. It goes off when the song ends, when you stop it, and by itself when the link or the program is gone. The sound leaves through this computer's sound output, and a cable takes it to the module: on the deck, a USB sound card, which the application finds by itself; the microphone is the one chosen in the sound settings, for example the deck's own. WAV files with 16 bit always play; MP3 and other formats need `ffmpeg`, the microphone `parec` or `arecord`. The usual firmware cannot transmit; see `fm-transmit` in [firmware.md](../docs/firmware.md) |
| Timeline | Key E. What every link, the GPS and the serial terminal received, on one time axis: a trace you choose, and lanes for controller events, sensor reports, CAN, radio, serial lines and position. Tap to choose a moment; the list below shows what each lane held closest to it and how far away in time. **Event** and **Problem** step through them: problems are missed reports, restarts, protection trips, missing modules, damaged packets and warnings. Drag to move, − and + change the window from 1 s to 15 min, **Follow** returns to the present. Hatching means that nothing was read then. Each lane goes back as far as its application keeps data: 3 000 readings and reports, 20 000 CAN frames, 2 000 packets per radio, 2 000 serial lines, 14 400 positions. **Saving** opens the events that are saved by themselves (below) and **Export CSV**, which saves all of it in order of time; with a GPS receiver that includes your position. A recorded session played back fills it again, except the terminal's lanes. |
| Files | Key A. What the deck has saved, newest first, with its size, its first lines and the free space. Sessions play again in every application, captures open in Replay. Copy a file or a folder to a memory stick and back, rename it, or delete it in two presses. Details below. |
| Jobs | Key J. One folder for each repair. While a job is open, sessions, exports, saved events and reports go into it, beside notes and the settings used. Details below. |
| Diagnostics | This computer (the same checks as `mv-deck-doctor`), the controller link with request outcomes and log, and this application's memory and frame interval. |
| Multimeter | Key M. Large reading with minimum, average, maximum and hold, a 60 s trend and CSV export, for the functions the controller offers: DC and AC voltage, DC current, resistance, continuity, diode, capacitance and power. The ESP32 firmware has a driver for MVZ-DMM, not yet tried on a board; the simulator has a multimeter with made-up readings. In continuity a tone sounds while the probes are connected, also behind another screen; **Sound on contact** switches it off for good. It is silent while the display is held, when the last reading is older than 0.3 s, and for recordings. **Calibrate** takes a zero and points against a trusted meter, for each range; the corrected reading is marked USER. Low-voltage circuits only, never the mains. |
| Terminal | Key T. One serial port of this computer, such as a USB serial adapter, or a simulated line. **Text**, **Hex**, **NMEA** (position, satellites and speed; only sentences with a correct checksum) and **Modbus** RTU (requests and answers; only frames with a correct CRC). Changing the format shows the same bytes again. **Find the speed** listens at ten common speeds, up to 12 s, and keeps the one that gives readable data; the device must be sending. Nothing is sent unless you press Send or Enter: text with a chosen ending, or bytes in hexadecimal, with the CRC added in Modbus. The last 256 KiB are kept and **Export CSV** saves them with their times; with a GPS receiver that file contains your position. Opening a port restarts some boards, because it raises DTR. The deck's own RS232 and RS485 connectors, GPS and tag reader appear by name once the panel controller is plugged in. GPS switches to NMEA by itself; for the tag reader only the raw bytes are shown. CAN does not appear here yet. |
| CAN bus | Key K. One row per identifier heard on the deck's CAN connector: its latest bytes, with the ones that just changed in green, how often it comes and how many frames came. **Find the bit rate** listens at each rate for 0.8 s until frames arrive. **Export CSV** saves the last 20 000 frames. The deck only listens and has no way to send; the bus needs two other devices that talk to each other. |
| Radio | Key L. The deck's LoRa, CC1101 and nRF24L01+ radios, one tab each; all three can listen at once. **Listen** lists the packets at one frequency and modulation with strength, signal-to-noise ratio and content; touch one to see all its bytes. **Scan** shows how strong the band is, or how often each 2.4 GHz channel is busy; touch a peak to listen there. With a controller built for it, **Transmit** opens a panel that sends one message at a time. Touch the frequency to type any other the radio covers. The power is set in per cent of the most the radio can do, starts at 1 % and is shown in dBm and mW. A red warning tells when the band or the power is not permitted without a licence; sending there needs a second confirmation, again after every change. The transmitter needs two presses and goes off with the panel. The CC1101 reads one packet format, and nRF24L01+ nodes have to send to the deck's address. |
| Modules | Opens from Diagnostics. Every controller and I²C module, with its address and whether it answers: found, missing, another chip, or not fitted because it belongs to a later revision. The launcher shows how many are missing. |
| Bluetooth | Opens from Diagnostics. Shows the adapter and the devices BlueZ knows, with signal strength, switches the adapter on and off, and searches for 20 s. Addresses are never stored. Tried only with a stand-in BlueZ. |
| RF bench | Key R. **Generator**: 35 to 4400 MHz as the controller reports it, by steps or typed on number keys, and four nominal levels in dBm and mW. **Sweep**: steps the generator and records the receiver, on the receiver's own scale. **Component tester**: measures a cable, then the part in its place, and shows the difference: loss, −3 dB width and response, with CSV export. The output needs the statement "joined by cable, no antenna" and enough attenuation to keep the receiver at or below −20 dBm nominal; a 20 dB amplifier is counted. It is off at the start, needs two presses, stops after 1 s without the host, and goes off when the bench is left. |
| Bench tests | The bench checklist B1–B18 from `docs/firmware.md`: what to do, when it passes, and Pass, Fail, Skip or Clear for each. The person decides every verdict. Evidence is shown only from links on a real serial port (controller, firmware, boot id, time open, frames, CRC and framing errors, lost frames, epochs) and is kept with the verdict; simulated and recorded links are left out and counted. Verdicts survive a restart in `bench.conf`; **Save report** writes a Markdown report with the `mv-deck-doctor` checks to `bench/` in the captures folder. Up, down and the dial move through the list. |
| Settings | Gear button or key 6. Supply calibration against a multimeter, shunt resistance for load current, serial speed, captures folder, start view and full screen at login. |

Recorded misses are red crossed squares and shaded bands. Intervals with no record at all are hatched and labelled *no record*. Shape and text carry the meaning, not colour alone.

**Dip detection.** The dip limit is the median supply voltage of the loaded window minus 150 mV. A dip leads a miss episode if it started at or before the first miss and was still below the limit on the record before it. The rule lives in [`rust/analysis.rs`](../rust/analysis.rs) and is not tuned to the demo.

**Long files.** The reader streams the file once on a worker thread. It keeps the latest 256 records for display and computes whole-file counts, misses and extremes in constant memory. The view states which numbers belong to which.

While reading, it also builds a page index: the byte offset of every 256th record plus each page's miss count, about 40 bytes per page. Replay then shows a pager under the chart: **Earlier** and **Later**, a file map with one column per page (orange where misses are, click to jump), and the range on screen, for example `999745–1000000 of 1000000`. Next and previous miss (N and P) cross page boundaries. Each page is read again from the file and validated; if the file changed since it was opened, the page is refused with a message instead of showing different data.

![Replay paging through a 1,000,000-row file](screenshots/replay-long-1024x600.png)

**Simulated live stream.** *Live* runs a synthetic controller on a worker thread. It speaks the real [wire protocol](../docs/protocol.md): COBS frames with CRC, sequence numbers and device ticks, through the same deframer and session code real hardware will use. A load burst draws current, the supply sags, and reports are missed while it is low. The values are synthetic and every badge says so.

- **Faults to try:** *Reboot device* opens a new epoch with a new boot id. *Corrupt 5* produces CRC or framing errors. *Drop 20* shows lost frames by sequence. *Unplug* turns the link stale after 1.5 s and shows the last values dimmed, never as zero.
- **Save and replay:** writes the recorded history as an aligned CSV to the per-user data folder (`$XDG_DATA_HOME/mv-deck/captures` or `~/.local/share/mv-deck/captures`, `%LOCALAPPDATA%\mv-deck\captures` on Windows), then opens it in Replay labelled SIMULATED.
- **Energy:** integrated only across consecutive valid samples. Longer gaps are reported separately.
- **Bounded memory:** about five minutes per series is kept in memory, and the reader queue is bounded, with visible drop counters.

![Live view with the simulated controller](screenshots/live-1024x600.png)

![Compare view: the synthetic demo against a steady repeat](screenshots/compare-1024x600.png)

![RF bench: a simulated band-pass filter compared with its reference cable](screenshots/rf-part-1024x600.png)

![Multimeter with simulated readings](screenshots/meter-1024x600.png)

![Modules: every module of the simulated controller and whether it answers](screenshots/modules-1024x600.png)

![Terminal: Modbus frames on the simulated line](screenshots/terminal-1024x600.png)

![CAN bus: a simulated bus, found at 500 kbit/s](screenshots/can-1024x600.png)

![Radio: packets of a simulated LoRa node](screenshots/radio-1024x600.png)

![Radio: two messages sent by the simulated deck at 1 % of the permitted power](screenshots/radio-transmit-1024x600.png)

![Radio: a simulated scan of the 868 MHz band](screenshots/radio-scan-1024x600.png)

![Bench tests with the simulator running: no evidence, because a simulated link never counts](screenshots/bench-1024x600.png)

**Real controllers.** *Sources* lists the serial ports the system reports, each with **Connect**, plus **Refresh** and a 115 200 / 921 600 baud toggle.
- **Same path as the simulator:** a serial port feeds the same bounded queue, decoder and Live view.
- **Lost port:** the reader reopens it every second and counts reconnects. While it is closed, the badge reads **HARDWARE · NO PORT** and the bar shows the error, for example *board not plugged in*, or on Linux a missing `dialout` group membership. Nothing is shown as current while no data arrives.
- **Fault buttons:** the simulator's buttons are hidden for real hardware.

![Sources view: capture sources, serial ports and what this build really provides](screenshots/sources-1024x600.png)

**Session logs.** Every Live session, simulated or hardware, is written to `…/mv-deck/captures/sessions/<kind>-<unix time>/`:
- **Files:** raw bytes in `link-NNNN.bin` (readable by [`linkmon`](../rust/linkmon.rs)), plus `link-NNNN.idx` with the host receive time of every chunk.
- **Limits:** segments rotate at 8 MiB, with at most 32 per session.
- **Writing:** the writer has its own thread and queue. Chunks it could not keep up with are counted, not hidden.
- **Save and replay** puts the aligned CSV in the same folder. A hardware session reopens as **RECORDED**.
- **Open CSV…** also lists `link-NNNN.bin` files. Opening one decodes its whole session folder and shows it in Replay, labelled by its origin.

**Events saved by themselves.** Under **Saving** in the Timeline you choose what is worth a file: a protection trip of the DC supply (the choice at first), any fault, any problem, or nothing; and how much around it: 5, 15 or 25 s before and as much after. It works on every screen while the application runs. The file is in `events/` in the captures folder, for example `simulated-1798048257-dc-supply-protection-over-current.csv`: the origin, the time in seconds since 1970 and what happened. It holds what the timeline holds, with times counted from the event, which has a row of its own in the lane `EVENT`; with a GPS receiver that includes your position. What happens again within those seconds is in the same file. A session that is stopped or restarted before the time is up gives a shorter file; if the computer loses power first, only the session log remains. Saving stops at 200 files in the folder and says so; nothing is ever deleted. Recorded sessions played back start no saves.

![Saved events: what is saved by itself and the files written, with simulated data](screenshots/events-1024x600.png)

**Files.** The list shows the captures folder, and each memory stick under its name once the system has mounted it under `/media` or `/run/media`, or on Windows as a removable drive. Only things inside the captures folder can be renamed or deleted; on a stick files are only read and copied. Copies go into `MV-DECK` on the stick, and from a stick into `imported` in the captures folder. With nothing selected the whole open folder is copied. A copy never replaces a file: it gets a number, and its name appears only when everything has been written, so an interrupted copy is not mistaken for a whole one. The free space is checked first. The application does not unmount the stick; let the system do that before pulling it out.

A session that is being written can be neither renamed nor deleted, and neither can single files of a session. The beginning `hardware-` or `simulated-` of a name stays when it is renamed and cannot be added to another name, because it says where the data came from. Deleting is final; there is no bin. Symbolic links are not shown and not followed. Renaming needs a keyboard.

![Files: a recorded session on the left, what can be done with it on the right, with simulated data](screenshots/files-1024x600.png)

**Jobs.** A job is the folder `jobs/NAME` in the captures folder. New job suggests the date as its name, so no keyboard is needed. Opening a job changes only where things are saved: a session already being recorded stays where it began, and the next one goes into the job. The job stays open after a restart, and the application says so when it starts. The open job can be neither renamed nor deleted in Files, and choosing another captures folder closes it. Bench reports stay in `bench`, because they are about the deck.

Notes carry the date and time in UTC. Touch a note to change it; empty it to remove it. Note reading writes down what the multimeter and the DC output show at that moment, and whether it was measured, recorded or simulated; without a fresh reading it writes nothing. Keep settings stores the speed, parity and line ending of Terminal, the voltage, the current limit and the frequency set in DC supply and Generator, and the CAN bit rate. Use settings puts them back as if typed: nothing is sent to a board, no port is opened, and the CAN bit rate is only shown.

All of this is in `job.txt`, plain text that can be edited by hand. It is read again before every change, and lines the application does not know are kept.

![Jobs: an open job with its notes and settings, with example data](screenshots/jobs-1024x600.png)

**Settings and calibration.** The multimeter's points are in `meter-calibration.csv` beside the settings; they belong to one MVZ-DMM board, so start over after replacing it. Settings are saved the moment they change, to `$XDG_CONFIG_HOME/mv-deck/settings.conf` (or `~/.config/…`, `%APPDATA%\mv-deck\` on Windows). A bad or unknown line is skipped and counted; it never stops the app.
- **Supply voltage:** with a real controller streaming, the view shows its reading before correction. Set the multimeter's reading with the ±0.01 V and ±0.10 V steps, which need no keyboard, and press **Apply correction**. The gain is limited to ±10 %; a bigger difference points at wiring, not calibration.
- **Load current:** the ESP32 sends the voltage across the INA226 shunt (channel 3). Pick the resistor value, for example 10 for an R010 part, or type another. Until then the samples are counted and no current is shown.
- **Labels:** every live value carries its state: UNCAL, FACTORY, USER or SYNTHETIC. Simulated values are never corrected.
- **Start-up:** the first view, and **Full screen at login**, which writes or removes `~/.config/autostart/mv-deck.desktop` on Linux.

![Settings view at 1024 × 600](screenshots/settings-1024x600.png)

**DC supply.** The application assumes nothing about the supply board. Its limits and features are not specified yet (question HW-08 for Codex).
- **Only what is reported.** A setpoint can be changed only if the controller reports it as writable, along with its minimum, maximum and step. The ± buttons move by 10 and 100 reported steps, and **Apply** sends the value. A refusal (invalid, unsafe, unsupported) or a missing answer is shown under the setting, and the controller's own value stays on screen.
- **Two presses to switch on.** **Switch output on…** arms the switch for 5 s and shows the setpoint and current limit; **Confirm: switch on** sends it. Switching off is one press. The encoder dial never changes a supply setpoint.
- **Protection** appears as red chips for each active flag. **Clear protection** is offered only if the controller allows it.
- **Setpoint keys** change the draft by 0.1 V or 1 V and by 10 mA or 100 mA, whatever step the controller reports, up to the maximum shown beside the setpoint. Holding a key repeats it. Nothing is sent before **Apply**.
- **Simulator.** Its range (0–12 V in 10 mV, 0–1 A in 10 mA) follows the MVZ-PSU-A1 design maxima, which are not measured yet. Its load switches between 10 Ω and 4 Ω every 8 s, so both constant-voltage and constant-current operation appear. **Trip over-current (simulated)** tests the protection path.
- **No supply reported:** a controller without one (today's ESP32 firmware) gets an explanation and no controls.

![DC supply at 5 V with a 1 A limit, in constant current on the simulator's 4 Ω load](screenshots/supply-1024x600.png)

![Generator with a square wave switched on, simulated](screenshots/generator-1024x600.png)

![Sensors: synthetic distance, temperature and humidity](screenshots/sensors-1024x600.png)

![Spectrum: synthetic sweeps, peak hold and waterfall](screenshots/spectrum-1024x600.png)

![FM radio: frequency, scale, kept stations, with simulated stations](screenshots/fm-1024x600.png)

![GPS: position, satellites, time and the way so far, with a simulated receiver](screenshots/gps-1024x600.png)

![Tilt: the spirit level, angles and turns, with a simulated deck](screenshots/tilt-1024x600.png)

![Clock: the deck's time, compared with this computer and the satellites](screenshots/clock-1024x600.png)

![Thermometer: a surface, its warmest and coldest, and the size of the spot, with a simulated sensor](screenshots/thermometer-1024x600.png)

![Battery: voltage, current, use and time left, and the limits of the DC supply and the processor, with a simulated battery](screenshots/battery-view-1024x600.png)

![Battery while charging: power into the battery, time to full and what the charger says, simulated](screenshots/battery-charging-1024x600.png)

![I–V curve of an imaginary LED behind 100 ohm, ended at 20 mA](screenshots/curve-1024x600.png)

![Link test: lost packets, their level and the way walked, with a simulated sender](screenshots/link-test-1024x600.png)

![Wi-Fi: invented networks over their channels, and the list with protection and strength](screenshots/wifi-1024x600.png)

**Programs**, from Modules, shows which program the ESP32 and the RP2040 run and installs another, without a cable. It asks once more before it starts, and goes on behind other screens. The ESP32 writes the new program beside the old one and goes back by itself if it does not work. The RP2040 restarts into its built-in loader, so its keys rest for half a minute. The package brings the programs of its own version; others go into the folder `firmware` in the captures folder. The simulator practises with an invented program.

![Programs: the version that runs, the one to install and how far it is](screenshots/programs-1024x600.png)

**Screen** sets the brightness by touch or with the dial, never below 10 %. Untouched, the screen gets darker after 5 minutes and, if you want, goes off; the first touch only wakes it. If the screen takes its brightness over the HDMI cable, its light changes, otherwise only the picture. Off means without power: the ESP32 switches it, and switches it on again if this program stops. It stays on while an output or a transmitter is on. The same page chooses how strongly the deck shakes when something is pressed: not at all, light, medium or strong.

![Screen: brightness at 75 %, and when it gets darker and goes off](screenshots/screen-1024x600.png)

**Lights** chooses what the strip round the deck's edge does. The picture runs with the same formulas as the strip. The lights go dark by themselves when the battery is low, while the SDR receiver runs, with a dark screen and when the program ends. If a protection of the DC supply trips they blink red.

![Lights: comets running round a drawing of the deck, with the simulated controller](screenshots/lights-1024x600.png)

**Camera** shows any USB camera that Linux knows, for a close look at a solder joint. `ffmpeg` reads it, so nothing else has to be installed. It is on only while the page is open: leaving the page, the lock and a dark screen switch it off, and nothing is kept unless you take a photo. **Detail** asks for 1600 × 1200 instead of 640 × 480: fewer pictures a second, but an enlarged joint stays sharp. The deck's own module, an ESP32-S3-CAM, is such a camera once it has [its program](../docs/firmware.md#camera-esp32-s3-cam). Under Windows only the example works.

![Camera: an invented circuit board, not a real camera](screenshots/camera-1024x600.png)

![Calibrations: the drift of V DC over two years, from an invented book](screenshots/calibrations-1024x600.png)

![The lock's page, with what it does and does not do](screenshots/lock-1024x600.png)

![Remote control: the keys of a remote, with the simulated receiver](screenshots/remote-1024x600.png)

![Tags: an NFC tag with a link and a text, with the simulated reader](screenshots/tags-1024x600.png)

![FM transmitter: frequency, power, warning and a song, with the simulated module](screenshots/onair-1024x600.png)

![Timeline: a supply dip and the two reports missed during it, with simulated data](screenshots/timeline-1024x600.png)

![Diagnostics: this computer, the controller link and this application](screenshots/diagnostics-1024x600.png)

The hardware abstraction layer behind these applications, and how a real backend is added, is described in [docs/hal.md](../docs/hal.md).

**Battery.** When a controller reports the deck's battery, its voltage stands in the header on every page, with a plus while a charger is connected. After 10 s below 6.6 V a panel covers the screen and counts down 30 s; the DC and RF outputs go off when it appears. **2 more minutes** puts it off, but not below 6.35 V. At zero the app closes its logs and asks Linux to power off, only on the deck itself and only for a measured battery. **Battery** in the power monitor's simulator buttons shows it all without a deck.

![The panel shown when the battery is almost empty](screenshots/battery-1024x600.png)

**Several controllers at once.** In Sources, **Add** opens a port as another link and keeps the current one, for example the panel's `/dev/ttyACM0` beside the ESP32 on `/dev/ttyS6`. `--serial` can also be given more than once. Each link has its own session log. The DC supply and generator use whichever link reports them, Sensors lists every link's channels, and Diagnostics shows each link's counters.

**Recorded sessions.** Every live session keeps what the controller sent (`link-NNNN.bin`) and, beside it, what the app sent (`tx-NNNN.bin`; read it with `mv-deck-linkmon --frames`). **Sources → Recorded session → Play…**, or `--play DIR`, plays a session folder back with its original timing through every application. Everything is labelled **RECORDED** and read-only: the DC supply and generator show the settings as they were recorded instead of controls, and nothing is ever sent.

![A recorded DC supply session played back: settings as recorded, no controls](screenshots/supply-recorded-1024x600.png)

**Sound.** On Windows it goes to the output chosen there. Elsewhere it goes to the first of `pacat` (package `pulseaudio-utils`, also with PipeWire), `aplay` (`alsa-utils`) and, for the radio only, `ffplay` (`ffmpeg`) that can play it, so to the output chosen in the system, Bluetooth included. A Bluetooth speaker adds its own delay to the continuity tone. When a panel controller with a speaker is connected, the panel plays the tone instead. Only one part of the program can hold the receiver: starting the radio takes it from Spectrum, and the other way round.

**RTL-SDR.** In Spectrum, **RTL-SDR** switches from the synthetic source to a real receiver through librtlsdr (`sudo apt install librtlsdr2`, or `librtlsdr0` on older releases). The library is loaded only when asked for, so the app runs without it and says what is missing. The receiver runs at 2.048 MS/s with automatic gain. Levels are dB relative to its full scale and are uncalibrated. The tuner decides which frequencies it accepts. `mv-deck-doctor` checks for the library and for the DVB-T driver that would claim the receiver first.

**Romanian.** Settings → Language → Română switches the whole interface; English stays the default. Labels that would be too long shrink their font instead of overflowing.

![The launcher in Romanian](screenshots/home-ro-1024x600.png)

**Errors.** A failed load keeps the current capture on screen and reports the file, line and a hint. The app never replaces a failed source with demo data.

## Controls

| Key | Action |
| --- | --- |
| Space or Enter | On the launcher: open the selected application. In Replay: play or pause (from the end, replays from the start). In the power monitor: start or stop the stream. |
| ← → ↑ ↓ | On the launcher: previous or next application. In Replay: ← → step one report |
| `[` `]`, `,` `.` or mouse wheel over the chart | Dial: on the launcher, the next or previous application; in Replay, scrub one report per detent; in the generator, step the frequency. Never a DC supply setpoint. |
| C or F14 | Dial: ×1 or ×10 reports per detent. The panel controller sends the encoder push as F14. |
| N, P | Next or previous miss episode |
| Home, End | Start, end |
| ↑ ↓ in Replay | Faster, slower (0.25× to 10× capture time) |
| O | Open CSV |
| 1 2 3 4 5 6 | Dashboard, Replay, Compare, Power monitor, Sources, Settings |
| 7 8 9 0 | DC supply, Sensors, Generator, Spectrum |
| A | Files |
| J | Jobs |
| E | Timeline |
| F | FM radio |
| G | GPS |
| V | Tilt |
| X | FM transmitter |
| W | Clock |
| Y | Thermometer |
| S | Battery |
| Z | I–V curve |
| Q | Remote control |
| U | Tags |
| B D M R T | Bench tests, Diagnostics, Multimeter, RF bench, Terminal |
| F13 (panel FN) | Home: the launcher, from anywhere |
| F11 | Full screen. *Exit full screen* and *Quit* stay on screen. |
| H | Help. Also **Keys and controls** in Settings. |
| I | Explanations: what each control on this screen does. Also the **i** in the top bar. |
| Arrows, or Tab | Move between controls; Enter presses, like the five-way pad. The first press enters the controls. In the launcher, Replay, Compare and Bench tests the arrows step instead, and Tab enters the controls. |
| Esc | Back: closes help or the picker, pauses, returns to the launcher, leaves full screen |

Touch: tap or drag the chart or timeline to seek. All controls are at least 46 px tall. Every input maps to one `Action` in [`model.rs`](src/model.rs), so the panel controller can drive the same actions later. Touchpad scrolling is accumulated into whole detents so one notch fires once.

## Verify

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
```

The tests run without a display or GPU. They cover playback (every record reached once across pause and resume), seeking and clamping, miss navigation, coarse dial mode, failed and stale loads, 257 and 1,000-record windows, background loading, the file picker, wheel detents, and UI tests at exactly 1024 × 600 with [egui_kittest](https://crates.io/crates/egui_kittest): controls on screen and touch-sized, keyboard-only operation, Tab reaching every replay control, error banners with line numbers, the Live view end to end (stream, corrupt, reboot, save and reopen in Replay), the launcher by touch, pad, digits and FN, and each device application against the simulator: the DC supply's setpoints, two-press switch-on, protection trip and clear; the generator's waveform, frequency and dial; sensors, spectrum and diagnostics. A controller that reports no DC supply gets no supply controls.

## Measurements

On x86-64 Linux under Xvfb with Mesa llvmpipe (software OpenGL), release build:

| Input | Peak resident memory |
| --- | ---: |
| Bundled demo, 31 rows | 113 MiB |
| 1,000,000 rows, 15.9 MB | 117 MiB |

One run each, read from `/proc/<pid>/status` VmHWM about six seconds after start. Most of the figure is the software renderer. The large file adds a few MiB because only 256 records are held. A hardware OpenGL driver on the NanoPi will differ and still needs measuring.

## Install on the NanoPi

Every CI run builds `mv-deck_<version>_arm64.deb` (and an amd64 one) as a downloadable artifact. The first-start guide, from a blank board to calibrated readings, is [docs/install.md](../docs/install.md). It starts with `mv-deck-doctor`, which checks the board and prints a report to send back. To build the package yourself:

```sh
desktop/packaging/build-deb.sh arm64 desktop/target/aarch64-unknown-linux-gnu/release rust/target/aarch64-unknown-linux-gnu/release dist
```

## ARM64

The application cross-compiles for the NanoPi R76S:

```sh
rustup target add aarch64-unknown-linux-gnu
CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc \
  cargo build --release --locked --target aarch64-unknown-linux-gnu
```

This produces a 7.3 MB stripped binary that needs only libc, libm and libgcc_s. It has not yet run on the target.

According to the [FriendlyELEC wiki](https://wiki.friendlyelec.com/wiki/index.php/NanoPi_R76S), the R76S GPU (Mali-G52 MC3) supports OpenGL ES up to 3.2. Official desktop images with hardware acceleration include Ubuntu 24.04 with LXQt on X11, so the app's OpenGL ES backend should run there. Display, GPU driver and touch input still need checking on the board.

## Layout

| File | Role |
| --- | --- |
| `src/model.rs` | Application state, views, launcher entries, actions and playback clock. No GUI types. |
| `src/loader.rs` | Worker-thread CSV loading with progress and cancellation |
| `src/lights.rs` | What the running lights should do now, and telling the panel |
| `src/live.rs` | One worker loop for every `Transport` (simulator, `SerialTransport` or a recording), bounded queue, deframer, session, recorder, `Devices`, and the session log in both directions |
| `src/sound.rs` | Sound output of this computer, and the continuity tone; `src/ui/contact.rs` decides when it sounds |
| `src/fm.rs` | FM radio: IQ from the receiver or the simulated band, and search; the demodulator is [`../rust/fm.rs`](../rust/fm.rs) |
| `src/gps.rs` | State of the satellite receiver, over the terminal's port reader; satellites and the GPX file are in [`../rust/gnss.rs`](../rust/gnss.rs), the time zone in [`../sdr/src/zone.rs`](../sdr/src/zone.rs) |
| `src/haptics.rs` | When the deck shakes: a click for a press, two buzzes for an alarm |
| `src/neon.rs` | The neon look: the colours exchanged just before they are drawn |
| `src/onair.rs` | Sound for the FM transmitter: WAV, ffmpeg and the microphone |
| `src/clock.rs` | Comparing and setting the deck's clock; the start-up program is [`../rust/clock.rs`](../rust/clock.rs) |
| `src/surface.rs` | The infrared thermometer; the correction for the surface is in [`../rust/surface.rs`](../rust/surface.rs) |
| `src/cpu.rs` | The processor's top speed on the deck while the battery is low |
| `src/saver.rs` | What rests while nobody uses it |
| `src/lock.rs` | The PIN on disk and what is typed; the hash and the waits are in [`../rust/lock.rs`](../rust/lock.rs) |
| `src/curve.rs` | The I–V sweep's state; the sweep itself is in [`../rust/curve.rs`](../rust/curve.rs) |
| `src/linktest.rs` | Follows a radio and the GPS for the link test; the counting is in [`../rust/linktest.rs`](../rust/linktest.rs) |
| `src/screen.rs` | The screen's brightness, over HDMI with `ddcutil` or as a darker picture, and when it rests |
| `src/update.rs` | Finds program files, sends the ESP32's and copies the RP2040's; the checks and the sending are in [`../rust/update.rs`](../rust/update.rs) |
| `src/wifi.rs` | Asks `nmcli` for the networks nearby; reading its answer and judging the channels is in [`../rust/wifi.rs`](../rust/wifi.rs) |
| `src/calbook.rs` | Adds to the calibration book on disk; what an entry means is in [`../rust/calbook.rs`](../rust/calbook.rs) |
| `src/camera.rs` | Finds USB cameras and reads their pictures through `ffmpeg` |
| `src/remote.rs` | Remote controls: their files, learning and sending; the signals are in [`../rust/infrared.rs`](../rust/infrared.rs) |
| `src/tags.rs` | Both tag readers, started and stopped together; what a tag says is worked out in [`../rust/tags.rs`](../rust/tags.rs) |
| `src/ui/tilt.rs` | The spirit level; the direction upwards is worked out in [`../rust/motion.rs`](../rust/motion.rs) |
| `src/sdr.rs` | RTL-SDR spectrum source on a worker thread, through the `mv-deck-sdr` crate in [`../sdr`](../sdr/) |
| `src/i18n.rs`, `src/i18n_ro.rs` | Interface language and the Romanian table |
| `src/input.rs` | Keyboard and wheel mapping |
| `src/browser.rs` | File picker listing, capped at 500 entries |
| `src/ui/` | Shell and top bar, launcher (`home.rs`), the applications (`dashboard`, `replay`, `compare`, `live_view`, `supply`, `sensors`, `generator`, `spectrum`, `diagnostics`, `sources`, `settings`), their shared drafts and states (`apps.rs`), charts and drawing helpers |
| `src/theme.rs` | Palette and type scale |
| `assets/fonts/` | One condensed technical family in three cuts, Latin subsets with tabular digits, [SIL OFL 1.1](assets/fonts/LICENSE-OFL.md) |

Parsing and analysis come from the dependency-free `mv-deck` library in [`../rust`](../rust/). The GUI dependencies stay in this package, so the CLI keeps building offline with the standard library only.
