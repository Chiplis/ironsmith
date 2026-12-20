// Permanents arriving on the battlefield: one shader effect per card type,
// tinted by the card's colors (falling back to its color identity, then to a
// neutral tint for the type), with a matching animation on the card itself.
// The light is drawn by ArrivalFxRenderer on one fixed canvas, alive only
// while an arrival is.

import { ArrivalFxRenderer, ARRIVAL_MODES } from "./arrival-fx-renderer.js";
import { burst, prefersReducedMotion } from "./stack-fx.js";
import { cardArtColors, normalizeArtColors } from "../card-art-colors.js";
import { effectPixelRatio } from "../graphics-quality.js";
import { getGraphicsQuality } from "../../hooks/useGraphicsQuality.js";

export const ARRIVAL_DURATIONS = {
  creature: 1200,
  artifact: 1500,
  enchantment: 1600,
  land: 1400,
  planeswalker: 1700,
};

const COLOR_RGB = {
  W: [1, 0.93, 0.7],
  U: [0.35, 0.66, 1],
  B: [0.62, 0.36, 0.86],
  R: [1, 0.4, 0.18],
  G: [0.36, 0.88, 0.42],
};
const NEUTRAL_RGB = {
  land: [0.85, 0.68, 0.45],
  default: [0.78, 0.84, 0.9],
};
const TYPE_PRIORITY = ["planeswalker", "creature", "battle", "land", "artifact", "enchantment"];
const LANE_KINDS = {
  planeswalkers: "planeswalker",
  creatures: "creature",
  battles: "battle",
  lands: "land",
  artifacts: "artifact",
  enchantments: "enchantment",
};

// ---- what arrives --------------------------------------------------------------

/** The effect family: a land creature slams like a creature, an artifact land roots like a land. */
export function arrivalKind(card) {
  const types = new Set((card?.card_types || []).map((type) => String(type).toLowerCase()));
  const kind = TYPE_PRIORITY.find((type) => types.has(type)) || LANE_KINDS[card?.lane] || "creature";
  return kind === "battle" ? "creature" : kind;
}

/** Live colors, else color identity (a Forest is green here), else empty: colorless. */
export function arrivalColors(card) {
  const colors = cardArtColors(card);
  if (colors.length) return colors;
  return normalizeArtColors(card?.color_identity || []);
}

function findPermanent(state, objectId) {
  const id = String(objectId);
  for (const player of state?.players || []) {
    for (const card of player?.battlefield || []) {
      if (String(card?.id) === id) return { card, grouped: false };
      if ((card?.member_ids || []).some((member) => String(member) === id)) {
        return { card, grouped: (card.member_ids || []).length > 1 };
      }
    }
  }
  return null;
}

export function battlefieldArrivalSpec(state, objectId) {
  if (objectId == null) return null;
  const found = findPermanent(state, objectId);
  if (!found) return null;
  const kind = arrivalKind(found.card);
  const colors = arrivalColors(found.card);
  return { kind, colors, grouped: found.grouped };
}

function shaderColors(spec) {
  if (spec.colors.length === 0) return [spec.kind === "land" ? NEUTRAL_RGB.land : NEUTRAL_RGB.default];
  return spec.colors.slice(0, 3).map((color) => COLOR_RGB[color] || NEUTRAL_RGB.default);
}

function cssRgb(rgb) {
  return rgb.map((value) => Math.round(value * 255)).join(", ");
}

// ---- the canvas ----------------------------------------------------------------

let canvas = null;
let canvasQuality;
let renderer = null;
let frame = null;
let unavailable = false;
const instances = new Set();

function enabled() {
  return getGraphicsQuality() !== "off" && !prefersReducedMotion();
}

function resize() {
  if (!renderer) return;
  const width = window.innerWidth;
  const height = window.innerHeight;
  canvasQuality = getGraphicsQuality();
  renderer.resize(width, height, effectPixelRatio(width, height, window.devicePixelRatio, canvasQuality));
  canvas.style.width = `${width}px`;
  canvas.style.height = `${height}px`;
}

function ensureCanvas() {
  if (renderer) {
    if (getGraphicsQuality() !== canvasQuality) resize();
    return true;
  }
  if (unavailable || typeof document === "undefined") return false;
  canvas = document.createElement("canvas");
  canvas.className = "arrival-fx-canvas";
  canvas.setAttribute("aria-hidden", "true");
  try { renderer = new ArrivalFxRenderer(canvas); }
  catch (error) {
    unavailable = true;
    canvas = null;
    console.warn("[arrival fx] GPU effects unavailable", error);
    return false;
  }
  const current = renderer;
  current.ready.then((ok) => { if (!ok && renderer === current) disable(); })
    .catch((error) => {
      if (renderer !== current) return;
      console.warn("[arrival fx] shader failed", error);
      disable();
    });
  canvas.style.display = "none";
  document.body.appendChild(canvas);
  resize();
  window.addEventListener("resize", resize);
  canvas.addEventListener("webglcontextlost", (event) => {
    event.preventDefault();
    disable();
  });
  return true;
}

function disable() {
  for (const instance of instances) instance.finish();
  instances.clear();
  renderer?.dispose();
  renderer = null;
  unavailable = true;
  canvas?.remove();
}

function tick(now) {
  frame = null;
  if (!renderer) return;
  const draws = [];
  for (const instance of instances) {
    const draw = instance.step(now);
    if (draw === false) instances.delete(instance);
    else if (draw) draws.push(draw);
  }
  renderer.render(draws, now);
  if (instances.size === 0) {
    canvas.style.display = "none";
    return;
  }
  frame = requestAnimationFrame(tick);
}

function start() {
  if (!renderer) return;
  canvas.style.display = "block";
  if (frame == null) frame = requestAnimationFrame(tick);
}

// ---- the quad around a card ---------------------------------------------------

function drawBox(kind, rect) {
  const cx = rect.left + rect.width / 2;
  const cy = rect.top + rect.height / 2;
  const hw = rect.width / 2;
  const hh = rect.height / 2;
  const big = Math.max(hw, hh);
  switch (kind) {
    case "artifact": return [cx - hw * 1.9, cy - hh * 1.5, cx + hw * 1.9, cy + hh * 1.5];
    case "enchantment": return [cx - big * 2.1, cy - big * 2.1, cx + big * 2.1, cy + big * 2.1];
    case "land": return [cx - hw * 3.2, cy - hh * 2.6, cx + hw * 3.2, cy + hh * 1.7];
    case "planeswalker": return [cx - big * 2.6, 0, cx + big * 2.6, cy + hh * 2.4];
    default: return [cx - big * 3.3, cy - big * 3.3, cx + big * 3.3, cy + big * 3.3];
  }
}

// ---- the card's own motion ------------------------------------------------------

function cardKeyframes(kind, grouped) {
  if (grouped) {
    return [[[
      { filter: "brightness(1)" },
      { filter: "brightness(1.6)", offset: 0.15 },
      { filter: "brightness(1)" },
    ], { duration: 700, easing: "ease-out" }]];
  }
  switch (kind) {
    case "creature": return [
      [[
        { scale: "1.14", filter: "brightness(1.5)", easing: "cubic-bezier(.55,0,.9,.4)" },
        { scale: "0.95", filter: "brightness(1.8)", offset: 0.3, easing: "cubic-bezier(.2,.7,.3,1)" },
        { scale: "1.02", filter: "brightness(1.15)", offset: 0.55 },
        { scale: "1", filter: "brightness(1)" },
      ], { duration: 520 }],
      [[
        { translate: "0px -18px", easing: "cubic-bezier(.55,0,.9,.4)" },
        { translate: "0px 2px", offset: 0.3, easing: "cubic-bezier(.2,.7,.3,1)" },
        { translate: "0px 0px" },
      ], { duration: 520, composite: "add" }],
    ];
    case "artifact": return [[[
      { clipPath: "inset(0% -40% 100% -40%)", filter: "brightness(1.6) saturate(0.6)", offset: 0 },
      { clipPath: "inset(0% -40% 100% -40%)", filter: "brightness(1.6) saturate(0.6)", offset: 0.06 },
      { clipPath: "inset(0% -40% 0% -40%)", filter: "brightness(1.4) saturate(0.7)", offset: 0.58, easing: "ease-out" },
      { clipPath: "inset(0% -40% 0% -40%)", filter: "brightness(1) saturate(1)", offset: 0.85 },
      { clipPath: "inset(0% -40% 0% -40%)", filter: "brightness(1) saturate(1)" },
    ], { duration: ARRIVAL_DURATIONS.artifact }]];
    case "enchantment": return [[[
      { opacity: 0, filter: "blur(4px) brightness(1.8)", scale: "0.96", offset: 0 },
      { opacity: 0, filter: "blur(4px) brightness(1.8)", scale: "0.96", offset: 0.18, easing: "ease-in-out" },
      { opacity: 1, filter: "blur(0px) brightness(1.25)", scale: "1", offset: 0.62, easing: "ease-out" },
      { opacity: 1, filter: "blur(0px) brightness(1)", scale: "1" },
    ], { duration: ARRIVAL_DURATIONS.enchantment }]];
    case "land": return [
      [[
        { scale: "1.03", filter: "brightness(1.35)" },
        { scale: "0.99", filter: "brightness(1.25)", offset: 0.35, easing: "ease-out" },
        { scale: "1", filter: "brightness(1)" },
      ], { duration: 520 }],
      [[
        { translate: "0px -6px", easing: "ease-in" },
        { translate: "0px 3px", offset: 0.35, easing: "ease-out" },
        { translate: "0px 0px" },
      ], { duration: 520, composite: "add" }],
    ];
    case "planeswalker": return [[[
      { opacity: 0, scale: "0.9", filter: "brightness(4) saturate(0)", offset: 0 },
      { opacity: 0, scale: "0.9", filter: "brightness(4) saturate(0)", offset: 0.12 },
      { opacity: 1, scale: "1.04", filter: "brightness(3.2) saturate(0.2)", offset: 0.22, easing: "ease-out" },
      { opacity: 1, scale: "1", filter: "brightness(1) saturate(1)", offset: 0.6 },
      { opacity: 1, scale: "1", filter: "brightness(1) saturate(1)" },
    ], { duration: ARRIVAL_DURATIONS.planeswalker }]];
    default: return [];
  }
}

function animateCard(node, kind, grouped) {
  const motions = [];
  for (const [keyframes, timing] of cardKeyframes(kind, grouped)) {
    try { motions.push(node.animate(keyframes, { fill: "backwards", ...timing })); }
    catch { /* An unsupported property must never hide the card. */ }
  }
  return motions;
}

// ---- playing an arrival ----------------------------------------------------------

function battlefieldNode(objectId) {
  if (typeof document === "undefined" || objectId == null) return null;
  const id = String(objectId);
  const own = document.querySelector(`.game-card[data-battlefield-layout][data-object-id="${CSS.escape(id)}"]`);
  const node = own || [...document.querySelectorAll(".game-card[data-battlefield-layout][data-member-object-ids]")]
    .find((candidate) => candidate.dataset.memberObjectIds.split(",").includes(id));
  if (!node || node.closest(".game-fx-layer, .zone-move-effects-layer")) return null;
  const rect = node.getBoundingClientRect();
  return rect.width > 0 && rect.height > 0 ? { node, grouped: !own } : null;
}

function cornerRadius(node, rect) {
  const radius = parseFloat(getComputedStyle(node).borderTopLeftRadius) || 0;
  return Math.min(radius || rect.width * 0.05, rect.width / 2, rect.height / 2);
}

let nextSeed = 1;

function begin(node, spec, grouped) {
  const kind = ARRIVAL_DURATIONS[spec.kind] ? spec.kind : "creature";
  const motions = animateCard(node, kind, grouped || spec.grouped);
  if (!ensureCanvas()) return;
  const duration = ARRIVAL_DURATIONS[kind];
  const colors = shaderColors(spec);
  const smoke = spec.colors.length ? spec.colors.filter((color) => color === "B").length / spec.colors.length : 0;
  const seed = ((nextSeed++ * 0.6180339887) % 1) * 10;
  const began = performance.now();
  let lastRect = node.getBoundingClientRect();
  const radius = cornerRadius(node, lastRect);
  let sparksAt = 0;
  const instance = {
    finish() { motions.forEach((motion) => motion.cancel()); },
    step(now) {
      const t = Math.min(1, Math.max(0, (now - began) / duration));
      if (t >= 1) return false;
      if (node.isConnected) {
        const rect = node.getBoundingClientRect();
        if (rect.width > 0 && rect.height > 0) lastRect = rect;
      }
      if (kind === "artifact" && t > 0.06 && t < 0.58 && now - sparksAt > 70) {
        // Sparks thrown off both ends of the forging line.
        sparksAt = now;
        const y = lastRect.top + lastRect.height * ((t - 0.06) / 0.52);
        for (const x of [lastRect.left, lastRect.right]) {
          burst({ at: { x, y }, rgb: cssRgb(colors[0]), accentRgb: "255, 244, 220", kind: "impact", count: 3 });
        }
      }
      return {
        box: drawBox(kind, lastRect),
        center: [lastRect.left + lastRect.width / 2, lastRect.top + lastRect.height / 2],
        half: [lastRect.width / 2, lastRect.height / 2],
        radius,
        t,
        seed,
        smoke,
        mode: ARRIVAL_MODES[kind],
        colors,
      };
    },
  };
  instances.add(instance);
  start();
}

/**
 * Plays the arrival of a permanent that just became visible on the battlefield.
 * Call it in the same task that reveals the card, so the card's first frame is
 * already the arrival's first pose. Waits a few frames for a card that has not
 * mounted yet.
 */
export function warmArrivalFx() {
  if (enabled()) ensureCanvas();
}

export function playBattlefieldArrival({ state = null, objectId, spec = null } = {}) {
  if (!enabled()) return;
  const resolved = spec || battlefieldArrivalSpec(state, objectId);
  if (!resolved) return;
  let tries = 0;
  const attempt = () => {
    const found = battlefieldNode(objectId);
    if (found) begin(found.node, resolved, found.grouped);
    else if (tries++ < 20) requestAnimationFrame(attempt);
  };
  attempt();
}

if (typeof window !== "undefined" && import.meta.env?.DEV) {
  // Debug: replay an arrival on any battlefield object, optionally as another type/colors.
  window.__ironsmithArrivalFx = (objectId, kind = null, colors = null) => {
    const found = battlefieldNode(objectId);
    if (!found) return false;
    const live = window.__ironsmithArrivalState?.() ?? null;
    const base = battlefieldArrivalSpec(live, objectId) || { kind: "creature", colors: [], grouped: false };
    begin(found.node, {
      ...base,
      kind: kind || base.kind,
      colors: colors ? normalizeArtColors(colors) : base.colors,
    }, found.grouped);
    return true;
  };
}
