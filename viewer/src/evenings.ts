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

/** The season's evenings as winds for the sweep, with cloud base at the page's updraft floor.
 * Each is turned so that, seen from its moving storm, the air at cloud base comes from +y: the
 * top of the map. The average over them then keeps the side that matters. */
export function windCases(s: Season, floorM: number) {
  return seasons[s].evenings.map((ev) => {
    // Along and left of the storm's motion: from the updraft toward where that air comes from.
    const [, along, left] = ev.wind.find(([z]) => z === 0)!;
    const from = [ev.motion_m_s - along, -left], n = Math.hypot(from[0], from[1]);
    const [fa, fl] = [from[0] / n, from[1] / n];
    const turn = (a: number, l: number): [number, number] => [r2(a * fl - l * fa), r2(a * fa + l * fl)];
    return {
      wind: ev.wind
        .map(([z, a, l]) => {
          const [u, v] = turn(a, l);
          return { z: Math.round(floorM + z), u, v };
        })
        .filter((l) => l.z >= 0),
      motion: turn(ev.motion_m_s, 0),
    };
  });
}

/** Share of evenings whose inflow comes from each direction, counterclockwise from the way the
 * storm moves, rad. */
export function inflowRose(s: Season): { angle: number; width: number; share: number }[] {
  const { rose, soundings } = seasons[s];
  const width = (2 * Math.PI) / rose.length;
  return rose.map((count, k) => ({ angle: k * width, width, share: count / soundings }));
}

const pct = (x: number) => `${Math.round(x * 100)} %`;
/** How often the inflow comes from each side of the storm's track. */
export function sideWords(s: Season): string {
  const d = seasons[s].sides;
  return `right ${pct(d.right)}, left ${pct(d.left)}, ahead ${pct(d.ahead)}, behind ${pct(d.behind)}`;
}

export function seasonWords(s: Season): string {
  const d = seasons[s];
  const [y0, y1] = data.years;
  return (
    `Average over ${d.evenings.length} evenings, picked from ${d.soundings.toLocaleString("en-US")} balloon soundings with storm-supporting air (${s === "spring" ? "April and May" : "June to September"}, ${y0}–${y1}). ` +
    `Each is turned so that its inflow, the low-level air as the moving storm meets it, comes from the top of the map. ` +
    `On ${pct(d.leaning)} the wind shear is strong enough to lean an updraft; the model's stays upright, so its shares are less certain then.`
  );
}
