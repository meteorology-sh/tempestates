// The parts of `tempestates-case` and `tempestates-recommendation` (sim_core::recommend)
// the operator page reads. The engine owns the format; these types only describe it.

export interface LatLon {
  lat: number;
  lon: number;
}

export interface Case {
  format: "tempestates-case";
  version: 1;
  name: string;
  ground_elevation_m: number;
  cell: { position?: LatLon; motion_m_s: [number, number]; stage: "growing" | "mature" | "decaying" };
  drone: { ceiling_ft_msl?: number; range_km?: number; launch?: LatLon };
  base: {
    storm: { w_max: number; updraft_radius: number; top: number; [k: string]: unknown };
    source: { agent: string; flare?: string; mass_g: number; burn_duration: number; [k: string]: unknown };
    thermo?: { source?: string; window_c: [number, number]; [k: string]: unknown };
    [k: string]: unknown;
  };
  perturb?: { motion_offset_m_s?: number; [k: string]: unknown };
  search?: Record<string, number>;
  severe_limits?: { max_cape_j_kg?: number; max_bulk_shear_0_6km_m_s?: number };
}

export interface Spread {
  median: number;
  min: number;
  max: number;
  n: number;
  of: number;
}

export interface Guidance {
  id: "plume_model" | "leading_edge_rule" | "cloud_model_rule";
  label: string;
  rule: string;
  source: string;
  position?: [number, number, number];
  note?: string;
  reachable: boolean;
  time_to_half_s?: Spread;
  share_reached?: Spread;
  in_zone: boolean;
}

export interface Rec {
  format: "tempestates-recommendation";
  decision: "go" | "hold" | "no_go";
  release?: {
    east_m: number;
    north_m: number;
    agl_m: number;
    msl_m: number;
    distance_m: number;
    bearing_deg: number;
    relation: string;
    position?: LatLon;
    from_launch_m?: number;
  };
  zone: [number, number][];
  zone_cell_m: number;
  confidence?: { level: string; members: number; members_delivering: number; members_in_zone: number; rule_in_zone: boolean };
  guidance: Guidance[];
  member_best: ([number, number, number] | null)[];
  setting: {
    cloud_base_agl_m: number;
    ceiling_agl_m: number;
    ground_elevation_m: number;
    cape_j_kg?: number | null;
    bulk_shear_0_6km_m_s: number;
    severe_screen: string;
    window_c: [number, number];
    sounding_source?: string;
  };
  grid: {
    x: number[];
    y: number[];
    z: number[];
    level: number;
    median_time_s: (number | null)[];
    near_best_share: number[];
    in_zone: boolean[];
    reachable: boolean[];
  };
  text: {
    decision: string;
    reason: string;
    location: string;
    altitude: string;
    when: string;
    effect: string;
    confidence: string;
    basis: string;
    why: string[];
  };
  case: Case;
}

export interface Flare {
  id: string;
  label: string;
  agent: "agi" | "hygroscopic";
  mass_g: number;
  burn_s: [number, number] | null;
}
