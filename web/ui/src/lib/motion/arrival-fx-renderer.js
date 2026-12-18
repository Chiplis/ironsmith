import { prepareShaderProgram } from "../shader-program.js";

// One WebGL2 surface for permanents arriving on the battlefield. Each arrival
// is a single quad around its card; the fragment shader draws the whole effect
// procedurally from the card's rect, the effect's progress and its colors.
// Glow is emitted with alpha 0 (additive under ONE, ONE_MINUS_SRC_ALPHA) and
// smoke with alpha, so black can darken the board instead of only glowing.

export const ARRIVAL_MODES = { creature: 0, artifact: 1, enchantment: 2, land: 3, planeswalker: 4 };

const vertex = `#version 300 es
precision highp float;
layout(location=0) in vec2 corner;
uniform vec4 u_box;
uniform vec2 u_resolution;
out vec2 v_px;
void main() {
  v_px = mix(u_box.xy, u_box.zw, corner);
  vec2 clip = v_px / u_resolution * 2.0 - 1.0;
  gl_Position = vec4(clip.x, -clip.y, 0.0, 1.0);
}`;

const fragment = `#version 300 es
precision highp float;
in vec2 v_px;
out vec4 outColor;
uniform vec4 u_box;
uniform vec2 u_center;
uniform vec2 u_half;
uniform float u_radius;
uniform float u_t;
uniform float u_time;
uniform float u_seed;
uniform float u_smoke;
uniform int u_mode;
uniform int u_count;
uniform vec3 u_colors[3];

const float PI = 3.14159265;
const float TAU = 6.28318531;

vec2 q; vec2 hb; float d; float inside; float outside; float ang; float rad; float T;
vec3 glow; vec3 smokeRgb; float smokeA;

float hash11(float p) { p = fract(p * 0.1031); p *= p + 33.33; p *= p + p; return fract(p); }
float hash21(vec2 p) {
  vec3 p3 = fract(vec3(p.xyx) * 0.1031);
  p3 += dot(p3, p3.yzx + 33.33);
  return fract((p3.x + p3.y) * p3.z);
}
float noise(vec2 p) {
  vec2 i = floor(p);
  vec2 f = fract(p);
  vec2 u = f * f * (3.0 - 2.0 * f);
  return mix(mix(hash21(i), hash21(i + vec2(1.0, 0.0)), u.x),
             mix(hash21(i + vec2(0.0, 1.0)), hash21(i + vec2(1.0, 1.0)), u.x), u.y);
}
float fbm(vec2 p) {
  float v = 0.0;
  float a = 0.5;
  for (int i = 0; i < 4; i++) { v += a * noise(p); p = p * 2.03 + 17.1; a *= 0.5; }
  return v;
}
float sdBox(vec2 p, vec2 b, float r) {
  vec2 k = abs(p) - b + r;
  return length(max(k, 0.0)) + min(max(k.x, k.y), 0.0) - r;
}
float band(float x, float w) { return exp(-(x * x) / (w * w)); }
float win(float t, float a, float b) { return clamp((t - a) / (b - a), 0.0, 1.0); }
float easeOut(float x) { float u = 1.0 - x; return 1.0 - u * u * u; }
float easeInOut(float x) { return x < 0.5 ? 4.0 * x * x * x : 1.0 - pow(-2.0 * x + 2.0, 3.0) / 2.0; }
float pulse(float x) { return sin(PI * clamp(x, 0.0, 1.0)); }
vec3 palette(float x) {
  if (u_count <= 1) return u_colors[0];
  float f = fract(x) * float(u_count);
  int i = int(floor(f));
  int j = i + 1;
  if (j >= u_count) j = 0;
  return mix(u_colors[i], u_colors[j], smoothstep(0.0, 1.0, fract(f)));
}
void addSmoke(float a, vec3 tint) {
  a = clamp(a, 0.0, 1.0);
  smokeRgb = smokeRgb * (1.0 - a) + tint * a;
  smokeA = smokeA + a * (1.0 - smokeA);
}

// ---- creature: the card slams down; shockwaves, cracks and dust ---------------
void creature() {
  float ti = 0.13;
  float k = win(u_t, ti, 1.0);
  float hit = step(ti, u_t);
  vec3 c0 = palette(ang / TAU + 0.5);
  float pre = win(u_t, 0.0, ti);
  glow += c0 * band(d, 0.08 + 0.25 * (1.0 - pre)) * pre * (1.0 - hit) * 0.55 * outside;
  float flash = band(d, 0.06 + 0.35 * k) * pow(1.0 - k, 3.0) * hit;
  glow += mix(c0, vec3(1.0), 0.35) * flash * 1.6 * (0.3 + 0.7 * outside);
  for (int j = 0; j < 2; j++) {
    float fj = float(j);
    float kj = win(u_t, ti + fj * 0.07, 0.72 + fj * 0.12);
    if (kj <= 0.0 || kj >= 1.0) continue;
    float wob = (fbm(vec2(ang * 2.2 + fj * 7.0, kj * 1.5 + u_seed)) - 0.5) * 0.35 * kj;
    float rr = easeOut(kj) * (1.45 + fj * 0.75);
    float x = d - rr - wob;
    float w = 0.035 + 0.16 * kj;
    float fade = pow(1.0 - kj, 1.6);
    glow += palette(ang / TAU + fj * 0.33) * band(x, w) * fade * (1.15 - 0.45 * fj) * outside;
    glow += vec3(1.0) * band(x, w * 0.25) * fade * fade * 0.55 * outside;
  }
  float grow = easeOut(win(u_t, ti, ti + 0.2));
  float cfade = 1.0 - win(u_t, 0.42, 0.95);
  if (d > 0.0 && grow > 0.0 && cfade > 0.0) {
    float N = 11.0;
    float jag = (fbm(vec2(d * 5.0, ang * 3.0 + u_seed)) - 0.5) * 0.5 / max(rad, 0.5);
    float a = (ang + jag) / TAU * N + u_seed * 3.1;
    float cell = floor(a);
    float keep = step(0.3, hash11(cell + u_seed * 17.0));
    float len = (0.35 + 0.75 * hash11(cell * 3.7 + 1.3)) * grow;
    float arc = abs(fract(a) - 0.5) * TAU / N * rad;
    float heat = clamp(1.0 - d / max(len, 0.001), 0.0, 1.0);
    float width = 0.012 * heat + 0.003;
    float reach = step(d, len) * keep;
    float line = (1.0 - smoothstep(width * 0.5, width * 1.6, arc)) * reach;
    vec3 cc = palette(cell / N);
    glow += mix(cc, vec3(1.0), 0.3 * heat) * line * heat * cfade * 1.4;
    glow += cc * band(arc, 0.04) * reach * heat * cfade * 0.25;
  }
  float dk = easeOut(k);
  float dust = band(d - 0.15 - 0.85 * dk, 0.18 + 0.35 * dk) * outside * pow(1.0 - k, 1.3) * hit;
  dust *= smoothstep(0.3, 0.8, fbm(q * 2.6 + vec2(u_seed, -T * 0.6)));
  addSmoke(dust * (0.22 + 0.5 * u_smoke), mix(c0 * 0.18, vec3(0.03, 0.01, 0.05), u_smoke));
  glow += c0 * dust * 0.35 * (1.0 - 0.6 * u_smoke);
}

// ---- artifact: a blueprint, forged into being by a scanline -------------------
void artifact() {
  vec3 c0 = palette(q.y * 0.25 + q.x * 0.1 + 0.5);
  float s = win(u_t, 0.06, 0.58);
  float ys = mix(-1.0, 1.0, s);
  float cool = win(u_t, 0.58, 0.95);
  float appear = win(u_t, 0.0, 0.06);
  float below = smoothstep(ys - 0.01, ys + 0.01, q.y) * (1.0 - step(0.999, s));
  vec2 g = abs(fract(q * 5.0) - 0.5);
  float grid = smoothstep(0.43, 0.5, max(g.x, g.y));
  vec2 g2 = abs(fract(q * 20.0) - 0.5);
  float fine = smoothstep(0.45, 0.5, max(g2.x, g2.y));
  float flick = 0.85 + 0.15 * sin(T * 40.0 + q.y * 30.0);
  glow += c0 * inside * below * (0.07 + grid * 0.5 + fine * 0.12) * flick * appear;
  glow += c0 * band(d, 0.012) * below * appear * 0.9;
  float on = smoothstep(0.0, 0.03, s) * (1.0 - smoothstep(0.97, 1.0, s));
  float xm = 1.0 - smoothstep(hb.x, hb.x + 0.28, abs(q.x));
  float dy = q.y - ys;
  glow += vec3(1.0) * band(dy, 0.008) * xm * on * 1.8;
  glow += c0 * band(dy, 0.05) * xm * on * 1.1;
  glow += c0 * band(dy, 0.2) * xm * on * 0.25;
  float above = inside * (1.0 - smoothstep(ys - 0.01, ys + 0.01, q.y));
  glow += c0 * above * exp(-max(ys - q.y, 0.0) * 5.0) * (1.0 - cool) * 0.4;
  float a0 = abs(atan(q.x, -q.y)) / PI;
  float trace = win(u_t, 0.0, 0.58);
  glow += c0 * band(d, 0.012) * step(a0, trace) * (1.0 - cool) * 1.2;
  glow += vec3(1.0) * band(a0 - trace, 0.025) * band(d, 0.03) * on * 2.0;
  float gl = win(u_t, 0.6, 0.86);
  float diag = q.x * 0.7 + q.y;
  glow += mix(c0, vec3(1.0), 0.6) * inside * band(diag - mix(-1.9, 1.9, gl), 0.09) * pulse(gl) * 0.65;
  float rv = band(u_t - 0.62, 0.05);
  for (int i = 0; i < 4; i++) {
    vec2 cs = vec2((i == 0 || i == 2) ? -1.0 : 1.0, i < 2 ? -1.0 : 1.0);
    vec2 dc = q - cs * (hb - 0.06);
    float st = exp(-length(dc) * 22.0)
      + 0.5 * exp(-abs(dc.x) * 70.0 - abs(dc.y) * 7.0)
      + 0.5 * exp(-abs(dc.y) * 70.0 - abs(dc.x) * 7.0);
    glow += mix(c0, vec3(1.0), 0.5) * st * rv * 1.3;
  }
}

// ---- enchantment: a rune circle weaves the card out of light --------------------
void enchantment() {
  float g = easeOut(win(u_t, 0.0, 0.32));
  float fade = 1.0 - win(u_t, 0.62, 1.0);
  float R = max(hb.x, 1.0) * 1.3 * max(g, 0.001);
  float rot = T * 0.55;
  float ground = smoothstep(0.0, 0.04, d);
  float ring = band(rad - R, 0.010) + 0.6 * band(rad - R * 0.84, 0.007) + 0.5 * band(rad - R * 1.1, 0.006);
  float v = (rad - R * 0.86) / (R * 0.12);
  float a = (ang + rot) / TAU * 30.0;
  float lx = fract(a);
  float h = hash11(floor(a) + u_seed * 9.0);
  float glyph = 0.0;
  if (v > 0.0 && v < 1.0) {
    float wv = 0.07;
    float inCell = step(abs(lx - 0.5), 0.32);
    glyph = max(glyph, band(lx - 0.5, wv) * step(0.2, h));
    glyph = max(glyph, band(v - 0.25, wv * 1.4) * step(fract(h * 7.0), 0.6) * inCell);
    glyph = max(glyph, band(v - 0.75, wv * 1.4) * step(0.45, fract(h * 13.0)) * inCell);
    glyph = max(glyph, band((lx - 0.5) - (v - 0.5) * 0.6, wv) * step(0.7, fract(h * 31.0)));
  }
  float tick = smoothstep(0.75, 0.8, fract((ang - rot * 1.6) / TAU * 72.0)) * band(rad - R * 1.1, 0.025);
  vec3 c = palette((ang + rot) / TAU);
  glow += c * (ring + glyph * 0.9 + tick * 0.6) * fade * ground * (0.6 + 0.4 * g) * 1.25;
  glow += c * band(rad - R * 0.93, 0.18) * 0.12 * fade * ground;
  for (int i = 0; i < 7; i++) {
    float fi = float(i);
    float ph = fi / 7.0 * TAU + u_seed;
    for (int k = 0; k < 4; k++) {
      float fk = float(k);
      float m = win(u_t, 0.04 + fi * 0.025, 0.5 + fi * 0.025) - fk * 0.03;
      if (m <= 0.0 || m >= 1.0) continue;
      float ro = mix(1.7, 0.05, easeInOut(m));
      float an = ph + m * 5.0;
      vec2 dd = q - vec2(cos(an), sin(an) * 0.85) * ro;
      float sz = 0.0022 * (1.0 - fk * 0.22);
      glow += palette(fi / 7.0) * sz / (dot(dd, dd) + sz * 0.9) * pulse(m) * (1.0 - fk * 0.25) * 0.9;
    }
  }
  float n = fbm(q * 2.4 + u_seed * 5.0);
  float th = win(u_t, 0.16, 0.62) * 1.3 - 0.15;
  float edge = band(n - th, 0.045) * inside * step(0.16, u_t);
  glow += mix(palette(n * 1.3), vec3(1.0), 0.25) * edge * 1.6;
  glow += palette(ang / TAU) * band(d, 0.12) * band(u_t - 0.64, 0.07) * 0.9;
}

// ---- land: the ground splits, light pools, roots climb, motes rise -------------
void land() {
  vec3 c0 = palette(q.x * 0.3 + 0.5);
  float k = win(u_t, 0.08, 1.0);
  float grow = easeOut(win(u_t, 0.06, 0.4));
  float fade = 1.0 - win(u_t, 0.5, 1.0);
  float gy = q.y - 1.0;
  float along = abs(q.x);
  float start = hb.x * 0.4;
  float reach = start + grow * 1.6;
  float inReach = (1.0 - smoothstep(reach - 0.15, reach, along)) * step(0.001, grow);
  float taper = 1.0 - clamp((along - start) / max(reach - start, 0.01), 0.0, 1.0);
  float lift = smoothstep(start, hb.x + 0.4, along);
  for (int b = 0; b < 2; b++) {
    float fb = float(b);
    float path = (fbm(vec2(q.x * 3.5, u_seed + fb * 4.0)) - 0.5) * (0.22 + fb * 0.2)
      + (noise(vec2(q.x * 14.0, u_seed * 3.0 + fb)) - 0.5) * 0.05 + fb * 0.06;
    float fis = band(gy - path * lift, 0.01 + 0.012 * taper) * inReach * (1.0 - fb * 0.45);
    glow += mix(c0, vec3(1.0), 0.35 * taper) * fis * fade * (0.6 + 0.8 * taper) * 1.4;
  }
  vec2 e = vec2(q.x / (hb.x * 1.7), gy / 0.22);
  glow += c0 * exp(-dot(e, e) * 1.6) * pulse(win(u_t, 0.04, 1.0)) * 1.15 * (0.4 + 0.6 * outside);
  float climb = easeOut(win(u_t, 0.12, 0.55)) * 2.0;
  float wav = sin(q.y * 9.0 + u_seed * 4.0) * 0.025;
  float vine = band(along - hb.x - wav, 0.01) * step(1.0 - climb, q.y) * step(q.y, 1.02);
  glow += c0 * vine * fade * 1.1;
  glow += vec3(1.0) * exp(-length(vec2(along - hb.x - wav, q.y - (1.0 - climb))) * 30.0)
    * step(0.001, climb) * (1.0 - win(u_t, 0.5, 0.6)) * 1.2;
  for (int i = 0; i < 20; i++) {
    float fi = float(i);
    float h1 = hash11(fi * 1.37 + u_seed);
    float h2 = hash11(fi * 2.71 + u_seed * 2.0);
    float h3 = hash11(fi * 5.13 + u_seed * 3.0);
    float birth = 0.06 + h1 * 0.38;
    float m = win(u_t, birth, birth + 0.45 + h2 * 0.15);
    if (m <= 0.0 || m >= 1.0) continue;
    vec2 mp = vec2((h2 * 2.0 - 1.0) * hb.x * 1.5 + sin(m * 7.0 + fi) * 0.07, 1.05 - m * (0.9 + h3 * 1.2));
    vec2 dd = (q - mp) * vec2(1.0, 0.7);
    float sz = 0.0012 + 0.0018 * h3;
    glow += palette(h1) * sz / (dot(dd, dd) + sz) * pulse(m) * 0.8;
  }
  float dust = band(gy + 0.05 + 0.3 * easeOut(k), 0.12 + 0.18 * k)
    * (1.0 - smoothstep(hb.x * 1.2, hb.x * 2.4, along)) * pow(1.0 - k, 1.5)
    * smoothstep(0.35, 0.8, fbm(vec2(q.x * 2.5, q.y * 3.0) + vec2(u_seed, T * 0.8))) * outside;
  addSmoke(dust * (0.25 + 0.45 * u_smoke), mix(vec3(0.16, 0.12, 0.08), vec3(0.03, 0.01, 0.05), u_smoke));
  glow += c0 * dust * 0.2;
}

// ---- planeswalker: a lance of light, a pillar, a starburst, loyalty sparks -----
void planeswalker() {
  vec3 c0 = palette(q.y * 0.15 + T * 0.1);
  float desc = win(u_t, 0.0, 0.13);
  float headY = mix(-14.0, 0.0, desc * desc);
  float before = 1.0 - step(0.14, u_t);
  glow += mix(c0, vec3(1.0), 0.6) * band(q.x, 0.035) * step(q.y, headY) * before * 1.6;
  glow += vec3(1.0) * exp(-length(q - vec2(0.0, headY)) * 8.0) * before * 1.5;
  float open = easeOut(win(u_t, 0.13, 0.3));
  float close = 1.0 - win(u_t, 0.3, 0.72);
  float w = mix(0.04, hb.x * 1.05, open);
  float flick = 0.75 + 0.25 * noise(vec2(q.x * 10.0, q.y * 1.5 - T * 9.0));
  float pillar = exp(-pow(q.x / w, 2.0)) * step(q.y, 1.05) * close * step(0.13, u_t);
  glow += mix(c0, vec3(1.0), 0.45 * exp(-abs(q.x) / (w * 0.3))) * pillar * flick * 1.1;
  float fl = band(u_t - 0.15, 0.04);
  glow += vec3(1.0) * exp(-rad * 3.0) * fl * 1.6;
  glow += mix(c0, vec3(1.0), 0.5) * exp(-abs(q.y) * 30.0 - abs(q.x) * 1.2) * fl * 1.2;
  float spin = (ang + T * 0.25) / TAU * 16.0;
  float ra = abs(fract(spin) - 0.5) * 2.0;
  float h = hash11(floor(spin) + u_seed);
  float ray = (1.0 - smoothstep(0.0, 0.18 + 0.1 * h, ra)) * exp(-max(d, 0.0) * (1.4 - 0.6 * h));
  glow += palette(ang / TAU) * ray * band(u_t - 0.45, 0.22) * outside * 0.9;
  float orbit = band(u_t - 0.55, 0.25);
  for (int i = 0; i < 3; i++) {
    float fi = float(i);
    float an = T * 2.6 + fi * TAU / 3.0;
    for (int k = 0; k < 6; k++) {
      float fk = float(k);
      float a2 = an - fk * 0.09;
      vec2 dd = q - vec2(cos(a2) * (hb.x + 0.22), sin(a2) * 1.2);
      float sz = 0.0016 * (1.0 - fk * 0.15);
      glow += palette(fi / 3.0) * sz / (dot(dd, dd) + sz) * orbit * (1.0 - fk * 0.15) * 0.8;
    }
  }
  glow += c0 * band(d, 0.04 + 0.1 * win(u_t, 0.15, 0.6)) * (1.0 - win(u_t, 0.15, 0.8)) * step(0.14, u_t) * 1.2;
}

void main() {
  vec2 p = v_px - u_center;
  float s = max(u_half.y, 1.0);
  q = p / s;
  hb = u_half / s;
  d = sdBox(p, u_half, u_radius) / s;
  inside = 1.0 - smoothstep(-0.006, 0.006, d);
  outside = 1.0 - inside;
  ang = atan(q.y, q.x);
  rad = length(q);
  T = u_time + u_seed * 13.0;
  glow = vec3(0.0);
  smokeRgb = vec3(0.0);
  smokeA = 0.0;
  if (u_mode == 1) artifact();
  else if (u_mode == 2) enchantment();
  else if (u_mode == 3) land();
  else if (u_mode == 4) planeswalker();
  else creature();
  vec2 edgeDist = min(v_px - u_box.xy, u_box.zw - v_px);
  float edge = smoothstep(0.0, 16.0, min(edgeDist.x, edgeDist.y));
  vec3 g = 1.0 - exp(-glow * 1.1);
  smokeA *= edge;
  outColor = vec4((smokeRgb * edge + g * (1.0 - smokeA * 0.5) * edge), smokeA);
}`;

export class ArrivalFxRenderer {
  constructor(canvas) {
    const gl = canvas.getContext("webgl2", { alpha: true, premultipliedAlpha: true, antialias: false, depth: false, stencil: false });
    if (!gl) throw new Error("WebGL2 unavailable");
    this.gl = gl;
    this.job = prepareShaderProgram(gl, vertex, fragment);
    this.program = this.job.program;
    this.ready = this.job.ready.then((ok) => {
      if (this.disposed || !ok) return false;
      const names = ["u_box", "u_resolution", "u_center", "u_half", "u_radius", "u_t", "u_time",
        "u_seed", "u_smoke", "u_mode", "u_count", "u_colors"];
      this.uniforms = Object.fromEntries(names.map((name) => [name, gl.getUniformLocation(this.program, name)]));
      this.initialized = true;
      return true;
    });
    this.vao = gl.createVertexArray();
    gl.bindVertexArray(this.vao);
    this.corners = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, this.corners);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([0, 0, 1, 0, 0, 1, 0, 1, 1, 0, 1, 1]), gl.STATIC_DRAW);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    this.colors = new Float32Array(9);
    this.epoch = performance.now();
  }

  resize(width, height, dpr) {
    const { gl } = this;
    this.width = width;
    this.height = height;
    gl.canvas.width = Math.max(1, Math.round(width * dpr));
    gl.canvas.height = Math.max(1, Math.round(height * dpr));
    gl.viewport(0, 0, gl.canvas.width, gl.canvas.height);
  }

  /**
   * draws: [{ box: [x0,y0,x1,y1], center: [x,y], half: [w,h], radius, t,
   *           seed, smoke, mode, colors: [[r,g,b], ...] }]
   */
  render(draws, now) {
    const { gl } = this;
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    if (!this.initialized || this.disposed || draws.length === 0) return;
    const u = this.uniforms;
    gl.useProgram(this.program);
    gl.bindVertexArray(this.vao);
    gl.uniform2f(u.u_resolution, this.width, this.height);
    gl.uniform1f(u.u_time, (now - this.epoch) / 1000);
    for (const draw of draws) {
      const colors = draw.colors.slice(0, 3);
      this.colors.fill(0);
      colors.forEach((rgb, index) => this.colors.set(rgb, index * 3));
      gl.uniform4f(u.u_box, ...draw.box);
      gl.uniform2f(u.u_center, ...draw.center);
      gl.uniform2f(u.u_half, ...draw.half);
      gl.uniform1f(u.u_radius, draw.radius);
      gl.uniform1f(u.u_t, draw.t);
      gl.uniform1f(u.u_seed, draw.seed);
      gl.uniform1f(u.u_smoke, draw.smoke);
      gl.uniform1i(u.u_mode, draw.mode);
      gl.uniform1i(u.u_count, Math.max(1, colors.length));
      gl.uniform3fv(u.u_colors, this.colors);
      gl.drawArrays(gl.TRIANGLES, 0, 6);
    }
  }

  dispose() {
    const { gl } = this;
    gl.deleteBuffer(this.corners);
    gl.deleteVertexArray(this.vao);
    this.disposed = true;
    this.job.dispose();
  }
}
