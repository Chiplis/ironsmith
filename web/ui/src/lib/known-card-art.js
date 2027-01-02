import { warmLocalizedHandFrame } from "../i18n/handFrameTranslations.js";
import { getActiveLocale } from "../i18n/catalog.js";
import { resolveAssetUrl } from "./card-art-url.js";
import { cardArtCropUrl, currentCardImageUrl } from "./card-image-variants.js";
import { cardGlintFace } from "./card-glint/card.mjs";
import { presentCardGlintFace } from "./card-glint/printing-choices.mjs";
import { handFrameFace, readDeckHandSource } from "./card-glint/hand.mjs";
import { loadCardGlint, renderCardGlint, warmCardGlintImage } from "./card-glint/session.mjs";
import { deckCardBaseName } from "./deck-color-notes.js";
import { parseCommanderList, parseDeckList, parseSideboardList } from "./decklists.js";
import { loadRandomCardPool } from "./random-game-catalog.js";
import { poolImageUrl } from "./random-card-pool.js";
import {
  createArtPreviewLookup, isCompiledCardName, isHiddenCardName, resolveScryfallImageUrl, resolveScryfallLocalizedImageUrl,
  rememberDeckImage, resolveScryfallPrintingMetadata,
} from "./scryfall.js";

const key = name => name.toLowerCase();
const list = cards => Array.isArray(cards) ? cards : [];

// The opening hand and public zones get the first network slots. Other known
// cards need only their crops until they appear, not hundreds of full scans.
export function gameArtPlan(payload) {
  const zones = list(payload?.players).map(player => player?.zones || {});
  const match = payload?.match || payload;
  const visible = [
    ...list(zones[0]?.hand),
    ...zones.flatMap(zone => list(zone.battlefield)),
    ...list(match?.commanders).flat(),
    ...zones.flatMap(zone => [...list(zone.command), ...list(zone.graveyard), ...list(zone.exile)]),
  ];
  const later = [
    ...zones.slice(1).flatMap(zone => list(zone.hand)),
    ...zones.flatMap(zone => [...list(zone.library), ...list(zone.ante)]),
    ...list(match?.decks).flat(), ...list(match?.sideboards).flat(), ...list(match?.planarDecks).flat(),
  ];
  const seen = new Set();
  function distinct(cards) {
    const names = [];
    for (const entry of cards) {
      if (typeof entry !== "string") continue;
      const name = deckCardBaseName(entry);
      if (!name || isHiddenCardName(name) || seen.has(key(name))) continue;
      seen.add(key(name));
      names.push(name);
    }
    return names;
  }
  return { visible: distinct(visible), later: distinct(later) };
}

// Local submissions are available in either mode. Never traverse other seats
// unless the lobby explicitly agreed to Trusted, even for open decklists.
export function lobbyArtPlan(session) {
  const deck = session?.localDeckText || "";
  const result = {
    decks: [parseDeckList(deck)],
    commanders: [parseCommanderList(session?.localCommanderText)],
    sideboards: [parseSideboardList(deck)],
  };
  if (session?.securityMode === "trusted" && session.lockedSecurityMode === "trusted" && !session.tournament) {
    for (const seat of list(session.players)) {
      if (seat?.deckAuditManifest) continue;
      result.decks.push(list(seat?.deck));
      result.commanders.push(list(seat?.commanders));
      result.sideboards.push(list(seat?.sideboard));
    }
  }
  return gameArtPlan(result);
}

// Separate lookup slots: a slow localized search or embedded catalogue read
// must never block downloads for cards whose URLs are already known.
export function workQueue(limit, { remember = true } = {}) {
  const foreground = new Map();
  const background = new Map();
  const running = new Set();
  const done = new Set();
  function pump() {
    while (running.size < limit && (foreground.size || background.size)) {
      const pending = foreground.size ? foreground : background;
      const job = pending.values().next().value;
      pending.delete(job.id);
      running.add(job.id);
      Promise.resolve().then(job.run).then(success => {
        if (!remember || success === false) return;
        done.add(job.id);
        if (done.size > 1024) done.delete(done.values().next().value);
      }).catch(() => {}).finally(() => {
        running.delete(job.id);
        pump();
      });
    }
  }
  return (id, visible, run) => {
    if (done.has(id) || running.has(id) || foreground.has(id)) return;
    if (visible) background.delete(id);
    const pending = visible ? foreground : background;
    pending.set(id, { id, run });
    if (pending.size > 1024) pending.delete(pending.keys().next().value);
    pump();
  };
}

const lookup = workQueue(2);
const download = workQueue(4);
const metadata = workQueue(4);
const layers = workQueue(2);
// The renderer owns completed-frame eviction. A later deal may need to
// request a canvas that is no longer resident.
const deckFrames = workQueue(2, { remember: false });
const deckInputs = workQueue(4, { remember: false });
const openingFrames = workQueue(8, { remember: false });
const poolIndexes = new WeakMap();
async function artIndex() {
  const cards = await loadRandomCardPool();
  if (!cards) return null;
  if (!poolIndexes.has(cards)) poolIndexes.set(cards, new Map(cards.map(card => [key(card.name), card])));
  return poolIndexes.get(cards);
}

function warmFrames(printing, url) {
  if (!printing) return;
  void loadCardGlint().then(api => {
    void api.loadCanvasFonts().catch(() => {});
    const face = presentCardGlintFace(api, cardGlintFace(printing, { imageUrl: url, printing }));
    for (const asset of api.canvasAssetUrls(face)) {
      if (!asset || asset === face.illustration || asset.startsWith("data:")) continue;
      layers(asset, true, () => warmCardGlintImage(api, asset));
    }
  }).catch(() => {});
}

// Keep a small working set of visible scans available for repeat inspection.
// The browser can still discard decoded pixels under memory pressure.
const recentScans = new Map();
function warmImageUrls(normal, crop, visible) {
  if (visible && normal && normal !== crop) {
    download(normal, true, () => new Promise(resolve => {
      const image = new Image();
      image.fetchPriority = "low";
      image.decoding = "async";
      image.referrerPolicy = "no-referrer";
      const timeout = setTimeout(() => { image.removeAttribute("src"); resolve(false); }, 15000);
      image.onload = () => {
        clearTimeout(timeout);
        resolve(true);
        image.decode?.().then(() => {
          recentScans.set(normal, image);
          if (recentScans.size > 16) recentScans.delete(recentScans.keys().next().value);
        }).catch(() => {});
      };
      image.onerror = () => { clearTimeout(timeout); resolve(false); };
      image.src = normal;
    }));
  }
  if (crop) download(crop, visible, async () => {
    const response = await fetch(crop, { mode: "cors", priority: "low", signal: AbortSignal.timeout(15000) });
    if (!response.ok) return false;
    await response.arrayBuffer();
    return true;
  });
}

// Sandbox and showcase cards already supply their own artwork, sometimes
// under the same names as real printings. Never search for them by name.
export function preloadDraftArt(draft, visible) {
  if (typeof window === "undefined") return;
  for (const face of draft?.faces || []) {
    const art = face.artUrl || face.imageUrl;
    if (!art || /^(?:data|blob):/i.test(art)) continue;
    try {
      warmImageUrls(resolveAssetUrl(currentCardImageUrl(face.imageUrl || art)),
        resolveAssetUrl(currentCardImageUrl(art)), visible);
    } catch { /* An invalid optional URL must not break the deal. */ }
  }
}

export function preloadSandboxArt(plan) {
  const players = plan.players.map((seat, index) => {
    const names = (cards, visible) => cards.flatMap(card => {
      if (card.draft) preloadDraftArt(card.draft, visible);
      return card.name ? [card.name] : [];
    });
    return { zones: { hand: names(seat.hand, index === 0), library: names(seat.library, false) } };
  });
  preloadGameArt({ players });
}

function warmPrinting(url, visible, card, opening, locale) {
  if (!url) return;
  // Public permanents use live inspector text, not the printed hand face.
  if ((opening || !visible) && card?.handChunk != null && !isCompiledCardName(card.name)) {
    // The painter fetches the crop into its own decoded image cache. Don't
    // also download it here. Share the exact same queue with mounted cards.
    if (visible) warmImageUrls(url, null, true);
    const id = JSON.stringify([locale, card.name, url]);
    const prepare = opening ? openingFrames : deckInputs;
    prepare(id, visible, async () => {
      const [source, printing] = await Promise.all([
        readDeckHandSource(card).catch(() => null), resolveScryfallPrintingMetadata(url),
      ]);
      if (!source || !printing) {
        warmImageUrls(null, cardArtCropUrl(url), visible);
        return false;
      }
      const printable = locale === "en" ? source
        : await warmLocalizedHandFrame(source, locale);
      const face = handFrameFace(printable, { imageUrl: url, printing });
      if (opening) return renderCardGlint(face);
      // A slow canvas must not prevent the rest of the deck from resolving
      // its rules and printings before the shuffle finishes.
      deckFrames(id, false, async () => {
        const result = await renderCardGlint(face, { background: true, speculative: true });
        if (!result) warmImageUrls(null, cardArtCropUrl(url), false);
      });
    });
    return;
  }
  warmImageUrls(url, cardArtCropUrl(url), visible);
  // Older catalogues and custom printings may only provide frame layers.
  if (visible) {
    metadata(url, true, async () => {
      const printing = await resolveScryfallPrintingMetadata(url);
      if (!printing) return false;
      warmFrames(printing, url);
    });
  }
}

export function preloadArtPlan({ visible, later }, { knownOnly = false, openingHand = [] } = {}) {
  if (typeof window === "undefined" || (!visible.length && !later.length)) return;
  const locale = getActiveLocale();
  const hand = new Set(openingHand.filter(name => typeof name === "string").map(name => key(deckCardBaseName(name))));
  void artIndex().then(index => {
    const preview = createArtPreviewLookup();
    const warm = (name, priority) => {
      const card = index?.get(key(name));
      if (knownOnly && !card) return;
      const opening = hand.has(key(name));
      const hint = poolImageUrl(card?.image);
      const { url, preference } = preview(name, hint);
      if (card?.handChunk != null && hint && url === hint && !preference) {
        rememberDeckImage(name, url, cardArtCropUrl(url));
      }
      if (locale === "en" && url) {
        warmPrinting(url, priority, card, opening, locale);
        return;
      }
      lookup(JSON.stringify([locale, name, preference, priority, opening]), priority, async () => {
        const localized = locale !== "en" && await resolveScryfallLocalizedImageUrl(name, locale).catch(() => "");
        const resolved = localized || url || await resolveScryfallImageUrl(name, "normal", { skipLocal: card?.image === false });
        if (!resolved) return false;
        warmPrinting(resolved, priority, card, opening, locale);
      });
    };
    for (const name of visible) warm(name, true);
    for (const name of later) warm(name, false);
  }).catch(() => {});
}

export function preloadGameArt(payload, options) {
  preloadArtPlan(gameArtPlan(payload), { ...options, openingHand: list(payload?.players?.[0]?.zones?.hand) });
}
