// WebGL2 renderer: plume particles coloured by one per-particle value, plus reference
// lines for the storm (ground grid, updraft axis, rings at cloud base, top, and the
// seeding-window edges). Scene units are km: x east, y north, z up (drawn as the vertical
// axis). Particles and storm lines are storm-relative; `setOffset` moves them together
// over the fixed ground grid, which draws the ground frame. The release marker sits where
// the release starts, relative to the storm centre at t = 0, and can be dragged. When the
// drone moves in the frame shown, a line gives its track over the burn and a ring its place.
//
// Every colour comes from the brand palette in theme.css (see palette.ts): the ground
// grid, the updraft, the seeding window, the prescribed downdraft and the release marker
// are brand roles, and the particle ramp is the brand-derived sequential scale.
import { lookAt, multiply, perspective, type Mat4 } from "./mat4";
import { palette, type RGB } from "./palette";

type RGBA = [number, number, number, number];

// How close (CSS px) a press must be to the marker to drag it rather than turn the camera.
const GRAB_PX = 18;
const FOVY = 0.9;

const PARTICLE_VS = `#version 300 es
uniform mat4 u_vp;
uniform vec2 u_range;
uniform vec2 u_offset;
in vec3 a_pos;
in float a_val;
out float v_t;
out float v_nan;
void main() {
  vec3 p = a_pos + vec3(u_offset, 0.0);
  gl_Position = u_vp * vec4(p.x, p.z, -p.y, 1.0);
  gl_PointSize = 2.0;
  v_nan = isnan(a_val) ? 1.0 : 0.0;
  v_t = clamp((a_val - u_range.x) / max(u_range.y - u_range.x, 1e-9), 0.0, 1.0);
}`;
const PARTICLE_FS = `#version 300 es
precision mediump float;
uniform vec3 u_ramp[5];
uniform vec3 u_unknown;
in float v_t;
in float v_nan;
out vec4 o;
void main() {
  if (v_nan > 0.5) { o = vec4(u_unknown, 0.6); return; }
  float x = v_t * 4.0;
  int i = int(min(floor(x), 3.0));
  vec3 c = mix(u_ramp[i], u_ramp[i + 1], x - float(i));
  o = vec4(c, 0.85);
}`;
const LINE_VS = `#version 300 es
uniform mat4 u_vp;
uniform vec2 u_offset;
in vec3 a_pos;
void main() {
  vec3 p = a_pos + vec3(u_offset, 0.0);
  gl_Position = u_vp * vec4(p.x, p.z, -p.y, 1.0);
}`;
const LINE_FS = `#version 300 es
precision mediump float;
uniform vec4 u_color;
out vec4 o;
void main() { o = u_color; }`;

function program(gl: WebGL2RenderingContext, vs: string, fs: string): WebGLProgram {
  const make = (type: number, src: string) => {
    const s = gl.createShader(type)!;
    gl.shaderSource(s, src);
    gl.compileShader(s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s) ?? "shader error");
    return s;
  };
  const p = gl.createProgram()!;
  gl.attachShader(p, make(gl.VERTEX_SHADER, vs));
  gl.attachShader(p, make(gl.FRAGMENT_SHADER, fs));
  gl.linkProgram(p);
  if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(p) ?? "link error");
  return p;
}

export interface StormGeometry {
  radiusKm: number;
  cloudBaseKm: number;
  topKm: number;
  /** Height where the updraft starts, km; 0 for the ground. */
  baseKm?: number;
  /** Seeding-window edges on the updraft axis [warm, cold], km; absent in V0. */
  windowKm?: [number | null, number | null];
  /** Prescribed downdraft, storm-relative. */
  downdraft?: { offsetKm: [number, number]; radiusKm: number; topKm: number };
  /** A second updraft cell, storm-relative, with the main updraft's base and top. */
  newCell?: { offsetKm: [number, number]; radiusKm: number };
}

interface LineSet {
  first: number;
  count: number;
  color: [number, number, number, number];
  // Storm lines move with the storm in the ground frame; the ground grid does not.
  moves: boolean;
}

/** Orbit camera. Two renderers that share one move together (side-by-side comparison). */
export class Orbit {
  yaw = 0.8;
  pitch = 0.45;
  dist = 30;
}

export class Renderer {
  private gl: WebGL2RenderingContext;
  private pProg: WebGLProgram;
  private lProg: WebGLProgram;
  private pBuf: WebGLBuffer;
  private vBuf: WebGLBuffer;
  private lBuf: WebGLBuffer;
  private pVao: WebGLVertexArrayObject;
  private lVao: WebGLVertexArrayObject;
  private count = 0;
  private lines: LineSet[] = [];
  private zmax = 12;
  private range: [number, number] = [0, 1];
  private offset: [number, number] = [0, 0];
  private stormVerts: number[] = [];
  private stormLines: LineSet[] = [];
  private release: [number, number, number] | null = null;
  /** The drone's velocity in the frame shown, km/s, and the burn time, s. */
  private drone: { velocity: [number, number]; burnS: number } = { velocity: [0, 0], burnS: 0 };
  private t = 0;
  // The camera of the last draw, for picking.
  private cam: { vp: Mat4; eye: number[]; target: number[]; w: number; h: number } | null = null;
  /** Brand colours for the storm lines and the release marker, read once at construction. */
  private readonly storm: { grid: RGBA; updraft: RGBA; window: RGBA; downdraft: RGBA; release: RGBA; unknown: RGB };
  /** Called while the release marker is dragged (`done` false) and once on release (`done`
   * true), with the new release start in km. Unset: the marker cannot be dragged. */
  onRelease: ((p: [number, number, number], done: boolean) => void) | null = null;
  constructor(
    private canvas: HTMLCanvasElement,
    private orbit: Orbit = new Orbit(),
  ) {
    const gl = canvas.getContext("webgl2", { preserveDrawingBuffer: true });
    if (!gl) throw new Error("WebGL2 is unavailable in this browser");
    this.gl = gl;
    this.pProg = program(gl, PARTICLE_VS, PARTICLE_FS);
    this.lProg = program(gl, LINE_VS, LINE_FS);
    this.pBuf = gl.createBuffer()!;
    this.vBuf = gl.createBuffer()!;
    this.lBuf = gl.createBuffer()!;

    // Brand roles: grid hairline, updraft primary, window accent, downdraft secondary,
    // release marker ink, particles with no value inked-muted.
    const t = palette();
    this.storm = {
      grid: [...t.hairline, 0.7],
      updraft: [...t.primary, 1],
      window: [...t.accent, 0.9],
      downdraft: [...t.secondary, 0.9],
      release: [...t.ink, 0.95],
      unknown: t["ink-muted"],
    };

    this.pVao = gl.createVertexArray()!;
    gl.bindVertexArray(this.pVao);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.pBuf);
    const pLoc = gl.getAttribLocation(this.pProg, "a_pos");
    gl.enableVertexAttribArray(pLoc);
    gl.vertexAttribPointer(pLoc, 3, gl.FLOAT, false, 0, 0);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.vBuf);
    const vLoc = gl.getAttribLocation(this.pProg, "a_val");
    gl.enableVertexAttribArray(vLoc);
    gl.vertexAttribPointer(vLoc, 1, gl.FLOAT, false, 0, 0);

    this.lVao = gl.createVertexArray()!;
    gl.bindVertexArray(this.lVao);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.lBuf);
    const lLoc = gl.getAttribLocation(this.lProg, "a_pos");
    gl.enableVertexAttribArray(lLoc);
    gl.vertexAttribPointer(lLoc, 3, gl.FLOAT, false, 0, 0);
    gl.bindVertexArray(null);

    gl.enable(gl.BLEND);
    gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
    this.bindInput();
  }

  private bindInput() {
    let drag: "orbit" | "release" | null = null;
    const c = this.canvas;
    c.addEventListener("pointerdown", (e) => {
      drag = this.onRelease && this.nearRelease(e) ? "release" : "orbit";
      if (drag === "release") c.style.cursor = "grabbing";
      c.setPointerCapture(e.pointerId);
    });
    const up = () => {
      if (drag === "release" && this.release && this.onRelease) this.onRelease(this.release, true);
      drag = null;
      c.style.cursor = "";
    };
    c.addEventListener("pointerup", up);
    c.addEventListener("pointercancel", up);
    c.addEventListener("pointermove", (e) => {
      if (drag === "release" && this.release) {
        const q = this.pointOnLevel(e, this.release[2]);
        if (!q) return;
        this.release = [q[0], q[1], this.release[2]];
        this.upload();
        this.onRelease?.(this.release, false);
      } else if (drag === "orbit") {
        const o = this.orbit;
        o.yaw -= e.movementX * 0.005;
        o.pitch = Math.max(-1.4, Math.min(1.4, o.pitch + e.movementY * 0.005));
      } else {
        c.style.cursor = this.onRelease && this.nearRelease(e) ? "grab" : "";
      }
    });
    c.addEventListener("wheel", (e) => {
      e.preventDefault();
      this.orbit.dist = Math.max(5, Math.min(120, this.orbit.dist * Math.exp(e.deltaY * 0.001)));
    }, { passive: false });
  }

  /** Scene point (km, x east, y north, z up) to CSS pixels in the canvas; null behind the camera. */
  private toScreen(p: [number, number, number]): [number, number] | null {
    if (!this.cam) return null;
    const m = this.cam.vp;
    const v = [p[0], p[2], -p[1], 1];
    const clip = [0, 1, 2, 3].map((r) => m[r] * v[0] + m[4 + r] * v[1] + m[8 + r] * v[2] + m[12 + r] * v[3]);
    if (clip[3] <= 0) return null;
    const w = this.canvas.clientWidth, h = this.canvas.clientHeight;
    return [((clip[0] / clip[3] + 1) / 2) * w, ((1 - clip[1] / clip[3]) / 2) * h];
  }

  /** The release marker's position on screen, CSS px from the canvas's top left; null if hidden. */
  releaseScreen(): [number, number] | null {
    return this.release ? this.toScreen(this.release) : null;
  }

  private nearRelease(e: PointerEvent): boolean {
    if (!this.release) return false;
    const s = this.toScreen(this.release);
    return !!s && Math.hypot(s[0] - e.offsetX, s[1] - e.offsetY) <= GRAB_PX;
  }

  /** Where the pointer's ray meets the level z = `zKm`, in scene km (x east, y north). */
  private pointOnLevel(e: PointerEvent, zKm: number): [number, number] | null {
    if (!this.cam) return null;
    const { eye, target } = this.cam;
    const w = this.canvas.clientWidth, h = this.canvas.clientHeight;
    const nx = (2 * e.offsetX) / w - 1, ny = 1 - (2 * e.offsetY) / h;
    const norm = (a: number[]) => {
      const l = Math.hypot(a[0], a[1], a[2]) || 1;
      return a.map((x) => x / l);
    };
    const cross = (a: number[], b: number[]) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    const f = norm([target[0] - eye[0], target[1] - eye[1], target[2] - eye[2]]);
    const r = norm(cross(f, [0, 1, 0]));
    const u = cross(r, f);
    const t = Math.tan(FOVY / 2);
    const d = [0, 1, 2].map((k) => f[k] + r[k] * nx * t * (w / Math.max(h, 1)) + u[k] * ny * t);
    // Drawn coordinates are (x, z, -y): the level is drawn y = zKm.
    if (Math.abs(d[1]) < 1e-6) return null;
    const s = (zKm - eye[1]) / d[1];
    if (s <= 0) return null;
    const x = eye[0] + s * d[0], y = -(eye[2] + s * d[2]);
    const lim = 40;
    return [Math.max(-lim, Math.min(lim, x)), Math.max(-lim, Math.min(lim, y))];
  }

  /** The release start, km (east, north, height), relative to the storm centre at t = 0; null hides it. */
  setRelease(p: [number, number, number] | null) {
    this.release = p;
    this.upload();
  }

  /** The drone's velocity in the frame shown, km/s, for the burn, and the model time, s. */
  setDrone(velocity: [number, number], burnS: number, t: number) {
    const now = Math.min(t, burnS);
    if (velocity[0] === this.drone.velocity[0] && velocity[1] === this.drone.velocity[1] && burnS === this.drone.burnS && (now === this.t || Math.hypot(...velocity) === 0)) return;
    this.drone = { velocity, burnS };
    this.t = now;
    this.upload();
  }

  /** Reference geometry: ground grid, updraft axis, rings at cloud base, top, and window edges. */
  setStorm(g: StormGeometry) {
    const v: number[] = [];
    this.lines = [];
    const begin = () => v.length / 3;
    const end = (first: number, color: [number, number, number, number], moves = true) =>
      this.lines.push({ first, count: v.length / 3 - first, color, moves });
    const seg = (a: number[], b: number[]) => v.push(...a, ...b);
    const ring = (z: number, r: number, cx = 0, cy = 0) => {
      const n = 64;
      for (let k = 0; k < n; k++) {
        const a0 = (k / n) * Math.PI * 2, a1 = ((k + 1) / n) * Math.PI * 2;
        seg([cx + r * Math.cos(a0), cy + r * Math.sin(a0), z], [cx + r * Math.cos(a1), cy + r * Math.sin(a1), z]);
      }
    };

    let first = begin();
    const half = 20;
    for (let i = -half; i <= half; i += 5) {
      seg([i, -half, 0], [i, half, 0]);
      seg([-half, i, 0], [half, i, 0]);
    }
    end(first, this.storm.grid, false);
    // No updraft (radius 0): no column to draw.
    first = begin();
    if (g.radiusKm > 0) {
      seg([0, 0, g.baseKm ?? 0], [0, 0, g.topKm]);
      if (g.baseKm) ring(g.baseKm, g.radiusKm);
      ring(g.cloudBaseKm, g.radiusKm);
      ring(g.topKm, g.radiusKm);
    }
    if (g.newCell) {
      const [ox, oy] = g.newCell.offsetKm;
      seg([ox, oy, g.baseKm ?? 0], [ox, oy, g.topKm]);
      if (g.baseKm) ring(g.baseKm, g.newCell.radiusKm, ox, oy);
      ring(g.cloudBaseKm, g.newCell.radiusKm, ox, oy);
      ring(g.topKm, g.newCell.radiusKm, ox, oy);
    }
    end(first, this.storm.updraft);

    // Prescribed downdraft: its axis, a ring at its top, and a ring near the ground where
    // its outflow spreads.
    if (g.downdraft) {
      const d = g.downdraft;
      first = begin();
      seg([d.offsetKm[0], d.offsetKm[1], 0], [d.offsetKm[0], d.offsetKm[1], d.topKm]);
      ring(d.topKm, d.radiusKm, d.offsetKm[0], d.offsetKm[1]);
      ring(0.05, d.radiusKm, d.offsetKm[0], d.offsetKm[1]);
      ring(0.05, 2 * d.radiusKm, d.offsetKm[0], d.offsetKm[1]);
      end(first, this.storm.downdraft);
    }

    if (g.windowKm) {
      first = begin();
      for (const z of g.windowKm) if (z !== null) ring(z, g.radiusKm * 1.15);
      const [w, c] = g.windowKm;
      if (w !== null && c !== null) {
        // Vertical ticks joining the two edges mark the window as a slab.
        for (let k = 0; k < 8; k++) {
          const a = (k / 8) * Math.PI * 2, r = g.radiusKm * 1.15;
          seg([r * Math.cos(a), r * Math.sin(a), w], [r * Math.cos(a), r * Math.sin(a), c]);
        }
      }
      end(first, this.storm.window);
    }

    this.zmax = g.topKm;
    this.stormVerts = v;
    this.stormLines = this.lines;
    this.upload();
  }

  /** Storm lines plus the release marker into the line buffer. */
  private upload() {
    const v = [...this.stormVerts];
    this.lines = [...this.stormLines];
    const p = this.release;
    if (p) {
      // A stalk from the ground, a cross and ring at the release height, a cross on the ground.
      // It does not move with the storm: the release start is fixed at t = 0.
      const first = v.length / 3;
      const seg = (a: number[], b: number[]) => v.push(...a, ...b);
      const [x, y, z] = p;
      seg([x, y, 0], [x, y, z]);
      for (const [h, a] of [[z, 0.8], [0.02, 0.4]]) {
        seg([x - a, y, h], [x + a, y, h]);
        seg([x, y - a, h], [x, y + a, h]);
      }
      const n = 32, rr = 0.5;
      for (let k = 0; k < n; k++) {
        const a0 = (k / n) * Math.PI * 2, a1 = ((k + 1) / n) * Math.PI * 2;
        seg([x + rr * Math.cos(a0), y + rr * Math.sin(a0), z], [x + rr * Math.cos(a1), y + rr * Math.sin(a1), z]);
      }
      this.lines.push({ first, count: v.length / 3 - first, color: this.storm.release, moves: false });
      const { velocity: [vx, vy], burnS } = this.drone;
      if (Math.hypot(vx, vy) * burnS > 0.05) {
        const track = v.length / 3;
        seg([x, y, z], [x + vx * burnS, y + vy * burnS, z]);
        const [r, g, b] = this.storm.release;
        this.lines.push({ first: track, count: v.length / 3 - track, color: [r, g, b, 0.5], moves: false });
        if (this.t > 0 && this.t < burnS) {
          const ring = v.length / 3;
          const cx = x + vx * this.t, cy = y + vy * this.t;
          for (let k = 0; k < n; k++) {
            const a0 = (k / n) * Math.PI * 2, a1 = ((k + 1) / n) * Math.PI * 2;
            seg([cx + 0.25 * Math.cos(a0), cy + 0.25 * Math.sin(a0), z], [cx + 0.25 * Math.cos(a1), cy + 0.25 * Math.sin(a1), z]);
          }
          seg([cx, cy, 0], [cx, cy, z]);
          this.lines.push({ first: ring, count: v.length / 3 - ring, color: this.storm.release, moves: false });
        }
      }
    }
    const gl = this.gl;
    gl.bindBuffer(gl.ARRAY_BUFFER, this.lBuf);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(v), gl.DYNAMIC_DRAW);
  }

  /** The GPU (or software rasterizer) WebGL reports, for stating where a budget was measured. */
  glRenderer(): string {
    const gl = this.gl;
    const ext = gl.getExtension("WEBGL_debug_renderer_info");
    return String(gl.getParameter(ext ? ext.UNMASKED_RENDERER_WEBGL : gl.RENDERER));
  }

  /** Shift particles and storm lines over the ground grid, km (the ground frame). */
  setOffset(xKm: number, yKm: number) {
    this.offset = [xKm, yKm];
  }

  /** Block until the GPU has finished, so a timing includes the draw (benchmark only). */
  finish() {
    this.gl.finish();
  }

  /** Storm-relative particle positions in metres (flat x,y,z) and one value per particle. */
  setParticles(posM: Float32Array, values: Float32Array, range: [number, number]) {
    const gl = this.gl;
    const km = new Float32Array(posM.length);
    for (let i = 0; i < posM.length; i++) km[i] = posM[i] / 1000;
    this.count = km.length / 3;
    this.range = range;
    gl.bindBuffer(gl.ARRAY_BUFFER, this.pBuf);
    gl.bufferData(gl.ARRAY_BUFFER, km, gl.DYNAMIC_DRAW);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.vBuf);
    gl.bufferData(gl.ARRAY_BUFFER, values, gl.DYNAMIC_DRAW);
  }

  draw() {
    const gl = this.gl;
    const t = palette();
    const dpr = window.devicePixelRatio || 1;
    const w = Math.floor(this.canvas.clientWidth * dpr), h = Math.floor(this.canvas.clientHeight * dpr);
    if (this.canvas.width !== w || this.canvas.height !== h) {
      this.canvas.width = w;
      this.canvas.height = h;
    }
    gl.viewport(0, 0, w, h);
    gl.clearColor(t.ground[0], t.ground[1], t.ground[2], 1);
    gl.clear(gl.COLOR_BUFFER_BIT);
    const { yaw, pitch, dist } = this.orbit;
    const target = [0, this.zmax * 0.4, 0];
    const eye = [
      target[0] + dist * Math.cos(pitch) * Math.sin(yaw),
      target[1] + dist * Math.sin(pitch),
      target[2] + dist * Math.cos(pitch) * Math.cos(yaw),
    ];
    const vp: Mat4 = multiply(perspective(FOVY, w / Math.max(h, 1), 0.1, 500), lookAt(eye, target, [0, 1, 0]));
    this.cam = { vp, eye, target, w, h };

    gl.useProgram(this.lProg);
    gl.uniformMatrix4fv(gl.getUniformLocation(this.lProg, "u_vp"), false, vp);
    gl.bindVertexArray(this.lVao);
    const colorLoc = gl.getUniformLocation(this.lProg, "u_color");
    const lineOffset = gl.getUniformLocation(this.lProg, "u_offset");
    for (const set of this.lines) {
      gl.uniform4f(colorLoc, ...set.color);
      gl.uniform2f(lineOffset, set.moves ? this.offset[0] : 0, set.moves ? this.offset[1] : 0);
      gl.drawArrays(gl.LINES, set.first, set.count);
    }

    gl.useProgram(this.pProg);
    gl.uniformMatrix4fv(gl.getUniformLocation(this.pProg, "u_vp"), false, vp);
    gl.uniform2f(gl.getUniformLocation(this.pProg, "u_range"), this.range[0], this.range[1]);
    gl.uniform2f(gl.getUniformLocation(this.pProg, "u_offset"), this.offset[0], this.offset[1]);
    gl.uniform3fv(gl.getUniformLocation(this.pProg, "u_ramp"), t.ramp.flat());
    gl.uniform3fv(gl.getUniformLocation(this.pProg, "u_unknown"), t["ink-muted"]);
    gl.bindVertexArray(this.pVao);
    gl.drawArrays(gl.POINTS, 0, this.count);
    gl.bindVertexArray(null);
  }
}