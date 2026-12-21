#!/usr/bin/env python3
"""Rank release points in a CM1 run the way tempestates ranks them.

Reads RUN_DIR (lattice.json from make_inputs.py, CM1's GrADS output) and
writes RUN_DIR/ranking.json and prints a summary.

A flare at lattice point (x, y, z, release time T) is the set of parcels
released there at T + each burn offset. A parcel arrives in the window at
the first output time it is in cloud (qc + qi >= CLOUD_Q) with a temperature
inside the window, measured from its own release, as tempestates counts
arrival (sim.rs, t_window_first). The flare's half-delivery time is the
ceil(n/2)-th fastest parcel's arrival, as V1Summary.time_to_half_in_window_s.

The reference point of a release time is the strongest updraft on the
model level nearest the release level at T: what a pilot would find.
"""

import json
import math
import os
import sys

import numpy as np

CLOUD_Q = 1.0e-5  # kg/kg, cloud water + cloud ice
NEAR_BEST = 0.9  # as sweep.rs
IGNITION_W = 300 * 0.3048 / 60  # 300 ft/min (laroche2017texas), m/s


def read_ctl(path):
    ctl = {"vars": []}
    lines = open(path).read().splitlines()
    i = 0
    while i < len(lines):
        f = lines[i].split()
        if not f:
            i += 1
            continue
        key = f[0].lower()
        if key == "dset":
            ctl["dset"] = os.path.join(os.path.dirname(path), f[1].lstrip("^"))
        elif key in ("xdef", "ydef", "zdef"):
            ctl[key] = (int(f[1]), float(f[3]), float(f[4]))
        elif key == "tdef":
            ctl["tdef"] = int(f[1])
        elif key == "vars":
            for j in range(int(f[1])):
                g = lines[i + 1 + j].split()
                ctl["vars"].append((g[0], max(1, int(g[1]))))
            i += int(f[1])
        i += 1
    return ctl


def read_grads(ctl_path):
    """Return {var: array[t, z, y, x]} as views of one memmap."""
    c = read_ctl(ctl_path)
    nx, ny = c["xdef"][0], c["ydef"][0]
    per_t = sum(n for _, n in c["vars"]) * nx * ny
    raw = np.memmap(c["dset"], dtype="<f4", mode="r")
    nt = min(c["tdef"], raw.size // per_t)
    raw = raw[: nt * per_t].reshape(nt, per_t)
    out, off = {}, 0
    for name, nlev in c["vars"]:
        size = nlev * nx * ny
        out[name] = raw[:, off : off + size].reshape(nt, nlev, ny, nx)
        off += size
    return out, c


def axis(d):
    n, x0, dx = d
    return x0 + dx * np.arange(n)


def main(run):
    lat = json.load(open(os.path.join(run, "lattice.json")))
    offs = np.array(lat["offsets_m"])
    levels, releases, burn = lat["levels_m"], lat["releases_s"], lat["burn_s"]
    cold_c, warm_c = lat["window_c"]
    nside = len(offs)

    p, _ = read_grads(os.path.join(run, "cm1out_parcel.ctl"))
    ptime = p["mtime"][:, 0, 0, 0].astype(float)
    pt = p["t"][:, 0, 0, :] - 273.15
    cloud = (p["qc"][:, 0, 0, :] + p["qi"][:, 0, 0, :]) >= CLOUD_Q
    inwin = cloud & (pt >= cold_c) & (pt <= warm_c)
    npar = pt.shape[1]
    shape = (len(releases), len(burn), len(levels), nside, nside)
    assert npar == int(np.prod(shape)), (npar, shape)

    # First output time in the window, per parcel (inf when never).
    first = np.where(inwin.any(axis=0), ptime[np.argmax(inwin, axis=0)], np.inf)
    trel = np.repeat([[t0 + b for b in burn] for t0 in releases], len(levels) * nside * nside).reshape(-1)
    arrive = (first - trel).reshape(shape)
    reached_ever = cloud.any(axis=0).reshape(shape)

    w3, wc = read_grads(os.path.join(run, "cm1out_w.ctl"))
    xw, yw = axis(wc["xdef"]) * 1000, axis(wc["ydef"]) * 1000
    zf = axis(wc["zdef"]) * 1000
    tap = 300.0  # tapfrq in namelist.input
    w = w3["w"]
    # A second pass may write no scalars (the flow repeats the first pass).
    cond, zh = None, None
    if os.path.exists(os.path.join(run, "cm1out_s.ctl")):
        s3, sc = read_grads(os.path.join(run, "cm1out_s.ctl"))
        if "qc" in s3 and "qi" in s3:
            cond, zh = s3["qc"] + s3["qi"], axis(sc["zdef"]) * 1000

    storm = []
    for it in range(w.shape[0]):
        kb = int(np.argmin(abs(zf - levels[-1])))
        wb = w[it, kb]
        j, i = np.unravel_index(int(np.argmax(wb)), wb.shape)
        top = zh[np.nonzero((cond[it] >= CLOUD_Q).any(axis=(1, 2)))[0]] if cond is not None else np.array([])
        storm.append(
            {
                "t_s": it * tap,
                "w_max_m_s": float(w[it].max()),
                "z_w_max_m": float(zf[np.unravel_index(int(np.argmax(w[it])), w[it].shape)[0]]),
                "w_max_cloud_base_m_s": float(wb.max()),
                "cloud_base_w_max_xy_m": [float(xw[i]), float(yw[j])],
                "cloud_base_area_w_gt_1_km2": float((wb > 1.0).sum() * 0.25),
                "cloud_top_m": float(top.max()) if top.size else None,
            }
        )

    half = math.ceil(len(burn) / 2)
    results = []
    centres = lat.get("centres_m", [(0.0, 0.0)] * len(releases))
    for ir, t0 in enumerate(releases):
        it = int(round(t0 / tap))
        cx, cy = centres[ir]
        px, py = cx + offs, cy + offs
        for il, z in enumerate(levels):
            kz = int(np.argmin(abs(zf - z)))
            wl = w[it, kz]
            j, i = np.unravel_index(int(np.argmax(wl)), wl.shape)
            level_max = (float(xw[i]), float(yw[j]), float(wl.max()))
            if "centres_m" in lat:
                # Second pass: the lattice centre is the cloud-base maximum; use it at
                # every level, so all levels share one reference.
                ref = (float(cx), float(cy))
                ii, jj = int(np.abs(xw - cx).argmin()), int(np.abs(yw - cy).argmin())
                ref_w = float(wl[jj, ii])
            else:
                ref, ref_w = (float(xw[i]), float(yw[j])), float(wl.max())
            a = np.sort(arrive[ir, :, il], axis=0)  # [burn, y, x]
            t_half = a[half - 1]
            # Felt updraft at each lattice point (nearest grid column).
            ix = np.abs(xw[None, :] - px[:, None]).argmin(axis=1)
            iy = np.abs(yw[None, :] - py[:, None]).argmin(axis=1)
            felt = wl[np.ix_(iy, ix)]
            ok = np.isfinite(t_half)
            pts = []
            for jy in range(nside):
                for jx in range(nside):
                    pts.append(
                        {
                            "x_m": float(px[jx]),
                            "y_m": float(py[jy]),
                            "dx_ref_m": float(px[jx] - ref[0]),
                            "dy_ref_m": float(py[jy] - ref[1]),
                            "t_half_s": float(t_half[jy, jx]) if ok[jy, jx] else None,
                            "frac_window": float(np.isfinite(arrive[ir, :, il, jy, jx]).mean()),
                            "frac_cloud": float(reached_ever[ir, :, il, jy, jx].mean()),
                            "w_felt_m_s": float(felt[jy, jx]),
                        }
                    )
            entry = {"release_s": t0, "level_m": z, "w_level_m": float(zf[kz]), "ref_xy_m": ref, "ref_w_m_s": ref_w,
                     "level_max_xyw": level_max}
            if ok.any():
                best = float(t_half[ok].min())
                jb, ib = np.unravel_index(int(np.argmin(np.where(ok, t_half, np.inf))), t_half.shape)
                near = ok & (t_half <= best / NEAR_BEST)
                entry.update(
                    best_t_half_s=best,
                    best_xy_m=[float(px[ib]), float(py[jb])],
                    best_offset_from_ref_m=[float(px[ib] - ref[0]), float(py[jb] - ref[1])],
                    best_w_felt_m_s=float(felt[jb, ib]),
                    n_delivering=int(ok.sum()),
                    n_near_best=int(near.sum()),
                    near_best_w_felt_m_s=[float(felt[near].min()), float(felt[near].max())],
                )
            # The pilot rule: release in the strongest updraft.
            jr, irx = int(np.argmin(abs(py - ref[1]))), int(np.argmin(abs(px - ref[0])))
            entry["ref_inside_lattice"] = bool(px[0] <= ref[0] <= px[-1] and py[0] <= ref[1] <= py[-1])
            entry["at_ref_t_half_s"] = float(t_half[jr, irx]) if ok[jr, irx] else None
            # Delivery among points where the felt updraft meets the ignition rule.
            strong = felt >= IGNITION_W
            entry["share_delivering_where_w_ge_ignition"] = float(ok[strong].mean()) if strong.any() else None
            entry["share_delivering_where_w_lt_ignition"] = float(ok[~strong].mean()) if (~strong).any() else None
            entry["points"] = pts
            results.append(entry)

    out = {"lattice": {k: lat.get(k) for k in ("example", "levels_m", "releases_s", "centres_m", "burn_s", "storm_motion_m_s", "window_c")},
           "cloud_q_kg_kg": CLOUD_Q, "storm": storm, "releases": results}
    json.dump(out, open(os.path.join(run, "ranking.json"), "w"), indent=1)

    print(" t(min) wmax(m/s) z(km) w_base cb_area(km2) top(km)")
    for s in storm:
        print(f"{s['t_s']/60:6.0f} {s['w_max_m_s']:8.1f} {s['z_w_max_m']/1000:5.1f} {s['w_max_cloud_base_m_s']:6.1f} {s['cloud_base_area_w_gt_1_km2']:8.1f} "
              f"{(s['cloud_top_m'] or 0)/1000:6.1f}  base-max at {s['cloud_base_w_max_xy_m']}")
    for e in results:
        line = f"T={e['release_s']/60:.0f} min z={e['level_m']:.0f}: ref w {e['ref_w_m_s']:.1f} at {e['ref_xy_m']}"
        if "best_t_half_s" in e:
            line += (f"; best {e['best_t_half_s']/60:.1f} min at offset {e['best_offset_from_ref_m']} (felt w {e['best_w_felt_m_s']:.1f});"
                     f" {e['n_delivering']} deliver, {e['n_near_best']} near-best; at ref "
                     f"{'none' if e['at_ref_t_half_s'] is None else round(e['at_ref_t_half_s']/60, 1)}")
        else:
            line += "; no point delivers half"
        print(line)


if __name__ == "__main__":
    main(sys.argv[1])
