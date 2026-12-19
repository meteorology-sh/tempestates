// WebGL2 renderer: plume particles plus a few reference lines for the storm.
// Scene units are km. Storm-relative frame: x east, y north, z up (drawn as the vertical axis).
import { lookAt, multiply, perspective, type Mat4 } from "./mat4";

const PARTICLE_VS = `#version 300 es
uniform mat4 u_vp;
uniform float u_zmax;
in vec3 a_pos;
out float v_h;
void main() {
  gl_Position = u_vp * vec4(a_pos.x, a_pos.z, -a_pos.y, 1.0);
  gl_PointSize = 2.0;
  v_h = clamp(a_pos.z / u_zmax, 0.0, 1.0);
}`;
const PARTICLE_FS = `#version 300 es
precision mediump float;
in float v_h;
out vec4 o;
void main() { o = vec4(mix(vec3(0.95, 0.75, 0.25), vec3(0.45, 0.8, 1.0), v_h), 0.85); }`;
const LINE_VS = `#version 300 es
uniform mat4 u_vp;
in vec3 a_pos;
void main() { gl_Position = u_vp * vec4(a_pos.x, a_pos.z, -a_pos.y, 1.0); }`;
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
}

export class Renderer {
  private gl: WebGL2RenderingContext;
  private pProg: WebGLProgram;
  private lProg: WebGLProgram;
  private pBuf: WebGLBuffer;
  private lBuf: WebGLBuffer;
  private pVao: WebGLVertexArrayObject;
  private lVao: WebGLVertexArrayObject;
  private count = 0;
  private lineVerts = 0;
  private zmax = 12;
  // orbit camera
  private yaw = 0.8;
  private pitch = 0.45;
  private dist = 30;

  constructor(private canvas: HTMLCanvasElement) {
    const gl = canvas.getContext("webgl2");
    if (!gl) throw new Error("WebGL2 is not available in this browser");
    this.gl = gl;
    this.pProg = program(gl, PARTICLE_VS, PARTICLE_FS);
    this.lProg = program(gl, LINE_VS, LINE_FS);
    this.pBuf = gl.createBuffer()!;
    this.lBuf = gl.createBuffer()!;
    this.pVao = this.makeVao(this.pProg, this.pBuf);
    this.lVao = this.makeVao(this.lProg, this.lBuf);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
    this.bindInput();
  }

  private makeVao(prog: WebGLProgram, buf: WebGLBuffer): WebGLVertexArrayObject {
    const gl = this.gl;
    const vao = gl.createVertexArray()!;
    gl.bindVertexArray(vao);
    gl.bindBuffer(gl.ARRAY_BUFFER, buf);
    const loc = gl.getAttribLocation(prog, "a_pos");
    gl.enableVertexAttribArray(loc);
    gl.vertexAttribPointer(loc, 3, gl.FLOAT, false, 0, 0);
    gl.bindVertexArray(null);
    return vao;
  }

  private bindInput() {
    let drag = false;
    this.canvas.addEventListener("pointerdown", (e) => { drag = true; this.canvas.setPointerCapture(e.pointerId); });
    this.canvas.addEventListener("pointerup", () => { drag = false; });
    this.canvas.addEventListener("pointermove", (e) => {
      if (!drag) return;
      this.yaw -= e.movementX * 0.005;
      this.pitch = Math.max(-1.4, Math.min(1.4, this.pitch + e.movementY * 0.005));
    });
    this.canvas.addEventListener("wheel", (e) => {
      e.preventDefault();
      this.dist = Math.max(5, Math.min(120, this.dist * Math.exp(e.deltaY * 0.001)));
    }, { passive: false });
  }

  /** Reference geometry: ground grid, updraft axis, and rings at cloud base and top. */
  setStorm(g: StormGeometry) {
    const gl = this.gl;
    const v: number[] = [];
    const seg = (a: number[], b: number[]) => v.push(...a, ...b);
    const half = 20;
    for (let i = -half; i <= half; i += 5) {
      seg([i, -half, 0], [i, half, 0]);
      seg([-half, i, 0], [half, i, 0]);
    }
    seg([0, 0, 0], [0, 0, g.topKm]);
    for (const z of [g.cloudBaseKm, g.topKm]) {
      const n = 64;
      for (let k = 0; k < n; k++) {
        const a0 = (k / n) * Math.PI * 2, a1 = ((k + 1) / n) * Math.PI * 2;
        seg([g.radiusKm * Math.cos(a0), g.radiusKm * Math.sin(a0), z], [g.radiusKm * Math.cos(a1), g.radiusKm * Math.sin(a1), z]);
      }
    }
    this.lineVerts = v.length / 3;
    this.zmax = g.topKm;
    gl.bindBuffer(gl.ARRAY_BUFFER, this.lBuf);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(v), gl.STATIC_DRAW);
  }

  /** Storm-relative particle positions in metres, flat x,y,z triples. */
  setParticles(posM: Float32Array) {
    const gl = this.gl;
    const km = new Float32Array(posM.length);
    for (let i = 0; i < posM.length; i++) km[i] = posM[i] / 1000;
    this.count = km.length / 3;
    gl.bindBuffer(gl.ARRAY_BUFFER, this.pBuf);
    gl.bufferData(gl.ARRAY_BUFFER, km, gl.DYNAMIC_DRAW);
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
    const target = [0, this.zmax * 0.4, 0];
    const eye = [
      target[0] + this.dist * Math.cos(this.pitch) * Math.sin(this.yaw),
      target[1] + this.dist * Math.sin(this.pitch),
      target[2] + this.dist * Math.cos(this.pitch) * Math.cos(this.yaw),
    ];
    const vp: Mat4 = multiply(perspective(0.9, w / Math.max(h, 1), 0.1, 500), lookAt(eye, target, [0, 1, 0]));

    gl.useProgram(this.lProg);
    gl.uniformMatrix4fv(gl.getUniformLocation(this.lProg, "u_vp"), false, vp);
    gl.uniform4f(gl.getUniformLocation(this.lProg, "u_color"), 0.35, 0.4, 0.5, 0.7);
    gl.bindVertexArray(this.lVao);
    gl.drawArrays(gl.LINES, 0, this.lineVerts);

    gl.useProgram(this.pProg);
    gl.uniformMatrix4fv(gl.getUniformLocation(this.pProg, "u_vp"), false, vp);
    gl.uniform1f(gl.getUniformLocation(this.pProg, "u_zmax"), this.zmax);
    gl.bindVertexArray(this.pVao);
    gl.drawArrays(gl.POINTS, 0, this.count);
    gl.bindVertexArray(null);
  }
}
