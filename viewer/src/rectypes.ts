// The parts of `tempestates-case` and `tempestates-recommendation` (sim_core::recommend)
// the operator page reads. The engine owns the format; these types only describe it.

export interface LatLon {
  lat: number;
  lon: number;
}

export interface Case {
  format: "tempestates-case";
  version: 2;
  name: string;
  ground_elevation_m: number;
  cell: {
    position?: LatLon;
    position_error_m?: number;
    motion_m_s: [number, number];
    stage: "growing" | "mature" | "decaying";
  };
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
  go_min_share?: number;
  /** Peak updraft `factor × √(2·CAPE)`, the factor drawn per storm variation. */
  updraft_from_cape?: { factor?: [number, number] };
}

export interface Spread {
  median: number;
  min: number;
  max: number;
  n: number;
  of: number;
}

export interface Expected {
  mean: number;
  min: number;
  max: number;
}

export interface Choice {
  id: "aim" | "ahead" | "under" | "leading_edge_rule" | "cloud_model_rule";
  label: string;
  rule: string;
  source: string;
  position?: [number, number, number];
  note?: string;
  reachable: boolean;
  expected?: Expected;
  share_on_point?: Expected;
  time_to_half_s?: Spread;
}

export type Direction = "ahead" | "behind" | "left" | "right" | "lower" | "higher";

export interface Margin {
  direction: Direction;
  distance_m?: number;
  checked_m: number;
  limit: string;
}

export interface Offset {
  direction: Direction;
  distance_m: number;
  share?: number;
}

export interface Rec {
  format: "tempestates-recommendation";
  version: 2;
  decision: "go" | "hold" | "no_go";
  release?: {
    east_m: number;
    north_m: number;
    ahead_m: number;
    left_m: number;
    agl_m: number;
    msl_m: number;
    distance_m: number;
    bearing_deg: number;
    relation: string;
    position?: LatLon;
    from_launch_m?: number;
  };
  expected?: Expected;
  margins: Margin[];
  offsets: Offset[];
  confidence?: { level: string; members: number; members_agreeing: number; rule_agrees: boolean };
  choices: Choice[];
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
    /** The storm feeds from above a cool layer at the ground. */
    elevated?: { from_agl_m: number; cape_j_kg: number };
    /** Set when the updraft comes from CAPE. */
    updraft?: { cape_j_kg: number; parcel_w_m_s: number; factor: [number, number]; w_max_m_s: [number, number] };
  };
  grid: {
    heading_deg: number;
    along: number[];
    across: number[];
    z: number[];
    level: number;
    share: number[];
    expected: number[];
    reachable: boolean[];
  };
  text: {
    decision: string;
    reason: string;
    plan: string;
    location: string;
    altitude: string;
    when: string;
    effect: string;
    margin: string;
    compare: string;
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
