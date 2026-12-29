#!/usr/bin/env python3
"""Rank the same release lattice in tempestates, with its storm matched to CM1.

For one release time of a second-pass run (lattice centred on CM1's strongest
cloud-base updraft), build a tempestates sweep whose prescribed updraft has
CM1's cloud-base updraft speed, equivalent radius, cloud top, and motion,
run it, and compare the two rankings point for point.

Also counts, for both, how many points deliver by their distance from the updraft, on the
side the storm-relative wind comes from and on the other: a wind that blows the agent out
of the updraft empties the far side first.

Usage: compare.py RUN_DIR RELEASE_INDEX EXAMPLE.json OUT_DIR [--first-pass DIR]
       [--top M] [--sim-cli PATH] [--particles 1000]
Writes OUT_DIR/spec.json, OUT_DIR/map.json, OUT_DIR/compare.json.
"""

import argparse
import copy
import json
import math
import os
import subprocess

import sys

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import analyze as an  # noqa: E402


def ranks(v):
    order = np.argsort(v, kind="stable")
    r = np.empty(len(v))
    r[order] = np.arange(len(v))
    # Average ties.
    for val in np.unique(v):
        idx = np.nonzero(v == val)[0]
        if len(idx) > 1:
            r[idx] = r[idx].mean()
    return r


def spearman(a, b):
    if len(a) < 3:
        return None
    ra, rb = ranks(np.asarray(a)), ranks(np.asarray(b))
    if ra.std() == 0 or rb.std() == 0:
        return None
    return float(np.corrcoef(ra, rb)[0, 1])


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("run")
    ap.add_argument("release", type=int)
    ap.add_argument("example")
    ap.add_argument("out")
    ap.add_argument("--first-pass", default=None, help="run with scalar output, for the cloud top")
    ap.add_argument("--top", type=float, default=None, help="storm top, m, for a run without scalar output")
    ap.add_argument("--sim-cli", default=os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "target", "release", "tempestates"))
    ap.add_argument("--particles", type=int, default=1000)
    ap.add_argument("--threads", type=int, default=4)
    a = ap.parse_args()

    lat = json.load(open(os.path.join(a.run, "lattice.json")))
    rk = json.load(open(os.path.join(a.run, "ranking.json")))
    t0 = lat["releases_s"][a.release]
    cx, cy = lat["centres_m"][a.release]
    offs = np.array(lat["offsets_m"])
    levels = lat["levels_m"]
    zb = levels[-1]

    # CM1 storm at the release time, from the w output.
    w3, wc = an.read_grads(os.path.join(a.run, "cm1out_w.ctl"))
    xw, yw = an.axis(wc["xdef"]) * 1000, an.axis(wc["ydef"]) * 1000
    zf = an.axis(wc["zdef"]) * 1000
    tap = lat.get("tapfrq_s", 300.0)
    it = int(round(t0 / tap))
    kb = int(np.argmin(abs(zf - zb)))
    wb = w3["w"][it, kb]
    j, i = np.unravel_index(int(np.argmax(wb)), wb.shape)
    w_base = float(wb[j, i])
    # Equivalent radius of the updraft around the maximum: area where w > 1 m/s
    # within 6 km of it. For w = W exp(-r^2/R^2), that area is pi R^2 ln W.
    X, Y = np.meshgrid(xw, yw)
    near = np.hypot(X - xw[i], Y - yw[j]) <= 6000.0
    area = float(((wb > 1.0) & near).sum()) * (xw[1] - xw[0]) * (yw[1] - yw[0])
    radius = math.sqrt(area / (math.pi * math.log(w_base))) if w_base > 1 else None

    def centroid(k, around):
        # w-weighted centroid of w > 3 m/s at cloud base within 5 km of `around`.
        k = min(max(k, 0), w3["w"].shape[0] - 1)
        b = w3["w"][k, kb]
        m = (b > 3.0) & (np.hypot(X - around[0], Y - around[1]) <= 5000.0)
        return np.array([(X[m] * b[m]).sum(), (Y[m] * b[m]).sum()]) / b[m].sum()

    # Cell motion: the base updraft's centroid tracked from 5 min before the
    # release to 5 min after, plus the domain motion.
    lag = int(round(300.0 / tap))
    c0 = centroid(it - lag, (xw[i], yw[j]))
    c1 = centroid(it, c0)
    c2 = centroid(it + lag, c1)
    drift = (c2 - c0) / (2 * lag * tap)
    motion = (np.array(lat["storm_motion_m_s"]) + drift).tolist()

    top = a.top
    fp = a.first_pass or a.run
    rk_fp = json.load(open(os.path.join(fp, "ranking.json")))
    for s in rk_fp["storm"]:
        if top is None and abs(s["t_s"] - t0) < 1:
            top = s["cloud_top_m"]

    ex = json.load(open(a.example))
    base = copy.deepcopy(ex)
    # The profile of sim_core::flow::UpdraftProfile has half its peak at cloud base,
    # which is the lattice's top level.
    w_max = w_base / 0.5
    base["storm"].update(
        {"center": [0.0, 0.0], "w_max": round(w_max, 3), "updraft_radius": round(radius, 1), "top": round(top, 1), "motion": [round(m, 3) for m in motion]}
    )
    base["source"].update({"burn_duration": 60, "platform_velocity": [round(m, 3) for m in motion] + [0.0]})
    base["particles"] = a.particles
    base["duration"] = 1800.0
    # The sweep's grid is relative to the updraft. A second pass is centred on it already.
    ox, oy = float(xw[i]) - cx, float(yw[j]) - cy
    spec = {
        "base": base,
        "x": {"start": float(offs[0]) - ox, "stop": float(offs[-1]) - ox, "count": len(offs)},
        "y": {"start": float(offs[0]) - oy, "stop": float(offs[-1]) - oy, "count": len(offs)},
        "z": {"start": levels[0], "stop": levels[-1], "count": len(levels)},
        "members": 1,
    }
    os.makedirs(a.out, exist_ok=True)
    sp, mp = os.path.join(a.out, "spec.json"), os.path.join(a.out, "map.json")
    json.dump(spec, open(sp, "w"), indent=1)
    subprocess.run([a.sim_cli, "sweep", sp, "-o", mp, "-j", str(a.threads)], check=True)
    m = json.load(open(mp))
    tt = m["member_values"]["time_to_half_in_window_s"]
    n = len(offs)

    # CM1 values for this release, relative to the lattice centre.
    cm1 = {}
    for e in rk["releases"]:
        if e["release_s"] == t0:
            for p in e["points"]:
                cm1[(round(p["x_m"] - cx), round(p["y_m"] - cy), e["level_m"])] = p
    out = {"release_s": t0, "centre_m": [cx, cy], "cm1_storm": {"w_cloud_base_m_s": w_base, "equivalent_radius_m": radius, "cloud_top_m": top,
           "motion_m_s": motion, "area_w_gt_1_km2": area / 1e6}, "tempestates_storm": base["storm"], "levels": []}
    PX, PY = np.meshgrid(offs - ox, offs - oy)
    dist = np.hypot(PX, PY) / radius
    for iz, z in enumerate(levels):
        A, B, both_a, both_b = [], [], [], []
        best_c = best_t = None
        for iy in range(n):
            for ix in range(n):
                k = (round(offs[ix]), round(offs[iy]), z)
                c = cm1[k]["t_half_s"]
                t = tt[iz * n * n + iy * n + ix][0]
                A.append(c)
                B.append(t)
                if c is not None and (best_c is None or c < best_c[0]):
                    best_c = (c, offs[ix], offs[iy])
                if t is not None and (best_t is None or t < best_t[0]):
                    best_t = (t, offs[ix], offs[iy])
                if c is not None and t is not None:
                    both_a.append(c)
                    both_b.append(t)
        dc = {i for i, v in enumerate(A) if v is not None}
        dt = {i for i, v in enumerate(B) if v is not None}
        nb_c = {i for i in dc if A[i] <= best_c[0] / an.NEAR_BEST} if best_c else set()
        nb_t = {i for i in dt if B[i] <= best_t[0] / an.NEAR_BEST} if best_t else set()
        rel = np.array([np.interp(z, [s["z"] for s in lat["sounding"]], [s[c] for s in lat["sounding"]]) for c in "uv"]) - motion
        near_side = PX * rel[0] + PY * rel[1] < 0
        by_distance = []
        for lo, hi in ((0, 0.5), (0.5, 1), (1, 1.5), (1.5, 2), (2, 3)):
            for side, m in (("wind side", near_side), ("far side", ~near_side)):
                m = m & (dist >= lo) & (dist < hi)
                if m.any():
                    got = [float(np.mean([v is not None for v, q in zip(V, m.ravel()) if q])) for V in (A, B)]
                    by_distance.append({"r_over_R": [lo, hi], "side": side, "points": int(m.sum()),
                                        "cm1": round(got[0], 2), "tempestates": round(got[1], 2)})
        out["levels"].append(
            {
                "by_distance": by_distance,
                "level_m": z,
                "cm1_best": None if best_c is None else {"t_half_s": best_c[0], "offset_m": [best_c[1], best_c[2]]},
                "tempestates_best": None if best_t is None else {"t_half_s": best_t[0], "offset_m": [best_t[1], best_t[2]]},
                "best_distance_m": None if (best_c is None or best_t is None) else float(math.hypot(best_c[1] - best_t[1], best_c[2] - best_t[2])),
                "n_deliver_cm1": len(dc),
                "n_deliver_tempestates": len(dt),
                "n_deliver_both": len(dc & dt),
                "spearman_t_half_where_both": spearman(both_a, both_b),
                "n_near_best_cm1": len(nb_c),
                "n_near_best_tempestates": len(nb_t),
                "near_best_overlap": len(nb_c & nb_t),
            }
        )
    json.dump(out, open(os.path.join(a.out, "compare.json"), "w"), indent=1)
    s = out["cm1_storm"]
    print(f"T={t0/60:.0f} min: CM1 base w {s['w_cloud_base_m_s']:.1f} m/s, R_eq {s['equivalent_radius_m']:.0f} m, top {s['cloud_top_m']:.0f} m, motion {[round(v,1) for v in s['motion_m_s']]}")
    for L in out["levels"]:
        print(json.dumps({k: v for k, v in L.items() if k != "by_distance"}))
        for b in L["by_distance"]:
            print("   ", b)


if __name__ == "__main__":
    main()
