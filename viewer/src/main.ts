import init, { Simulation } from "./wasm/sim_wasm.js";
import baseline from "../../examples/v0-baseline.json?raw";
import { Renderer } from "./render";

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

async function main() {
  await init();

  // The badge is always visible: every picture carries its fidelity layer.
  $("badge").textContent = `${Simulation.fidelity()} · prescribed kinematic storm · plume transport only · no nucleation, no rain`;

  const renderer = new Renderer($("view") as HTMLCanvasElement);
  const configBox = $<HTMLTextAreaElement>("config");
  configBox.value = baseline;

  let sim: Simulation | null = null;
  let playing = true;

  function start() {
    $("error").textContent = "";
    try {
      sim?.free();
      sim = new Simulation(configBox.value);
      const cfg = JSON.parse(configBox.value);
      renderer.setStorm({
        radiusKm: cfg.storm.updraft_radius / 1000,
        cloudBaseKm: cfg.storm.cloud_base / 1000,
        topKm: cfg.storm.top / 1000,
      });
    } catch (e) {
      sim = null;
      $("error").textContent = String(e instanceof Error ? e.message : e);
    }
  }

  $("play").addEventListener("click", () => {
    playing = !playing;
    $("play").textContent = playing ? "Pause" : "Play";
  });
  $("reset").addEventListener("click", start);
  $("apply").addEventListener("click", start);
  start();

  const speed = $<HTMLInputElement>("speed");
  function frame() {
    if (sim) {
      if (playing && !sim.finished()) sim.step(Number(speed.value));
      renderer.setParticles(sim.positions());
      $("clock").textContent = `t = ${sim.time().toFixed(0)} s${sim.finished() ? " (finished)" : ""}`;
      $("summary").textContent = sim.summary_json();
    }
    renderer.draw();
    requestAnimationFrame(frame);
  }
  requestAnimationFrame(frame);
}

main().catch((e) => {
  document.body.textContent = `failed to start: ${e instanceof Error ? e.message : e}`;
});
