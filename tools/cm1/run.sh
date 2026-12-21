#!/bin/sh
# Run the release-ranking check. Usage:
#   tools/cm1/run.sh BUILD_DIR RUN_DIR EXAMPLE.json [make_inputs.py options]
# Needs about 1 GB in RUN_DIR; 80 model minutes take about 35 min on 6 threads.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
BUILD=${1:?usage: run.sh BUILD_DIR RUN_DIR EXAMPLE.json [options]}
RUN=${2:?}
EXAMPLE=${3:?}
shift 3
python3 "$HERE/make_inputs.py" "$EXAMPLE" "$RUN" "$@"
ln -sf "$BUILD/CM1-21.1/run/cm1.exe" "$BUILD/CM1-21.1/run/LANDUSE.TBL" "$RUN/"
cd "$RUN"
OMP_NUM_THREADS=${OMP_NUM_THREADS:-6} ./cm1.exe > cm1.log 2>&1
python3 "$HERE/analyze.py" "$RUN"
