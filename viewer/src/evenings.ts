// The storms that a Texas seeding season brings: which side of the storm its low-level air comes
// from, and winds measured on a few dozen evenings, which stand for all of them. The file is written by scripts/inflow_side.py from the
// 00 UTC weather balloons of seven stations in and near Texas (docs/research/PARAMETERS.md).

import data from "./texas-evenings.json";

type Months = "summer" | "spring";
/** The whole seeding season, or a part of it. */
export type Season = "all" | Months;
/** The storms of the release map: the one on the page, or the range a season brings. */
export type MapWind = "own" | Season;

type SeasonData = {
  months: number[];
  soundings: number;
  sides: { right: number; left: number; ahead: number; behind: number };
  rose: number[];
  leaning: number;
  evenings: { station: string; time: string; motion_m_s: number; wind: number[][] }[];
};
const { summer, spring } = data.seasons as Record<Months, SeasonData>;
/** Mean of both parts, each counting by its number of soundings. */
const pool = (f: (d: SeasonData) => number) => (f(summer) * summer.soundings + f(spring) * spring.soundings) / (summer.soundings + spring.soundings);
const seasons: Record<Season, SeasonData> = {
  summer,
  spring,
  // A quarter of the soundings are from spring, and so are 8 of the 32 evenings.
  all: {
    months: [...spring.months, ...summer.months],
    soundings: summer.soundings + spring.soundings,
    sides: { right: pool((d) => d.sides.right), left: pool((d) => d.sides.left), ahead: pool((d) => d.sides.ahead), behind: pool((d) => d.sides.behind) },
    rose: summer.rose.map((n, k) => n + spring.rose[k]),
    leaning: pool((d) => d.leaning),
    evenings: [...summer.evenings, ...spring.evenings.filter((_, k) => k % 3 === 1)],
  },
};

export const isSeason = (w: string | null): w is Season => w === "all" || w === "summer" || w === "spring";
/** Storms in the average, one per evening. */
export const stormCount = (s: Season) => seasons[s].evenings.length;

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

const MONTHS: Record<Season, string> = { all: "the seeding season, April to September", summer: "June to September", spring: "April and May" };
/** What the average covers; `varies` says what else changes from storm to storm. */
export function seasonWords(s: Season, varies: string): string {
  const d = seasons[s];
  const [y0, y1] = data.years;
  return (
    `Average over ${d.evenings.length} storms that stand for the range Texas has in ${MONTHS[s]}: ${varies}winds from ${d.soundings.toLocaleString("en-US")} balloon soundings with storm-supporting air (${y0}–${y1}). ` +
    `Each is turned so that its inflow, the low-level air as the moving storm meets it, comes from the top of the map. ` +
    `In ${pct(d.leaning)} the wind shear is strong enough to lean an updraft; the model's stays upright, so its shares are less certain then.`
  );
}
