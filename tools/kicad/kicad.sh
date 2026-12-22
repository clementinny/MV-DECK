#!/bin/sh
# Run kicad-cli from the system, or from a KiCad root made with mmdebstrap when KICAD_ROOT is set.
set -e
cd "$(dirname "$0")/../.."
if [ -n "$KICAD_ROOT" ]; then
    mkdir -p "$KICAD_ROOT/work"
    mountpoint -q "$KICAD_ROOT/work" || mount --bind "$PWD" "$KICAD_ROOT/work"
    exec chroot "$KICAD_ROOT" sh -c 'cd /work && HOME=/root exec "$@"' sh "$@"
fi
exec "$@"
