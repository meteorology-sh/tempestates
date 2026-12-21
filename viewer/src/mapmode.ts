// Response-map mode: controls, readout, the severe screen, and the link to the 3D plume.

import { sweep_run_config } from "./wasm/sim_wasm.js";
import exampleMapUrl from "../../examples/maps/sweep-v1-wk82.map.json?url";
import hygroMapUrl from "../../examples/maps/sweep-v1-wk82-hygroscopic.map.json?url";
import lifecycleMapUrl from "../../examples/maps/sweep-v1-wk82-lifecycle.map.json?url";
import downdraftMapUrl from "../../examples/maps/sweep-v1-wk82-downdraft.map.json?url";
import mafMapUrl from "../../examples/maps/sweep-v1-maf-20250804.map.json?url";
import mafHrrrMapUrl from "../../examples/maps/sweep-v1-maf-20250804-hrrr.map.json?url";
import mafFineMapUrl from "../../examples/maps/sweep-v1-maf-20250804-fine.map.json?url";
import mafTexarcMapUrl from "../../examples/maps/sweep-v1-maf-20250804-texarc.map.json?url";
import mafTexarcNarrowMapUrl from "../../examples/maps/sweep-v1-maf-20250804-texarc-narrow.map.json?url";
import { rampCss } from "./palette";
import { ageLabel, fmt, info, MapView, METRIC_INFO, num, PanelSpec, pointAxes, pointIndex, rangeOf, ResponseMap, severeExceeded, soundingKind } from "./mapview";

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

export const MAP_EXAMPLES: Record<string, string> = {
  "sweep-v1-wk82": exampleMapUrl,
  "sweep-v1-wk82-hygroscopic": hygroMapUrl,
  "sweep-v1-wk82-lifecycle": lifecycleMapUrl,
  "sweep-v1-wk82-downdraft": downdraftMapUrl,
  "sweep-v1-maf-20250804": mafMapUrl,
  "sweep-v1-maf-20250804-hrrr": mafHrrrMapUrl,
  "sweep-v1-maf-20250804-fine": mafFineMapUrl,
  "sweep-v1-maf-20250804-texarc": mafTexarcMapUrl,
  "sweep-v1-maf-20250804-texarc-narrow": mafTexarcNarrowMapUrl,
};

const MAP_LABELS: Record<string, string> = {
  "sweep-v1-wk82": "V1 · standard storm",
  "sweep-v1-wk82-hygroscopic": "V1 · hygroscopic flare",
  "sweep-v1-wk82-lifecycle": "V1 · storm life cycle",
  "sweep-v1-wk82-downdraft": "V1 · downdraft and outflow",
  "sweep-v1-maf-20250804": "V1 · observed sounding, Midland 2025-08-04 00 UTC",
  "sweep-v1-maf-20250804-hrrr": "V1 · HRRR model sounding, Midland 2025-08-04 00 UTC (same grid)",
  "sweep-v1-maf-20250804-fine": "V1 · observed Midland sounding, 500 m grid around the best release",
  "sweep-v1-maf-20250804-texarc": "V1 · observed Midland sounding, cloud-base updraft from Texas seeding flights (same grid)",
  "sweep-v1-maf-20250804-texarc-narrow": "V1 · as above, updraft radius 1.5–2 km (same grid)",
};

/** Metrics shown in the readout for every point, when the map has them. */
const READOUT = [
  "near_best.time_to_half_in_window_s",
  "near_best.frac_reached_window",
  "near_best.frac_ingested",
  "near_best.lifecycle.frac_ingested_first_half_life",
  "time_to_half_in_window_s",
  "w_at_release_m_s",
  "frac_ingested",
  "frac_reached_window",
  "time_to_window_p50_s",
  "time_in_window_p50_s",
  "agi.activated_total.o24",
  "agi.activated_total.m25",
  "agi.frac_total_extrapolated",
  "agi.ice_nuclei.peak_per_litre",
  "agi.ice_nuclei.mean_per_litre",
  "aerosol.peak_per_cm3",
  "aerosol.mean_per_cm3",
  "ccn.frac_entered_cloud",
  "ccn.at_entry_p50_per_cm3",
  "ccn.at_entry_p90_per_cm3",
  "lifecycle.frac_ingested_first_half_life",
  "sinks.anvil",
  "sinks.flank",
  "sinks.ever_in_downdraft",
  "sinks.outflow",
  "fate.missed_below_base",
  "fate.missed_aloft",
];

export interface MapModeHost {
  badgeFor: (fidelity: string, agent: string, lifecycle: boolean, downdraft: boolean, sounding: string | null) => string;
  setBadge: (text: string) => void;
  openInPlume: (configJson: string, label: string, slot: "a" | "b") => void;
}

function check(map: any): ResponseMap {
  if (map?.format !== "tempestates-response-map") throw new Error("expected a tempestates response map");
  if (map.version !== 1 && map.version !== 2) throw new Error(`map format version ${map.version} is outside the versions this viewer reads (1 and 2)`);
  if (map.version === 2 && !map.cloud_age_s) throw new Error("map format version 2 needs cloud_age_s");
  return map as ResponseMap;
}

export class MapMode {
  private view: MapView;
  private a: ResponseMap | null = null;
  private b: ResponseMap | null = null;
  private metricSel = $<HTMLSelectElement>("map-metric");
  private zSel = $<HTMLSelectElement>("map-z");
  private ageSel = $<HTMLSelectElement>("map-age");
  private ySel = $<HTMLSelectElement>("map-y");
  private compareSel = $<HTMLSelectElement>("map-compare");
  private memberSel = $<HTMLSelectElement>("map-member");
  private inspect = $<HTMLInputElement>("map-inspect");
  private shared = $<HTMLInputElement>("map-shared");
  active = false;

  constructor(private host: MapModeHost, params: URLSearchParams) {
    this.view = new MapView($("mapview") as HTMLCanvasElement);
    const sourceSel = $<HTMLSelectElement>("map-source");
    for (const name of Object.keys(MAP_EXAMPLES)) sourceSel.add(new Option(MAP_LABELS[name] ?? name, name));
    sourceSel.addEventListener("change", () => MAP_EXAMPLES[sourceSel.value] && this.loadUrl(MAP_EXAMPLES[sourceSel.value]));
    $<HTMLInputElement>("map-file").addEventListener("change", (e) => this.loadFile(e, "a"));
    $<HTMLInputElement>("map-file-b").addEventListener("change", (e) => this.loadFile(e, "b"));
    for (const el of [this.metricSel, this.zSel, this.ySel, this.compareSel, this.inspect, this.shared]) {
      el.addEventListener("change", () => this.redraw());
    }
    // A new cloud age keeps the selected release position and moves the selection to it.
    this.ageSel.addEventListener("change", () => {
      const sel = this.view.selected;
      if (sel?.map.cloud_age_s) {
        const [ix, iy, iz] = pointAxes(sel.map, sel.i);
        const ia = Math.min(Number(this.ageSel.value), sel.map.cloud_age_s.length - 1);
        this.view.selected = { map: sel.map, i: pointIndex(sel.map, ix, iy, iz, ia) };
      }
      this.redraw();
    });
    const canvas = $("mapview");
    canvas.addEventListener("mousemove", (e) => {
      this.view.hover = this.view.pick(e.clientX, e.clientY);
      this.redraw();
    });
    canvas.addEventListener("mouseleave", () => {
      this.view.hover = null;
      this.redraw();
    });
    canvas.addEventListener("click", (e) => {
      const hit = this.view.pick(e.clientX, e.clientY);
      if (hit) this.view.selected = hit;
      this.redraw();
    });
    $("map-open").addEventListener("click", () => this.openSelected("a"));
    $("map-open-b").addEventListener("click", () => this.openSelected("b"));
    window.addEventListener("resize", () => this.active && this.redraw());
    this.initial = params;
  }

  private initial: URLSearchParams | null;

  async loadUrl(url: string) {
    try {
      const res = await fetch(url);
      this.setA(check(await res.json()));
    } catch (e) {
      this.error(e);
    }
  }

  private loadFile(e: Event, slot: "a" | "b") {
    const file = (e.target as HTMLInputElement).files?.[0];
    if (!file) return;
    file.text().then((t) => {
      try {
        const map = check(JSON.parse(t));
        if (slot === "a") {
          const sel = $<HTMLSelectElement>("map-source");
          let opt = Array.from(sel.options).find((o) => o.value === "(file)");
          if (!opt) sel.add((opt = new Option("", "(file)")));
          opt.text = `(file: ${file.name})`;
          sel.value = "(file)";
          this.setA(map);
        }
        else this.setB(map, file.name);
      } catch (err) {
        this.error(err);
      }
    });
  }

  private error(e: unknown) {
    $("map-error").textContent = String(e instanceof Error ? e.message : e);
  }

  private setA(map: ResponseMap) {
    $("map-error").textContent = "";
    this.a = map;
    this.b = null;
    this.view.selected = null;
    const keep = this.metricSel.value;
    this.metricSel.innerHTML = "";
    const names = Object.keys(METRIC_INFO).filter((k) => map.metrics[k]);
    for (const k of Object.keys(map.metrics)) if (!names.includes(k)) names.push(k);
    for (const k of names) this.metricSel.add(new Option(info(k).label, k));
    this.zSel.innerHTML = "";
    map.z.forEach((z, k) => this.zSel.add(new Option(`${z.toFixed(0)} m`, String(k))));
    this.ySel.innerHTML = "";
    map.y.forEach((y, k) => this.ySel.add(new Option(`${(y / 1000).toFixed(1)} km`, String(k))));
    this.ageSel.innerHTML = "";
    (map.cloud_age_s ?? []).forEach((_, k) => this.ageSel.add(new Option(ageLabel(map, k), String(k))));
    $("map-age-row").hidden = !map.cloud_age_s;
    this.memberSel.innerHTML = "";
    for (let m = 0; m < map.spec.members; m++) this.memberSel.add(new Option(`${m + 1} of ${map.spec.members}`, String(m)));
    const p = this.initial;
    this.initial = null;
    this.metricSel.value = p?.get("metric") && map.metrics[p.get("metric")!] ? p.get("metric")! : map.metrics[keep] ? keep : names[0];
    this.zSel.value = p?.get("z") ?? "0";
    if (!this.zSel.value) this.zSel.value = "0";
    this.ageSel.value = p?.get("age") ?? "0";
    if (map.cloud_age_s && !this.ageSel.value) this.ageSel.value = "0";
    this.ySel.value = p?.get("y") ?? String(Math.floor(map.y.length / 2));
    if (!this.ySel.value) this.ySel.value = String(Math.floor(map.y.length / 2));
    this.fillCompare(p?.get("compare") ?? "");
    if (p?.get("point")) this.view.selected = { map, i: Number(p.get("point")) };
    this.describe();
    this.redraw();
    // `mapb=<example>` opens a second example map beside this one.
    const b = p?.get("mapb");
    if (b && MAP_EXAMPLES[b]) {
      fetch(MAP_EXAMPLES[b])
        .then((r) => r.json())
        .then((j) => this.setB(check(j), MAP_LABELS[b] ?? b))
        .catch((e) => this.error(e));
    }
  }

  private setB(map: ResponseMap, name: string) {
    const a = this.a;
    if (!a) return;
    const same = (u: number[], v: number[]) => u.length === v.length && u.every((x, k) => Math.abs(x - v[k]) < 1e-6);
    if (!same(a.x, map.x) || !same(a.y, map.y) || !same(a.z, map.z)) {
      this.error(`map B (${name}) has a different release grid; comparison needs the same grid`);
      return;
    }
    $("map-error").textContent = "";
    this.b = map;
    this.fillCompare("B");
    this.redraw();
  }

  private fillCompare(want: string) {
    const a = this.a!;
    this.compareSel.innerHTML = "";
    this.compareSel.add(new Option("nothing", ""));
    if (this.b) this.compareSel.add(new Option("map B, same metric", "B"));
    for (const k of Object.keys(a.metrics)) this.compareSel.add(new Option(`A: ${info(k).label}`, `A:${k}`));
    this.compareSel.value = Array.from(this.compareSel.options).some((o) => o.value === want) ? want : "";
  }

  private describe() {
    const a = this.a!;
    const env = a.environment;
    const lines = [
      `${a.spec.members} members per point · ${a.spec.base.particles} particles per run · ${a.x.length}×${a.y.length}×${a.z.length} release points` +
        (a.cloud_age_s ? ` × ${a.cloud_age_s.length} cloud ages` : ""),
      `spread: ${a.spread}`,
      `0–6 km bulk shear ${env.bulk_shear_0_6km_m_s.toFixed(1)} m/s` +
        (env.cape_j_kg !== null ? ` · CAPE ${env.cape_j_kg.toFixed(0)} J/kg (surface parcel, dry-bulb temperature)` : "") +
        (env.lcl_m !== null ? ` · cloud base ${env.lcl_m.toFixed(0)} m` : ""),
      `severe screen: ${env.severe_screen}${env.severe_screen === "unset" || env.severe_screen === "not set" ? " (set max_cape_j_kg and max_bulk_shear_0_6km_m_s in the sweep spec to apply it)" : ""}`,
    ];
    $("map-env").textContent = lines.join("\n");
    $("map-severe").hidden = !severeExceeded(a);
    const notes = $("map-notes");
    notes.innerHTML = "";
    for (const n of a.notes) {
      const li = document.createElement("li");
      li.textContent = n;
      notes.appendChild(li);
    }
    const { spec, metrics, ...header } = a;
    void metrics;
    $("map-header").textContent = JSON.stringify({ ...header, spec: { ...spec, base: "(see Open this release in 3D)" } }, null, 1);
  }

  show(on: boolean) {
    this.active = on;
    if (on && !this.a) {
      const want = this.initial?.get("map");
      const name = want && MAP_EXAMPLES[want] ? want : Object.keys(MAP_EXAMPLES)[0];
      $<HTMLSelectElement>("map-source").value = name;
      this.loadUrl(MAP_EXAMPLES[name]);
    }
    if (on) this.redraw();
  }

  private panels(): PanelSpec[][] {
    const a = this.a!;
    const metric = this.metricSel.value;
    const iz = Number(this.zSel.value);
    const iy = Number(this.ySel.value);
    const ia = Number(this.ageSel.value) || 0;
    // A map without an age axis (or with fewer ages) shows its only, or last, age.
    const ageOf = (map: ResponseMap) => (map.cloud_age_s ? Math.min(ia, map.cloud_age_s.length - 1) : 0);
    const stamp = severeExceeded(a)
      ? !this.inspect.checked
        ? "Severe screen exceeded: release positions shown for inspection only"
        : "Severe screen exceeded: model inspection only"
      : undefined;
    const cmp = this.compareSel.value;
    const second: { map: ResponseMap; metric: string; tag: string } | null =
      cmp === "B" && this.b ? { map: this.b, metric, tag: "B" } : cmp.startsWith("A:") ? { map: a, metric: cmp.slice(2), tag: "A" } : null;
    let rA = rangeOf(a, metric);
    let rB = second ? rangeOf(second.map, second.metric) : rA;
    const unitsMatch = second && info(second.metric).unit === info(metric).unit;
    if (second && this.shared.checked && unitsMatch) {
      rA = rB = [Math.min(rA[0], rB[0]), Math.max(rA[1], rB[1])];
    }
    const zLabel = `${a.z[iz].toFixed(0)} m`;
    const yLabel = `${(a.y[iy] / 1000).toFixed(1)} km north`;
    const make = (map: ResponseMap, m: string, r: [number, number], tag: string): PanelSpec[] => {
      const screen = severeExceeded(map);
      const hide = screen && !this.inspect.checked;
      const age = ageOf(map);
      const at = map.cloud_age_s ? `, cloud ${ageLabel(map, age)} old at release` : "";
      return [
        { map, metric: m, range: r, kind: "plan", index: iz, age, title: `${tag}${info(m).label} · plan view, release at ${zLabel}${at}`, showValues: !hide, stamp: screen ? stamp : undefined },
        { map, metric: m, range: r, kind: "slice", index: iy, age, title: `${tag}${info(m).label} · vertical slice at ${yLabel}${at}`, showValues: !hide, stamp: screen ? stamp : undefined },
      ];
    };
    const left = make(a, metric, rA, second ? "A: " : "");
    if (!second) return [[left[0]], [left[1]]];
    const right = make(second.map, second.metric, rB, `${second.tag === "B" ? "B" : "A"}: `);
    this.legend("map-ramp-b", rB, second.metric, true);
    return [
      [left[0], right[0]],
      [left[1], right[1]],
    ];
  }

  private legend(id: string, r: [number, number], metric: string, visible: boolean) {
    const wrap = $(`${id}-wrap`);
    wrap.hidden = !visible;
    if (!visible) return;
    $(id).style.background = rampCss();
    const m = info(metric);
    $(`${id}-lo`).textContent = `${num(m, r[0])} ${m.unit}`;
    $(`${id}-hi`).textContent = `${num(m, r[1])} ${m.unit}`;
    $(`${id}-title`).textContent = m.label;
  }

  redraw() {
    if (!this.active || !this.a) return;
    const a = this.a;
    const rows = this.panels();
    this.legend("map-ramp", rows[0][0].range, this.metricSel.value, true);
    if (rows[0].length === 1) this.legend("map-ramp-b", [0, 1], this.metricSel.value, false);
    this.view.draw(rows);
    this.host.setBadge(`${this.host.badgeFor(a.fidelity, a.spec.base.source.agent, !!a.spec.base.storm.lifecycle, !!a.spec.base.storm.downdraft, soundingKind(a.spec.base.thermo?.source))} · response map · spread shown as dots`);
    this.readout();
  }

  private readout() {
    const hit = this.view.hover ?? this.view.selected;
    const a = this.a!;
    const closed = !this.view.selected || this.view.selected.map !== a || (severeExceeded(a) && !this.inspect.checked);
    $<HTMLButtonElement>("map-open").disabled = closed;
    $<HTMLButtonElement>("map-open-b").disabled = closed;
    const box = $("map-readout");
    box.innerHTML = "";
    const say = (t: string) => {
      const d = document.createElement("div");
      d.className = "where";
      d.textContent = t;
      box.appendChild(d);
    };
    if (!hit) return say("Point at a cell to read it; click to select it.");
    const map = hit.map;
    if (severeExceeded(map) && !this.inspect.checked) return say("Severe screen exceeded: fields withheld.");
    const i = hit.i;
    const [ix, iy, iz, ia] = pointAxes(map, i);
    say(
      `${hit === this.view.selected ? "Selected" : "Pointer"}${map === this.b ? " (map B)" : ""}: ${(map.x[ix] / 1000).toFixed(1)} km east, ${(map.y[iy] / 1000).toFixed(1)} km north, ${map.z[iz].toFixed(0)} m` +
        (map.cloud_age_s ? `, cloud ${ageLabel(map, ia)} old` : "") +
        (map.below_uav_ignition_limit[i] ? " (below the 105 m UAV ignition limit)" : ""),
    );
    const table = document.createElement("table");
    const row = (cells: string[], head = false) => {
      const tr = table.insertRow();
      for (const c of cells) {
        const td = document.createElement(head ? "th" : "td");
        td.textContent = c;
        tr.appendChild(td);
      }
    };
    row(["", "mean", "± sd", "min … max", "n"], true);
    for (const k of READOUT) {
      const f = map.metrics[k];
      if (!f) continue;
      if (f.mean[i] === null) row([info(k).label, "—", "", "undefined for every member", "0"]);
      else row([info(k).label, fmt(k, f.mean[i]), fmt(k, f.sd[i]), `${fmt(k, f.min[i])} … ${fmt(k, f.max[i])}`, `${f.n[i]}/${map.spec.members}`]);
    }
    box.appendChild(table);
  }

  private openSelected(slot: "a" | "b") {
    const sel = this.view.selected;
    if (!sel || !this.a || sel.map !== this.a) return;
    try {
      const m = Number(this.memberSel.value);
      const cfg = sweep_run_config(JSON.stringify(sel.map.spec), sel.i, m);
      this.host.openInPlume(cfg, `map point ${sel.i}, member ${m + 1}`, slot);
    } catch (e) {
      this.error(e);
    }
  }
}
