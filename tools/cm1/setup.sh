#!/bin/sh
# Fetch CM1 r21.1 (MIT licence), apply the tempestates parcel patch, and build
# it with gfortran and OpenMP. Usage: tools/cm1/setup.sh BUILD_DIR
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
DIR=${1:?usage: setup.sh BUILD_DIR}
URL=https://github.com/NCAR/CM1/archive/refs/tags/21.1.tar.gz
SHA=311865dfb940c8c86e0179ba6dee67a918b52ba1212beea93afac3220e97ac96
mkdir -p "$DIR"
cd "$DIR"
[ -f cm1-21.1.tar.gz ] || curl -fsSL -o cm1-21.1.tar.gz "$URL"
echo "$SHA  cm1-21.1.tar.gz" | sha256sum -c -
rm -rf CM1-21.1
tar xzf cm1-21.1.tar.gz
cd CM1-21.1
patch -p1 < "$HERE/tempestates-cm1.patch"
cd src
make -j4 FC=gfortran USE_OPENMP=true
echo "built $DIR/CM1-21.1/run/cm1.exe"
