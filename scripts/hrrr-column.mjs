#!/usr/bin/env node
// Extract one HRRR model column at a point from NOAA's HRRR archive on AWS
// (https://noaa-hrrr-bdp-pds.s3.amazonaws.com), for `data-prep hrrr-config`.
//
//   node scripts/hrrr-column.mjs --cycle 2025-08-04T00 --fhour 0 --lat 31.9425 --lon -102.1891 -o column.tsv
//
// Reads the pressure-level file (wrfprs): height, temperature, dew point and wind on
// every pressure level, the surface pressure and height, 2 m temperature and dew point,
// 10 m wind, and HRRR's own CAPE, LCL and equilibrium-level heights (for comparison
// only). Only those records are downloaded, by byte range from the file's .idx, and
// decoded with ECMWF eccodes (`grib_get`, `grib_ls`; Debian package libeccodes-tools)
// at the grid point nearest the requested one. Winds are written as stored, grid-relative
// on HRRR's Lambert conformal grid, with the grid keys `data-prep` needs to rotate them.
//
// Needs network access and eccodes. Not run in CI; `data-prep` is tested on a committed
// column.

import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync, openSync, writeSync, closeSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const ARCHIVE = "https://noaa-hrrr-bdp-pds.s3.amazonaws.com";

function args() {
  const a = process.argv.slice(2);
  const o = { fhour: 0, out: null };
  for (let i = 0; i < a.length; i++) {
    const v = a[i + 1];
    switch (a[i]) {
      case "--cycle": o.cycle = v; i++; break;
      case "--fhour": o.fhour = Number(v); i++; break;
      case "--lat": o.lat = Number(v); i++; break;
      case "--lon": o.lon = Number(v); i++; break;
      case "-o": o.out = v; i++; break;
      default: throw new Error(`unknown argument ${a[i]}`);
    }
  }
  const m = /^(\d{4})-(\d{2})-(\d{2})T(\d{2})$/.exec(o.cycle ?? "");
  if (!m || !Number.isFinite(o.lat) || !Number.isFinite(o.lon) || !Number.isInteger(o.fhour)) {
    throw new Error("usage: --cycle YYYY-MM-DDTHH --fhour N --lat LAT --lon LON [-o out.tsv]");
  }
  o.ymd = `${m[1]}${m[2]}${m[3]}`;
  o.hh = m[4];
  return o;
}

/** Records to keep: [name, level] where level is the .idx's level text. */
function wanted(name, level) {
  if (/^\d+(\.\d+)? mb$/.test(level)) return ["HGT", "TMP", "DPT", "UGRD", "VGRD"].includes(name);
  const keep = {
    "PRES:surface": 1, "HGT:surface": 1,
    "TMP:2 m above ground": 1, "DPT:2 m above ground": 1,
    "UGRD:10 m above ground": 1, "VGRD:10 m above ground": 1,
    "CAPE:surface": 1,
    "HGT:level of adiabatic condensation from sfc": 1,
    "HGT:equilibrium level": 1,
  };
  return keep[`${name}:${level}`] === 1;
}

async function get(url, range) {
  for (let attempt = 0; ; attempt++) {
    const r = await fetch(url, range ? { headers: { Range: `bytes=${range[0]}-${range[1] ?? ""}` } } : {});
    if (r.ok) return Buffer.from(await r.arrayBuffer());
    if (attempt >= 3) throw new Error(`${url}: HTTP ${r.status}`);
    await new Promise((res) => setTimeout(res, 1000 * (attempt + 1)));
  }
}

async function main() {
  const o = args();
  const f = String(o.fhour).padStart(2, "0");
  const url = `${ARCHIVE}/hrrr.${o.ymd}/conus/hrrr.t${o.hh}z.wrfprsf${f}.grib2`;
  const idx = (await get(`${url}.idx`)).toString("utf8").trim().split("\n");
  const rows = idx.map((line) => {
    const p = line.split(":");
    return { start: Number(p[1]), name: p[3], level: p[4] };
  });
  const picks = [];
  rows.forEach((r, i) => {
    if (wanted(r.name, r.level)) picks.push([r.start, i + 1 < rows.length ? rows[i + 1].start - 1 : null]);
  });
  const dir = mkdtempSync(join(tmpdir(), "hrrr-"));
  try {
    const file = join(dir, "column.grib2");
    const parts = new Array(picks.length);
    let next = 0;
    await Promise.all(
      Array.from({ length: 8 }, async () => {
        while (next < picks.length) {
          const k = next++;
          parts[k] = await get(url, picks[k]);
        }
      }),
    );
    const fd = openSync(file, "w");
    for (const p of parts) writeSync(fd, p);
    closeSync(fd);

    // The nearest-point search on the Lambert grid is slow, so it runs once, on the first
    // record; every record shares the grid, and the rest are read at that index.
    const point = `${o.lat},${o.lon},1`;
    const near = execFileSync("grib_ls", ["-w", "count=1", "-l", point, file], { encoding: "utf8" });
    const m = /index=(\d+)\s+latitude=(\S+)\s+longitude=(\S+)\s+distance=(\S+)\s+\(Km\)/.exec(
      near.slice(near.indexOf("Grid Point chosen")),
    );
    if (!m) throw new Error(`could not read the nearest grid point:\n${near}`);
    const index = m[1];
    const shape = execFileSync("grib_get", ["-w", "count=1", "-p", "Nx,Ny", file], { encoding: "utf8" }).trim().replace(/\s+/, "x");
    // grib_get prints the value at an index straight after the last key, with no space, so
    // the keys and the values come from two passes over the same records, in file order.
    const run = (a) => execFileSync("grib_get", a, { encoding: "utf8", maxBuffer: 1 << 26 }).trim().split("\n");
    // `level` is a whole number of hPa, so HRRR's 1013.2 hPa level reads 1013; the
    // pressure comes from the fixed-surface value (Pa) and its decimal scale instead.
    const keys = run([
      "-p",
      "shortName,typeOfLevel,level,gridType,Nx,Ny,scaledValueOfFirstFixedSurface,scaleFactorOfFirstFixedSurface",
      file,
    ]);
    const vals = run(["-F", "%.9g", "-i", index, file]);
    if (keys.length !== vals.length || keys.length !== picks.length) {
      throw new Error(`${picks.length} records fetched, ${keys.length} decoded, ${vals.length} values`);
    }
    const grid = execFileSync(
      "grib_get",
      ["-w", "count=1", "-p", "gridType,LoVInDegrees,Latin1InDegrees,Latin2InDegrees,uvRelativeToGrid", file],
      { encoding: "utf8" },
    ).trim().split(/\s+/);
    let lon = Number(m[3]);
    if (lon > 180) lon -= 360;

    const lines = [
      "# tempestates HRRR column v1",
      `# source ${url}`,
      `# cycle ${o.cycle} fhour ${o.fhour}`,
      `# requested ${o.lat} ${o.lon}`,
      `# nearest ${Number(m[2])} ${lon} distance_km ${Number(m[4])} index ${index}`,
      `# grid ${grid[0]} LoV ${grid[1]} Latin1 ${grid[2]} Latin2 ${grid[3]} uvRelativeToGrid ${grid[4]}`,
      "shortName\ttypeOfLevel\tlevel\tvalue",
    ];
    keys.forEach((line, k) => {
      const [shortName, typeOfLevel, whole, gridType, nx, ny, scaled, scale] = line.trim().split(/\s+/);
      // Every record must be on the grid the index was found on.
      if (gridType !== grid[0] || `${nx}x${ny}` !== shape) throw new Error(`record on another grid: ${line}`);
      let level = whole;
      if (typeOfLevel === "isobaricInhPa") {
        const hpa = Number(scaled) / 10 ** Number(scale) / 100;
        if (Math.round(hpa) !== Number(whole) && Math.floor(hpa) !== Number(whole)) {
          throw new Error(`pressure ${hpa} hPa does not match level ${whole}: ${line}`);
        }
        level = String(Math.round(hpa * 100) / 100);
      }
      lines.push([shortName, typeOfLevel, level, vals[k].trim()].join("\t"));
    });
    const text = lines.join("\n") + "\n";
    if (o.out) writeFileSync(o.out, text);
    else process.stdout.write(text);
    process.stderr.write(`${picks.length} records from ${url}\n`);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

main().catch((e) => {
  console.error(e.message ?? e);
  process.exit(1);
});
