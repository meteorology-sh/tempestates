#!/usr/bin/env python3
"""Write CM1 inputs for the release-ranking check from a tempestates example.

Outputs, in the run directory:
  input_sounding  CM1 isnd=7 format, from the example's sounding and wind
  parcels.txt     release lattice: count, then "x y z t_release" per parcel
  namelist.input  the template with nparcels and the storm motion filled in
  lattice.json    the lattice and release times, for analyze.py

Usage:
  make_inputs.py EXAMPLE.json RUN_DIR [--spacing 500] [--half-width 10000]
      [--levels 2370,2570,2770] [--releases 1800,2400,3000] [--burn 0,30,60]
      [--centres 1800:-8250:250,2400:-11750:-1750] [--set NAME=VALUE ...]

--centres gives each release time its own lattice centre (m, in the moving
frame), for a second pass centred on the updraft a first pass located; it
replaces --releases. CM1 repeats bit for bit, so the flow is unchanged.

--set changes one namelist variable, for example `--set tapfrq=60 --set output_u=1`.
"""

import argparse
import json
import math
import os
import re

# Same constants as crates/sim-core/src/thermo.rs.
RD, RV, CPD, G = 287.04, 461.5, 1005.7, 9.80665
EPS = RD / RV
T0C = 273.15


def e_sat_hpa(t_c):
    """Bolton (1980) saturation vapour pressure over water, as thermo.rs."""
    return 6.112 * math.exp(17.67 * t_c / (t_c + 243.5))


def mixing_ratio(td_c, p_hpa):
    e = e_sat_hpa(td_c)
    return EPS * e / (p_hpa - e)


def sounding_rows(example):
    snd = example["thermo"]["sounding"]
    wind = example["wind"]
    assert [s["z"] for s in snd] == [w["z"] for w in wind], "sounding and wind levels differ"
    p = example["thermo"]["surface_pressure_hpa"]
    rows = []
    for k, (s, w) in enumerate(zip(snd, wind)):
        if k > 0:
            # Hypsometric step in 10 m sub-steps on linearly interpolated Tv.
            s0 = snd[k - 1]
            n = max(1, int(math.ceil((s["z"] - s0["z"]) / 10.0)))
            dz = (s["z"] - s0["z"]) / n
            for i in range(n):
                f = (i + 0.5) / n
                t = s0["t_c"] + f * (s["t_c"] - s0["t_c"])
                td = s0["td_c"] + f * (s["td_c"] - s0["td_c"])
                r = mixing_ratio(td, p)
                tv = (t + T0C) * (1 + r / EPS) / (1 + r)
                p *= math.exp(-G * dz / (RD * tv))
        r = mixing_ratio(s["td_c"], p)
        theta = (s["t_c"] + T0C) * (1000.0 / p) ** (RD / CPD)
        rows.append({"z": s["z"], "p": p, "theta": theta, "qv": r * 1000.0, "u": w["u"], "v": w["v"]})
    return rows


def write_sounding(rows, path):
    # CM1 needs a statically stable or neutral base state; the afternoon
    # surface layer is superadiabatic. Theta is made non-decreasing with
    # height (the mixed-layer value is carried down to the surface).
    theta = [r["theta"] for r in rows]
    for k in range(len(theta) - 2, -1, -1):
        theta[k] = min(theta[k], theta[k + 1])
    with open(path, "w") as f:
        f.write(f"{rows[0]['p']:10.3f} {theta[0]:9.3f} {rows[0]['qv']:8.4f}\n")
        for r, th in zip(rows[1:], theta[1:]):
            f.write(f"{r['z']:9.1f} {th:9.3f} {r['qv']:8.4f} {r['u']:8.3f} {r['v']:8.3f}\n")
    return theta


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("example")
    ap.add_argument("run_dir")
    ap.add_argument("--spacing", type=float, default=500.0)
    ap.add_argument("--half-width", type=float, default=10000.0)
    ap.add_argument("--levels", default="2370,2570,2770")
    ap.add_argument("--releases", default="1800,2400,3000")
    ap.add_argument("--burn", default="0,30,60")
    ap.add_argument("--centres", default=None)
    ap.add_argument("--set", action="append", default=[], metavar="NAME=VALUE")
    ap.add_argument("--template", default=os.path.join(os.path.dirname(__file__), "namelist.input"))
    a = ap.parse_args()

    ex = json.load(open(a.example))
    os.makedirs(a.run_dir, exist_ok=True)
    rows = sounding_rows(ex)
    theta = write_sounding(rows, os.path.join(a.run_dir, "input_sounding"))

    n_side = int(round(a.half_width / a.spacing))
    offsets = [i * a.spacing for i in range(-n_side, n_side + 1)]
    levels = [float(z) for z in a.levels.split(",")]
    if a.centres:
        cs = [[float(v) for v in c.split(":")] for c in a.centres.split(",")]
        releases, centres = [c[0] for c in cs], [(c[1], c[2]) for c in cs]
    else:
        releases = [float(t) for t in a.releases.split(",")]
        centres = [(0.0, 0.0)] * len(releases)
    burn = [float(t) for t in a.burn.split(",")]
    parcels = []
    for t0, (cx, cy) in zip(releases, centres):
        for db in burn:
            for z in levels:
                for y in offsets:
                    for x in offsets:
                        parcels.append((cx + x, cy + y, z, t0 + db))
    with open(os.path.join(a.run_dir, "parcels.txt"), "w") as f:
        f.write(f"{len(parcels)}\n")
        for x, y, z, t in parcels:
            f.write(f"{x:.1f} {y:.1f} {z:.1f} {t:.1f}\n")

    mx, my = ex["storm"]["motion"]
    nl = open(a.template).read()
    nl = nl.replace("@NPARCELS@", str(len(parcels))).replace("@UMOVE@", f"{mx:.3f}").replace("@VMOVE@", f"{my:.3f}")
    for item in a.set:
        name, value = item.split("=")
        nl, n = re.subn(rf"(?m)^( {re.escape(name)} *= *)[^,\n]*,", lambda m: f"{m[1]}{value},", nl)
        assert n == 1, f"{name} is in the namelist {n} times"
    tapfrq = float(re.search(r"(?m)^ tapfrq *= *([^,\n]*),", nl)[1])
    open(os.path.join(a.run_dir, "namelist.input"), "w").write(nl)

    json.dump(
        {
            "example": os.path.basename(a.example),
            "offsets_m": offsets,
            "levels_m": levels,
            "releases_s": releases,
            "centres_m": centres,
            "burn_s": burn,
            "tapfrq_s": tapfrq,
            "order": "release, burn, level, y, x (x fastest)",
            "storm_motion_m_s": [mx, my],
            "window_c": ex["thermo"]["window_c"],
            "sounding": [dict(r, theta=th) for r, th in zip(rows, theta)],
        },
        open(os.path.join(a.run_dir, "lattice.json"), "w"),
        indent=1,
    )
    print(f"{len(parcels)} parcels; surface {rows[0]['p']:.1f} hPa; top {rows[-1]['z']:.0f} m, {rows[-1]['p']:.1f} hPa")


if __name__ == "__main__":
    main()
