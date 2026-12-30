#!/usr/bin/env python3
"""Light the same flares in tempestates and in CM1, over several evenings.

Usage: compare_evenings.py OUT_DIR NAME=REDUCED.npz:CONFIG.json [...] [--generic] [--threads 4]
           [--life S] [--downdraft KM,RADIUS_M,W,TOP_M] [--core-motion]

CM1's releases are taken around every deep updraft core: one whose axis reaches 3 km above
cloud base with at least MIN_ALOFT there or above. A parcel counts as delivered when it is in
cloud inside the seeding band within 30 min. tempestates gets the evening's sounding and wind
and one storm per evening: the cores' median peak and radius (default), or the app's
typical storm (--generic). The storm moves as in the app, with the wind 3 km up, unless
--core-motion moves it as the cores themselves went. Positions are turned so that +x points to
where the low-level air comes from, so evenings can be averaged.

--life gives the updraft a life of S seconds and averages five moments of it, because CM1's
releases find a core at any age. --downdraft adds one, averaged over the four sides.

Prints the share delivered by distance and side for both, and the mean difference.
"""

import argparse
import copy
import json
import os
import subprocess
import sys

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import evenings as ev  # noqa: E402

MIN_ALOFT = 5.0
WITHIN_S = 1800.0
REACH = 4000.0
EDGES = [0, 500, 1000, 1500, 2000, 3000, 4000]
SIDES = ("inflow side", "left of it", "far side", "right of it")
CLI = os.path.join(HERE, "..", "..", "target", "release", "tempestates")


def deep_cores(z):
    c, h = z["cores"], z["axis_h"]
    if not len(c):
        return np.zeros(0, int), np.zeros(0), np.zeros(0)
    ax = c[:, 4:].reshape(len(c), len(h), 3)
    peak = np.nanmax(np.concatenate([ax[:, :, 2], c[:, 3:4]], 1), 1)
    aloft = np.nan_to_num(ax[:, h >= 3000, 2]).max(1)
    return np.nonzero(aloft >= MIN_ALOFT)[0], peak, aloft


def radius(z, rows):
    """e-folding radius (m) of the cores 3 km above cloud base, from the area above peak / e."""
    c, h, x, y = z["cores"], z["axis_h"], z["x"], z["y"]
    ax = c[:, 4:].reshape(len(c), len(h), 3)
    k = int(np.nonzero(h == 3000.0)[0][0])
    X, Y = np.meshgrid(x, y)
    w = z["w"]  # read once: every access unpacks the whole array
    out = []
    for r in rows:
        if not np.isfinite(ax[r, k, 0]):
            continue
        f = w[int(round(c[r, 0] / 60)), 3].astype(float)
        m = (f >= ax[r, k, 2] / np.e) & (np.hypot(X - ax[r, k, 0], Y - ax[r, k, 1]) <= 2500)
        out.append(np.sqrt(m.sum() * (x[1] - x[0]) ** 2 / np.pi))
    return np.array(out)


def turn(dx, dy, e):
    return dx * e[0] + dy * e[1], -dx * e[1] + dy * e[0]


def cells(x, y, v):
    """Mean of v and count, by distance ring and side."""
    r = np.hypot(x, y)
    q = ((np.degrees(np.arctan2(y, x)) + 45) // 90).astype(int) % 4
    out = np.full((len(EDGES) - 1, 4, 2), np.nan)
    for i, (lo, hi) in enumerate(zip(EDGES, EDGES[1:])):
        for s in range(4):
            m = (r >= lo) & (r < hi) & (q == s)
            out[i, s] = (v[m].mean() if m.any() else np.nan, m.sum())
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("out")
    ap.add_argument("runs", nargs="+")
    ap.add_argument("--generic", action="store_true")
    ap.add_argument("--threads", type=int, default=4)
    ap.add_argument("--from-s", type=float, default=0.0)
    ap.add_argument("--set", action="append", default=[], metavar="KEY=JSON", help="set one storm field of the engine, for example downdraft={...}")
    ap.add_argument("--life", type=float)
    ap.add_argument("--downdraft", metavar="KM,RADIUS_M,W,TOP_M")
    ap.add_argument("--core-motion", action="store_true")
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    total_c, total_e, rows = [], [], []
    for spec in a.runs:
        name, rest = spec.split("=", 1)
        npz, cfg = rest.rsplit(":", 1)
        with np.load(npz) as packed:
            z = {k: packed[k] for k in packed.files}
        c = z["cores"]
        deep, peak, _ = deep_cores(z)
        deep = np.array([i for i in deep if c[i, 0] >= a.from_s and max(abs(c[i, 1]), abs(c[i, 2])) < 16000], int)
        if not len(deep):
            print(f"{name}: no deep core")
            continue
        base, mo = float(z["base"]), z["motion"]
        e = mo - ev.wind_at(z["env"], base)
        e = e / np.hypot(*e)
        # The cores' own motion, from minute to minute along each track.
        dset, drift = set(deep.tolist()), []
        for t in ev.tracks(c):
            for p, q in zip(t, t[1:]):
                if q in dset:
                    drift.append((c[q, 1:3] - c[p, 1:3]) / 60.0)
        drift = np.median(np.array(drift), 0) if len(drift) >= 5 else np.zeros(2)
        rad = radius(z, deep)
        X, Y, V = [], [], []
        ok = np.isfinite(z["px"]) & (np.abs(z["pz"] - z["pz"].max()) < 1)
        for tr in np.unique(z["t_rel"]):
            here = deep[np.abs(c[deep, 0] - tr) < 31]
            if not len(here):
                continue
            m = ok & (z["t_rel"] == tr)
            dx = z["px"][m][:, None] - c[here, 1]
            dy = z["py"][m][:, None] - c[here, 2]
            n = np.argmin(np.hypot(dx, dy), 1)
            dx, dy = dx[np.arange(len(n)), n], dy[np.arange(len(n)), n]
            near = np.hypot(dx, dy) < REACH
            X.append(dx[near]); Y.append(dy[near]); V.append(z["arrive_s"][m][near] <= WITHIN_S)
        if not X:
            print(f"{name}: no deep core at a release time")
            continue
        X, Y, V = np.concatenate(X), np.concatenate(Y), np.concatenate(V).astype(float)
        cm = cells(*turn(X, Y, e), V)

        b = copy.deepcopy(json.load(open(cfg)))
        motion = mo + (drift if a.core_motion else 0)
        storm = b["storm"]
        storm.update({"center": [0.0, 0.0], "motion": [round(float(v), 3) for v in motion], "base": base, "top": 12000.0})
        if not a.generic:
            top = float(np.percentile(z["storm"][:, 4][z["storm"][:, 4] > 0], 90))
            storm.update({"w_max": round(float(np.median(peak[deep])), 2), "updraft_radius": round(float(np.median(rad)), 0), "top": round(min(max(top, base + 6500.0), 15000.0), 0)})
        for kv in a.set:
            k, v = kv.split("=", 1)
            storm[k] = json.loads(v)
        b["source"].update({"platform_velocity": [*storm["motion"], 0.0], "burn_duration": 60.0, "position": [0.0, 0.0, float(z["pz"].max())]})
        b["source"].pop("flare", None)  # its burn time would not allow the short release CM1 has
        b["particles"], b["duration"] = 100, WITHIN_S
        ax = {"start": -REACH, "stop": REACH, "count": 21}
        zz = float(z["pz"].max())
        sp, mp = (os.path.join(a.out, f"{name}.{k}.json") for k in ("spec", "map"))
        cases = [storm]
        if a.life:
            cases = [{**q, "lifecycle": {"lifetime_s": a.life, "age_at_start_s": f * a.life, "growth_end": 0.4, "decay_start": 0.8}} for q in cases for f in (0.15, 0.325, 0.5, 0.675, 0.85)]
        if a.downdraft:
            km, dr, dw, dt = map(float, a.downdraft.split(","))
            cases = [{**q, "downdraft": {"offset": [1000 * km * ox, 1000 * km * oy], "radius": dr, "w_max": dw, "top": dt}} for q in cases for ox, oy in ((1, 0), (0, 1), (-1, 0), (0, -1))]
        got = []
        for q in cases:
            b["storm"] = q
            json.dump({"base": b, "x": ax, "y": ax, "z": {"start": zz, "stop": zz, "count": 1}, "members": 4}, open(sp, "w"))
            subprocess.run([CLI, "sweep", sp, "-o", mp, "-j", str(a.threads)], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            m = json.load(open(mp))
            got.append(np.array([np.nan if g is None else g for g in m["metrics"]["frac_reached_window"]["mean"]], float))
        v = np.mean(got, 0)
        gx, gy = np.meshgrid(m["x"], m["y"])
        keep = np.hypot(gx, gy).ravel() < REACH
        en = cells(*turn(gx.ravel()[keep], gy.ravel()[keep], e), v[keep])
        total_c.append(cm); total_e.append(en)
        lifts = np.hypot(X, Y) < 1000
        row = {"name": name, "deep_core_minutes": int(len(deep)), "peak": float(np.median(peak[deep])), "radius": float(np.median(rad)), "drift": drift.tolist(), "storm": {k: storm[k] for k in ("w_max", "updraft_radius", "top", "motion")},
               "cm1_within_1km": float(V[lifts].mean()), "engine_within_1km": float(np.nanmean(v[np.hypot(gx, gy).ravel() < 1000])), "cm1": cm.tolist(), "engine": en.tolist()}
        rows.append(row)
        print(f"{name}: {len(deep)} deep core-minutes, peak {row['peak']:.1f} m/s, radius {row['radius']:.0f} m, drift {np.round(drift, 1)}; within 1 km CM1 {100 * row['cm1_within_1km']:.0f} %, tempestates {100 * row['engine_within_1km']:.0f} %")
    if rows:
        C, E = np.array(total_c)[..., 0], np.array(total_e)[..., 0]
        print("\nmean over evenings, CM1 / tempestates, %")
        print("km          " + "  ".join(f"{s:>12}" for s in SIDES))
        for i, (lo, hi) in enumerate(zip(EDGES, EDGES[1:])):
            print(f"{lo / 1000:.1f} to {hi / 1000:.1f}  " + "  ".join(f"{100 * np.nanmean(C[:, i, s]):5.0f} /{100 * np.nanmean(E[:, i, s]):4.0f} " for s in range(4)))
        area = np.array([hi**2 - lo**2 for lo, hi in zip(EDGES, EDGES[1:])], float)[:, None] * np.ones((1, 4))
        d = np.nanmean(E, 0) - np.nanmean(C, 0)
        print(f"mean difference, by area: {100 * (d * area).sum() / area.sum():+.1f} points, size {100 * (abs(d) * area).sum() / area.sum():.1f}; inside 1 km {100 * (d[:2] * area[:2]).sum() / area[:2].sum():+.1f}, size {100 * (abs(d[:2]) * area[:2]).sum() / area[:2].sum():.1f}")
    json.dump(rows, open(os.path.join(a.out, "compare_evenings.json"), "w"), indent=1)


if __name__ == "__main__":
    main()
