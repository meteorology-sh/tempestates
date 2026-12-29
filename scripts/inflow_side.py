#!/usr/bin/env python3
"""From which side of a storm does its low-level air come, over many soundings?

    python3 scripts/inflow_side.py <USM000NNNNN-data.txt> [more files] [--months 6,7,8] [--hour 0] [--min-cape 1000]

Reads IGRA v2 radiosonde files (data-prep's input; the files are at
https://www.ncei.noaa.gov/data/integrated-global-radiosonde-archive/access/data-y2d/) and
keeps the soundings whose engine CAPE is at least --min-cape. The storm is taken to move with
the 700 hPa wind, as Texas cells did (riggio1983hiplex). The inflow is the wind at the
engine's cloud base minus that motion. Prints the share of soundings by the side of the track
it comes from. Build data-prep first: cargo build --release -p data-prep
"""
import argparse
import math
import os
import subprocess

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
MISSING = -8000


def soundings(path):
    """(time, [(pressure Pa, height m, direction deg, speed 0.1 m/s)]) of an IGRA v2 file."""
    now = None
    for line in open(path):
        if line[0] == "#":
            if now:
                yield now
            now = (f"{line[13:17]}-{line[18:20]}-{line[21:23]}T{line[24:26]}", [])
        else:
            now[1].append(tuple(int(line[a:b]) for a, b in ((9, 15), (16, 21), (40, 45), (46, 51))))
    if now:
        yield now


def wind(levels, column, at):
    """Wind, m/s east and north, at a pressure (column 0) or height (column 1); None outside."""
    rows = sorted(
        (v[column], -v[3] / 10 * math.sin(math.radians(v[2])), -v[3] / 10 * math.cos(math.radians(v[2])))
        for v in levels
        if min(v[column], v[2], v[3]) > MISSING
    )
    for a, b in zip(rows, rows[1:]):
        if a[0] <= at <= b[0]:
            f = (at - a[0]) / max(b[0] - a[0], 1e-9)
            return a[1] + f * (b[1] - a[1]), a[2] + f * (b[2] - a[2])
    return None


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("files", nargs="+")
    ap.add_argument("--months", default="6,7,8")
    ap.add_argument("--hour", default="0")
    ap.add_argument("--min-cape", type=float, default=1000.0)
    a = ap.parse_args()
    prep = os.path.join(ROOT, "target", "release", "data-prep")
    every = []
    for path in a.files:
        listed = subprocess.run([prep, "igra2-list", path, "--hour", a.hour, "--months", a.months], capture_output=True, text=True, check=True).stdout
        base = {}
        for row in (line.split() for line in listed.splitlines()[1:]):
            try:
                if float(row[5]) >= a.min_cape:
                    base[row[0]] = float(row[4])
            except (IndexError, ValueError):
                pass
        angles = []
        for t, levels in soundings(path):
            ground = next((v[1] for v in levels if v[1] > MISSING), None)
            if t not in base or ground is None:
                continue
            low, move = wind(levels, 1, ground + base[t]), wind(levels, 0, 70000)
            if not low or not move:
                continue
            # From the updraft toward the side the air comes from.
            side = (move[0] - low[0], move[1] - low[1])
            if math.hypot(*move) < 1 or math.hypot(*side) < 1:
                continue
            # Degrees to the left of the track; negative to the right.
            angles.append(math.degrees(math.atan2(move[0] * side[1] - move[1] * side[0], move[0] * side[0] + move[1] * side[1])))
        every += angles
        report(os.path.basename(path).split("-")[0], angles)
    report("all", every)


def report(name, angles):
    n = len(angles)
    if not n:
        print(f"{name:12} no soundings")
        return
    share = lambda keep: f"{100 * sum(map(keep, angles)) / n:3.0f} %"
    print(
        f"{name:12} {n:4} soundings  right {share(lambda d: -160 < d < -20)}  left {share(lambda d: 20 < d < 160)}"
        f"  ahead {share(lambda d: abs(d) <= 20)}  behind {share(lambda d: abs(d) >= 160)}"
    )


if __name__ == "__main__":
    main()
