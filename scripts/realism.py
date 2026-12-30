#!/usr/bin/env python3
"""How much does each departure from the ideal storm change what a flare delivers?

    python3 scripts/realism.py [--season spring|summer|fall] [--jobs 4]

Lights the flare of examples/v1-texas.json just below cloud base in the winds of the real
evenings of viewer/src/texas-evenings.json (scripts/inflow_side.py), changes one thing at a
time, and prints the mean share that reaches the seeding band, with the 2nd lowest and 2nd
highest evening. Each evening starts at another moment of the pulse. Sources of the ranges: docs/research/PARAMETERS.md, "The range of storms".
Build the CLI first: cargo build --release -p sim-cli
"""
import argparse
import copy
import json
import math
import os
import subprocess
import tempfile
from concurrent.futures import ThreadPoolExecutor

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CLOUD_BASE = 999  # of the example's sounding, m


def storm(**k):
    return lambda c, e: c["storm"].update(k)


def life(minutes, age):
    return storm(lifecycle={"lifetime_s": 60.0 * minutes, "age_at_start_s": 60.0 * age, "growth_end": 0.4, "decay_start": 0.8})


def pulses(**k):
    return lambda c, e: c["storm"]["pulses"].update(k)


def even(c, e):
    del c["storm"]["pulses"]


def mixing(**k):
    return lambda c, e: c["diffusion"].update(k)


def downdraft(c, e):
    """The nearest downdraft near Houston (mckeown2026drafts): 1.16 km away, the updraft's size
    and speed. No side is measured; each evening takes the next quarter turn."""
    a = e["k"] * math.pi / 2
    c["storm"]["downdraft"] = {"offset": [1160 * math.cos(a), 1160 * math.sin(a)], "radius": 800.0, "w_max": 12.0, "top": 6000.0}


def at(side, metres, hold=False):
    def f(c, e):
        x, y = {"inflow": e["inflow"], "track": (1.0, 0.0), "random": (math.cos(2.4 * e["k"]), math.sin(2.4 * e["k"]))}[side]
        c["source"]["position"][:2] = [metres * x, metres * y]
        if hold:
            c["source"]["platform_velocity"] = [0.0, 0.0, 0.0]

    return f


CASES = [
    ("As the scenario, lit under the core", None),
    ("Even updraft, no pulses", even),
    ("Peak 8 m/s", storm(w_max=8.0)),
    ("Peak 20 m/s", storm(w_max=20.0)),
    ("Pulses fall to 0.25 of the peak", pulses(lull=0.25)),
    ("Pulses fall to 0.75 of the peak", pulses(lull=0.75)),
    ("A pulse every 8 min", pulses(period_s=480.0)),
    ("A pulse every 15 min", pulses(period_s=900.0)),
    ("Radius 0.6 km", storm(updraft_radius=600.0)),
    ("Radius 1.0 km", storm(updraft_radius=1000.0)),
    ("Cell lives 53 min, lit at 13 min", life(53, 13)),
    ("Cell lives 35 min, lit at birth", life(35, 0)),
    ("Downdraft 1.16 km away", downdraft),
    ("Mixing in cloud 50 m2/s, as outside", mixing(k_h_cloud=50.0)),
    ("Mixing in cloud 500 m2/s", mixing(k_h_cloud=500.0)),
    ("Lit 0.5 km out, inflow side", at("inflow", 500)),
    ("Lit 1 km out, inflow side", at("inflow", 1000)),
    ("Lit 1 km out, ahead of the storm", at("track", 1000)),
    ("Lit 1 km out, any side", at("random", 1000)),
    ("Lit 1 km out, side away from the inflow", at("inflow", -1000)),
    ("Stationary drone, under the core", at("inflow", 0, True)),
    ("Stationary drone, 1 km ahead", at("track", 1000, True)),
]


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--season", default="summer")
    ap.add_argument("--jobs", type=int, default=4)
    a = ap.parse_args()
    base = json.load(open(os.path.join(ROOT, "examples", "v1-texas.json")))
    evenings = json.load(open(os.path.join(ROOT, "viewer", "src", "texas-evenings.json")))["seasons"][a.season]["evenings"]

    def share(job):
        change, k = job
        ev = evenings[k]
        c = copy.deepcopy(base)
        speed = ev["motion_m_s"]
        # The storm moves toward +x; "left" is +y.
        c["storm"]["motion"] = [speed, 0.0]
        c["wind"] = [{"z": CLOUD_BASE + z, "u": u, "v": v} for z, u, v in ev["wind"] if CLOUD_BASE + z >= 0]
        c["source"].update(position=[0.0, 0.0, CLOUD_BASE - 9.0], platform_velocity=[speed, 0.0, 0.0])
        c["particles"] = 1000
        c["storm"]["pulses"]["phase"] = 0.6180339887 * k % 1
        low = next(w for w in ev["wind"] if w[0] == 0)
        side = (speed - low[1], -low[2])
        n = math.hypot(*side)
        if change:
            change(c, {"k": k, "inflow": (side[0] / n, side[1] / n)})
        with tempfile.NamedTemporaryFile("w", suffix=".json") as f:
            json.dump(c, f)
            f.flush()
            out = subprocess.run([os.path.join(ROOT, "target", "release", "tempestates"), "run", f.name], capture_output=True, text=True, check=True).stdout
        return json.loads(out)["v1"]["frac_reached_window"]

    with ThreadPoolExecutor(a.jobs) as pool:
        for name, change in CASES:
            v = sorted(pool.map(share, [(change, k) for k in range(len(evenings))]))
            print(f"{name:42} {100 * sum(v) / len(v):3.0f} %   ({100 * v[1]:.0f} to {100 * v[-2]:.0f} %)", flush=True)


if __name__ == "__main__":
    main()
