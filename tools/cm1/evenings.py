#!/usr/bin/env python3
"""What the updrafts of several CM1 evenings look like, from their reduced.npz files.

Usage: evenings.py REDUCED.npz [...] [--from-s 0] [--json OUT]

Updraft cores are followed from minute to minute. Printed per evening and for all:

  life       minutes a core at cloud base stays above 3 m/s, and its strongest w aloft
  pulse      minutes between peaks of w 3 km above cloud base in cores that live 12 min
  lean       how far the axis moves sideways per metre of height (0 to 3 km above base),
             along the wind shear over the same layer, and across it
  downdraft  share of cores with one of at least 3 m/s within 3 km, at cloud base and 2 km
             above; how far, and on which side seen from the storm's motion and the inflow
"""

import argparse
import json
import os

import numpy as np

REACH = 1300.0  # m a core may move in a minute, in the storm's frame


def tracks(cores):
    """Core rows grouped into tracks: lists of row numbers, one per minute."""
    out, live = [], []
    for t in np.unique(cores[:, 0]):
        rows = np.nonzero(cores[:, 0] == t)[0]
        free = set(rows)
        nxt = []
        # Strongest first, so a weak neighbour cannot take a strong core's place.
        for tr in sorted(live, key=lambda q: -cores[q[-1], 3]):
            if t - cores[tr[-1], 0] > 61 or not free:
                continue
            at = cores[tr[-1], 1:3]
            if len(tr) > 1:
                at = at + (cores[tr[-1], 1:3] - cores[tr[-2], 1:3])
            cand = sorted(free)
            d = np.hypot(cores[cand, 1] - at[0], cores[cand, 2] - at[1])
            n = int(np.argmin(d))
            if d[n] <= REACH:
                tr.append(cand[n])
                free.discard(cand[n])
                nxt.append(tr)
        for r in sorted(free):
            tr = [r]
            out.append(tr)
            nxt.append(tr)
        live = nxt
    return out


def wind_at(env, z):
    return np.array([np.interp(z, env[:, 0], env[:, 1]), np.interp(z, env[:, 0], env[:, 2])])


def side(v, ref):
    """Angle of v from ref in degrees, positive to the left."""
    return np.degrees(np.arctan2(ref[0] * v[..., 1] - ref[1] * v[..., 0], ref[0] * v[..., 0] + ref[1] * v[..., 1]))


def one(path, from_s):
    z = np.load(path)
    c, d, env, base, mo = z["cores"], z["downs"], z["env"], float(z["base"]), z["motion"]
    h = z["axis_h"]
    ax = c[:, 4:].reshape(len(c), len(h), 3) if len(c) else np.zeros((0, len(h), 3))
    low = wind_at(env, base)
    inflow = mo - low  # from the updraft toward where the low air comes from
    shear = wind_at(env, base + 3000.0) - low
    r = {"name": os.path.basename(os.path.dirname(path)), "base_m": base, "inflow_m_s": float(np.hypot(*inflow)), "shear_s": float(np.hypot(*shear) / 3000.0)}
    r["inflow_side_deg"] = float(side(inflow, mo))
    tr = [t for t in tracks(c)] if len(c) else []
    age = np.zeros(len(c))
    for t in tr:
        age[t] = c[t, 0] - c[t[0], 0]
    peak = np.array([np.nanmax(np.append(ax[t][:, :, 2].ravel(), 0.0)) for t in tr])
    life = np.array([len(t) for t in tr])
    r["tracks"] = [(float(c[t[0], 0]), int(n), float(p)) for t, n, p in zip(tr, life, peak)]
    r["pulse_min"] = []
    r["pulse_low"] = []
    k3 = int(np.nonzero(h == 3000.0)[0][0])
    for t in tr:
        if len(t) < 12:
            continue
        s = np.nan_to_num(ax[t][:, k3, 2])
        s = np.convolve(s, [0.25, 0.5, 0.25], "same")
        pk = [i for i in range(1, len(s) - 1) if s[i] > s[i - 1] and s[i] >= s[i + 1] and s[i] >= 3.0]
        for a, b in zip(pk, pk[1:]):
            r["pulse_min"].append(b - a)
            r["pulse_low"].append(float(s[a : b + 1].min() / (0.5 * (s[a] + s[b]))))
    ok = (c[:, 0] >= from_s) & np.isfinite(ax[:, k3, 0]) if len(c) else np.zeros(0, bool)
    lean = (ax[ok][:, k3, :2] - ax[ok][:, 0, :2]) / 3000.0 if ok.any() else np.zeros((0, 2))
    e = shear / max(np.hypot(*shear), 1e-9)
    r["lean_along"] = (lean @ e).tolist()
    r["lean_across"] = (lean @ np.array([-e[1], e[0]])).tolist()
    r["downs"] = []
    for level in (-500.0, 0.0, 2000.0):
        # Cores whose axis reaches 2 km above cloud base, away from the edges.
        k2 = int(np.nonzero(h == 2000.0)[0][0])
        deep = [i for i in range(len(c)) if c[i, 0] >= from_s and np.isfinite(ax[i, k2, 0]) and max(abs(c[i, 1]), abs(c[i, 2])) < 15000]
        near = {int(q[1]): q for q in d if q[2] == level} if len(d) else {}
        for i in deep:
            q = near.get(i)
            v = q[3:5] if q is not None else None
            r["downs"].append((level, float(age[i]), float(ax[i, k2, 2]), float(np.hypot(*v)) if v is not None else None, float(side(v, mo)) if v is not None else None, float(side(v, inflow)) if v is not None else None, float(side(v, shear)) if v is not None else None, float(q[5]) if q is not None else None))
    return r


def quart(v):
    return "none" if not len(v) else "%.2f (%.2f to %.2f)" % tuple(np.percentile(v, [50, 25, 75]))


def quarter(angles):
    """Share within 45 degrees of ahead, left, behind and right of the reference."""
    a = np.asarray(angles, float)
    if not len(a):
        return "none"
    n = ((a + 45) // 90).astype(int) % 4
    return " ".join(f"{k} {100 * np.mean(n == i):.0f}" for i, k in enumerate(("toward", "left", "away", "right")))


def show(name, rs):
    tr = [t for r in rs for t in r["tracks"]]
    print(f"== {name}: {len(tr)} cores")
    if not tr:
        return
    t = np.array(tr)
    deep = t[t[:, 2] >= 8.0]
    print(f"  life of all cores, min {quart(t[:, 1])}; of the {len(deep)} above 8 m/s {quart(deep[:, 1])}; strongest w of those {quart(deep[:, 2])}")
    print(f"  pulse, min {quart([p for r in rs for p in r['pulse_min']])} n {sum(len(r['pulse_min']) for r in rs)}; lull/peak {quart([p for r in rs for p in r['pulse_low']])}")
    print(f"  lean along shear {quart([p for r in rs for p in r['lean_along']])}, across {quart([p for r in rs for p in r['lean_across']])}, n {sum(len(r['lean_along']) for r in rs)}")
    for level in (-500.0, 0.0, 2000.0):
        q = [x for r in rs for x in r["downs"] if x[0] == level]
        for lab, lo, hi in (("first 5 min", 0, 300), ("later", 300, 1e9)):
            s = [x for x in q if lo <= x[1] < hi]
            near = [x for x in s if x[3] is not None and x[3] <= 3000]
            if s:
                print(f"  downdraft {level:+5.0f} m, {lab}: {100 * len(near) / len(s):.0f} % of {len(s)} within 3 km; km {quart([x[3] / 1000 for x in near])}; w {quart([x[7] for x in near])}")
                print(f"     seen from motion: {quarter([x[4] for x in near])} | from inflow: {quarter([x[5] for x in near])} | from shear: {quarter([x[6] for x in near])}")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("files", nargs="+")
    ap.add_argument("--from-s", type=float, default=0.0)
    ap.add_argument("--json")
    a = ap.parse_args()
    rs = [one(f, a.from_s) for f in a.files]
    for r in rs:
        print(f"{r['name']}: base {r['base_m']:.0f} m, inflow {r['inflow_m_s']:.1f} m/s from {r['inflow_side_deg']:+.0f} deg, shear {r['shear_s']:.4f} 1/s")
        show(r["name"], [r])
    if len(rs) > 1:
        show("all", rs)
    if a.json:
        json.dump(rs, open(a.json, "w"))


if __name__ == "__main__":
    main()
