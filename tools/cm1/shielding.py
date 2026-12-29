#!/usr/bin/env python3
"""How much of the storm-relative wind blows through an updraft in CM1.

Follows every updraft core up and down from cloud base, level by level, and tracks it for
5 min either side to get its own motion c. U = (sounding wind) - c is the wind that would
cross a fixed column. Two things keep the core's air in it, and a prescribed upright column
has neither: the air does not take on the outside wind at once, and the core leans along the
path of its air. So the wind that really crosses the core is

    X = (air in the core) - c - w * lean

and the shielding is 1 - (sum of X.U) / (sum of U.U) over the cores. 0 is the wind blowing
through, 1 is none. The air is the w-weighted mean within R of the core's centre
(w = W exp(-r^2/R^2)), where the inflow averages out, and the lean is taken over 1 km.

The size of the sheltered area comes from rings around the core: the along-wind part of
(air - c), averaged over a ring, as a share of U. sim_core::flow diverts the wind with the
stream function U y (1 - s exp(-r^2/S^2)), whose ring average is 1 - s (1 - q) exp(-q),
q = (r/S)^2; the fit gives S in units of R.

Usage: shielding.py RUN_DIR CLOUD_BASE_M [--from-s 1500] [--to-s 3000] [--every-s 60]
The run needs winds once a minute: make_inputs.py ... --set tapfrq=60 --set output_u=1
--set output_v=1. Writes RUN_DIR/shielding.json.
"""

import argparse
import json
import os
import sys

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import analyze as an  # noqa: E402

MIN_CORE_M_S = 3.0
SPACING_M = 3000.0
# How far a core may lean between model levels, or move in a minute, m.
STEP_M = 1000.0
TRACK_S = 300.0
# The lean is taken over this many model levels either side.
LEAN_LEVELS = 2
# Below this storm-relative wind the ratio is noise.
MIN_WIND_M_S = 2.0
RINGS = np.arange(0.0, 4.01, 0.25)  # r / R


def peak(field, x, y, near, reach):
    """Strongest point of a level within `reach` of `near`, refined to the w-weighted
    centroid of the points above half of it. None at the domain's edge."""
    i0, i1 = np.searchsorted(x, [near[0] - reach, near[0] + reach])
    j0, j1 = np.searchsorted(y, [near[1] - reach, near[1] + reach])
    if i0 < 3 or j0 < 3 or i1 > len(x) - 3 or j1 > len(y) - 3:
        return None
    box = field[j0:j1, i0:i1]
    j, i = np.unravel_index(int(np.argmax(box)), box.shape)
    i, j = i + i0, j + j0
    top = float(field[j, i])
    b = field[j - 2 : j + 3, i - 2 : i + 3]
    m = np.where(b >= 0.5 * top, b, 0.0)
    if top <= 0 or m.sum() <= 0:
        return None
    xx, yy = np.meshgrid(x[i - 2 : i + 3], y[j - 2 : j + 3])
    return np.array([(m * xx).sum() / m.sum(), (m * yy).sum() / m.sum()]), top


def gaussian_radius(field, xx, yy, at, top):
    """R of w = W exp(-r^2/R^2) with the same area above W/2 within 3 km of the core."""
    dx = xx[0, 1] - xx[0, 0]
    near = np.hypot(xx - at[0], yy - at[1]) <= SPACING_M
    area = ((field >= 0.5 * top) & near).sum() * dx * dx
    return float(np.sqrt(area / (np.pi * np.log(2.0))))


def track(w, it, k, x, y, at, lag):
    """Core motion (m/s, in the domain) from its place `lag` outputs before and after."""
    ends = []
    for sign in (-1, 1):
        p = at
        for n in range(1, lag + 1):
            t = it + sign * n
            if not 0 <= t < w.shape[0]:
                return None
            hit = peak(w[t, k], x, y, p, STEP_M)
            if hit is None or hit[1] < 0.5 * MIN_CORE_M_S:
                return None
            p = hit[0]
        ends.append(p)
    return ends[1] - ends[0]


def cloud_base_cores(level, x, y, xx, yy):
    left = np.array(level)
    while True:
        j, i = np.unravel_index(int(np.argmax(left)), left.shape)
        if left[j, i] < MIN_CORE_M_S:
            return
        left[np.hypot(xx - x[i], yy - y[j]) <= SPACING_M] = -np.inf
        yield np.array([x[i], y[j]])


def ring_model(r, s, size):
    q = (r / size) ** 2
    return 1.0 - s * (1.0 - q) * np.exp(-q)


def fit(r, a, weight):
    best = None
    for size in np.arange(0.5, 6.01, 0.05):
        g = 1.0 - ring_model(r, 1.0, size)
        s = float((weight * g * (1.0 - a)).sum() / (weight * g * g).sum())
        err = float((weight * (a - 1.0 + s * g) ** 2).sum() / weight.sum())
        if best is None or err < best[0]:
            best = (err, s, float(size))
    return {"strength": round(best[1], 2), "size_over_R": round(best[2], 2), "rms": round(best[0] ** 0.5, 3)}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("run")
    ap.add_argument("cloud_base_m", type=float)
    ap.add_argument("--from-s", type=float, default=1500.0)
    ap.add_argument("--to-s", type=float, default=3000.0)
    ap.add_argument("--every-s", type=float, default=60.0)
    a = ap.parse_args()

    lat = json.load(open(os.path.join(a.run, "lattice.json")))
    tap = lat["tapfrq_s"]
    f = {}
    for name in "uvw":
        fields, ctl = an.read_grads(os.path.join(a.run, f"cm1out_{name}.ctl"))
        f[name] = fields[name]
    w = f["w"]
    x, y, zf = (an.axis(ctl[k]) * 1000 for k in ("xdef", "ydef", "zdef"))
    xx, yy = np.meshgrid(x, y)
    # CM1 writes the winds relative to the moving grid. The first output is the sounding.
    move = np.array(lat["storm_motion_m_s"])
    env = np.array([f[c][0].mean(axis=(1, 2)) for c in "uv"]) + move[:, None]
    nz = env.shape[1]
    zh = 0.5 * (zf[:nz] + zf[1 : nz + 1])
    snd = lat["sounding"]
    given = np.array([np.interp(zh, [s["z"] for s in snd], [s[c] for s in snd]) for c in "uv"])
    assert np.abs(env - given).max() < 1.0, "the first output is not the sounding"

    kb = int(np.argmin(abs(zf - a.cloud_base_m)))
    lag = int(round(TRACK_S / tap))
    rows = []
    for it in range(w.shape[0]):
        t = it * tap
        if not a.from_s <= t <= a.to_s or (t - a.from_s) % a.every_s:
            continue
        for start in cloud_base_cores(w[it, kb], x, y, xx, yy):
            found = {}
            for ks in (range(kb, w.shape[1] - 1), range(kb - 1, 1, -1)):
                at = start
                for k in ks:
                    hit = peak(w[it, k], x, y, at, STEP_M)
                    if hit is None or hit[1] < (MIN_CORE_M_S if k >= kb else 1.0):
                        break
                    found[k], at = hit, hit[0]
            for k, (at, top) in found.items():
                if k - LEAN_LEVELS not in found or k + LEAN_LEVELS not in found:
                    continue
                drift = track(w, it, k, x, y, at, lag)
                if drift is None:
                    continue
                c = drift / (2 * lag * tap) + move
                rel = 0.5 * (env[:, k - 1] + env[:, k]) - c
                speed = float(np.hypot(*rel))
                if speed < MIN_WIND_M_S:
                    continue
                # Winds at the w level: mean of the half levels either side, and of the
                # faces either side of each column.
                uu = 0.5 * (f["u"][it, k - 1] + f["u"][it, k])
                vv = 0.5 * (f["v"][it, k - 1] + f["v"][it, k])
                uu = 0.5 * (uu[:, :-1] + uu[:, 1:]) + move[0] - c[0]
                vv = 0.5 * (vv[:-1] + vv[1:]) + move[1] - c[1]
                big_r = gaussian_radius(w[it, k], xx, yy, at, top)
                r = np.hypot(xx - at[0], yy - at[1]) / big_r
                along = (uu * rel[0] + vv * rel[1]) / speed
                core = np.where(r <= 1.0, np.maximum(w[it, k], 0.0), 0.0)
                w_mean = float((core * w[it, k]).sum() / core.sum())
                lo, hi = found[k - LEAN_LEVELS][0], found[k + LEAN_LEVELS][0]
                lean = (hi - lo) / (zf[k + LEAN_LEVELS] - zf[k - LEAN_LEVELS])
                air = float((core * along).sum() / core.sum())
                rings = [float(along[m].mean()) if (m := (r >= a_) & (r < b_)).any() else np.nan
                         for a_, b_ in zip(RINGS[:-1], RINGS[1:])]
                rows.append({"t": t, "z": float(zf[k]), "w": top, "R": big_r, "U": speed, "c": c.tolist(), "ring": rings,
                             "air": air, "cross": air - w_mean * float(lean @ rel) / speed})

    mid = 0.5 * (RINGS[:-1] + RINGS[1:])

    def summary(sel):
        if len(sel) < 10:
            return {"levels_of_cores": len(sel)}
        u = np.array([r["U"] for r in sel])
        ring = np.array([r["ring"] for r in sel])
        ok = np.isfinite(ring)
        den = (ok * u[:, None] ** 2).sum(0)
        good = den > 0
        ratio = np.where(ok, ring * u[:, None], 0.0).sum(0)[good] / den[good]
        share = {}
        for name in ("air", "cross"):
            v = np.array([r[name] for r in sel])
            # Standard error over cores at one time: levels of one core are not independent.
            groups = {}
            for r, a_, b_ in zip(sel, v * u, u * u):
                g = groups.setdefault(r["t"], [0.0, 0.0])
                g[0] += a_
                g[1] += b_
            q = float((v * u).sum() / (u * u).sum())
            err = np.sqrt(sum((g[0] - q * g[1]) ** 2 for g in groups.values())) / (u * u).sum()
            share[name] = [round(q, 2), round(float(err), 2)]
        return {
            "levels_of_cores": len(sel),
            "median_wind_m_s": round(float(np.median(u)), 1),
            "median_w_m_s": round(float(np.median([r["w"] for r in sel])), 1),
            "median_R_m": round(float(np.median([r["R"] for r in sel]))),
            "air_share_of_wind": share["air"],
            "crossing_share_of_wind": share["cross"],
            "shielding": round(1.0 - share["cross"][0], 2),
            "ring_r_over_R": mid[good].tolist(),
            "ring_share_of_wind": [round(float(v), 2) for v in ratio],
            "fit": fit(mid[good], ratio, den[good] * mid[good]),
        }

    zb = a.cloud_base_m
    bands = [(-2500, -500), (-500, 500), (500, 1500), (1500, 3000), (3000, 5000), (5000, 8000)]
    out = {
        "times_s": [a.from_s, a.to_s],
        "all": summary(rows),
        "by_height_over_cloud_base_m": {f"{lo}..{hi}": summary([r for r in rows if lo <= r["z"] - zb < hi]) for lo, hi in bands},
        "by_updraft_m_s": {f"{lo}..{hi}": summary([r for r in rows if lo <= r["w"] < hi and r["z"] >= zb + 250]) for lo, hi in ((1, 5), (5, 10), (10, 20), (20, 60))},
        "by_updraft_over_wind": {f"{lo}..{hi}": summary([r for r in rows if lo <= r["w"] / r["U"] < hi and r["z"] >= zb + 250]) for lo, hi in ((0, 0.75), (0.75, 1.5), (1.5, 3), (3, 20))},
    }
    json.dump(out, open(os.path.join(a.run, "shielding.json"), "w"), indent=1)
    for name, group in [("all", {"all": out["all"]})] + [(k, out[k]) for k in out if k.startswith("by_")]:
        print(name)
        for k, s in group.items():
            print(f"  {k:>14}", {a: b for a, b in s.items() if not a.startswith("ring")})
            if "ring_share_of_wind" in s:
                print(" " * 17, s["ring_share_of_wind"])


if __name__ == "__main__":
    main()
