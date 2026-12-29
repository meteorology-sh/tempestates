#!/usr/bin/env python3
"""Updraft speed by height in the CM1 storm, against sim_core::flow::UpdraftProfile.

Takes every updraft core at cloud base (local maximum of at least 3 m/s, 3 km from a
stronger one) at each output time after the trigger is off, and reports:
- below cloud base, the mean w within 1.5 km of the core as a share of its cloud-base
  value, and the curvature c of the parabola q (1 + c - c q) that fits it (q is height over
  cloud base; 0 is a straight line, 1 has no slope left at cloud base);
- the core's cloud-base speed as a share of the strongest updraft above it, within 3 km.

Usage: profile.py RUN_DIR CLOUD_BASE_M [--from-s 1500] [--to-s 3000]
Writes RUN_DIR/profile.json.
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
NEAR_M = 1500.0


def cores(base, x, y, xx, yy):
    """Indices of the updraft cores in a cloud-base field, strongest first."""
    left = np.array(base)
    while True:
        j, i = np.unravel_index(int(np.argmax(left)), left.shape)
        if left[j, i] < MIN_CORE_M_S:
            return
        left[np.hypot(xx - x[i], yy - y[j]) <= SPACING_M] = -np.inf
        # A core at the edge of the domain has no full neighbourhood.
        if 4 <= i < len(x) - 4 and 4 <= j < len(y) - 4:
            yield j, i


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("run")
    ap.add_argument("cloud_base_m", type=float)
    ap.add_argument("--from-s", type=float, default=1500.0)
    ap.add_argument("--to-s", type=float, default=3000.0)
    a = ap.parse_args()

    fields, ctl = an.read_grads(os.path.join(a.run, "cm1out_w.ctl"))
    w = fields["w"]
    x, y, z = (an.axis(ctl[k]) * 1000 for k in ("xdef", "ydef", "zdef"))
    xx, yy = np.meshgrid(x, y)
    kb = int(np.argmin(abs(z - a.cloud_base_m)))
    q = z[: kb + 1] / z[kb]
    bend = q * (1 - q)

    shares, curvature, base_over_peak, speed = [], [], [], []
    for it in range(w.shape[0]):
        if not a.from_s <= it * 300.0 <= a.to_s:
            continue
        for j, i in cores(w[it, kb], x, y, xx, yy):
            r = np.hypot(xx - x[i], yy - y[j])
            below = np.array([w[it, k][r <= NEAR_M].mean() for k in range(kb + 1)])
            if below[-1] < 1:
                continue
            s = below / below[-1]
            shares.append(s)
            curvature.append(float(((s - q) * bend).sum() / (bend * bend).sum()))
            speed.append(float(w[it, kb, j, i]))
            aloft = max(float(w[it, k][r <= SPACING_M].max()) for k in range(kb, w.shape[1]))
            base_over_peak.append(speed[-1] / aloft)

    def quartiles(v):
        return [round(float(p), 2) for p in np.quantile(v, [0.25, 0.5, 0.75])]

    out = {
        "times_s": [a.from_s, a.to_s],
        "cores": len(speed),
        "cloud_base_level_m": round(float(z[kb]), 1),
        "height_over_cloud_base": [round(float(v), 3) for v in q],
        "median_share_of_cloud_base_speed": [round(float(v), 3) for v in np.median(shares, 0)],
        "curvature_quartiles": quartiles(curvature),
        "cloud_base_over_peak_quartiles": quartiles(base_over_peak),
    }
    json.dump(out, open(os.path.join(a.run, "profile.json"), "w"), indent=1)
    print(json.dumps(out, indent=1))


if __name__ == "__main__":
    main()
