// Keyword auras for battlefield permanents (flying, hexproof, shroud, ward, indestructible, protection, attacking, blocking).
//
// A single hidden WebGL2 canvas renders every registered aura layer as a tile
// of one atlas; each tile is then copied into a small 2D canvas that sits
// inside its card. Living inside the card means the card's transforms, tap
// tilt, hover growth and stacking order all apply with no overlay math, and
// cards that cover each other occlude each other's auras correctly.

import { alignCardAnimation } from "../graphics-quality.js";
import { KeywordFxRenderer } from "./keyword-fx-renderer.js";
import { FX, BACK_FX } from "./flags.js";

export { FX, BACK_FX };

const ATLAS_WIDTH = 2048;
const entries = new Set();
let canvas = null;
let renderer = null;
let unavailable = false;
let frame = null;
let lastPaint = 0;
let quality = "high";
let motionPreference;
const epoch = performance.now();

function invalidate() {
  for (const entry of entries) entry.dirty = true;
  schedule();
}

function watchRenderer() {
  renderer.ready.then(invalidate, error => {
    unavailable = true;
    console.warn("[keyword fx] shader failed", error);
  });
}

function hexToRgb(hex) {
  const value = String(hex || "#fff1ce").replace("#", "");
  const n = parseInt(value.length === 3 ? value.replace(/./g, c => c + c) : value, 16);
  return [((n >> 16) & 255) / 255, ((n >> 8) & 255) / 255, (n & 255) / 255];
}

function ensureRenderer() {
  if (renderer) return true;
  if (unavailable || typeof document === "undefined") return false;
  canvas = document.createElement("canvas");
  try { renderer = new KeywordFxRenderer(canvas); }
  catch (error) {
    unavailable = true;
    canvas = null;
    console.warn("[keyword fx] GPU auras unavailable", error);
    return false;
  }
  canvas.addEventListener("webglcontextlost", event => {
    event.preventDefault();
    renderer?.dispose();
    renderer = null;
  });
  canvas.addEventListener("webglcontextrestored", () => {
    try { renderer = new KeywordFxRenderer(canvas); watchRenderer(); }
    catch { unavailable = true; }
  });
  watchRenderer();
  return true;
}

function schedule() {
  if (frame == null && entries.size && !document.hidden && typeof requestAnimationFrame === "function") {
    frame = requestAnimationFrame(tick);
  }
}

function frameInterval() {
  return quality === "low" ? 1000 / 24 : 1000 / 48;
}

function pixelScale() {
  const dpr = window.devicePixelRatio || 1;
  return quality === "low" ? 0.6 : Math.min(1.5, dpr);
}

// Smooth 1D value noise in [-1, 1]: random heights at integer points, eased
// between, so the path wanders without ever repeating.
function hash1(n) {
  const s = Math.sin(n * 127.1 + 311.7) * 43758.5453;
  return s - Math.floor(s);
}
function noise1(t) {
  const i = Math.floor(t), f = t - i, u = f * f * (3 - 2 * f);
  return (hash1(i) * (1 - u) + hash1(i + 1) * u) * 2 - 1;
}

// A flying card drifts on its own random path: every card gets its own noise
// streams and its own pace from its seed, so no two cards move together.
// Returns {x, y} with y as height above the table.
function flyingMotion(seed, time) {
  const k = seed * 9973;
  const pace = 0.8 + 0.4 * hash1(k + 3.1);
  const t = time * pace;
  return {
    x: 5.5 * noise1(t * 0.32 + k) + 1.5 * noise1(t * 0.9 + k * 1.7 + 40),
    y: 9 + 3.6 * noise1(t * 0.38 + k * 2.3 + 80) + 1.0 * noise1(t * 1.1 + k * 0.6 + 120),
  };
}

// Flight only needs a soft silhouette. Give the compositor the path of the
// card and its counter-moving shadow instead of copying WebGL tiles every
// frame. Renew the path in contiguous segments so different birds never sync.
export function animateFlyingCard(shadow, seed) {
  const card = shadow.closest(".game-card");
  const entry = { card };
  const motion = matchMedia("(prefers-reduced-motion: reduce)");
  function layout() {
    const box = faceBox(entry);
    Object.assign(shadow.style, {
      left: `${box.x}px`, top: `${box.y}px`, width: `${box.width}px`, height: `${box.height}px`,
      borderRadius: entry.face ? getComputedStyle(entry.face).borderRadius : "4.5%",
      transformOrigin: `${card.offsetWidth / 2 - box.x}px ${card.offsetHeight / 2 - box.y}px`,
    });
  }
  layout();
  const observer = new ResizeObserver(layout);
  observer.observe(card);
  if (entry.face) observer.observe(entry.face);
  const originalTranslate = card.style.translate;
  let flight, shade;
  function stop() {
    if (flight) flight.onfinish = null;
    flight?.cancel();
    shade?.cancel();
    card.style.translate = originalTranslate;
  }
  function start() {
    stop();
    if (motion.matches) {
      card.style.translate = "0 -9px";
      return;
    }
    const startTime = (performance.now() - epoch) / 1000;
    const poses = [], shadows = [];
    for (let i = 0; i <= 120; i++) {
      const { x, y } = flyingMotion(seed, startTime + i / 8);
      poses.push({ translate: `${x}px ${-y}px` });
      shadows.push({ translate: `${y * .35 - x}px ${y + 5}px`, opacity: .62 - y * .022 });
    }
    // Match the 25 fps rim light instead of compositing at display refresh rate.
    const timing = { duration: 15000, easing: "steps(375, end)", fill: "both" };
    flight = card.animate(poses, timing);
    shade = shadow.animate(shadows, timing);
    flight.ready.then(alignCardAnimation, () => {});
    shade.ready.then(alignCardAnimation, () => {});
    flight.onfinish = start;
  }
  start();
  motion.addEventListener("change", start);
  return () => {
    observer.disconnect();
    motion.removeEventListener("change", start);
    stop();
  };
}

// The visible face inside the card's layout box: art tiles inset their face
// (2px, a planeswalker's 17% sides, a compact land's smaller tile). Offsets
// ignore transforms, so the tap tilt does not distort the measurement.
function faceBox(entry) {
  const { card } = entry;
  if (!entry.face?.isConnected || !card.contains(entry.face)) {
    entry.face = card.querySelector(':scope > .game-card-surface .arena-permanent');
  }
  const face = entry.face;
  if (face && face.offsetWidth && face.offsetHeight) {
    let x = 0, y = 0, node = face;
    while (node && node !== card) { x += node.offsetLeft; y += node.offsetTop; node = node.offsetParent; }
    if (node === card) return { x, y, width: face.offsetWidth, height: face.offsetHeight };
  }
  return { x: 0, y: 0, width: card.offsetWidth, height: card.offsetHeight };
}

// One computed border-radius corner ("48%", "4px", "48% 30%") as [x, y] css px.
function cornerRadii(value, width, height) {
  const parts = String(value || "0").trim().split(/\s+/);
  const length = (part, side) => {
    const n = parseFloat(part);
    if (!Number.isFinite(n) || n <= 0) return 0;
    return part.endsWith("%") ? side * n / 100 : n;
  };
  return [length(parts[0], width), length(parts[1] ?? parts[0], height)];
}

// The face's real silhouette (border radii), clamped the way CSS clamps
// overlapping radii. Fallback: the old gently rounded rectangle.
function faceRadii(entry, face, width, height) {
  const node = entry.face;
  const key = node ? `${width}:${height}:${node.className}:${node.dataset.token ?? ""}:${node.dataset.kind ?? ""}` : null;
  if (entry.radiiKey === key && entry.radii) return entry.radii;
  entry.radiiKey = key;
  let corners;
  if (node && face.width === node.offsetWidth) {
    const style = getComputedStyle(node);
    corners = [style.borderTopLeftRadius, style.borderTopRightRadius, style.borderBottomRightRadius, style.borderBottomLeftRadius]
      .map(value => cornerRadii(value, width, height));
  } else {
    const r = Math.min(width, height) * 0.045;
    corners = [[r, r], [r, r], [r, r], [r, r]];
  }
  const [tl, tr, br, bl] = corners;
  const fit = Math.min(1,
    width / Math.max(1e-6, tl[0] + tr[0]), width / Math.max(1e-6, bl[0] + br[0]),
    height / Math.max(1e-6, tl[1] + bl[1]), height / Math.max(1e-6, tr[1] + br[1]));
  entry.radii = [corners.map(c => c[0] * fit), corners.map(c => c[1] * fit)];
  return entry.radii;
}

function tick(now) {
  frame = null;
  if (!entries.size || !renderer?.initialized || document.hidden) return;
  if (now - lastPaint < frameInterval() && !Array.from(entries).some(entry => entry.visible && entry.dirty)) {
    schedule();
    return;
  }
  lastPaint = now;
  const still = motionPreference.matches;
  const time = still ? 0 : (now - epoch) / 1000;
  const scale = pixelScale();

  // Reads first: sizes and visibility for every card.
  const jobs = [];
  for (const entry of entries) {
    const { card } = entry;
    if (!entry.visible || !card.isConnected) continue;
    if (!card.offsetWidth || !card.offsetHeight) continue;
    const face = faceBox(entry);
    const { width, height } = face;
    if (!width || !height) continue;
    jobs.push({ entry, width, height, face, cardWidth: card.offsetWidth, cardHeight: card.offsetHeight });
  }

  // Pack every visible layer into the atlas.
  const tiles = [];
  let x = 0, y = 0, row = 0, atlasWidth = 0;
  for (const job of jobs) {
    const { entry, width, height } = job;
    const margin = Math.round(Math.min(26, Math.max(12, Math.min(width, height) * 0.2)));
    const size = [width + margin * 2, height + margin * 2];
    const w = Math.max(1, Math.round(size[0] * scale)), h = Math.max(1, Math.round(size[1] * scale));
    job.margin = margin; job.size = size;
    job.radii = faceRadii(entry, job.face, width, height);
    for (const [layer, target] of [[0, entry.back], [1, entry.front]]) {
      if (!target) continue;
      if (x + w > ATLAS_WIDTH) { x = 0; y += row; row = 0; }
      tiles.push({ x, y, w, h, size, card: [width, height], radii: job.radii, flags: entry.spec.flags, layer, seed: entry.spec.seed,
        protection: entry.spec.protection, target });
      x += w; atlasWidth = Math.max(atlasWidth, x); row = Math.max(row, h);
    }
  }
  if (tiles.length) {
    renderer.ensureSize(atlasWidth, y + row);
    if (!renderer.render(tiles, time)) return;
  }

  // Writes: lay out each aura canvas and copy its tile out of the atlas.
  for (const job of jobs) {
    const { entry, margin, size, face, cardWidth, cardHeight } = job;
    const left = face.x - margin, top = face.y - margin;
    const key = `${left}:${top}:${size[0]}:${size[1]}:${cardWidth}:${cardHeight}`;
    if (entry.layoutKey !== key) {
      entry.layoutKey = key;
      for (const target of [entry.back, entry.front]) {
        if (!target) continue;
        target.style.left = `${left}px`;
        target.style.top = `${top}px`;
        // Pivot where the card's face layers pivot (the card centre), so the
        // tap tilt lands the aura exactly on the tilted face.
        target.style.transformOrigin = `${cardWidth / 2 - left}px ${cardHeight / 2 - top}px`;
        target.style.width = `${size[0]}px`;
        target.style.height = `${size[1]}px`;
      }
    }
    entry.dirty = false;
  }
  for (const tile of tiles) {
    const { target } = tile;
    if (target.width !== tile.w || target.height !== tile.h) { target.width = tile.w; target.height = tile.h; }
    const context = target.getContext("2d");
    context.clearRect(0, 0, tile.w, tile.h);
    context.drawImage(canvas, tile.x, tile.y, tile.w, tile.h, 0, 0, tile.w, tile.h);
  }
  if (!still && jobs.length) schedule();
}

export function setKeywordFxQuality(value) {
  quality = value === "low" ? "low" : "high";
}

// Registers one card's aura canvases; returns {update(spec), dispose()}.
export function registerKeywordAura({ card, back, front, spec }) {
  if (!card || !front || !ensureRenderer()) return { update() {}, dispose() {} };
  if (!entries.size) {
    motionPreference = matchMedia("(prefers-reduced-motion: reduce)");
    motionPreference.addEventListener("change", invalidate);
    document.addEventListener("visibilitychange", invalidate);
  }
  const entry = { card, back, front, spec: normalize(spec), dirty: true, layoutKey: null, visible: false };
  entries.add(entry);
  // Let the browser account for scroll containers and clipping, including
  // rows outside a crowded battlefield. Static effects wake only on changes.
  const wake = () => { entry.dirty = true; schedule(); };
  const visibility = new IntersectionObserver(records => {
    entry.visible = records.at(-1).isIntersecting;
    if (entry.visible) wake();
  }, { rootMargin: "40px" });
  visibility.observe(card);
  const resize = new ResizeObserver(wake);
  resize.observe(card);
  const face = card.querySelector(":scope > .game-card-surface .arena-permanent");
  if (face) resize.observe(face);
  return {
    update(next) {
      entry.spec = normalize(next);
      wake();
    },
    dispose() {
      visibility.disconnect();
      resize.disconnect();
      entries.delete(entry);
      if (!entries.size) {
        motionPreference.removeEventListener("change", invalidate);
        document.removeEventListener("visibilitychange", invalidate);
        if (frame != null) cancelAnimationFrame(frame);
        frame = null;
      }
    },
  };
}

function normalize(spec) {
  return {
    flags: spec?.flags | 0,
    seed: Number.isFinite(spec?.seed) ? spec.seed : 0,
    protection: hexToRgb(spec?.protection),
  };
}
