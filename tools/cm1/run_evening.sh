#!/bin/bash
# One real Texas evening in CM1 at 200 m, on heated ground, with a gentle lift. Usage:
#   tools/cm1/run_evening.sh BUILD_DIR RUN_DIR EVENING [CORES]
# EVENING is a name in evenings/runs.tsv. Six cores need about 1.5 h; 20 to 60 GB while it
# runs, 70 MB (reduced.npz) after it. Too much for a laptop. The lift stays on to the end.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
BUILD=${1:?usage: run_evening.sh BUILD_DIR RUN_DIR EVENING [CORES]}; RUN=${2:?}; E=${3:?}; CORES=${4:-6}
read -r _ BASE DROPLETS LIFT END FIRST LAST < <(grep "^$E	" "$HERE/evenings/runs.tsv")
python3 "$HERE/make_inputs.py" "$HERE/evenings/$E.json" "$RUN" --spacing 400 --half-width 14000 \
  --levels $((BASE - 10)) --releases "$(seq -s, "$FIRST" 300 "$LAST")" --burn 0 \
  --set nx=200 --set ny=200 --set nz=75 --set dx=200.0 --set dy=200.0 --set dz=200.0 --set dtl=2.0 --set tapfrq=60 --set timax="$END" \
  --set wbc=1 --set ebc=1 --set sbc=1 --set nbc=1 --set iinit=0 --set irandp=1 --set isfcflx=1 --set sfcmodel=1 --set set_flx=1 \
  --set output_u=1 --set output_v=1 --set output_dbz=0 \
  --set cnst_shflx=0.17 --set cnst_lhflx=8.9e-5 --set ndcnst="$DROPLETS.0" \
  --set var9="$LIFT" --set var10=2000.0 --set var11=5000.0 --set var12=10.0 --set var13=12000.0
ln -sf "$BUILD/CM1-21.1/run/cm1.exe" "$BUILD/CM1-21.1/run/LANDUSE.TBL" "$RUN/"
(cd "$RUN" && ulimit -s "$(ulimit -H -s)" && OMP_NUM_THREADS=$CORES OMP_STACKSIZE=512M ./cm1.exe > cm1.log 2>&1)
python3 "$HERE/reduce.py" "$RUN" "$BASE" && rm "$RUN"/cm1out_[suvw].dat "$RUN"/cm1out_pdata.dat
