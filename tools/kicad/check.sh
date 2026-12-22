#!/bin/sh
# Check a KiCad project: its connections against the script, then ERC.
#   tools/kicad/check.sh p04 hardware/p04 mvz-main          check the committed files
#   tools/kicad/check.sh p04 hardware/p04 mvz-main write    write them first, then the PDF and parts list
set -e
cd "$(dirname "$0")/../.."
: "${KICAD_SYMBOLS:=${KICAD_ROOT:-}/usr/share/kicad/symbols}"
export KICAD_SYMBOLS
script=$1 dir=$2 name=$3
run=tools/kicad/kicad.sh
[ "$4" != write ] || python3 "tools/kicad/$script.py"
$run kicad-cli sch export netlist -o "$dir/$name.net" "$dir/$name.kicad_sch" >/dev/null
$run kicad-cli sch erc --severity-all --format json -o "$dir/erc.json" "$dir/$name.kicad_sch" >/dev/null
python3 tools/kicad/compare.py "$script" "$dir/$name.net"
python3 tools/kicad/report.py "$dir/erc.json"
rm "$dir/$name.net" "$dir/erc.json"
if [ "$4" = write ]; then
    $run kicad-cli sch export pdf -o "$dir/$name.pdf" "$dir/$name.kicad_sch" >/dev/null
    $run kicad-cli sch export bom --exclude-dnp --fields 'Reference,Value,MPN,Manufacturer,Footprint,${QUANTITY}' \
        --labels 'Refs,Value,MPN,Manufacturer,Footprint,Qty' --group-by 'Value,MPN,Footprint' \
        -o "$dir/bom.csv" "$dir/$name.kicad_sch" >/dev/null
fi
