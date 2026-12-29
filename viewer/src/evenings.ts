// Real Texas evenings: which side of the storm its low-level air comes from, and the winds of
// a few evenings to light the flare in. The file is written by scripts/inflow_side.py from the
// 00 UTC weather balloons of seven stations in and near Texas (docs/research/PARAMETERS.md).

import data from "./texas-evenings.json";

export type Season = "summer" | "spring";
/** The release map's wind: the storm's own, or a season's evenings. */
export type MapWind = "own" | Season;

type SeasonData = {
  months: number[];
  soundings: number;
  sides: { right: number; left: number; ahead: number; behind: number };
  rose: number[];
  leaning: number;
  evenings: { station: string; time: string; motion_m_s: number; wind: number[][] }[];
};
const seasons = data.seasons as Record<Season, SeasonData>;

export const isSeason = (w: string | null): w is Season => w === "summer" || w === "spring";
export const eveningCount = (s: Season) => seasons[s].evenings.length;

const r2 = (x: number) => Math.round(x * 100) / 100;

/** The season's evenings as winds for the sweep, turned so that every storm moves the way the
 * page's storm does, with cloud base at the page's updraft floor. */
export function windCases(s: Season, motion: [number, number], floorM: number) {
  const sp = Math.hypot(motion[0], motion[1]);
  const [e, n] = sp > 0.05 ? [motion[0] / sp, motion[1] / sp] : [0, 1];
  return seasons[s].evenings.map((ev) => ({
    wind: ev.wind
      .map(([z, along, left]) => ({ z: Math.round(floorM + z), u: r2(along * e - left * n), v: r2(along * n + left * e) }))
      .filter((l) => l.z >= 0),
    motion: [r2(ev.motion_m_s * e), r2(ev.motion_m_s * n)] as [number, number],
  }));
}

/** Share of evenings whose inflow comes from each direction, as unit vectors (east, north)
 * from the updraft around the page's storm motion. */
export function inflowRose(s: Season, motion: [number, number]): { angle: number; width: number; share: number }[] {
  const track = Math.atan2(motion[1], motion[0]);
  const { rose, soundings } = seasons[s];
  const width = (2 * Math.PI) / rose.length;
  return rose.map((count, k) => ({ angle: track + k * width, width, share: count / soundings }));
}

const pct = (x: number) => `${Math.round(x * 100)} %`;
export function seasonWords(s: Season): string {
  const d = seasons[s];
  const [y0, y1] = data.years;
  return (
    `Average over ${d.evenings.length} evenings, picked from ${d.soundings.toLocaleString("en-US")} balloon soundings with storm-supporting air (${s === "spring" ? "April and May" : "June to September"}, ${y0}–${y1}). ` +
    `Seen from the moving storm, the low-level air comes from the right on ${pct(d.sides.right)} of them, the left on ${pct(d.sides.left)}, ahead on ${pct(d.sides.ahead)} and behind on ${pct(d.sides.behind)}. ` +
    `On ${pct(d.leaning)} the wind shear is strong enough to lean an updraft; the model's stays upright, so its shares are less certain then.`
  );
}
