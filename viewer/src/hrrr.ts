// Reads one HRRR model column from NOAA's archive on AWS (the `noaa-hrrr-bdp-pds` bucket
// that weatherman's server also reads). The `.idx` beside each pressure-level file
// (`wrfprs`) names every record's byte offset; only the records the column needs are read,
// and each only as far as the column's grid point (the engine's GRIB2 reader says how far).
// S3 ignores multi-range requests, so every range is its own request, and each must come
// back 206 (Partial Content).
//
// No imports, so `scripts/check-hrrr-fetch.mjs` can run it under Node as well as the page.

export const ARCHIVE = "https://noaa-hrrr-bdp-pds.s3.amazonaws.com";
/** HRRR's hourly forecasts reach 18 h. */
export const MAX_FHOUR = 18;
const HOUR = 3_600_000;

/** The engine's `HrrrColumn`. */
export type ColumnSink = {
  needed(prefix: Uint8Array): number;
  add(order: number, name: string, level: string, bytes: Uint8Array): void;
  tsv(): string;
};

export type IdxRow = { order: number; start: number; end: number | null; name: string; level: string };

export type Cycle = {
  /** Model run (initialisation) time. */
  run: Date;
  fhour: number;
  url: string;
  /** YYYY-MM-DDTHH, as the column file names it. */
  label: string;
};

export type Progress = { records: number; of: number; bytes: number };

export type Fetcher = (url: string, init?: RequestInit) => Promise<Response>;

const pad = (n: number) => String(n).padStart(2, "0");

export function floorHour(t: Date): Date {
  return new Date(Math.floor(t.getTime() / HOUR) * HOUR);
}

export function cycleAt(run: Date, fhour: number): Cycle {
  const ymd = `${run.getUTCFullYear()}${pad(run.getUTCMonth() + 1)}${pad(run.getUTCDate())}`;
  const hh = pad(run.getUTCHours());
  return {
    run,
    fhour,
    url: `${ARCHIVE}/hrrr.${ymd}/conus/hrrr.t${hh}z.wrfprsf${pad(fhour)}.grib2`,
    label: `${run.getUTCFullYear()}-${pad(run.getUTCMonth() + 1)}-${pad(run.getUTCDate())}T${hh}`,
  };
}

export function parseIdx(text: string): IdxRow[] {
  const lines = text.trim().split("\n");
  return lines.map((line, i) => {
    const p = line.split(":");
    const next = lines[i + 1]?.split(":")[1];
    return { order: Number(p[0]), start: Number(p[1]), end: next != null ? Number(next) - 1 : null, name: p[3], level: p[4] };
  });
}

/**
 * The newest run with a file valid at `valid` (floored to the hour): the analysis of that
 * hour if it is in the archive, else the forecast from the latest earlier run, up to 18 h.
 */
export async function findCycle(valid: Date, get: Fetcher = fetch, signal?: AbortSignal): Promise<{ cycle: Cycle; rows: IdxRow[] }> {
  const at = floorHour(valid);
  for (let back = 0; back <= MAX_FHOUR; back++) {
    const cycle = cycleAt(new Date(at.getTime() - back * HOUR), back);
    if (cycle.run.getTime() > Date.now()) continue;
    let res: Response;
    try {
      res = await get(`${cycle.url}.idx`, { signal });
    } catch (e) {
      if (signal?.aborted) throw e;
      throw new Error(`NOAA's HRRR archive did not answer (${e instanceof Error ? e.message : e}). Check the connection.`);
    }
    if (res.ok) return { cycle, rows: parseIdx(await res.text()) };
    // A missing file reads 404 (or 403 where listing is refused).
    if (res.status !== 404 && res.status !== 403) throw new Error(`NOAA's HRRR archive answered ${res.status} for ${cycle.url}.idx`);
  }
  throw new Error(`No HRRR run in the archive is valid at ${at.toISOString().slice(0, 13)} UTC: the newest runs reach ${MAX_FHOUR} h ahead.`);
}

async function range(get: Fetcher, url: string, from: number, to: number | null, signal?: AbortSignal): Promise<Uint8Array> {
  for (let attempt = 0; ; attempt++) {
    try {
      const res = await get(url, { headers: { Range: `bytes=${from}-${to ?? ""}` }, signal });
      if (res.status === 206) return new Uint8Array(await res.arrayBuffer());
      // A 200 would be the whole 400 MB file.
      if (res.status === 200) {
        await res.body?.cancel();
        throw new Error("the archive ignored the byte range");
      }
      if (res.status < 500 || attempt >= 3) throw new Error(`the archive answered ${res.status}`);
    } catch (e) {
      if (signal?.aborted || attempt >= 3) throw e;
    }
    await new Promise((r) => setTimeout(r, 500 * (attempt + 1)));
  }
}

function concat(a: Uint8Array, b: Uint8Array): Uint8Array {
  const c = new Uint8Array(a.length + b.length);
  c.set(a);
  c.set(b, a.length);
  return c;
}

/**
 * Read the column's records into `sink`, `concurrency` at a time. Each record is read
 * from its start, first as far as the mean share of a record earlier ones needed (64 KiB
 * for the first), then as far as the sink asks.
 */
export async function readColumn(
  cycle: Cycle,
  rows: IdxRow[],
  sink: ColumnSink,
  wants: (name: string, level: string) => boolean,
  onProgress: (p: Progress) => void = () => {},
  opts: { get?: Fetcher; concurrency?: number; signal?: AbortSignal } = {},
): Promise<{ records: number; bytes: number; requests: number }> {
  const get = opts.get ?? fetch;
  const picks = rows.filter((r) => wants(r.name, r.level));
  if (!picks.length) throw new Error("The HRRR index lists none of the column's records.");
  // Mean share of a record that the column's point needed, so far.
  let share = 0;
  let shares = 0;
  let next = 0;
  let done = 0;
  let bytes = 0;
  let requests = 0;
  const one = async (r: IdxRow) => {
    const size = r.end != null ? r.end - r.start + 1 : Infinity;
    const first = share > 0 && Number.isFinite(size) ? Math.ceil(size * share * 1.05) + 8192 : 65536;
    const last = (n: number) => (r.end != null ? Math.min(r.start + n - 1, r.end) : r.start + n - 1);
    let have = await range(get, cycle.url, r.start, last(first), opts.signal);
    requests++;
    bytes += have.length;
    let need = 0;
    for (let ask = 0; ; ask++) {
      need = sink.needed(have);
      if (need <= have.length) break;
      if (ask >= 4) throw new Error(`${r.name} at ${r.level}: the record did not settle on a length`);
      const more = await range(get, cycle.url, r.start + have.length, last(need), opts.signal);
      requests++;
      bytes += more.length;
      have = concat(have, more);
    }
    sink.add(r.order, r.name, r.level, have);
    if (Number.isFinite(size)) share = (share * shares + Math.min(1, need / size)) / ++shares;
    done++;
    onProgress({ records: done, of: picks.length, bytes });
  };
  // The first record alone: it fixes the grid point the others are read at.
  await one(picks[next++]);
  await Promise.all(
    Array.from({ length: opts.concurrency ?? 8 }, async () => {
      while (next < picks.length) await one(picks[next++]);
    }),
  );
  return { records: done, bytes, requests };
}
