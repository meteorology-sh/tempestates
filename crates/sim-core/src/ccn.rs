//! Background CCN for the hygroscopic CCN increment (WP 6).
//!
//! The proposal accepts no CCN default without a Texas source. These are the airborne
//! averages of `roberts2026ccn` (ESCAPE, NRC Convair CV-580, research flight RF09 over
//! the Houston metropolitan area, 12 June 2022), Table 3: mean and 1-σ variability of CCN
//! at three supersaturations for each aerosol source region. They are one flight on one
//! day, so a config names the region it means and every output repeats the source.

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
    },
    BackgroundCcn {
        id: "rural-inland",
        label: "Rural Inland",
        n4: [1466.0, 201.0],
        ccn: [32.0, 389.0, 580.0],
        ccn_sd: [7.3, 16.0, 29.0],
    },
    BackgroundCcn {
        id: "houston-urban-core",
        label: "Houston Urban Core",
        n4: [4340.0, 1140.0],
        ccn: [51.0, 451.0, 735.0],
        ccn_sd: [11.0, 17.0, 53.0],
    },
    BackgroundCcn {
        id: "wpgs-1.5h",
        label: "WPGS (1.5 hr)",
        n4: [17850.0, 16630.0],
        ccn: [30.2, 1462.0, 7432.0],
        ccn_sd: [3.8, 1550.0, 7860.0],
    },
    BackgroundCcn {
        id: "wpgs-4.5h",
        label: "WPGS (4.5 hr)",
        n4: [12790.0, 4540.0],
        ccn: [60.0, 2466.0, 4145.0],
        ccn_sd: [11.0, 2180.0, 3270.0],
    },
    BackgroundCcn {
        id: "houston-ship-channel",
        label: "Houston Ship Channel",
        n4: [24130.0, 5830.0],
        ccn: [42.3, 788.0, 1922.0],
        ccn_sd: [8.9, 246.0, 562.0],
    },
];

pub fn find(id: &str) -> Option<&'static BackgroundCcn> {
    ROBERTS2026.iter().find(|b| b.id == id)
}
