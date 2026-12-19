#!/usr/bin/env python3
"""Print the Weisman and Klemp (1982) analytic sounding as tempestates `thermo.sounding` levels.

    theta(z) = theta0 + (theta_tr - theta0) (z / z_tr)^(5/4)        z <= z_tr
             = theta_tr exp(g (z - z_tr) / (cp T_tr))                z >  z_tr
    RH(z)    = 1 - 0.75 (z / z_tr)^(5/4)                            z <= z_tr
             = 0.25                                                  z >  z_tr
    q_v      = min(RH q_sat, q_v0)

theta0 = 300 K, theta_tr = 343 K, z_tr = 12 km, T_tr = 213 K, q_v0 = 14 g/kg by default.

These constants are written from memory of the paper and of its common use as an
idealized-storm benchmark. Weisman and Klemp (1982) is not yet in Oracle (proposal
section 11): verify the constants against the full text before citing a result that
depends on them.

Usage: scripts/wk82_sounding.py [--qv0 G_PER_KG] [--top M] [--step M] [--p0 HPA]
Standard library only.
"""

import argparse
import json
import math

RD, RV, CPD, G = 287.04, 461.5, 1005.7, 9.80665
EPS = RD / RV
KAPPA = RD / CPD


def e_sat(t_c):
    """Saturation vapour pressure over water, hPa (Bolton 1980), matching sim-core."""
    return 6.112 * math.exp(17.67 * t_c / (t_c + 243.5))


def dew_point(e_hpa):
    x = math.log(e_hpa / 6.112)
    return 243.5 * x / (17.67 - x)


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--qv0", type=float, default=14.0, help="boundary-layer cap, g/kg")
    ap.add_argument("--top", type=float, default=15000.0, help="highest level, m")
    ap.add_argument("--step", type=float, default=500.0, help="level spacing, m")
    ap.add_argument("--p0", type=float, default=1000.0, help="surface pressure, hPa")
    a = ap.parse_args()

    theta0, theta_tr, z_tr, t_tr = 300.0, 343.0, 12000.0, 213.0
    qv0 = a.qv0 / 1000.0

    def theta(z):
        if z <= z_tr:
            return theta0 + (theta_tr - theta0) * (z / z_tr) ** 1.25
        return theta_tr * math.exp(G * (z - z_tr) / (CPD * t_tr))

    def rh(z):
        return 1.0 - 0.75 * (z / z_tr) ** 1.25 if z <= z_tr else 0.25

    def state(z, p):
        t = theta(z) * (p / 1000.0) ** KAPPA
        es = e_sat(t - 273.15)
        qv = min(rh(z) * EPS * es / (p - es), qv0)
        return t, qv

    # Hydrostatic integration of the Exner function with a fine internal step.
    levels, p, z, dz = [], a.p0, 0.0, 10.0
    out_z = 0.0
    while out_z <= a.top + 1e-6:
        while z < out_z - 1e-9:
            t, qv = state(z, p)
            thv = theta(z) * (1.0 + qv / EPS) / (1.0 + qv)
            pi = (p / 1000.0) ** KAPPA - G * dz / (CPD * thv)
            p = 1000.0 * pi ** (1.0 / KAPPA)
            z += dz
        t, qv = state(out_z, p)
        e = qv * p / (EPS + qv)
        levels.append(
            {"z": round(out_z, 1), "t_c": round(t - 273.15, 2), "td_c": round(dew_point(e), 2)}
        )
        out_z += a.step
    print(json.dumps(levels))


if __name__ == "__main__":
    main()
