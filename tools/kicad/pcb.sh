#!/bin/sh
# Place, route, fill and check a board.
#   tools/kicad/pcb.sh psu hardware/psu mvz-psu            check the committed board
#   tools/kicad/pcb.sh psu hardware/psu mvz-psu write      build it again first; needs Freerouting 1.9 (FREEROUTING=...jar)
#   PASSES=10 GAIN=40 were used for pwr. GAIN=5 ends the optimisation sooner (percent gained per pass). Version 2.1 does not stop on this board. Without a screen, set HEADLESS="xvfb-run -a".
set -e
cd "$(dirname "$0")/../.."
script=${1:?board script} base=${2:?folder}/${3:?project name}
run=tools/kicad/kicad.sh
if [ "$4" = write ]; then
    rm -f "${base:?}.ses"
    $run kicad-cli sch export netlist --format kicadxml -o "$base.xml" "$base.kicad_sch" >/dev/null
    $run python3 "tools/kicad/${script}_pcb.py" "$base.dsn"
    [ -n "$PLACE_ONLY" ] || $HEADLESS java -jar "${FREEROUTING:-/opt/freerouting/fr19.jar}" \
        -de "$base.dsn" -do "$base.ses" -mp "${PASSES:-15}" -oit "${GAIN:-0.1}" -da >/dev/null 2>&1
    $run python3 tools/kicad/finish.py "$base"
    $run kicad-cli pcb export pdf --mode-multipage --include-border-title --cl Edge.Cuts \
        -l F.Cu,In1.Cu,In2.Cu,B.Cu,F.Silkscreen,F.Fab -o "${2:?}/plot" "$base.kicad_pcb" >/dev/null
    mv "${2:?}"/plot/*.pdf "$base-board.pdf"
    rmdir "${2:?}/plot"
fi
$run kicad-cli pcb drc --schematic-parity --severity-all --format json -o "$base.drc.json" "$base.kicad_pcb" >/dev/null
python3 tools/kicad/report.py "$base.drc.json"
