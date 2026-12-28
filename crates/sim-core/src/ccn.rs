//! Background CCN for the hygroscopic CCN increment (WP 6).
//!
//! The plan accepts no CCN default without a Texas source. These are the airborne
//! averages of `roberts2026ccn` (ESCAPE, NRC Convair CV-580, research flight RF09 over
//! the Houston metropolitan area, 12 June 2022), Table 3: mean and 1-σ variability of CCN
//! at three supersaturations for each aerosol source region. They are one flight on one
//! day, so a config names the region it means and every output repeats the source.

use crate::droplet::{kappa_from_critical, Kappa, Mode, Population};

/// Temperature at which `petters2007kappa` defines κ from a critical supersaturation, K.
const KAPPA_T_K: f64 = 298.15;

/// Limits of κ outside the measured sizes, `roberts2026ccn` Section 4.2: organic below about
/// 30 nm, sea salt from about 200 nm. Dry diameter, µm, and κ.
const KAPPA_ORGANIC: (f64, f64) = (0.030, 0.16);
const KAPPA_SEA_SALT: (f64, f64) = (0.200, 1.2);

/// Supersaturations of the CCN columns, %.
pub const SUPERSATURATION_PCT: [f64; 3] = [0.04, 0.4, 0.8];

pub const SOURCE: &str = "roberts2026ccn Table 3: ESCAPE RF09 (12 June 2022), CV-580 \
                          averages and 1-sigma variability over the source-region transects";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BackgroundCcn {
    /// Id used in the config's `background_ccn`.
    pub id: &'static str,
    /// Row label in the source table.
    pub label: &'static str,
    /// Total particles larger than 4 nm, cm⁻³: mean and 1 σ.
    pub n4: [f64; 2],
    /// CCN at [`SUPERSATURATION_PCT`], cm⁻³: mean.
    pub ccn: [f64; 3],
    /// CCN at [`SUPERSATURATION_PCT`], cm⁻³: 1 σ.
    pub ccn_sd: [f64; 3],
    /// Fitted lognormal modes, `roberts2026ccn` Table 4: number, cm⁻³; median dry
    /// diameter, µm; geometric standard deviation.
    pub modes: [[f64; 3]; 3],
}

impl BackgroundCcn {
    /// The fitted size distribution with κ by size, from Tables 3 and 4 together, as the
    /// paper does it: the dry diameter that just activates at a supersaturation is the one
    /// with as many larger particles as the CCN measured there, and κ follows from
    /// `petters2007kappa` Eq. 10. The population therefore returns the measured CCN. Outside
    /// the measured sizes κ goes to the paper's limits.
    pub fn population(&self) -> Population {
        let modes: Vec<Mode> = self
            .modes
            .iter()
            .map(|&[n, d, sg]| Mode {
                n_per_cm3: n,
                d_um: d,
                ln_sigma: libm::log(sg),
            })
            .collect();
        let mut points: Vec<(f64, f64)> = SUPERSATURATION_PCT
            .iter()
            .zip(self.ccn)
            .map(|(&s, n)| {
                let d = diameter_with_n_larger(&modes, n);
                (d, kappa_from_critical(d, s, KAPPA_T_K))
            })
            .collect();
        points.push(KAPPA_ORGANIC);
        points.insert(0, KAPPA_SEA_SALT);
        points.reverse();
        Population {
            modes,
            kappa: Kappa(points),
        }
    }
}

/// Dry diameter, µm, with `n` particles per cm³ larger than it.
fn diameter_with_n_larger(modes: &[Mode], n: f64) -> f64 {
    let (mut lo, mut hi) = (libm::log(1e-3), libm::log(1e2));
    for _ in 0..60 {
        let mid = 0.5 * (lo + hi);
        let larger: f64 = modes.iter().map(|m| m.n_larger_than(libm::exp(mid))).sum();
        if larger > n {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    libm::exp(0.5 * (lo + hi))
}

/// `roberts2026ccn` Table 3, in its row order. The table lists CCN0.8, CCN0.4, CCN0.04;
/// here they are reordered to increasing supersaturation.
pub const ROBERTS2026: &[BackgroundCcn] = &[
    BackgroundCcn {
        id: "gulf-marine",
        label: "Marine (Gulf of Mexico)",
        n4: [621.0, 16.0],
        ccn: [29.9, 339.0, 485.0],
        ccn_sd: [4.0, 26.0, 16.0],
        modes: [
            [497.0, 0.044, 1.225],
            [99.0, 0.145, 1.475],
            [3.9, 0.51, 1.45],
        ],
    },
    BackgroundCcn {
        id: "rural-inland",
        label: "Rural Inland",
        n4: [1466.0, 201.0],
        ccn: [32.0, 389.0, 580.0],
        ccn_sd: [7.3, 16.0, 29.0],
        modes: [
            [1390.0, 0.035, 1.325],
            [113.0, 0.133, 1.55],
            [2.5, 0.5, 1.45],
        ],
    },
    BackgroundCcn {
        id: "houston-urban-core",
        label: "Houston Urban Core",
        n4: [4340.0, 1140.0],
        ccn: [51.0, 451.0, 735.0],
        ccn_sd: [11.0, 17.0, 53.0],
        modes: [[3810.0, 0.026, 1.5], [119.0, 0.157, 1.5], [2.3, 0.5, 1.425]],
    },
    BackgroundCcn {
        id: "wpgs-1.5h",
        label: "WPGS (1.5 hr)",
        n4: [17850.0, 16630.0],
        ccn: [30.2, 1462.0, 7432.0],
        ccn_sd: [3.8, 1550.0, 7860.0],
        modes: [
            [16060.0, 0.032, 1.275],
            [131.0, 0.124, 1.575],
            [3.9, 0.5, 1.475],
        ],
    },
    BackgroundCcn {
        id: "wpgs-4.5h",
        label: "WPGS (4.5 hr)",
        n4: [12790.0, 4540.0],
        ccn: [60.0, 2466.0, 4145.0],
        ccn_sd: [11.0, 2180.0, 3270.0],
        modes: [
            [11770.0, 0.032, 1.475],
            [122.0, 0.169, 1.45],
            [1.4, 0.57, 1.325],
        ],
    },
    BackgroundCcn {
        id: "houston-ship-channel",
        label: "Houston Ship Channel",
        n4: [24130.0, 5830.0],
        ccn: [42.3, 788.0, 1922.0],
        ccn_sd: [8.9, 246.0, 562.0],
        modes: [
            [21720.0, 0.02, 1.525],
            [198.0, 0.121, 1.6],
            [3.3, 0.53, 1.375],
        ],
    },
];

pub fn find(id: &str) -> Option<&'static BackgroundCcn> {
    ROBERTS2026.iter().find(|b| b.id == id)
}
