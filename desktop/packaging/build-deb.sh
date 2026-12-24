#!/bin/sh
# Build a Debian package for MV-DECK ZERO from already compiled binaries.
#
# Usage: desktop/packaging/build-deb.sh ARCH BIN_DIR TOOLS_DIR OUT_DIR [FIRMWARE_DIR]
#   ARCH       Debian architecture: arm64 or amd64
#   BIN_DIR    folder with the desktop binary `mv-deck`
#   TOOLS_DIR  folder with `linkmon`, `simstream`, `doctor` and `clock` from rust/
#   OUT_DIR    where to write mv-deck_<version>_<arch>.deb
#   FIRMWARE_DIR  folder with `mv-deck-sensor.bin` and `mv-deck-panel.uf2`,
#              which the application can install on the controllers
#
# Run from the repository root. Needs dpkg-deb.
set -eu

arch=$1 bin=$2 tools=$3 out=$4 firmware=${5:-}
version=$(sed -n 's/^version = "\(.*\)"/\1/p' desktop/Cargo.toml | head -n 1)
root=$(mktemp -d)
chmod 0755 "$root"
trap 'rm -rf "$root"' EXIT

install -D -m 0755 "$bin/mv-deck" "$root/usr/bin/mv-deck"
install -D -m 0755 "$tools/linkmon" "$root/usr/bin/mv-deck-linkmon"
install -D -m 0755 "$tools/simstream" "$root/usr/bin/mv-deck-simstream"
install -D -m 0755 "$tools/doctor" "$root/usr/bin/mv-deck-doctor"
install -D -m 0755 "$tools/clock" "$root/usr/bin/mv-deck-clock"
install -D -m 0644 desktop/packaging/mv-deck.desktop "$root/usr/share/applications/mv-deck.desktop"
install -D -m 0644 desktop/packaging/mv-deck-autostart.desktop "$root/usr/share/mv-deck/mv-deck-autostart.desktop"
install -D -m 0644 desktop/packaging/mv-deck.svg "$root/usr/share/icons/hicolor/scalable/apps/mv-deck.svg"
install -D -m 0644 desktop/assets/fonts/LICENSE-OFL.md "$root/usr/share/doc/mv-deck/fonts-OFL.md"
install -D -m 0644 desktop/packaging/61-mv-deck.rules "$root/usr/lib/udev/rules.d/61-mv-deck.rules"
install -D -m 0644 desktop/packaging/mv-deck-modules.conf "$root/usr/lib/modules-load.d/mv-deck.conf"
install -D -m 0755 desktop/packaging/mv-deck-poweroff "$root/usr/lib/systemd/system-shutdown/mv-deck-poweroff"
install -D -m 0644 desktop/packaging/mv-deck-clock.service "$root/usr/lib/systemd/system/mv-deck-clock.service"
# Runs at every start; it does nothing on any computer but the deck.
install -d -m 0755 "$root/usr/lib/systemd/system/multi-user.target.wants"
ln -s ../mv-deck-clock.service "$root/usr/lib/systemd/system/multi-user.target.wants/mv-deck-clock.service"
install -D -m 0755 desktop/packaging/mv-deck-cpufreq "$root/usr/lib/mv-deck/mv-deck-cpufreq"
install -D -m 0644 desktop/packaging/mv-deck-cpufreq.service "$root/usr/lib/systemd/system/mv-deck-cpufreq.service"
ln -s ../mv-deck-cpufreq.service "$root/usr/lib/systemd/system/multi-user.target.wants/mv-deck-cpufreq.service"
if [ -n "$firmware" ]; then
    install -D -m 0644 "$firmware/mv-deck-sensor.bin" "$root/usr/share/mv-deck/firmware/mv-deck-sensor.bin"
    install -D -m 0644 "$firmware/mv-deck-panel.uf2" "$root/usr/share/mv-deck/firmware/mv-deck-panel.uf2"
fi
install -D -m 0644 docs/install.md "$root/usr/share/doc/mv-deck/install.md"

size=$(du -sk "$root/usr" | cut -f1)
mkdir -p "$root/DEBIAN"
cat > "$root/DEBIAN/control" <<CONTROL
Package: mv-deck
Version: $version
Architecture: $arch
Maintainer: MV-DECK ZERO project <noreply@users.noreply.github.com>
Installed-Size: $size
Depends: libc6, libgcc-s1, libxkbcommon0, libxkbcommon-x11-0 | libwayland-client0, libgl1 | libegl1
Recommends: librtlsdr2 | librtlsdr0, bluez, network-manager, udisks2, ddcutil, pulseaudio-utils | alsa-utils, ffmpeg
Section: electronics
Priority: optional
Homepage: https://github.com/clementinny/MV-DECK-ZERO
Description: MV-DECK ZERO signal replay instrument
 Replays aligned supply and radio-report captures, streams live data
 from MV-DECK ZERO controllers over a serial port, and logs every
 session to disk. Includes mv-deck-linkmon, a bench monitor for the
 controller links, mv-deck-simstream, a synthetic stream for tests, and
 mv-deck-doctor, read-only bring-up checks for the board. On the deck,
 mv-deck-clock takes the time from its own clock at every start.
CONTROL

mkdir -p "$out"
deb="$out/mv-deck_${version}_${arch}.deb"
dpkg-deb --root-owner-group --build "$root" "$deb" >/dev/null
echo "$deb"
