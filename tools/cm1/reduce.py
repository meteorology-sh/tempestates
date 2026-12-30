#!/usr/bin/env python3
"""Boil one CM1 evening down to what the comparison needs (a few tens of MB).

Usage: reduce.py RUN_DIR CLOUD_BASE_M [--from-min 21]
Writes RUN_DIR/reduced.npz:

  arrive_s, z_max_m   per parcel: seconds from release to its first minute in cloud inside
                      the seeding band (inf: never), and the highest it got
  px, py, pz, t_rel   where and when each parcel was let go
  storm               per minute: strongest w anywhere, its height, strongest w at cloud
                      base, cloud top, share of the domain with rain
  cores               one row per updraft core and minute: t, x, y, w at cloud base, then
                      x, y, w of its axis at every STEP_LEVEL m above cloud base (nan above
                      the core's top)
  downs               one row per core, minute and level: t, core row, height above cloud
                      base, x and y offset of the nearest downdraft, its w, and the core's w
                      and position there. A downdraft is a local minimum of at most -MIN_W.
  w                   w on six levels, once a minute, as 16-bit floats

A core is a local maximum of at least MIN_W, averaged over the 600 m above cloud base, 2 km or
more from a stronger one. Its axis is followed up, one model level at a time.
"""

import argparse
import json
import os
import sys

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import analyze as an  # noqa: E402

MIN_W = 3.0  # m/s, the threshold of the Houston radar study (mckeown2026drafts)
APART_M = 2000.0
STEP_LEVEL = 500.0
TOP_M = 8000.0
DOWN_LEVELS = np.arange(-500.0, 5001.0, 500.0)
DOWN_REACH_M = 6000.0


def local_max(f, reach):
    """Mask of cells that are the largest within `reach` cells either way."""
    out = np.ones(f.shape, bool)
    for dj in range(-reach, reach + 1):
        for di in range(-reach, reach + 1):
            if di or dj:
                out &= f >= np.roll(np.roll(f, dj, 0), di, 1)
    out[:3] = out[-3:] = False
    out[:, :3] = out[:, -3:] = False
    return out


def centre(f, j, i, x, y):
    """Weighted centre of the 5 x 5 cells above half of the peak."""
    b = f[j - 2 : j + 3, i - 2 : i + 3]
    m = np.where(b >= 0.5 * f[j, i], b, 0.0)
    s = m.sum()
    return float((m.sum(0) * x[i - 2 : i + 3]).sum() / s), float((m.sum(1) * y[j - 2 : j + 3]).sum() / s)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("run")
    ap.add_argument("base", type=float)
    ap.add_argument("--from-min", type=int, default=21)
    a = ap.parse_args()
    lat = json.load(open(os.path.join(a.run, "lattice.json")))
    cold, warm = lat["window_c"]
    par = np.loadtxt(os.path.join(a.run, "parcels.txt"), skiprows=1)

    p, _ = an.read_grads(os.path.join(a.run, "cm1out_parcel.ctl"))
    nt = p["mtime"].shape[0]
    arrive = np.full(len(par), np.inf)
    z_max = np.zeros(len(par))
    for it in range(nt):
        t = float(p["mtime"][it, 0, 0, 0])
        tc = p["t"][it, 0, 0] - 273.15
        cloud = p["qc"][it, 0, 0] + p["qi"][it, 0, 0] >= an.CLOUD_Q
        new = cloud & (tc >= cold) & (tc <= warm) & (t >= par[:, 3]) & ~np.isfinite(arrive)
        arrive[new] = t - par[new, 3]
        z_max = np.maximum(z_max, p["z"][it, 0, 0])

    w3, wc = an.read_grads(os.path.join(a.run, "cm1out_w.ctl"))
    s3, sc = an.read_grads(os.path.join(a.run, "cm1out_s.ctl"))
    w = w3["w"]
    x, y, zf = (an.axis(wc[k]) * 1000 for k in ("xdef", "ydef", "zdef"))
    zh = an.axis(sc["zdef"]) * 1000
    level = lambda h: int(np.clip(round((a.base + h) / (zf[1] - zf[0])), 1, len(zf) - 2))
    kb = slice(level(0.0), level(600.0) + 1)
    axis_h = np.arange(0.0, TOP_M + 1, STEP_LEVEL)
    keep = [level(h) for h in (0.0, 1000.0, 2000.0, 3000.0, 4000.0, 5000.0)]

    storm, cores, downs, saved = [], [], [], []
    for it in range(w.shape[0]):
        f = np.asarray(w[it])
        k, _, _ = np.unravel_index(int(np.argmax(f)), f.shape)
        wb = f[kb].mean(0)
        cond = (s3["qc"][it] + s3["qi"][it] >= an.CLOUD_Q).any(axis=(1, 2))
        top = float(zh[np.nonzero(cond)[0]].max()) if cond.any() else 0.0
        rain = float((s3["qr"][it, 0] > 1e-4).mean())
        storm.append((it * 60.0, float(f[k].max()), float(zf[k]), float(wb.max()), top, rain))
        saved.append(f[keep].astype(np.float16))
        if it < a.from_min:
            continue
        js, is_ = np.nonzero(local_max(wb, 2) & (wb >= MIN_W))
        found = []
        for n in np.argsort(-wb[js, is_]):
            j, i = js[n], is_[n]
            if all(np.hypot(x[i] - x[q], y[j] - y[r]) >= APART_M for r, q in found):
                found.append((j, i))
        mins = {}
        for h in DOWN_LEVELS:
            g = -f[level(h)]
            dj, di = np.nonzero(local_max(g, 1) & (g >= MIN_W))
            mins[h] = (x[di], y[dj], -g[dj, di])
        for j, i in found:
            row = [it * 60.0, *centre(wb, j, i, x, y), float(wb[j, i])]
            axis = {}
            jj, ii = j, i
            for kk in range(level(0.0), level(TOP_M) + 1):
                # One level is 200 m: the axis moves at most two cells.
                box = f[kk, jj - 2 : jj + 3, ii - 2 : ii + 3]
                if box.shape != (5, 5):
                    break
                m = np.unravel_index(int(np.argmax(box)), box.shape)
                jj, ii = jj - 2 + m[0], ii - 2 + m[1]
                if box[m] < MIN_W or min(jj, ii) < 3 or max(jj, ii) > len(x) - 4:
                    break
                axis[kk] = (*centre(f[kk], jj, ii, x, y), float(box[m]))
            for h in axis_h:
                row += axis.get(level(h), (np.nan,) * 3)
            for h in DOWN_LEVELS:
                q = axis.get(max(level(h), level(0.0)))
                mx, my, mw = mins[h]
                if q is None or not len(mx):
                    continue
                d = np.hypot(mx - q[0], my - q[1])
                n = int(np.argmin(d))
                if d[n] <= DOWN_REACH_M:
                    downs.append((it * 60.0, len(cores), h, mx[n] - q[0], my[n] - q[1], mw[n], q[2], q[0], q[1]))
            cores.append(row)

    np.savez_compressed(
        os.path.join(a.run, "reduced.npz"),
        arrive_s=arrive.astype(np.float32), z_max_m=z_max.astype(np.float32),
        px=par[:, 0].astype(np.float32), py=par[:, 1].astype(np.float32), pz=par[:, 2].astype(np.float32), t_rel=par[:, 3].astype(np.float32),
        storm=np.array(storm), cores=np.array(cores), downs=np.array(downs), axis_h=axis_h, w=np.array(saved),
        x=x, y=y, base=a.base, motion=lat["storm_motion_m_s"],
        env=np.array([(r["z"], r["u"], r["v"]) for r in lat["sounding"]]),
    )
    s = np.array(storm)
    print(os.path.basename(a.run.rstrip("/")), f"minutes {len(s)}, peak w {s[a.from_min:, 1].max() if len(s) > a.from_min else 0:.1f} m/s, top {s[:, 4].max():.0f} m, "
          f"core rows {len(cores)}, downdraft rows {len(downs)}, parcels delivering {np.isfinite(arrive).mean():.3f}")


if __name__ == "__main__":
    main()
