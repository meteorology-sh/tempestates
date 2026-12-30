//! The simulation loop: emit particles from the moving source, advect them through the
//! prescribed flow, apply turbulent displacements, track V1 thermodynamics along each
//! trajectory, and summarise.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{
    ccn,
    config::{Agent, Config, ConfigError, DEFAULT_CONCENTRATION_CELL_M},
    droplet::{self, Ascent, DropletFormation},
    flares::{self, FlareType},
    flow::{Flow, KinematicStorm},
    rng::{Rng, Stream},
    thermo::{agi, Thermo},
    turbulence::{reflect_ground, VerticalDiffusivity},
    Vec3,
};

/// Per-particle V1 state. Sentinels: `INFINITY` means "never".
struct V1State {
    /// Current temperature, °C.
    temp_c: Vec<f64>,
    /// Time from emission to the first in-cloud step inside the window, s.
    t_window_first: Vec<f64>,
    /// Accumulated in-cloud time inside the window, s.
    time_in_window: Vec<f64>,
    /// Coldest in-cloud temperature, °C.
    t_min_cloud: Vec<f64>,
    /// Coldest in-cloud temperature while inside the window, °C.
    t_min_window: Vec<f64>,
}

/// Cloud-base entry bookkeeping for the CCN increment: kept only when the flare type
/// gives a particle number per gram.
struct EntryState {
    /// Agent mass concentration in the particle's cell at its entry step, g/m³; NaN
    /// until it enters.
    conc_g_m3: Vec<f64>,
    /// Time from emission to entry, s.
    t_entry: Vec<f64>,
    /// Updraft at the entry step, m/s.
    updraft: Vec<f64>,
}

/// Particles per work unit in [`Sim::step`]. Fixed, so the result does not depend on
/// the number of threads.
const CHUNK: usize = 4096;

/// What one step reads and does not change.
struct StepCtx<'a, F: Flow> {
    flow: &'a F,
    kv: &'a VerticalDiffusivity,
    thermo: Option<&'a Thermo>,
    cloud_base: f64,
    dt: f64,
    t: f64,
    t1: f64,
    /// Horizontal diffusivity outside the cloud, and how much more there is in its middle.
    k_h: f64,
    k_h_extra: Option<f64>,
    threshold: f64,
    has_downdraft: bool,
    top: f64,
    stream: Stream,
    /// Normals drawn by all earlier steps.
    normal_base: u64,
    t_emit: &'a [f64],
}

/// The V1 state of one chunk of particles.
struct V1Chunk<'a> {
    temp_c: &'a mut [f64],
    t_window_first: &'a mut [f64],
    time_in_window: &'a mut [f64],
    t_min_cloud: &'a mut [f64],
    t_min_window: &'a mut [f64],
}

/// The state of particles `start .. start + x.len()`.
struct Chunk<'a> {
    start: usize,
    x: &'a mut [f64],
    y: &'a mut [f64],
    z: &'a mut [f64],
    ingested: &'a mut [bool],
    t_ingest: &'a mut [f64],
    downdrafted: &'a mut [bool],
    v1: Option<V1Chunk<'a>>,
    t_entry: Option<&'a [f64]>,
}

/// Split the first `active` particles into chunks of [`CHUNK`].
#[allow(clippy::too_many_arguments)]
fn chunks<'a>(
    active: usize,
    x: &'a mut [f64],
    y: &'a mut [f64],
    z: &'a mut [f64],
    ingested: &'a mut [bool],
    t_ingest: &'a mut [f64],
    downdrafted: &'a mut [bool],
    v1: Option<&'a mut V1State>,
    t_entry: Option<&'a [f64]>,
) -> Vec<Chunk<'a>> {
    let x = x[..active].chunks_mut(CHUNK);
    let mut y = y[..active].chunks_mut(CHUNK);
    let mut z = z[..active].chunks_mut(CHUNK);
    let mut ing = ingested[..active].chunks_mut(CHUNK);
    let mut ti = t_ingest[..active].chunks_mut(CHUNK);
    let mut dd = downdrafted[..active].chunks_mut(CHUNK);
    let mut te = t_entry.map(|e| e[..active].chunks(CHUNK));
    let mut v1 = v1.map(|v| {
        (
            v.temp_c[..active].chunks_mut(CHUNK),
            v.t_window_first[..active].chunks_mut(CHUNK),
            v.time_in_window[..active].chunks_mut(CHUNK),
            v.t_min_cloud[..active].chunks_mut(CHUNK),
            v.t_min_window[..active].chunks_mut(CHUNK),
        )
    });
    let mut out = Vec::with_capacity(active.div_ceil(CHUNK));
    let mut start = 0;
    for xc in x {
        let n = xc.len();
        out.push(Chunk {
            start,
            x: xc,
            y: y.next().expect("same length"),
            z: z.next().expect("same length"),
            ingested: ing.next().expect("same length"),
            t_ingest: ti.next().expect("same length"),
            downdrafted: dd.next().expect("same length"),
            v1: v1.as_mut().map(|(a, b, c, d, e)| V1Chunk {
                temp_c: a.next().expect("same length"),
                t_window_first: b.next().expect("same length"),
                time_in_window: c.next().expect("same length"),
                t_min_cloud: d.next().expect("same length"),
                t_min_window: e.next().expect("same length"),
            }),
            t_entry: te.as_mut().map(|it| it.next().expect("same length")),
        });
        start += n;
    }
    out
}

impl<F: Flow> StepCtx<'_, F> {
    /// Advance one chunk; return the particles that entered the cloud this step.
    fn advance(&self, c: Chunk<'_>) -> Vec<usize> {
        let Chunk {
            start,
            x,
            y,
            z,
            ingested,
            t_ingest,
            downdrafted,
            mut v1,
            t_entry,
        } = c;
        let (dt, t, t1) = (self.dt, self.t, self.t1);
        let mut entering = Vec::new();
        let sh_clear = libm::sqrt(2.0 * self.k_h * dt);
        for k in 0..x.len() {
            let i = start + k;
            let p0 = [x[k], y[k], z[k]];
            let (sh, drift) = match self.k_h_extra {
                Some(extra) if p0[2] >= self.cloud_base && p0[2] <= self.top => {
                    let (g, dg) = self.flow.cloud_weight(p0, t);
                    let sh = libm::sqrt(2.0 * (self.k_h + extra * g) * dt);
                    (sh, [extra * dg[0] * dt, extra * dg[1] * dt])
                }
                _ => (sh_clear, [0.0, 0.0]),
            };
            let k1 = self.flow.velocity(p0, t);
            let pm = [p0[0] + dt * k1[0], p0[1] + dt * k1[1], p0[2] + dt * k1[2]];
            let k2 = self.flow.velocity(pm, t1);
            let [nx, ny, nz] = self.stream.three_normals(self.normal_base + 3 * i as u64);
            let p = [
                p0[0] + 0.5 * dt * (k1[0] + k2[0]) + drift[0] + sh * nx,
                p0[1] + 0.5 * dt * (k1[1] + k2[1]) + drift[1] + sh * ny,
                reflect_ground(
                    p0[2] + 0.5 * dt * (k1[2] + k2[2]) + self.kv.displacement(p0[2], dt, nz),
                ),
            ];
            x[k] = p[0];
            y[k] = p[1];
            z[k] = p[2];
            let w = self.flow.updraft(p, t1);
            let in_cloud =
                p[2] >= self.cloud_base && self.flow.updraft_at_pulse_peak(p, t1) >= self.threshold;
            if w >= self.threshold && !ingested[k] {
                ingested[k] = true;
                t_ingest[k] = t1;
            }
            if self.has_downdraft && !downdrafted[k] && self.flow.downdraft(p, t1) >= self.threshold
            {
                downdrafted[k] = true;
            }
            if let Some(te) = t_entry {
                if in_cloud && te[k].is_nan() {
                    entering.push(i);
                }
            }
            if let (Some(th), Some(st)) = (self.thermo, v1.as_mut()) {
                let core = self.flow.core_weight(p, t1);
                let tc = th.particle_t_c(p[2], core, p[2] <= self.top);
                st.temp_c[k] = tc;
                if in_cloud {
                    st.t_min_cloud[k] = st.t_min_cloud[k].min(tc);
                    if th.in_window(tc) {
                        if st.t_window_first[k].is_infinite() {
                            st.t_window_first[k] = t1 - self.t_emit[i];
                        }
                        st.time_in_window[k] += dt;
                        st.t_min_window[k] = st.t_min_window[k].min(tc);
                    }
                }
            }
        }
        entering
    }
}

/// One emitted particle as the dose field counts it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DoseParticle {
    /// Position relative to the storm centre (east, north), m, and height above ground, m.
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// Agent mass the particle carries, g.
    pub mass_g: f64,
    /// In cloud now: at or above cloud base in an updraft of at least the ingest threshold.
    pub in_cloud: bool,
    /// In cloud now and at a temperature inside the seeding window (V1; false in V0).
    pub in_window: bool,
    /// Ice nuclei carried: mass times the ICE chamber yield at the coldest in-cloud
    /// temperature so far (AgI in V1; 0 otherwise).
    pub ice_nuclei: f64,
    /// Ice-nucleated fraction at the coldest in-cloud temperature so far, below 0 °C, under
    /// the O24 and M25 schemes (AgI in V1; 0 otherwise), as in `activated_total`.
    pub activated_o24: f64,
    pub activated_m25: f64,
}

/// One run in progress. Particles are stored as parallel arrays.
pub struct Sim<F: Flow = KinematicStorm> {
    cfg: Config,
    flow: F,
    kv: VerticalDiffusivity,
    thermo: Option<Thermo>,
    cloud_base: f64,
    /// The turbulence draws: the seed's stream after the emission-time draws.
    stream: Stream,
    /// Normals drawn so far (three per emitted particle per step).
    normals_used: u64,
    t: f64,
    steps: u64,
    x: Vec<f64>,
    y: Vec<f64>,
    z: Vec<f64>,
    t_emit: Vec<f64>,
    ingested: Vec<bool>,
    /// Time of first ingestion, s; NaN until ingested.
    t_ingest: Vec<f64>,
    /// Has felt the prescribed downdraft at the ingestion threshold or more.
    downdrafted: Vec<bool>,
    v1: Option<V1State>,
    entry: Option<EntryState>,
}

/// Where the emitted agent is at the summary time. Fractions of emitted particles; they sum to 1.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Fate {
    /// Currently inside the updraft (updraft speed at least the ingestion threshold).
    pub in_updraft: f64,
    /// Ingested earlier, now outside the updraft above cloud base (upper outflow or anvil
    /// in a real storm; V0/V1 prescribe no anvil).
    pub detrained_aloft: f64,
    /// Ingested earlier, now outside the updraft below cloud base.
    pub detrained_below_base: f64,
    /// Never ingested, below cloud base.
    pub missed_below_base: f64,
    /// Never ingested, above cloud base (passed the updraft on the flank).
    pub missed_aloft: f64,
}

/// Percentiles of a distribution over particles.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Quantiles {
    pub p10: f64,
    pub p50: f64,
    pub p90: f64,
}

/// One number under each AgI activation scheme.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SchemePair {
    /// Omanovic et al. (2024) sigmoid, laboratory 400 nm AgI (Marcolli et al. 2016 data).
    pub o24: f64,
    /// Miller et al. (2025) linear field fit, CLOUDLAB flares in supercooled stratus.
    pub m25: f64,
}

/// AgI activation, evaluated at the coldest in-cloud temperature each particle has felt
/// (immersion freezing treated as singular and irreversible).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgiSummary {
    /// Ice-nucleated fraction of the emitted particles from in-window exposure only.
    pub activated_in_window: SchemePair,
    /// Ice-nucleated fraction from all in-cloud exposure, including colder than the window.
    pub activated_total: SchemePair,
    /// Of particles that reached the window, the share whose coldest in-window temperature
    /// lies outside the measured range: their activation is extrapolated.
    pub frac_in_window_extrapolated: f64,
    /// Of particles that were in cloud below 0 °C, the share whose coldest in-cloud
    /// temperature lies outside the measured range.
    pub frac_total_extrapolated: f64,
    /// The field-measured temperature range, °C (Miller et al. 2025).
    pub measured_range_c: [f64; 2],
    /// Ice-nucleus numbers from a measured per-gram yield.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ice_nuclei: Option<IceNuclei>,
}

/// Ice nuclei from the ICE pyrotechnic cloud-chamber yield (`agi::ice_yield_per_g`):
/// each particle carries `mass_g / particles` grams of pyrotechnic and contributes that
/// mass times the yield at its coldest in-cloud temperature. The nuclei then stay with
/// their particle: no growth, fallout, or activation time, so a concentration here is
/// an upper bound on seeded ice number at that place and time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IceNuclei {
    /// Where the yield comes from, and the formulation it was measured for.
    pub yield_source: String,
    /// True unless `source.flare` names the formulation the yield was measured on.
    #[serde(default)]
    pub formulation_transfer: bool,
    /// Temperatures the yield was measured at, °C.
    pub yield_range_c: [f64; 2],
    /// Nuclei activated by the emitted mass, count.
    pub total: f64,
    /// `total` per gram of emitted pyrotechnic.
    pub per_gram_emitted: f64,
    /// Share of `total` from particles colder than −10.5 °C, whose yield is held at
    /// the −10.5 °C value.
    pub frac_held_at_cold_limit: f64,
    /// Share of emitted mass that was in cloud below 0 °C but never colder than −4.0 °C,
    /// counted as zero nuclei (no measurement there).
    pub frac_mass_warmer_than_measured: f64,
    /// Edge of the cubic storm-relative cells concentrations are counted in, m.
    pub cell_m: f64,
    /// Highest cell concentration at `time_s`, nuclei per litre.
    pub peak_per_litre: f64,
    /// Particles in that cell: below about 10 the peak is mostly sampling noise.
    pub particles_in_peak_cell: usize,
    /// Centre of that cell relative to the storm centre, m. Absent when no nuclei.
    pub peak_cell_center_m: Option<Vec3>,
    /// Nucleus-weighted mean of the cell concentrations: the concentration a typical
    /// nucleus sits in, nuclei per litre.
    pub mean_per_litre: f64,
}

/// V1 outputs: sounding diagnostics, seeding-window timing, activation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct V1Summary {
    /// Lifting condensation level of the surface parcel = cloud base, m.
    pub lcl_m: f64,
    /// CAPE of the surface parcel in the input sounding, J/kg (see `Thermo::cape_j_kg`).
    #[serde(default)]
    pub cape_j_kg: f64,
    /// Seeding window `[cold, warm]`, °C.
    pub window_c: [f64; 2],
    /// Heights of the window's warm and cold edges in the environment, m.
    pub window_env_m: [Option<f64>; 2],
    /// Heights of the window's warm and cold edges on the updraft axis (parcel), m.
    pub window_core_m: [Option<f64>; 2],
    /// Fraction of emitted particles that have been in cloud inside the window.
    pub frac_reached_window: f64,
    /// Time from emission to the first in-cloud window step, over particles that reached it, s.
    pub time_to_window_s: Option<Quantiles>,
    /// Half-delivery time: the median over all emitted particles of the time from emission to
    /// the window, a particle that never reached it counting as never, s. `None` when fewer
    /// than half have reached it. Combines how much and how soon in one number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_to_half_in_window_s: Option<f64>,
    /// In-cloud time spent inside the window, over particles that reached it, s.
    pub time_in_window_s: Option<Quantiles>,
    /// Present for a silver iodide release.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agi: Option<AgiSummary>,
}

/// What a run reports. Carries the fidelity layer and the seed so an export is self-describing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub fidelity: String,
    pub seed: u64,
    pub time_s: f64,
    pub particles: usize,
    pub emitted: usize,
    /// Sum of particle mass weights, g. Conserved: equals `mass_g` once all are emitted.
    pub mass_g: f64,
    /// Mean position of emitted particles (ground frame), m.
    pub mean_position: Vec3,
    /// Mean position relative to the storm centre at `time_s`, m.
    pub mean_storm_relative: Vec3,
    /// Cloud base used by the run (input in V0, the sounding's LCL in V1), m.
    #[serde(default)]
    pub cloud_base_m: f64,
    /// Vertical air velocity at the release point when the burn starts, m/s: what a pilot
    /// deciding whether to ignite would feel (updraft plus any downdraft, no turbulence).
    #[serde(default)]
    pub w_at_release_m_s: f64,
    /// Fraction of emitted particles currently above cloud base.
    pub frac_above_cloud_base: f64,
    /// Fraction of emitted particles that have felt an updraft of at least the threshold.
    pub frac_ingested: f64,
    pub max_height_m: f64,
    /// 0–6 km bulk shear of the input wind profile, m/s.
    #[serde(default)]
    pub bulk_shear_0_6km_m_s: f64,
    #[serde(default)]
    pub fate: Fate,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub v1: Option<V1Summary>,
    /// Aerosol number concentrations, when `source.flare` gives particles per gram.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aerosol: Option<Aerosol>,
    /// Flare particles entering cloud base in the updraft, when `source.flare` gives
    /// particles per gram.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ccn_increment: Option<CcnIncrement>,
    /// Where the agent is now, by the plan's sinks (§1, §4).
    pub sinks: Sinks,
    /// Release timing against the cloud's life, when `storm.lifecycle` is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lifecycle: Option<LifecycleSummary>,
}

/// Where each emitted particle is now, by the plan's sinks (§1: flanks, outflow,
/// downdraft; §4 adds the anvil). Every emitted particle is in exactly one class, taken
/// in this order: in the updraft; in the downdraft; outflow; then by ingestion and height.
/// All are defined on the prescribed fields, so they partition the agent by where the
/// prescribed flow put it, not by a simulated storm's structure.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sinks {
    /// In the updraft (updraft speed at least the ingestion threshold).
    pub in_updraft: f64,
    /// In the prescribed downdraft (downward speed at least the threshold). `None`
    /// without a downdraft.
    pub downdraft: Option<f64>,
    /// Has been in the downdraft, now in neither draft and below cloud base: carried out
    /// in the outflow pool. `None` without a downdraft.
    pub outflow: Option<f64>,
    /// Ingested, now out of the updraft at or above `anvil_base_m`, where the prescribed
    /// updraft diverges (half its depth).
    pub anvil: f64,
    /// Ingested, now out of the updraft between cloud base and `anvil_base_m`.
    pub detrained_mid_level: f64,
    /// Ingested, now out of the updraft below cloud base.
    pub detrained_below_base: f64,
    /// Never ingested, now above cloud base: passed the updraft on the flank.
    pub flank: f64,
    /// Never ingested, below cloud base: still on its way in, or passed underneath.
    pub not_ingested_below_base: f64,
    /// Height above which detrained agent counts as anvil, m.
    pub anvil_base_m: f64,
    /// Has passed through the downdraft at any time, whatever its class now. `None`
    /// without a downdraft.
    pub ever_in_downdraft: Option<f64>,
}

/// Release timing against the updraft life cycle. Texas operations judge timing by the
/// share of agent ingested during the cloud's first half-lifetime (`laroche2017texas`:
/// 95 % for seeded small clouds and 100 % for large clouds in 2016, from TITAN).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LifecycleSummary {
    pub lifetime_s: f64,
    /// Cloud age at the start of the run and at `time_s`, s.
    pub age_at_start_s: f64,
    pub age_now_s: f64,
    /// Updraft strength factor at `time_s`.
    pub strength_now: f64,
    /// Fraction of emitted particles first ingested while the cloud was at most half
    /// its lifetime old.
    pub frac_ingested_first_half_life: f64,
    /// The same as a share of the particles ingested at all.
    pub share_of_ingested_in_first_half_life: f64,
    /// Cloud age at first ingestion, over ingested particles, s.
    pub age_at_ingestion_s: Option<Quantiles>,
}

/// The hygroscopic CCN increment (plan §3: "delivery to cloud base and ingestion into
/// the updraft, with the CCN increment as the output"). A particle enters the cloud at
/// its first step at or above cloud base with the updraft at least the ingestion
/// threshold. At that step the engine counts the flare particles in a cube of edge
/// `cell_m` centred on it: the concentration of flare particles in the air entering the
/// cloud there. The
/// distribution is over entering particles, so it is the concentration a typical flare
/// particle enters the cloud in. These are dry particles. [`Sim::droplet_formation`] says
/// which become droplets.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CcnIncrement {
    pub flare: String,
    /// Edge of the counting cube, m. A numerical choice the numbers depend on.
    pub cell_m: f64,
    /// Fraction of emitted particles that have entered the cloud.
    pub frac_entered_cloud: f64,
    /// Time from emission to entry, s.
    pub time_to_entry_s: Option<Quantiles>,
    /// Flare particles per cm³ at entry, over entering particles.
    pub at_entry_per_cm3: Option<Quantiles>,
    pub at_entry_max_per_cm3: f64,
    /// One simulated particle alone in the cube, per cm³: the smallest concentration
    /// the run resolves. An entering particle counts itself.
    pub one_particle_per_cm3: f64,
    /// The same for particles larger than 1 µm and 2 µm, where the flare type gives
    /// their shares (large and giant CCN in `rosenfeld2010hygroscopic`).
    pub at_entry_larger_than_1um_per_cm3: Option<Quantiles>,
    pub at_entry_larger_than_2um_per_cm3: Option<Quantiles>,
    /// Comparison with a measured background, when the config names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<BackgroundRatio>,
}

/// The CCN increment against a `roberts2026ccn` background region.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BackgroundRatio {
    /// Region id in [`crate::ccn::ROBERTS2026`].
    pub id: String,
    pub source: String,
    pub supersaturation_pct: [f64; 3],
    /// Background CCN, cm⁻³: mean and 1 σ.
    pub ccn_per_cm3: [f64; 3],
    pub ccn_sd_per_cm3: [f64; 3],
    /// Median flare particles at entry over background CCN, at each supersaturation.
    /// Every flare particle is counted as a CCN, as `rosenfeld2010hygroscopic` does, so
    /// this is an upper bound on the relative increment at that supersaturation.
    pub upper_bound_ratio_p50: [f64; 3],
}

/// Aerosol number from a flare type's measured particles per gram
/// ([`crate::flares::FlareType::particles_per_g`]). The particles are a passive tracer:
/// no activation, growth, or scavenging, so these are concentrations of dry flare
/// particles where the plume is at `time_s`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Aerosol {
    /// Catalogue id of the flare type the number comes from.
    pub flare: String,
    pub particles_per_g: f64,
    /// Particles emitted so far.
    pub total: f64,
    /// Edge of the cubic storm-relative cells, m.
    pub cell_m: f64,
    /// Highest cell concentration, particles per cm³.
    pub peak_per_cm3: f64,
    /// Simulated particles in that cell: below about 10 the peak is mostly sampling noise.
    pub particles_in_peak_cell: usize,
    pub peak_cell_center_m: Option<Vec3>,
    /// Particle-weighted mean of the cell concentrations, per cm³.
    pub mean_per_cm3: f64,
    /// The same for particles larger than 1 µm, where the flare type gives their share.
    pub peak_larger_than_1um_per_cm3: Option<f64>,
    pub mean_larger_than_1um_per_cm3: Option<f64>,
}

/// Weighted counts in cubic storm-relative cells. A `BTreeMap`, not a `HashMap`, so
/// the sums do not depend on iteration order and native and WASM agree.
struct Cells {
    h: f64,
    centre: [f64; 2],
    map: BTreeMap<(i64, i64, i64), (f64, usize)>,
}

struct CellStats {
    /// Centre of the peak cell (storm-relative), its summed weight, and its particle count.
    peak: Option<(Vec3, f64, usize)>,
    /// Sum over cells of the squared summed weight.
    sum_sq: f64,
}

impl Cells {
    fn new(h: f64, centre: [f64; 2]) -> Self {
        Self {
            h,
            centre,
            map: BTreeMap::new(),
        }
    }

    fn add(&mut self, p: Vec3, weight: f64) {
        let key = (
            libm::floor((p[0] - self.centre[0]) / self.h) as i64,
            libm::floor((p[1] - self.centre[1]) / self.h) as i64,
            libm::floor(p[2] / self.h) as i64,
        );
        let e = self.map.entry(key).or_insert((0.0, 0));
        e.0 += weight;
        e.1 += 1;
    }

    fn stats(&self) -> CellStats {
        let mut peak: Option<((i64, i64, i64), f64, usize)> = None;
        let mut sum_sq = 0.0;
        for (&k, &(v, count)) in &self.map {
            sum_sq += v * v;
            if peak.map_or(true, |p| v > p.1) {
                peak = Some((k, v, count));
            }
        }
        let c = |k: i64| (k as f64 + 0.5) * self.h;
        CellStats {
            peak: peak.map(|((a, b, z), v, n)| ([c(a), c(b), c(z)], v, n)),
            sum_sq,
        }
    }
}

/// A per-particle quantity for colouring the plume.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attribute {
    /// Time since emission, s.
    Age,
    /// Height above ground, m.
    Height,
    /// Temperature, °C (V1; NaN in V0).
    Temperature,
    /// 1 if ever ingested, else 0.
    Ingested,
    /// Seconds spent in cloud inside the seeding window (V1; NaN in V0).
    WindowTime,
    /// Ice-nucleated fraction under the O24 scheme at the coldest in-cloud temperature (V1; NaN in V0).
    ActivatedO24,
    /// Updraft speed where the particle is now, m/s.
    Updraft,
}

impl Attribute {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "age" => Self::Age,
            "height" => Self::Height,
            "temperature" => Self::Temperature,
            "ingested" => Self::Ingested,
            "window_time" => Self::WindowTime,
            "activated_o24" => Self::ActivatedO24,
            "updraft" => Self::Updraft,
            _ => return None,
        })
    }
}

fn quantiles(mut v: Vec<f64>) -> Option<Quantiles> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let at = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
    Some(Quantiles {
        p10: at(0.1),
        p50: at(0.5),
        p90: at(0.9),
    })
}

/// The sounding's parcel, if there is a sounding, and cloud base, m above ground.
fn environment(cfg: &Config) -> Result<(Option<Thermo>, f64), ConfigError> {
    let thermo = cfg
        .thermo
        .as_ref()
        .map(|th| Thermo::new_from(th, cfg.storm.base.unwrap_or(0.0)));
    let cloud_base = match (&thermo, cfg.storm.cloud_base) {
        (Some(th), _) => th.lcl_m(),
        (None, Some(cb)) => cb,
        (None, None) => unreachable!("validated"),
    };
    if cloud_base >= cfg.storm.top {
        return Err(ConfigError(format!(
            "the sounding's LCL ({cloud_base:.0} m) is not below storm.top"
        )));
    }
    Ok((thermo, cloud_base))
}

impl Sim<KinematicStorm> {
    /// A run through the prescribed kinematic storm the configuration describes.
    pub fn new(cfg: Config) -> Result<Self, ConfigError> {
        cfg.validate()?;
        let (thermo, cloud_base) = environment(&cfg)?;
        let flow = KinematicStorm::with_cloud_base(&cfg, cloud_base);
        Self::build(cfg, flow, thermo, cloud_base)
    }
}

impl<F: Flow> Sim<F> {
    /// A run through any flow. The storm block still supplies cloud base, top, and the
    /// ingestion threshold; analytic tests use this with their own flows.
    pub fn with_flow(cfg: Config, flow: F) -> Result<Self, ConfigError> {
        cfg.validate()?;
        let (thermo, cloud_base) = environment(&cfg)?;
        Self::build(cfg, flow, thermo, cloud_base)
    }

    fn build(
        cfg: Config,
        flow: F,
        thermo: Option<Thermo>,
        cloud_base: f64,
    ) -> Result<Self, ConfigError> {
        let n = cfg.particles;
        let mut rng = Rng::new(cfg.seed);
        // `rng` draws one uniform per particle for the emission times; the turbulence
        // draws continue the same stream after them.
        let stream = Stream::new(cfg.seed, n as u64);
        let s = &cfg.source;
        let c0 = flow.center(0.0);
        // Emission times: stratified over the burn so the line source is evenly sampled.
        let t_emit: Vec<f64> = (0..n)
            .map(|i| (i as f64 + rng.uniform()) / n as f64 * s.burn_duration)
            .collect();
        let (mut x, mut y, mut z) = (vec![0.0; n], vec![0.0; n], vec![0.0; n]);
        for (i, &te) in t_emit.iter().enumerate() {
            x[i] = c0[0] + s.position[0] + s.platform_velocity[0] * te;
            y[i] = c0[1] + s.position[1] + s.platform_velocity[1] * te;
            z[i] = (s.position[2] + s.platform_velocity[2] * te).max(0.0);
        }
        let v1 = thermo.as_ref().map(|th| {
            let temp_c = (0..n)
                .map(|i| {
                    let p = [x[i], y[i], z[i]];
                    let core = flow.core_weight(p, t_emit[i]);
                    th.particle_t_c(p[2], core, p[2] <= flow.column_top())
                })
                .collect();
            V1State {
                temp_c,
                t_window_first: vec![f64::INFINITY; n],
                time_in_window: vec![0.0; n],
                t_min_cloud: vec![f64::INFINITY; n],
                t_min_window: vec![f64::INFINITY; n],
            }
        });
        let numbered = cfg
            .source
            .flare
            .as_deref()
            .and_then(flares::find)
            .is_some_and(|f| f.particles_per_g.is_some());
        let entry = numbered.then(|| EntryState {
            conc_g_m3: vec![f64::NAN; n],
            t_entry: vec![f64::NAN; n],
            updraft: vec![f64::NAN; n],
        });
        Ok(Self {
            kv: VerticalDiffusivity::from_params(&cfg.diffusion),
            cfg,
            flow,
            thermo,
            cloud_base,
            stream,
            normals_used: 0,
            t: 0.0,
            steps: 0,
            x,
            y,
            z,
            t_emit,
            ingested: vec![false; n],
            t_ingest: vec![f64::NAN; n],
            downdrafted: vec![false; n],
            v1,
            entry,
        })
    }

    pub fn config(&self) -> &Config {
        &self.cfg
    }

    pub fn flow(&self) -> &F {
        &self.flow
    }

    pub fn thermo(&self) -> Option<&Thermo> {
        self.thermo.as_ref()
    }

    /// Fidelity layer of this run.
    pub fn fidelity(&self) -> &'static str {
        self.cfg.fidelity()
    }

    pub fn cloud_base(&self) -> f64 {
        self.cloud_base
    }

    pub fn time(&self) -> f64 {
        self.t
    }

    pub fn finished(&self) -> bool {
        self.t >= self.cfg.duration
    }

    /// Whether particle `i` has been emitted by the current time.
    fn emitted(&self, i: usize) -> bool {
        self.t_emit[i] <= self.t
    }

    /// Advance one timestep: Heun's method for advection, then the random-displacement
    /// turbulence step, ground reflection, and the ingestion and V1 bookkeeping.
    ///
    /// Particles are independent within a step, and each draws its turbulence from its
    /// own place in the seed's random stream, so they are processed in fixed chunks that
    /// run in parallel with the `parallel` feature and give the same result in any order.
    pub fn step(&mut self) {
        let dt = self.cfg.dt;
        let t = self.t;
        let ctx = StepCtx {
            flow: &self.flow,
            kv: &self.kv,
            thermo: self.thermo.as_ref(),
            cloud_base: self.cloud_base,
            dt,
            t,
            t1: t + dt,
            k_h: self.cfg.diffusion.k_h,
            k_h_extra: self
                .cfg
                .diffusion
                .k_h_cloud
                .map(|k| k - self.cfg.diffusion.k_h),
            threshold: self.cfg.storm.ingest_w_threshold,
            has_downdraft: self.flow.has_downdraft(),
            top: self.flow.column_top(),
            stream: self.stream,
            normal_base: self.normals_used,
            t_emit: &self.t_emit,
        };
        // Emission times increase with the index, so the emitted particles are a prefix.
        let active = self.t_emit.partition_point(|&te| te <= t);
        let chunks = chunks(
            active,
            &mut self.x,
            &mut self.y,
            &mut self.z,
            &mut self.ingested,
            &mut self.t_ingest,
            &mut self.downdrafted,
            self.v1.as_mut(),
            self.entry.as_ref().map(|e| e.t_entry.as_slice()),
        );
        #[cfg(feature = "parallel")]
        let entering: Vec<Vec<usize>> = {
            use rayon::prelude::*;
            chunks.into_par_iter().map(|c| ctx.advance(c)).collect()
        };
        #[cfg(not(feature = "parallel"))]
        let entering: Vec<Vec<usize>> = chunks.into_iter().map(|c| ctx.advance(c)).collect();
        let entering: Vec<usize> = entering.into_iter().flatten().collect();
        let t1 = ctx.t1;
        self.normals_used += 3 * active as u64;
        if !entering.is_empty() {
            self.record_entries(&entering, t1);
        }
        self.steps += 1;
        self.t = self.steps as f64 * dt;
    }

    /// Mass concentration around each particle entering the cloud this step: emitted
    /// particles in a cube of edge `cell_m` centred on it, itself included. Centring
    /// avoids a grid edge at cloud base. The cost is one pass over the particles per
    /// entering particle, and each particle enters once.
    fn record_entries(&mut self, entering: &[usize], t1: f64) {
        let half = 0.5 * self.cell_edge();
        let counts = self.count_near(entering, half, t1);
        let volume = 8.0 * half * half * half;
        let w = self.cfg.source.mass_g / self.x.len() as f64;
        let e = self
            .entry
            .as_mut()
            .expect("entries are recorded only with entry state");
        for (k, &i) in entering.iter().enumerate() {
            e.conc_g_m3[i] = counts[k] as f64 * w / volume;
            e.t_entry[i] = t1 - self.t_emit[i];
            e.updraft[i] = self.flow.updraft([self.x[i], self.y[i], self.z[i]], t1);
        }
    }

    /// For each particle in `centres`, the emitted particles within `half` of it on every
    /// axis, itself included. Particles are binned in cubes of edge `2 · half`, so any
    /// neighbour lies in the same or an adjacent bin; the counts equal a direct pass.
    fn count_near(&self, centres: &[usize], half: f64, t1: f64) -> Vec<usize> {
        use std::collections::HashMap;
        let edge = 2.0 * half;
        let bin = |v: f64| libm::floor(v / edge) as i64;
        // Only particles inside the centres' bounding box, widened by `half`, can count.
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for &i in centres {
            for (a, v) in [self.x[i], self.y[i], self.z[i]].into_iter().enumerate() {
                lo[a] = lo[a].min(v - half);
                hi[a] = hi[a].max(v + half);
            }
        }
        let mut bins: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();
        let active = self.t_emit.partition_point(|&te| te <= t1);
        for j in 0..active {
            let p = [self.x[j], self.y[j], self.z[j]];
            if (0..3).all(|a| p[a] >= lo[a] && p[a] <= hi[a]) {
                bins.entry((bin(p[0]), bin(p[1]), bin(p[2])))
                    .or_default()
                    .push(j);
            }
        }
        centres
            .iter()
            .map(|&i| {
                let (bx, by, bz) = (bin(self.x[i]), bin(self.y[i]), bin(self.z[i]));
                let mut n = 0;
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        for dz in -1..=1 {
                            let Some(js) = bins.get(&(bx + dx, by + dy, bz + dz)) else {
                                continue;
                            };
                            n += js
                                .iter()
                                .filter(|&&j| {
                                    (self.x[j] - self.x[i]).abs() <= half
                                        && (self.y[j] - self.y[i]).abs() <= half
                                        && (self.z[j] - self.z[i]).abs() <= half
                                })
                                .count();
                        }
                    }
                }
                n
            })
            .collect()
    }

    pub fn run(&mut self) {
        while !self.finished() {
            self.step();
        }
    }

    /// Positions of emitted particles as `x, y, z` triples relative to the storm centre, f32.
    pub fn storm_relative_positions(&self, out: &mut Vec<f32>) {
        out.clear();
        let c = self.flow.center(self.t);
        for i in 0..self.x.len() {
            if self.emitted(i) {
                out.push((self.x[i] - c[0]) as f32);
                out.push((self.y[i] - c[1]) as f32);
                out.push(self.z[i] as f32);
            }
        }
    }

    /// Every emitted particle as the dose field counts it (`dose`), in particle order.
    pub fn for_each_dose_particle(&self, mut f: impl FnMut(DoseParticle)) {
        let n = self.x.len();
        if n == 0 {
            return;
        }
        let c = self.flow.center(self.t);
        let w = self.cfg.source.mass_g / n as f64;
        let threshold = self.cfg.storm.ingest_w_threshold;
        let agi = self.cfg.source.agent == Agent::Agi;
        for i in 0..n {
            if !self.emitted(i) {
                continue;
            }
            let p = [self.x[i], self.y[i], self.z[i]];
            let in_cloud =
                p[2] >= self.cloud_base && self.flow.updraft_at_pulse_peak(p, self.t) >= threshold;
            let (mut in_window, mut ice_nuclei, mut o24, mut m25) = (false, 0.0, 0.0, 0.0);
            if let (Some(th), Some(s)) = (self.thermo.as_ref(), self.v1.as_ref()) {
                in_window = in_cloud && th.in_window(s.temp_c[i]);
                let tc = s.t_min_cloud[i];
                if agi && tc.is_finite() {
                    ice_nuclei = w * agi::ice_yield_per_g(tc);
                    if tc < 0.0 {
                        o24 = agi::o24(tc);
                        m25 = agi::m25(tc);
                    }
                }
            }
            f(DoseParticle {
                x: p[0] - c[0],
                y: p[1] - c[1],
                z: p[2],
                mass_g: w,
                in_cloud,
                in_window,
                ice_nuclei,
                activated_o24: o24,
                activated_m25: m25,
            });
        }
    }

    /// One value per emitted particle, in the order of [`Self::storm_relative_positions`].
    pub fn attribute(&self, kind: Attribute, out: &mut Vec<f32>) {
        out.clear();
        let v1 = self.v1.as_ref();
        for i in 0..self.x.len() {
            if !self.emitted(i) {
                continue;
            }
            let value = match kind {
                Attribute::Age => self.t - self.t_emit[i],
                Attribute::Height => self.z[i],
                Attribute::Ingested => f64::from(u8::from(self.ingested[i])),
                Attribute::Temperature => v1.map_or(f64::NAN, |s| s.temp_c[i]),
                Attribute::WindowTime => v1.map_or(f64::NAN, |s| s.time_in_window[i]),
                Attribute::ActivatedO24 => v1.map_or(f64::NAN, |s| {
                    let tm = s.t_min_cloud[i];
                    if tm.is_finite() {
                        agi::o24(tm)
                    } else {
                        0.0
                    }
                }),
                Attribute::Updraft => self.flow.updraft([self.x[i], self.y[i], self.z[i]], self.t),
            };
            out.push(value as f32);
        }
    }

    /// The summary as pretty JSON.
    pub fn summary_json(&self) -> String {
        serde_json::to_string_pretty(&self.summary()).expect("summary serializes")
    }

    pub fn summary(&self) -> Summary {
        let n = self.x.len();
        let c = self.flow.center(self.t);
        let threshold = self.cfg.storm.ingest_w_threshold;
        let (mut emitted, mut above, mut ingested) = (0usize, 0usize, 0usize);
        let mut fate = [0usize; 5];
        // in updraft, downdraft, outflow, anvil, mid-level, below base, flank, not ingested.
        let mut sink = [0usize; 8];
        let mut ever_down = 0usize;
        let anvil_base = 0.5 * self.cfg.storm.top;
        let (mut sx, mut sy, mut sz, mut zmax) = (0.0, 0.0, 0.0, 0.0_f64);
        for i in 0..n {
            if !self.emitted(i) {
                continue;
            }
            emitted += 1;
            sx += self.x[i];
            sy += self.y[i];
            sz += self.z[i];
            zmax = zmax.max(self.z[i]);
            let aloft = self.z[i] > self.cloud_base;
            if aloft {
                above += 1;
            }
            if self.ingested[i] {
                ingested += 1;
            }
            let p = [self.x[i], self.y[i], self.z[i]];
            let in_up = self.flow.updraft_at_pulse_peak(p, self.t) >= threshold;
            let j = if in_up {
                0
            } else if self.flow.downdraft(p, self.t) >= threshold {
                1
            } else if self.downdrafted[i] && !aloft {
                2
            } else if self.ingested[i] {
                if self.z[i] >= anvil_base {
                    3
                } else if aloft {
                    4
                } else {
                    5
                }
            } else if aloft {
                6
            } else {
                7
            };
            sink[j] += 1;
            if self.downdrafted[i] {
                ever_down += 1;
            }
            let k = if in_up {
                0
            } else {
                match (self.ingested[i], aloft) {
                    (true, true) => 1,
                    (true, false) => 2,
                    (false, false) => 3,
                    (false, true) => 4,
                }
            };
            fate[k] += 1;
        }
        let m = emitted.max(1) as f64;
        let mean = [sx / m, sy / m, sz / m];
        let (src, c0) = (self.cfg.source.position, self.flow.center(0.0));
        let w_at_release_m_s = self
            .flow
            .velocity([src[0] + c0[0], src[1] + c0[1], src[2]], 0.0)[2];
        Summary {
            fidelity: self.fidelity().to_string(),
            seed: self.cfg.seed,
            time_s: self.t,
            particles: n,
            emitted,
            mass_g: self.cfg.source.mass_g * emitted as f64 / n as f64,
            mean_position: mean,
            mean_storm_relative: [mean[0] - c[0], mean[1] - c[1], mean[2]],
            cloud_base_m: self.cloud_base,
            w_at_release_m_s,
            frac_above_cloud_base: above as f64 / m,
            frac_ingested: ingested as f64 / m,
            max_height_m: zmax,
            bulk_shear_0_6km_m_s: self.cfg.bulk_shear_m_s(0.0, 6000.0),
            fate: Fate {
                in_updraft: fate[0] as f64 / m,
                detrained_aloft: fate[1] as f64 / m,
                detrained_below_base: fate[2] as f64 / m,
                missed_below_base: fate[3] as f64 / m,
                missed_aloft: fate[4] as f64 / m,
            },
            v1: self.v1_summary(emitted),
            aerosol: self.aerosol(),
            ccn_increment: self.ccn_increment(emitted),
            sinks: {
                let f = |k: usize| sink[k] as f64 / m;
                let dd = self.flow.has_downdraft();
                Sinks {
                    in_updraft: f(0),
                    downdraft: dd.then(|| f(1)),
                    outflow: dd.then(|| f(2)),
                    anvil: f(3),
                    detrained_mid_level: f(4),
                    detrained_below_base: f(5),
                    flank: f(6),
                    not_ingested_below_base: f(7),
                    anvil_base_m: anvil_base,
                    ever_in_downdraft: dd.then_some(ever_down as f64 / m),
                }
            },
            lifecycle: self.lifecycle_summary(emitted),
        }
    }

    fn lifecycle_summary(&self, emitted: usize) -> Option<LifecycleSummary> {
        let l = self.cfg.storm.lifecycle.as_ref()?;
        let half = 0.5 * l.lifetime_s;
        let mut ages = Vec::new();
        let mut first_half = 0usize;
        for i in 0..self.x.len() {
            if self.emitted(i) && self.ingested[i] {
                let age = l.age_at_start_s + self.t_ingest[i];
                ages.push(age);
                if age <= half {
                    first_half += 1;
                }
            }
        }
        let ingested = ages.len();
        let age_now = l.age_at_start_s + self.t;
        Some(LifecycleSummary {
            lifetime_s: l.lifetime_s,
            age_at_start_s: l.age_at_start_s,
            age_now_s: age_now,
            strength_now: l.strength(age_now),
            frac_ingested_first_half_life: first_half as f64 / emitted.max(1) as f64,
            share_of_ingested_in_first_half_life: first_half as f64 / ingested.max(1) as f64,
            age_at_ingestion_s: quantiles(ages),
        })
    }

    fn ccn_increment(&self, emitted: usize) -> Option<CcnIncrement> {
        let e = self.entry.as_ref()?;
        let flare = self.flare()?;
        let per_g = flare.particles_per_g?;
        let h = self.cell_edge();
        // g/m³ to particles/cm³.
        let k = per_g * 1e-6;
        let (mut conc, mut times) = (Vec::new(), Vec::new());
        for i in 0..self.x.len() {
            if self.emitted(i) && !e.t_entry[i].is_nan() {
                conc.push(e.conc_g_m3[i] * k);
                times.push(e.t_entry[i]);
            }
        }
        let entered = conc.len();
        let max = conc.iter().copied().fold(0.0, f64::max);
        let at_entry = quantiles(conc);
        let scaled = |f: Option<f64>| {
            f.zip(at_entry).map(|(f, q)| Quantiles {
                p10: f * q.p10,
                p50: f * q.p50,
                p90: f * q.p90,
            })
        };
        let background = self
            .cfg
            .background_ccn
            .as_deref()
            .and_then(ccn::find)
            .map(|b| {
                let p50 = at_entry.map_or(0.0, |q| q.p50);
                BackgroundRatio {
                    id: b.id.to_string(),
                    source: ccn::SOURCE.to_string(),
                    supersaturation_pct: ccn::SUPERSATURATION_PCT,
                    ccn_per_cm3: b.ccn,
                    ccn_sd_per_cm3: b.ccn_sd,
                    upper_bound_ratio_p50: b.ccn.map(|n| p50 / n),
                }
            });
        Some(CcnIncrement {
            flare: flare.id.to_string(),
            cell_m: h,
            frac_entered_cloud: entered as f64 / emitted.max(1) as f64,
            time_to_entry_s: quantiles(times),
            at_entry_per_cm3: at_entry,
            at_entry_max_per_cm3: max,
            one_particle_per_cm3: self.cfg.source.mass_g / self.x.len() as f64 * k / (h * h * h),
            at_entry_larger_than_1um_per_cm3: scaled(flare.frac_larger_than_1um),
            at_entry_larger_than_2um_per_cm3: scaled(flare.frac_larger_than_2um),
            background,
        })
    }

    /// Droplets at cloud base with and without the flare, from an adiabatic parcel at the
    /// median updraft of the entering particles ([`crate::droplet`]). `None` unless the run
    /// has a sounding, a `background_ccn`, a flare with a known size distribution, and
    /// particles that entered the cloud. Not part of [`Sim::summary`]: it costs three
    /// parcel runs.
    pub fn droplet_formation(&self, flare_kappa: f64) -> Option<DropletFormation> {
        let e = self.entry.as_ref()?;
        let flare = self.flare()?;
        let background = ccn::find(self.cfg.background_ccn.as_deref()?)?;
        let thermo = self.thermo.as_ref()?;
        let k = flare.particles_per_g? * 1e-6;
        let entered: Vec<usize> = (0..self.x.len())
            .filter(|&i| self.emitted(i) && !e.t_entry[i].is_nan())
            .collect();
        let conc = quantiles(entered.iter().map(|&i| e.conc_g_m3[i] * k).collect())?;
        let updraft_ms = quantiles(entered.iter().map(|&i| e.updraft[i]).collect())?.p50;
        let base = thermo.lcl_m();
        let (cloud_base_t_c, cloud_base_p_hpa) =
            (thermo.parcel_t_c(base), thermo.pressure_hpa(base));
        let ascent = Ascent::to_cloud_base(cloud_base_t_c, cloud_base_p_hpa, updraft_ms);
        let (unseeded, mut cases) = droplet::seeding_cases(
            &ascent,
            &background.population(),
            flare.id,
            flare_kappa,
            &[conc.p50, conc.p90],
        )?;
        let at_entry_p90 = cases.pop()?;
        let at_entry_p50 = cases.pop()?;
        Some(DropletFormation {
            flare: flare.id.to_string(),
            background: background.id.to_string(),
            flare_kappa,
            updraft_ms,
            cloud_base_t_c,
            cloud_base_p_hpa,
            unseeded,
            at_entry_p50,
            at_entry_p90,
        })
    }

    fn cell_edge(&self) -> f64 {
        self.cfg
            .concentration_cell_m
            .unwrap_or(DEFAULT_CONCENTRATION_CELL_M)
    }

    fn flare(&self) -> Option<&'static FlareType> {
        self.cfg.source.flare.as_deref().and_then(flares::find)
    }

    fn ice_nuclei(&self, st: &V1State) -> IceNuclei {
        let n = self.x.len();
        let w = self.cfg.source.mass_g / n as f64;
        let h = self.cell_edge();
        let mut cells = Cells::new(h, self.flow.center(self.t));
        let cold_limit = agi::ICE_YIELD_RANGE_C[0];
        let warm_limit = agi::ICE_YIELD_RANGE_C[1];
        let (mut total, mut held, mut mass, mut mass_warm) = (0.0, 0.0, 0.0, 0.0);
        for i in 0..n {
            if !self.emitted(i) {
                continue;
            }
            mass += w;
            let tc = st.t_min_cloud[i];
            if !tc.is_finite() {
                continue;
            }
            if tc < 0.0 && tc > warm_limit {
                mass_warm += w;
            }
            let nuclei = w * agi::ice_yield_per_g(tc);
            if nuclei <= 0.0 {
                continue;
            }
            total += nuclei;
            if tc < cold_limit {
                held += nuclei;
            }
            cells.add([self.x[i], self.y[i], self.z[i]], nuclei);
        }
        let litres = h * h * h * 1000.0;
        let stats = cells.stats();
        let flare = self.flare();
        let transfer = !flare.is_some_and(|f| f.ice_yield_formulation);
        let applied = match flare {
            Some(f) if f.ice_yield_formulation => {
                format!("the formulation of {} (no transfer)", f.id)
            }
            Some(f) => format!(
                "another formulation than {}, applied here as a transfer",
                f.id
            ),
            None => "another formulation than most flares, applied here as a transfer".to_string(),
        };
        IceNuclei {
            yield_source: format!(
                "ICE glaciogenic pyrotechnic, CSU isothermal cloud chamber at LWC 1.5 g/m3 \
                 (DeMott 1999, via gilbert2016alberta Table 2); {applied}"
            ),
            formulation_transfer: transfer,
            yield_range_c: agi::ICE_YIELD_RANGE_C,
            total,
            per_gram_emitted: if mass > 0.0 { total / mass } else { 0.0 },
            frac_held_at_cold_limit: if total > 0.0 { held / total } else { 0.0 },
            frac_mass_warmer_than_measured: if mass > 0.0 { mass_warm / mass } else { 0.0 },
            cell_m: h,
            peak_per_litre: stats.peak.map_or(0.0, |p| p.1 / litres),
            particles_in_peak_cell: stats.peak.map_or(0, |p| p.2),
            peak_cell_center_m: stats.peak.map(|p| p.0),
            mean_per_litre: if total > 0.0 {
                stats.sum_sq / total / litres
            } else {
                0.0
            },
        }
    }

    /// Aerosol number from the flare type's particles per gram, for every emitted particle.
    fn aerosol(&self) -> Option<Aerosol> {
        let flare = self.flare()?;
        let per_g = flare.particles_per_g?;
        let n = self.x.len();
        let weight = self.cfg.source.mass_g / n as f64 * per_g;
        let h = self.cell_edge();
        let mut cells = Cells::new(h, self.flow.center(self.t));
        let mut total = 0.0;
        for i in 0..n {
            if self.emitted(i) {
                total += weight;
                cells.add([self.x[i], self.y[i], self.z[i]], weight);
            }
        }
        let cm3 = h * h * h * 1e6;
        let stats = cells.stats();
        let peak = stats.peak.map_or(0.0, |p| p.1 / cm3);
        let mean = if total > 0.0 {
            stats.sum_sq / total / cm3
        } else {
            0.0
        };
        Some(Aerosol {
            flare: flare.id.to_string(),
            particles_per_g: per_g,
            total,
            cell_m: h,
            peak_per_cm3: peak,
            particles_in_peak_cell: stats.peak.map_or(0, |p| p.2),
            peak_cell_center_m: stats.peak.map(|p| p.0),
            mean_per_cm3: mean,
            peak_larger_than_1um_per_cm3: flare.frac_larger_than_1um.map(|f| f * peak),
            mean_larger_than_1um_per_cm3: flare.frac_larger_than_1um.map(|f| f * mean),
        })
    }

    fn v1_summary(&self, emitted: usize) -> Option<V1Summary> {
        let (th, st) = (self.thermo.as_ref()?, self.v1.as_ref()?);
        let m = emitted.max(1) as f64;
        let mut to_window = Vec::new();
        let mut in_window = Vec::new();
        let (mut act_win, mut act_tot) = ((0.0, 0.0), (0.0, 0.0));
        let (mut n_win_extrap, mut n_cold, mut n_cold_extrap) = (0usize, 0usize, 0usize);
        for i in 0..self.x.len() {
            if !self.emitted(i) {
                continue;
            }
            if st.t_window_first[i].is_finite() {
                to_window.push(st.t_window_first[i]);
                in_window.push(st.time_in_window[i]);
                let tw = st.t_min_window[i];
                act_win.0 += agi::o24(tw);
                act_win.1 += agi::m25(tw);
                if !agi::measured(tw) {
                    n_win_extrap += 1;
                }
            }
            let tc = st.t_min_cloud[i];
            if tc.is_finite() && tc < 0.0 {
                act_tot.0 += agi::o24(tc);
                act_tot.1 += agi::m25(tc);
                n_cold += 1;
                if !agi::measured(tc) {
                    n_cold_extrap += 1;
                }
            }
        }
        let reached = to_window.len();
        // The ceil(emitted / 2)-th fastest arrival, if that many arrived.
        let half = emitted.div_ceil(2).max(1);
        let time_to_half_in_window_s = (reached >= half).then(|| {
            let mut t = to_window.clone();
            t.sort_by(f64::total_cmp);
            t[half - 1]
        });
        let agi_summary = (self.cfg.source.agent == Agent::Agi).then(|| AgiSummary {
            activated_in_window: SchemePair {
                o24: act_win.0 / m,
                m25: act_win.1 / m,
            },
            activated_total: SchemePair {
                o24: act_tot.0 / m,
                m25: act_tot.1 / m,
            },
            frac_in_window_extrapolated: n_win_extrap as f64 / reached.max(1) as f64,
            frac_total_extrapolated: n_cold_extrap as f64 / n_cold.max(1) as f64,
            measured_range_c: agi::MEASURED_RANGE_C,
            ice_nuclei: Some(self.ice_nuclei(st)),
        });
        let (we, wc) = (th.window_env(), th.window_core());
        Some(V1Summary {
            lcl_m: th.lcl_m(),
            cape_j_kg: th.cape_j_kg(),
            window_c: th.window_c(),
            window_env_m: [we.warm_edge_m, we.cold_edge_m],
            window_core_m: [wc.warm_edge_m, wc.cold_edge_m],
            frac_reached_window: reached as f64 / m,
            time_to_window_s: quantiles(to_window),
            time_to_half_in_window_s,
            time_in_window_s: quantiles(in_window),
            agi: agi_summary,
        })
    }
}
