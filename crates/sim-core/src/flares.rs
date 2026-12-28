//! Flare types (plan WP 5): per-flare numbers from the literature, used as inputs.
//!
//! A configuration names a flare with `source.flare`. Validation then checks the release
//! against the catalogue entry: the agent matches, `mass_g` is a whole number of flares,
//! and `burn_duration` fits one flare's burn (simultaneous) or several (in sequence).
//! Where an entry gives a particle number per gram, the run reports number
//! concentrations. Every number here is from the cited full text in Oracle; a field the
//! source does not give is `None`, not a guess.

use serde::Serialize;

use crate::config::Agent;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct FlareType {
    /// Catalogue id used in `source.flare`.
    pub id: &'static str,
    pub label: &'static str,
    pub agent: Agent,
    /// Material burned by one flare, g.
    pub mass_g: f64,
    /// Burn time of one flare, s, as a range. `None` when the source gives none.
    pub burn_s: Option<[f64; 2]>,
    /// Share of the mass that is ice-active (glaciogenic flares), as the source words it.
    pub active_mass_fraction: Option<f64>,
    /// Silver iodide in one flare, g, where the source gives the AgI content itself.
    pub agi_g: Option<f64>,
    /// Aerosol particles produced per gram burned.
    pub particles_per_g: Option<f64>,
    /// Share of those particles larger than 1 µm diameter.
    pub frac_larger_than_1um: Option<f64>,
    /// Share larger than 2 µm diameter (giant CCN in `rosenfeld2010hygroscopic`).
    pub frac_larger_than_2um: Option<f64>,
    /// Whether the ICE cloud-chamber yield (`thermo::agi::ICE_YIELD_TABLE`) was measured
    /// on this formulation.
    pub ice_yield_formulation: bool,
    /// Where each number comes from.
    pub source: &'static str,
}

/// The catalogue.
pub const FLARES: &[FlareType] = &[
    FlareType {
        id: "zeus-mk2",
        label: "Zeus MK2 burn-in-place (Cloud Seeding Technologies)",
        agent: Agent::Agi,
        mass_g: 200.0,
        burn_s: Some([300.0, 360.0]),
        active_mass_fraction: Some(0.1),
        agi_g: None,
        particles_per_g: None,
        frac_larger_than_1um: None,
        frac_larger_than_2um: None,
        ice_yield_formulation: false,
        source: "miller2024uav: 200 g of material, around 20 g ice-active, burns for 5-6 min; \
                 henneberger2023seeding: 200 g, approximately 10% ice-active, 5-6 min",
    },
    FlareType {
        id: "ice-bip-150",
        label: "ICE 150 g burn-in-place glaciogenic pyrotechnic (Ice Crystal Engineering)",
        agent: Agent::Agi,
        mass_g: 150.0,
        burn_s: Some([180.0, 270.0]),
        active_mass_fraction: None,
        agi_g: Some(16.2),
        particles_per_g: None,
        frac_larger_than_1um: None,
        frac_larger_than_2um: None,
        ice_yield_formulation: true,
        source: "gilbert2016alberta: 150 gram glaciogenic pyrotechnics burned on the wings; \
                 ice-nucleus yield per gram in its Table 2 (DeMott 1999). \
                 slocounty2020cloudseeding: the ICE 150 g flare burns for approximately 3-4 \
                 minutes (at ground sites); the 150 g includes all components, of which 16.2 g \
                 is silver iodide; the same CSU chamber yields in its Table 3-2. \
                 tessendorf2019snowie: burn-in-place flares with the same 16.2 g burn for about \
                 4.5 min on an aircraft",
    },
    FlareType {
        id: "sa-hygroscopic-1kg",
        label: "South African 1 kg hygroscopic flare",
        agent: Agent::Hygroscopic,
        mass_g: 1000.0,
        burn_s: Some([300.0, 300.0]),
        particles_per_g: Some(6.4e12),
        frac_larger_than_1um: Some(0.005),
        frac_larger_than_2um: Some(0.0005),
        active_mass_fraction: None,
        agi_g: None,
        ice_yield_formulation: false,
        source: "rosenfeld2010hygroscopic: 1-kg flares, burning time 5 min, 6.4e15 particles per \
                 flare from the measured size distribution (Cooper et al. 1997 Fig. 1; the \
                 lognormal fit gives 8e14), 0.5% of particles exceed 1 um, about 0.05% \
                 exceed 2 um (GCCN)",
    },
    FlareType {
        id: "twma-agi-27",
        label: "TWMA 27 g burn-in-place glaciogenic (AgI) flare, Texas programs",
        agent: Agent::Agi,
        mass_g: 27.0,
        burn_s: None,
        active_mass_fraction: None,
        agi_g: None,
        particles_per_g: None,
        frac_larger_than_1um: None,
        frac_larger_than_2um: None,
        ice_yield_formulation: false,
        source: "laroche2017texas: individual 27 gram flares with glaciogenic (AgI) material \
                 developed by the Texas Weather Modification Association, burn-in-place on wing \
                 racks; cloud base seeding only, ignited in an updraft of at least 300 ft/min \
                 along its leading edge (2016 programs). No burn time, active fraction, or \
                 particle number given",
    },
    FlareType {
        id: "ice-hygroscopic-1kg",
        label: "ICE 1 kg hygroscopic flare (Ice Crystal Engineering), Texas programs",
        agent: Agent::Hygroscopic,
        mass_g: 1000.0,
        burn_s: None,
        active_mass_fraction: None,
        agi_g: None,
        particles_per_g: None,
        frac_larger_than_1um: None,
        frac_larger_than_2um: None,
        ice_yield_formulation: false,
        source: "laroche2017texas: 1 kilogram flares with hygroscopic material made by Ice \
                 Crystal Engineering LLC (2016 programs). slocounty2020cloudseeding lists the \
                 product (a burn in place 1000-gram hygroscopic flare). No burn time, salt \
                 content, or particle numbers given; the sa-hygroscopic-1kg numbers are for \
                 another flare",
    },
];

pub fn find(id: &str) -> Option<&'static FlareType> {
    FLARES.iter().find(|f| f.id == id)
}

/// Largest number of flares one release may represent.
pub const MAX_FLARES: u32 = 10;

/// Check a release against its catalogue entry; returns the number of flares.
pub fn check_release(
    flare: &FlareType,
    agent: Agent,
    mass_g: f64,
    burn_duration: f64,
) -> Result<u32, String> {
    if agent != flare.agent {
        return Err(format!(
            "flare {} is {:?}, but source.agent is {:?}",
            flare.id, flare.agent, agent
        ));
    }
    let n = mass_g / flare.mass_g;
    let count = n.round();
    if (n - count).abs() > 1e-9 || count < 1.0 || count > f64::from(MAX_FLARES) {
        return Err(format!(
            "mass_g must be 1 to {MAX_FLARES} whole flares of {} g for {}",
            flare.mass_g, flare.id
        ));
    }
    let count = count as u32;
    if let Some([lo, hi]) = flare.burn_s {
        // From all flares at once (one burn) to all in sequence (count burns).
        let (min, max) = (lo, hi * f64::from(count));
        if burn_duration < min || burn_duration > max {
            return Err(format!(
                "burn_duration {burn_duration} s does not fit {count} x {} ({lo}-{hi} s each): \
                 allowed {min}-{max} s",
                flare.id
            ));
        }
    }
    Ok(count)
}
