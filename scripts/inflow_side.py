#!/usr/bin/env python3
"""From which side of a storm does its low-level air come, over many soundings?

    python3 scripts/inflow_side.py <USM000NNNNN-data.txt> [more files] [--months 6,7,8] [--hour 0] [--from-year 1996] [--min-cape 1000]
    python3 scripts/inflow_side.py <files> --evenings viewer/src/texas-evenings.json
    python3 scripts/inflow_side.py viewer/src/texas-evenings.json --typical

Reads IGRA v2 radiosonde files (data-prep's input; the full records are at
https://www.ncei.noaa.gov/data/integrated-global-radiosonde-archive/access/data-por/) and
keeps the soundings whose engine CAPE is at least --min-cape. The storm is taken to move with
the 700 hPa wind, as Texas cells did (riggio1983hiplex). The inflow is the wind at the
engine's cloud base minus that motion. Prints the share of soundings by the side of the track
it comes from.

--evenings writes the winds of the release map's storms: for spring (April, May), summer (June
to September) and fall (October, November), how often the inflow comes from each of 16 directions around the track, how often
the wind shear from cloud base to 4.5 km above it exceeds LEAN_SHEAR, and SAMPLE evenings picked evenly along the sorted inflow angle. Their winds are given along and
to the left of the storm's motion, at heights from cloud base, so the page can put them
around any storm. Build data-prep first: cargo build --release -p data-prep

--typical prints the one wind that stands for the whole season, the wind of examples/v1-texas*.json:
at each height the mean speed past the moving storm over the season's evenings (MIX), blowing
from the inflow side or toward it as their mean does, all along the storm's track.
"""
import argparse
import json
import math
import os
import subprocess

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
MISSING = -8000
SEASONS = {"spring": (4, 5), "summer": (6, 7, 8, 9), "fall": (10, 11)}
DIRECTIONS = 16
SAMPLE = 24
# The whole season's evenings, [first, every nth] of each part, so that each part counts by its
# number of soundings.
MIX = {"summer": [0, 1], "spring": [1, 3], "fall": [3, 6]}
# Shear above which updrafts lean, 1/s (damiani2005horizontal); the engine's stays upright.
LEAN_SHEAR = 0.003
# Heights of the evenings' winds, m from cloud base.
HEIGHTS = [-1500, -1000, -500, 0, 500, 1000, 1500, 2000, 3000, 4000, 5000, 6000, 7000, 8000, 9000, 10000, 11000]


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


def evenings(path, hour, months, from_year, min_cape):
    """The storm-supporting soundings of a file: time, angle of the inflow side from the track
    (degrees, positive to the left), storm motion, wind at a height above cloud base."""
    prep = os.path.join(ROOT, "target", "release", "data-prep")
    listed = subprocess.run([prep, "igra2-list", path, "--hour", hour, "--months", months], capture_output=True, text=True, check=True).stdout
    base = {}
    for row in (line.split() for line in listed.splitlines()[1:]):
        try:
            if float(row[5]) >= min_cape and int(row[0][:4]) >= from_year:
                base[row[0]] = float(row[4])
        except (IndexError, ValueError):
            pass
    for t, levels in soundings(path):
        ground = next((v[1] for v in levels if v[1] > MISSING), None)
        if t not in base or ground is None:
            continue
        floor = ground + base[t]
        low, move = wind(levels, 1, floor), wind(levels, 0, 70000)
        if not low or not move:
            continue
        # From the updraft toward the side the air comes from.
        side = (move[0] - low[0], move[1] - low[1])
        if math.hypot(*move) < 1 or math.hypot(*side) < 1:
            continue
        angle = math.degrees(math.atan2(move[0] * side[1] - move[1] * side[0], move[0] * side[0] + move[1] * side[1]))
        yield t, angle, move, lambda z, levels=levels, floor=floor: wind(levels, 1, floor + z)


def write_evenings(files, out, hour, from_year, min_cape):
    doc = {
        "source": "IGRA v2 radiosondes, 00 UTC; scripts/inflow_side.py",
        "stations": sorted(os.path.basename(p).split("-")[0] for p in files),
        "min_cape_j_kg": min_cape,
        "years": [9999, 0],
        "mix": MIX,
        "seasons": {},
    }
    for season, months in SEASONS.items():
        rows = []
        for path in files:
            station = os.path.basename(path).split("-")[0]
            for t, angle, move, at in evenings(path, hour, ",".join(map(str, months)), from_year, min_cape):
                rows.append((angle, station, t, move, at))
                doc["years"] = [min(doc["years"][0], int(t[:4])), max(doc["years"][1], int(t[:4]))]
        rows.sort(key=lambda r: r[:3])
        rose = [0] * DIRECTIONS
        ends = [(r[4](0), r[4](4500)) for r in rows]
        shear = [math.dist(a, b) / 4500 for a, b in ends if a and b]
        for r in rows:
            rose[round(r[0] / 360 * DIRECTIONS) % DIRECTIONS] += 1
        picked = []
        for k in range(SAMPLE):
            i = int((k + 0.5) * len(rows) / SAMPLE)
            # The nearest sounding in angle that reaches high enough.
            for i in sorted(range(max(0, i - 50), min(len(rows), i + 50)), key=lambda j: abs(j - i)):
                angle, station, t, move, at = rows[i]
                levels = [(z, at(z)) for z in HEIGHTS]
                if all(w for z, w in levels if 0 <= z <= 10000):
                    break
            else:
                raise SystemExit(f"{season}: no complete sounding near rank {i}")
            speed = math.hypot(*move)
            e = (move[0] / speed, move[1] / speed)
            picked.append(
                {
                    "station": station,
                    "time": t,
                    "motion_m_s": round(speed, 2),
                    # height from cloud base, wind along the storm's motion, wind to its left
                    "wind": [[z, round(w[0] * e[0] + w[1] * e[1], 2), round(-w[0] * e[1] + w[1] * e[0], 2)] for z, w in levels if w],
                }
            )
        # rose[k]: soundings whose inflow comes from k / 16 of a turn to the left of the track.
        doc["seasons"][season] = {"months": list(months), "soundings": len(rows), "sides": sides([r[0] for r in rows]), "rose": rose, "leaning": round(sum(s > LEAN_SHEAR for s in shear) / len(shear), 3), "evenings": picked}
        report(season, [r[0] for r in rows])
    with open(out, "w") as f:
        f.write(json.dumps(doc, separators=(",", ":")).replace('{"station"', '\n{"station"') + "\n")


def typical(path):
    """Height above cloud base and wind along the storm's track, m/s, and the storm's speed."""
    doc = json.load(open(path))
    evs = [e for part, (first, step) in doc["mix"].items() for e in doc["seasons"][part]["evenings"][first::step]]
    motion = sum(e["motion_m_s"] for e in evs) / len(evs)
    print(f"{len(evs)} evenings, storm speed {motion:.1f} m/s\nheight  past the storm  along the track")
    past = {}
    for e in evs:
        rel = {z: (along - e["motion_m_s"], left) for z, along, left in e["wind"]}
        for z, (x, y) in rel.items():
            past.setdefault(z, []).append((math.hypot(x, y), (x * rel[0][0] + y * rel[0][1]) / math.hypot(*rel[0])))
    for z in sorted(past):
        if len(past[z]) > 0.8 * len(evs):
            speed = sum(p[0] for p in past[z]) / len(past[z])
            inflow = sum(p[1] for p in past[z]) > 0
            print(f"{z:6} {speed:10.1f} {'in ' if inflow else 'out'} {round(motion, 1) + (-speed if inflow else speed):12.1f}")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("files", nargs="+")
    ap.add_argument("--months", default="6,7,8")
    ap.add_argument("--hour", default="0")
    ap.add_argument("--from-year", type=int, default=1996)
    ap.add_argument("--min-cape", type=float, default=1000.0)
    ap.add_argument("--evenings", metavar="OUT")
    ap.add_argument("--typical", action="store_true")
    a = ap.parse_args()
    if a.typical:
        return typical(a.files[0])
    if a.evenings:
        return write_evenings(sorted(a.files), a.evenings, a.hour, a.from_year, a.min_cape)
    every = []
    for path in a.files:
        angles = [e[1] for e in evenings(path, a.hour, a.months, a.from_year, a.min_cape)]
        every += angles
        report(os.path.basename(path).split("-")[0], angles)
    report("all", every)


def sides(angles):
    """Share of the angles on each side of the track; ahead and behind are within 20 degrees."""
    n = len(angles)
    count = {
        "right": sum(-160 < d < -20 for d in angles),
        "left": sum(20 < d < 160 for d in angles),
        "ahead": sum(abs(d) <= 20 for d in angles),
        "behind": sum(abs(d) >= 160 for d in angles),
    }
    return {k: round(v / n, 3) for k, v in count.items()}


def report(name, angles):
    if not angles:
        print(f"{name:12} no soundings")
        return
    print(f"{name:12} {len(angles):4} soundings  " + "  ".join(f"{k} {100 * v:3.0f} %" for k, v in sides(angles).items()))


if __name__ == "__main__":
    main()
