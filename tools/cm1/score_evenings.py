#!/usr/bin/env python3
"""One line per variant of compare_evenings.py: how far tempestates is from CM1.

Usage: score_evenings.py [--json OUT] NAME=DIR [...]   (DIR holds compare_evenings.json)

miss is the mean over evenings of the difference, without sign, in the share delivered from
within 1 km of an updraft. All shares are in percent.
"""

import json
import sys

import numpy as np

EDGES = np.array([0, 500, 1000, 1500, 2000, 3000, 4000], float)
AREA = np.diff(EDGES**2)


def ring(cells, lo, hi):
    v = 100 * np.nanmean(np.array(cells)[..., 0], (0, 2))
    return float((v[lo:hi] * AREA[lo:hi]).sum() / AREA[lo:hi].sum())


def main():
    args = sys.argv[1:]
    out = args[args.index("--json") + 1] if "--json" in args else None
    res = {}
    for spec in (a for a in args if "=" in a):
        name, d = spec.split("=", 1)
        r = json.load(open(f"{d}/compare_evenings.json"))
        c = np.array([100 * q["cm1_within_1km"] for q in r])
        e = np.array([100 * q["engine_within_1km"] for q in r])
        res[name] = {"cm1": c.mean(), "tempestates": e.mean(), "miss": abs(c - e).mean(), "correlation": np.corrcoef(c, e)[0, 1],
                     "cm1_1_to_2_km": ring([q["cm1"] for q in r], 2, 4), "tempestates_1_to_2_km": ring([q["engine"] for q in r], 2, 4),
                     "cm1_2_to_4_km": ring([q["cm1"] for q in r], 4, 6), "tempestates_2_to_4_km": ring([q["engine"] for q in r], 4, 6)}
        res[name] = {k: round(float(v), 2) for k, v in res[name].items()}
        res[name]["evenings"] = {q["name"]: [round(float(x), 1), round(float(y), 1)] for q, x, y in zip(r, c, e)}
        print(f"{name:32}", " ".join(f"{k} {v}" for k, v in res[name].items() if k != "evenings"))
    if out:
        json.dump(res, open(out, "w"), indent=1)


if __name__ == "__main__":
    main()
