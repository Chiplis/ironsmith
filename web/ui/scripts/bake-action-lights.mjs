// Run with node scripts/bake-action-lights.mjs after changing the shaders.
// Bake one cycle per sheet so the browser can draw the lights even without a live WebGL context.
import { writeFile } from "node:fs/promises";
import { chromium } from "playwright";

const common = `#version 300 es
precision highp float;
out vec4 color;
uniform vec2 size;
uniform vec2 grid;
const float TAU = 6.28318530718;

float hash(vec2 p) {
  vec3 h = fract(p.xyx * vec3(.1031, .1030, .0973));
  h += dot(h, h.yzx + 33.33);
  return fract((h.x + h.y) * h.z);
}
float noise(vec2 p) {
  vec2 i = floor(p), f = fract(p);
  f = f*f*(3.-2.*f);
  return mix(mix(hash(i), hash(i+vec2(1,0)), f.x),
             mix(hash(i+vec2(0,1)), hash(i+1.), f.x), f.y);
}
float bell(float x) { return exp(-x*x); }
`;

const lights = [
  ["turn", 96, 60, `
    // Radial shafts above a horizontal glint. Leave the digits in shadow.
    vec2 p = (uv - vec2(.5,.27)) * vec2(1.6,1.);
    float r = length(p);
    float a = atan(p.x, p.y);
    float fan = smoothstep(.18, .88, cos(a)) * smoothstep(.05,.19,r);
    float beam = noise(vec2(a*14., 3.) + .55*vec2(cos(t),sin(t)));
    float thread = pow(.5+.5*cos(92.*a+2.*sin(t+a*9.)), 7.);
    float rays = fan * (.12 + beam*beam*1.15 + .38*thread) * bell(r*2.9);
    float stripe = bell(p.y*80.) * bell(p.x*2.7) * .75;
    float halo = bell((r-.17)*12.) * (.26 + .08*cos(t*2.));
    float light = rays + stripe + halo;
    color = vec4(1., .52 + light*.48, .12 + light*.77,
                 min(1.,light) * smoothstep(.12,.21,r));
  `],
  ["current", 192, 48, `
    // Fluid amber edge light around a darker band for the action label.
    vec2 p = uv*vec2(4.,1.);
    float swirl = noise(p + vec2(cos(t),sin(t))*.7);
    float wave = .5+.5*sin(2.*p.x - t + 4.*swirl + 5.*p.y);
    float caustic = bell((uv.y-.03-.08*wave)*13.);
    float base = .36*wave + .64*swirl;
    float edge = pow(abs(2.*uv.y-1.), 3.);
    float light = .28*base + .44*edge + .38*caustic + .26*bell((uv.y-.95)*26.)*wave;
    vec3 amber = mix(vec3(.64,.15,.045), vec3(1.,.42,.105), smoothstep(.0,.4,light));
    color = vec4(mix(amber, vec3(1.,.94,.56), smoothstep(.35,1.,light)), 1.);
  `],
];

const browser = await chromium.launch();
try {
  const page = await browser.newPage();
  for (const [name, width, height, body, columns = 1, rows = 48] of lights) {
    const fragment = common + `
      void main() {
        vec2 uv = gl_FragCoord.xy / size;
        float frame = (grid.y - 1. - floor(uv.y)) * grid.x + floor(uv.x);
        float t = TAU * frame / (grid.x * grid.y);
        uv = fract(uv);
        ${body}
        // Limit the entropy of near-transparent pixels in WebP's lossless alpha plane.
        color.a = round(color.a * 63.) / 63.;
      }`;
    const url = await page.evaluate(({ width, height, columns, rows, fragment }) => {
      const canvas = document.createElement("canvas");
      canvas.width = columns * width;
      canvas.height = rows * height;
      const gl = canvas.getContext("webgl2", { premultipliedAlpha: false, antialias: false });
      if (!gl) throw new Error("Baking action lighting requires WebGL 2");
      const program = gl.createProgram();
      function attach(type, source) {
        const shader = gl.createShader(type);
        gl.shaderSource(shader, source);
        gl.compileShader(shader);
        if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(shader));
        gl.attachShader(program, shader);
      }
      attach(gl.VERTEX_SHADER, `#version 300 es
        void main() {
          gl_Position = vec4(gl_VertexID == 1 ? 3. : -1., gl_VertexID == 2 ? 3. : -1., 0., 1.);
        }`);
      attach(gl.FRAGMENT_SHADER, fragment);
      gl.linkProgram(program);
      if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(program));
      gl.useProgram(program);
      gl.uniform2f(gl.getUniformLocation(program, "size"), width, height);
      gl.uniform2f(gl.getUniformLocation(program, "grid"), columns, rows);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
      return canvas.toDataURL("image/webp", .88);
    }, { width, height, columns, rows, fragment });
    if (!url.startsWith("data:image/webp;base64,")) throw new Error("WebP encoding failed");
    await writeFile(new URL(`../src/assets/lighting/${name}.webp`, import.meta.url), Buffer.from(url.split(",")[1], "base64"));
  }
} finally {
  await browser.close();
}
