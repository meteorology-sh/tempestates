// WebGL2 renderer: plume particles coloured by one per-particle value, plus reference
// lines for the storm (ground grid, updraft axis, rings at cloud base, top, and the
// seeding-window edges). Scene units are km: x east, y north, z up (drawn as the vertical
// axis). Particles and storm lines are storm-relative; `setOffset` moves them together
// over the fixed ground grid, which draws the ground frame.
import { lookAt, multiply, perspective, type Mat4 } from "./mat4";

// Colour ramp shared by the shader and the legend: violet -> blue -> teal -> yellow.
// Its dark end is kept light enough to read on the dark background.
export const RAMP: [number, number, number][] = [
  [0.45, 0.36, 0.9],
  [0.25, 0.58, 0.95],
  [0.2, 0.78, 0.7],
  [0.68, 0.87, 0.3],
  [1.0, 0.85, 0.2],
];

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
in float v_t;
in float v_nan;
out vec4 o;
void main() {
  if (v_nan > 0.5) { o = vec4(0.6, 0.6, 0.6, 0.6); return; }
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
  /** Seeding-window edges on the updraft axis [warm, cold], km; absent in V0. */
  windowKm?: [number | null, number | null];
  /** Prescribed downdraft, storm-relative. */
  downdraft?: { offsetKm: [number, number]; radiusKm: number; topKm: number };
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
  constructor(
    private canvas: HTMLCanvasElement,
    private orbit: Orbit = new Orbit(),
  ) {
    const gl = canvas.getContext("webgl2", { preserveDrawingBuffer: true });
    if (!gl) throw new Error("WebGL2 is not available in this browser");
    this.gl = gl;
    this.pProg = program(gl, PARTICLE_VS, PARTICLE_FS);
    this.lProg = program(gl, LINE_VS, LINE_FS);
    this.pBuf = gl.createBuffer()!;
    this.vBuf = gl.createBuffer()!;
    this.lBuf = gl.createBuffer()!;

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
    let drag = false;
    this.canvas.addEventListener("pointerdown", (e) => { drag = true; this.canvas.setPointerCapture(e.pointerId); });
    this.canvas.addEventListener("pointerup", () => { drag = false; });
    this.canvas.addEventListener("pointermove", (e) => {
      if (!drag) return;
      const o = this.orbit;
      o.yaw -= e.movementX * 0.005;
      o.pitch = Math.max(-1.4, Math.min(1.4, o.pitch + e.movementY * 0.005));
    });
    this.canvas.addEventListener("wheel", (e) => {
      e.preventDefault();
      this.orbit.dist = Math.max(5, Math.min(120, this.orbit.dist * Math.exp(e.deltaY * 0.001)));
    }, { passive: false });
  }

  /** Reference geometry: ground grid, updraft axis, rings at cloud base, top, and window edges. */
  setStorm(g: StormGeometry) {
    const gl = this.gl;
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
    end(first, [0.35, 0.4, 0.5, 0.7], false);
    // No updraft (radius 0): no column to draw.
    first = begin();
    if (g.radiusKm > 0) {
      seg([0, 0, 0], [0, 0, g.topKm]);
      ring(g.cloudBaseKm, g.radiusKm);
      ring(g.topKm, g.radiusKm);
    }
    end(first, [0.35, 0.4, 0.5, 0.7]);

    // Prescribed downdraft: its axis, a ring at its top, and a ring near the ground where
    // its outflow spreads.
    if (g.downdraft) {
      const d = g.downdraft;
      first = begin();
      seg([d.offsetKm[0], d.offsetKm[1], 0], [d.offsetKm[0], d.offsetKm[1], d.topKm]);
      ring(d.topKm, d.radiusKm, d.offsetKm[0], d.offsetKm[1]);
      ring(0.05, d.radiusKm, d.offsetKm[0], d.offsetKm[1]);
      ring(0.05, 2 * d.radiusKm, d.offsetKm[0], d.offsetKm[1]);
      end(first, [1.0, 0.55, 0.35, 0.8]);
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
      end(first, [0.4, 0.85, 1.0, 0.8]);
    }

    this.zmax = g.topKm;
    gl.bindBuffer(gl.ARRAY_BUFFER, this.lBuf);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(v), gl.STATIC_DRAW);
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
    const dpr = window.devicePixelRatio || 1;
    const w = Math.floor(this.canvas.clientWidth * dpr), h = Math.floor(this.canvas.clientHeight * dpr);
    if (this.canvas.width !== w || this.canvas.height !== h) {
      this.canvas.width = w;
      this.canvas.height = h;
    }
    gl.viewport(0, 0, w, h);
    gl.clearColor(0.055, 0.067, 0.086, 1);
    gl.clear(gl.COLOR_BUFFER_BIT);
    const { yaw, pitch, dist } = this.orbit;
    const target = [0, this.zmax * 0.4, 0];
    const eye = [
      target[0] + dist * Math.cos(pitch) * Math.sin(yaw),
      target[1] + dist * Math.sin(pitch),
      target[2] + dist * Math.cos(pitch) * Math.cos(yaw),
    ];
    const vp: Mat4 = multiply(perspective(0.9, w / Math.max(h, 1), 0.1, 500), lookAt(eye, target, [0, 1, 0]));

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
    gl.uniform3fv(gl.getUniformLocation(this.pProg, "u_ramp"), RAMP.flat());
    gl.bindVertexArray(this.pVao);
    gl.drawArrays(gl.POINTS, 0, this.count);
    gl.bindVertexArray(null);
  }
}
