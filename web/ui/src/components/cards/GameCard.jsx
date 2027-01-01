import { alignCardAnimation } from "@/lib/graphics-quality";
import { handManaCostPresentation } from "@/lib/hand-mana-cost";
import { customCardAssets, customCardImageUrl } from "@/lib/custom-card-assets";
import { combinedFaceLayout, withOfficialOracleText } from "@/lib/hand-oracle-text";
import { loadHandSource, peekHandSource } from "@/lib/card-glint/hand.mjs";
import useBattlefieldAppearance from '@/hooks/useBattlefieldAppearance';
import { cardArtCropUrl } from '@/lib/card-image-variants';
import { arenaFrameColor, arenaPermanentKind } from '@/lib/mobile-arena';
import './battlefield-appearance.css';
import { cardArtColors } from "@/lib/card-art-colors";
import LoadingCardArt from "./LoadingCardArt";
import MobileArenaCardFace from "./MobileArenaCardFace";
import LandManaStrip from "./LandManaStrip";
import { permanentManaColors } from "@/lib/land-mana-colors";
import BattlefieldGroupBadge from "./BattlefieldGroupBadge";
import ZoneIcon from "@/components/board/ZoneIcon";
import { boardChosenValues } from "@/lib/board-chosen-values";
import useUiText from "@/i18n/useUiText";
import { translateUiText as ui } from "@/i18n/catalog";
import { cardFrameFaceIndex } from "@/lib/card-frame-snapshot.mjs";
import { useCastTargeting, useCastObjectHovered, useDragFrameSource } from "@/context/DragContext";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useGame } from "@/context/GameContext";
import KeywordAura from "./KeywordAura";
import { keywordAuraSpec } from "@/lib/effect-palette";
import { useChosenObjectIdAmong } from "@/context/ObjectSelectionContext";
import SelectionCheckBadge from "./SelectionCheckBadge";
import { cancelMotion, uiSpring } from "@/lib/motion/anime";
import { animateEffect as animate, createEffectTimeline as createTimeline } from "@/lib/motion/native-effects";
import { debounceClick, debouncePointerDown } from "@/lib/interactionDebounce";
import { cn } from "@/lib/utils";
import { getPlayerAccent } from "@/lib/player-colors";
import {
  customCardCounterOverrides,
  fetchScryfallCardMeta,
  fetchCardFaceSource,
  isCompiledCardName,
} from "@/lib/scryfall";
import { useScryfallImage } from "@/hooks/useScryfallImageUrl";
import { knownFaceDownNames } from "@/lib/look-pile";
import { HIDDEN_CARD_BACK_IMAGE_URL as FACE_DOWN_BACK_URL } from "@/lib/scryfall";
import { useTranslatedCardName } from "@/i18n/useTranslatedCardName";
import { useLocalizedHandFrameCard } from "@/i18n/useLocalizedHandFrameCard";
import MiniatureCardFrame from "./MiniatureCardFrame";
import HoloFoil from "./HoloFoil";
import { useIsFoilCard } from "@/lib/foil-cards";
import { samePlayerId } from "@/lib/player-display";
import {
  aggregateCounterEntries,
  BattlefieldCounterBadge,
  buildCounterBadge,
  resolveCardCounters,
} from "./counter-badges";

const semanticScoreCache = new Map();

function clamp(value, min, max) {
  return Math.min(Math.max(value, min), max);
}

function parseCssPixelValue(value) {
  const parsed = Number.parseFloat(value);
  return Number.isFinite(parsed) ? parsed : 0;
}

function repairTransparentHandCorners(image) {
  const width = image.naturalWidth;
  const height = image.naturalHeight;
  if (!width || !height) return null;
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const context = canvas.getContext("2d", { willReadFrequently: true });
  if (!context) return null;
  context.drawImage(image, 0, 0);
  const pixels = context.getImageData(0, 0, width, height);
  const { data } = pixels;
  const corners = {
    tl: [0, 0, 1, 1], tr: [width - 1, 0, -1, 1],
    bl: [0, height - 1, 1, -1], br: [width - 1, height - 1, -1, -1],
  };
  const scanSize = Math.max(10, Math.round(Math.min(width, height) * 0.026));
  let repairedPixels = 0;

  for (const [originX, originY, xDirection, yDirection] of Object.values(corners)) {
    for (let y = 0; y < scanSize; y += 1) {
      for (let x = 0; x < scanSize; x += 1) {
        const targetX = originX + x * xDirection;
        const targetY = originY + y * yDirection;
        const targetOffset = (targetY * width + targetX) * 4;
        const distanceFromCurveCenter = Math.hypot(x - scanSize, y - scanSize);
        const outsideRoundedFrame = distanceFromCurveCenter > scanSize - 0.5;
        const needsAlphaRepair = data[targetOffset + 3] < 250;
        if (!outsideRoundedFrame && !needsAlphaRepair) continue;

        // Project the broken pixel onto the curved frame. This preserves the
        // exact local tone (including a dark, textured or white frame) rather
        // than assigning one colour to every card corner.
        const scale = Math.min(1, (scanSize - 1) / Math.max(distanceFromCurveCenter, 1));
        const sourceX = Math.round(scanSize + (x - scanSize) * scale);
        const sourceY = Math.round(scanSize + (y - scanSize) * scale);
        const absoluteX = originX + sourceX * xDirection;
        const absoluteY = originY + sourceY * yDirection;
        const sourceOffset = (absoluteY * width + absoluteX) * 4;
        if (data[sourceOffset + 3] < 250) continue;

        const colourDistance = Math.abs(data[targetOffset] - data[sourceOffset])
          + Math.abs(data[targetOffset + 1] - data[sourceOffset + 1])
          + Math.abs(data[targetOffset + 2] - data[sourceOffset + 2]);
        if (!needsAlphaRepair && colourDistance < 42) continue;

        data[targetOffset] = data[sourceOffset];
        data[targetOffset + 1] = data[sourceOffset + 1];
        data[targetOffset + 2] = data[sourceOffset + 2];
        data[targetOffset + 3] = 255;
        repairedPixels += 1;
      }
    }
  }
  if (repairedPixels === 0) return { url: null, hasIrregularCorners: false };
  context.putImageData(pixels, 0, 0);
  return { url: canvas.toDataURL("image/webp", 0.98), hasIrregularCorners: true };
}

function normalizeSemanticScore(rawScore) {
  const score = Number(rawScore);
  if (!Number.isFinite(score) || score < 0) return null;
  return Math.min(1, Math.max(0, score));
}

function formatSemanticScore(score) {
  return `${(score * 100).toFixed(1)}%`;
}

// Whether the card sits in the viewing player's own hand or battlefield.
function isViewerCard(state, card, variant) {
  if (card?.owner != null) return samePlayerId(card.owner, state?.perspective);
  const viewer = (state?.players || []).find((player) => samePlayerId(player?.id, state?.perspective));
  const zone = variant === "hand" ? viewer?.hand_cards : viewer?.battlefield;
  const ids = new Set([card?.id, ...(card?.member_ids || [])].map(Number));
  return Array.isArray(zone) && zone.some((entry) => ids.has(Number(entry?.id)));
}

function glowPhaseFromSeed(seed) {
  let hash = 0;
  const text = String(seed || "");
  for (let i = 0; i < text.length; i++) {
    hash = ((hash * 31) + text.charCodeAt(i)) | 0;
  }
  return Math.abs(hash);
}

const BATTLEFIELD_SYMBOL_DEFS = [
  { id: "flying", title: "Flying", aliases: ["flying"] },
  { id: "vigilance", title: "Vigilance", aliases: ["vigilance"] },
  { id: "trample", title: "Trample", aliases: ["trample"] },
  { id: "haste", title: "Haste", aliases: ["haste"] },
  { id: "deathtouch", title: "Deathtouch", aliases: ["deathtouch"] },
  { id: "lifelink", title: "Lifelink", aliases: ["lifelink"] },
  { id: "menace", title: "Menace", aliases: ["menace"] },
  { id: "ward", title: "Ward", aliases: ["ward"] },
  { id: "hexproof", title: "Hexproof", aliases: ["hexproof"] },
  { id: "indestructible", title: "Indestructible", aliases: ["indestructible"] },
  { id: "reach", title: "Reach", aliases: ["reach"] },
  { id: "flash", title: "Flash", aliases: ["flash"] },
  { id: "first-strike", title: "First Strike", aliases: ["first strike", "firststrike"] },
  { id: "double-strike", title: "Double Strike", aliases: ["double strike", "doublestrike"] },
];
const BATTLEFIELD_MANA_TEXT_FIELDS = ["oracle_text", "effect_text", "ability_text"];
const BATTLEFIELD_MANA_SYMBOL_RE = /\{([^}]+)\}/g;
const BATTLEFIELD_MANA_CODE_RE = /^(?:W|U|B|R|G|C|S|E|T|Q|X|Y|Z|\d+)$/i;

function manaBadgeSymbolId(code) {
  return `mana:${code}`;
}

function battlefieldManaCodeFromSymbolId(symbolId) {
  if (typeof symbolId !== "string" || !symbolId.startsWith("mana:")) return null;
  const code = symbolId.slice(5).trim().toUpperCase();
  return code || null;
}

function normalizeBattlefieldManaCode(rawCode) {
  const code = String(rawCode || "").trim().toUpperCase();
  if (!code || !BATTLEFIELD_MANA_CODE_RE.test(code)) return null;
  return code;
}

function buildBattlefieldManaSymbolDisplay(code) {
  const normalizedCode = normalizeBattlefieldManaCode(code);
  if (!normalizedCode) return null;
  return {
    kind: "symbol",
    symbol: manaBadgeSymbolId(normalizedCode),
    title: `Adds ${normalizedCode}`,
  };
}

function buildBattlefieldSplitManaSymbolDisplay(leftCode, rightCode) {
  const left = normalizeBattlefieldManaCode(leftCode);
  const right = normalizeBattlefieldManaCode(rightCode);
  if (!left || !right || left === right) {
    return buildBattlefieldManaSymbolDisplay(left || right);
  }
  return {
    kind: "split-symbol",
    left: manaBadgeSymbolId(left),
    right: manaBadgeSymbolId(right),
    title: `Adds ${left} or ${right}`,
  };
}

function escapeRegExp(text) {
  return String(text).replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

function normalizeBattlefieldBadgeDisplay(value) {
  if (!value) return null;
  if (value.kind === "number") return value.label ? value : null;
  if (value.kind === "symbol") return value.symbol ? value : null;
  if (value.kind === "split-symbol") {
    return value.left && value.right ? value : null;
  }
  return null;
}

function uniqueBattlefieldDisplays(displays) {
  const unique = [];
  const seen = new Set();
  for (const display of displays) {
    const normalized = normalizeBattlefieldBadgeDisplay(display);
    if (!normalized) continue;
    const key = normalized.kind === "number"
      ? `number:${normalized.label}`
      : normalized.kind === "symbol"
        ? `symbol:${normalized.symbol}`
        : `split:${normalized.left}|${normalized.right}`;
    if (seen.has(key)) continue;
    seen.add(key);
    unique.push(normalized);
  }
  return unique;
}

function deriveBattlefieldManaDisplays(card) {
  const displays = [];
  const sections = BATTLEFIELD_MANA_TEXT_FIELDS
    .map((field) => card?.[field])
    .filter(Boolean)
    .map((value) => String(value));

  for (const section of sections) {
    const clauses = section
      .split(/\r?\n|(?<=[.;])\s+/)
      .map((clause) => clause.trim())
      .filter(Boolean);
    for (const clause of clauses) {
      if (!/\badd\b/i.test(clause)) continue;
      const codes = Array.from(clause.matchAll(BATTLEFIELD_MANA_SYMBOL_RE))
        .map((match) => normalizeBattlefieldManaCode(match[1]))
        .filter(Boolean);
      if (codes.length === 0) continue;

      const uniqueCodes = [...new Set(codes)];
      if (uniqueCodes.length >= 2 && /(?:\bor\b|\/)/i.test(clause)) {
        displays.push(buildBattlefieldSplitManaSymbolDisplay(uniqueCodes[0], uniqueCodes[1]));
      } else {
        for (const code of uniqueCodes.slice(0, 2)) {
          displays.push(buildBattlefieldManaSymbolDisplay(code));
        }
      }
    }
  }

  if (displays.length === 0 && Array.isArray(card?.produced_mana)) {
    const producedMana = card.produced_mana
      .map(normalizeBattlefieldManaCode)
      .filter(Boolean);
    const uniqueProducedMana = [...new Set(producedMana)];
    if (uniqueProducedMana.length >= 2) {
      displays.push(buildBattlefieldSplitManaSymbolDisplay(uniqueProducedMana[0], uniqueProducedMana[1]));
    } else if (uniqueProducedMana.length === 1) {
      displays.push(buildBattlefieldManaSymbolDisplay(uniqueProducedMana[0]));
    }
  }

  return uniqueBattlefieldDisplays(displays).slice(0, 2);
}

function deriveBattlefieldEffectSymbolDisplays(card) {
  const textParts = [];
  if (Array.isArray(card?.keywords)) {
    for (const keyword of card.keywords) {
      if (keyword) textParts.push(String(keyword));
    }
  }
  for (const value of [card?.oracle_text, card?.effect_text, card?.ability_text, card?.keyword_text]) {
    if (value) textParts.push(String(value));
  }
  const sourceText = textParts.join("\n").trim();
  if (!sourceText) return [];

  const matches = [];
  for (const def of BATTLEFIELD_SYMBOL_DEFS) {
    for (const alias of def.aliases) {
      const regex = new RegExp(`\\b${escapeRegExp(alias)}\\b`, "gi");
      let match = regex.exec(sourceText);
      while (match) {
        matches.push({
          id: def.id,
          title: def.title,
          index: match.index,
          end: match.index + match[0].length,
        });
        match = regex.exec(sourceText);
      }
    }
  }

  matches.sort((left, right) => left.index - right.index);
  const orderedUnique = [];
  const seenIds = new Set();
  for (const match of matches) {
    if (seenIds.has(match.id)) continue;
    seenIds.add(match.id);
    orderedUnique.push(match);
  }

  const displays = [];
  for (let index = 0; index < orderedUnique.length; index += 1) {
    const current = orderedUnique[index];
    const next = orderedUnique[index + 1] || null;
    if (next) {
      const between = sourceText.slice(current.end, next.index);
      if (/^[\s,;:()/-]*(?:or|\/)[\s,;:()/-]*$/i.test(between)) {
        displays.push({
          kind: "split-symbol",
          left: current.id,
          right: next.id,
          title: `${current.title} or ${next.title}`,
        });
        index += 1;
        continue;
      }
    }
    displays.push({
      kind: "symbol",
      symbol: current.id,
      title: current.title,
    });
  }

  return uniqueBattlefieldDisplays(displays).slice(0, 2);
}

function renderBattlefieldBadgeSymbolShape(symbolId) {
  switch (symbolId) {
    case "flying":
      return (
        <>
          <path d="M-8 2 Q-2 -7 7 -1" />
          <path d="M-7 4 Q-1 0 6 5" />
        </>
      );
    case "vigilance":
      return <path d="M0 -8 L7 -4 V2 C7 6 4 8 0 10 C-4 8 -7 6 -7 2 V-4 Z" />;
    case "trample":
      return (
        <>
          <path d="M-8 5 L-2 -3 L2 2 L8 -6" />
          <path d="M5 -6 H8 V-3" />
        </>
      );
    case "haste":
      return <path d="M-4 -8 L1 -8 L-2 -1 H4 L-5 10 L-1 2 H-6 Z" />;
    case "deathtouch":
      return (
        <>
          <path d="M0 -9 C4 -4 5 -1 5 2 C5 6 2 9 0 10 C-2 9 -5 6 -5 2 C-5 -1 -4 -4 0 -9 Z" />
          <path d="M-2 2 Q0 4 2 2" />
        </>
      );
    case "lifelink":
      return (
        <>
          <circle cx="0" cy="0" r="8" />
          <path d="M0 -4 V4" />
          <path d="M-4 0 H4" />
        </>
      );
    case "menace":
      return (
        <>
          <path d="M-8 -2 L-1 -8 L-1 8" />
          <path d="M8 -2 L1 -8 L1 8" />
        </>
      );
    case "ward":
    case "hexproof":
      return <path d="M0 -9 L7 -5 V4 L0 9 L-7 4 V-5 Z" />;
    case "indestructible":
      return <path d="M0 -9 L4 -1 L9 0 L4 4 L5 9 L0 6 L-5 9 L-4 4 L-9 0 L-4 -1 Z" />;
    case "reach":
      return (
        <>
          <circle cx="0" cy="0" r="6.5" />
          <path d="M0 -10 V10" />
          <path d="M-10 0 H10" />
        </>
      );
    case "flash":
      return (
        <>
          <path d="M-5 -8 L1 -8 L-1 -2 H5 L-4 9 L-1 1 H-7 Z" />
          <path d="M5 -7 L8 -10" />
        </>
      );
    case "first-strike":
      return <path d="M-6 8 L4 -8" />;
    case "double-strike":
      return (
        <>
          <path d="M-8 8 L1 -8" />
          <path d="M-1 8 L8 -8" />
        </>
      );
    default:
      return <circle cx="0" cy="0" r="7.5" />;
  }
}

function battlefieldManaSymbolPalette(code) {
  switch (code) {
    case "W":
      return { fill: "#e7dbc1", stroke: "#fff6df", text: "#2f281b" };
    case "U":
      return { fill: "#6ba9d8", stroke: "#dff4ff", text: "#081721" };
    case "B":
      return { fill: "#857b92", stroke: "#ece4f5", text: "#faf7ff" };
    case "R":
      return { fill: "#cf6a49", stroke: "#ffd8ca", text: "#2b0902" };
    case "G":
      return { fill: "#6a9f5b", stroke: "#ddf6d7", text: "#0d1a0c" };
    case "C":
      return { fill: "#8c949f", stroke: "#eef2f5", text: "#10161b" };
    default:
      return { fill: "#9aa5b1", stroke: "#eff4f8", text: "#11161b" };
  }
}

function renderBattlefieldManaSymbolShape(code, isMain) {
  const palette = battlefieldManaSymbolPalette(code);
  const radius = isMain ? 8 : 6.9;
  const fontSize = isMain ? 9.6 : 7.7;
  const y = isMain ? 3.7 : 3.1;

  return (
    <>
      <circle
        cx="0"
        cy="0"
        r={radius}
        fill={palette.fill}
        stroke={palette.stroke}
        strokeWidth={isMain ? 1.35 : 1.2}
      />
      <text
        x="0"
        y={y}
        textAnchor="middle"
        fill={palette.text}
        fontSize={fontSize}
        fontWeight="900"
        letterSpacing="-0.02em"
        fontFamily="Rajdhani, Avenir Next, Segoe UI, system-ui, sans-serif"
      >
        {code}
      </text>
    </>
  );
}

function renderBattlefieldSplitChoiceBackdrop(display, slot, ids) {
  const leftManaCode = battlefieldManaCodeFromSymbolId(display?.left);
  const rightManaCode = battlefieldManaCodeFromSymbolId(display?.right);
  if (!leftManaCode || !rightManaCode) return null;

  const isMain = slot === "main";
  const leftFill = battlefieldManaSymbolPalette(leftManaCode).fill;
  const rightFill = battlefieldManaSymbolPalette(rightManaCode).fill;
  const leftClipId = isMain ? ids.mainLeft : ids.sideLeft;
  const rightClipId = isMain ? ids.mainRight : ids.sideRight;
  const choiceDividerClassName = isMain
    ? "battlefield-token-main-divider battlefield-token-choice-divider"
    : "battlefield-token-side-divider battlefield-token-choice-divider";

  return (
    <>
      {isMain ? (
        <>
          <polygon
            points="60,78 71,84.5 71,97 60,103.5 49,97 49,84.5"
            className="battlefield-token-choice-half battlefield-token-choice-half--left"
            fill={leftFill}
            clipPath={`url(#${leftClipId})`}
          />
          <polygon
            points="60,78 71,84.5 71,97 60,103.5 49,97 49,84.5"
            className="battlefield-token-choice-half battlefield-token-choice-half--right"
            fill={rightFill}
            clipPath={`url(#${rightClipId})`}
          />
          <path d="M57 83.25 L60 80.9 L63 83.25" className="battlefield-token-choice-indicator" />
          <path d="M60 81 L60 101" className={choiceDividerClassName} />
        </>
      ) : (
        <>
          <rect
            x="77"
            y="83.5"
            width="26"
            height="19"
            rx="3.5"
            className="battlefield-token-choice-half battlefield-token-choice-half--left"
            fill={leftFill}
            clipPath={`url(#${leftClipId})`}
          />
          <rect
            x="77"
            y="83.5"
            width="26"
            height="19"
            rx="3.5"
            className="battlefield-token-choice-half battlefield-token-choice-half--right"
            fill={rightFill}
            clipPath={`url(#${rightClipId})`}
          />
          <path d="M87.7 87.2 L90 85.5 L92.3 87.2" className="battlefield-token-choice-indicator" />
          <path d="M90 84.5 L90 101.5" className={choiceDividerClassName} />
        </>
      )}
    </>
  );
}

function renderBattlefieldBadgeGraphic(symbolId, options) {
  const { centerX, centerY, symbolScale, clipPathId, isMain, offsetX = 0 } = options;
  const manaCode = battlefieldManaCodeFromSymbolId(symbolId);
  if (manaCode) {
    const content = (
      <g
        className="battlefield-token-mana-symbol"
        transform={`translate(${centerX + offsetX} ${centerY}) scale(${symbolScale})`}
      >
        {renderBattlefieldManaSymbolShape(manaCode, isMain)}
      </g>
    );
    return clipPathId ? <g clipPath={`url(#${clipPathId})`}>{content}</g> : content;
  }

  const shape = (
    <g
      className="battlefield-token-symbol"
      transform={`translate(${centerX + offsetX} ${centerY}) scale(${symbolScale})`}
    >
      {renderBattlefieldBadgeSymbolShape(symbolId)}
    </g>
  );
  return clipPathId ? <g clipPath={`url(#${clipPathId})`}>{shape}</g> : shape;
}

function battlefieldPowerToughness(card) {
  return card?.power_toughness_without_counters || card?.power_toughness || null;
}

function battlefieldPrimaryInfo(card) {
  const powerToughness = battlefieldPowerToughness(card);
  if (powerToughness) {
    return {
      kind: "number",
      label: String(powerToughness),
      title: `Power/Toughness ${powerToughness}`,
    };
  }
  if (card?.loyalty != null) {
    return {
      kind: "number",
      label: String(card.loyalty),
      title: `Loyalty ${card.loyalty}`,
    };
  }
  if (card?.defense != null) {
    return {
      kind: "number",
      label: String(card.defense),
      title: `Defense ${card.defense}`,
    };
  }
  return null;
}

function renderBattlefieldTokenBadgeContent(display, slot, ids) {
  const normalized = normalizeBattlefieldBadgeDisplay(display);
  if (!normalized) return null;

  const isMain = slot === "main";
  const centerX = isMain ? 60 : 90;
  const centerY = isMain ? 91 : 93;
  const symbolScale = isMain ? 1 : 0.92;
  const textClassName = isMain ? "battlefield-token-main-text" : "battlefield-token-side-text";
  const dividerClassName = isMain ? "battlefield-token-main-divider" : "battlefield-token-side-divider";
  const leftClipId = isMain ? ids.mainLeft : ids.sideLeft;
  const rightClipId = isMain ? ids.mainRight : ids.sideRight;
  const isManaChoice = normalized.kind === "split-symbol"
    && battlefieldManaCodeFromSymbolId(normalized.left)
    && battlefieldManaCodeFromSymbolId(normalized.right);

  if (normalized.kind === "number") {
    return (
      <text
        x={centerX}
        y={isMain ? 97 : 97}
        textAnchor="middle"
        className={textClassName}
      >
        {ui(normalized.label)}
      </text>
    );
  }

  if (normalized.kind === "symbol") {
    return renderBattlefieldBadgeGraphic(normalized.symbol, {
      centerX,
      centerY,
      symbolScale,
      isMain,
    });
  }

  return (
    <>
      {isManaChoice ? renderBattlefieldSplitChoiceBackdrop(normalized, slot, ids) : null}
      {renderBattlefieldBadgeGraphic(normalized.left, {
        centerX,
        centerY,
        symbolScale: isManaChoice ? (symbolScale * (isMain ? 0.84 : 0.8)) : symbolScale,
        clipPathId: leftClipId,
        isMain,
        offsetX: isManaChoice ? (isMain ? -4.2 : -3.1) : 0,
      })}
      {renderBattlefieldBadgeGraphic(normalized.right, {
        centerX,
        centerY,
        symbolScale: isManaChoice ? (symbolScale * (isMain ? 0.84 : 0.8)) : symbolScale,
        clipPathId: rightClipId,
        isMain,
        offsetX: isManaChoice ? (isMain ? 4.2 : 3.1) : 0,
      })}
      {!isManaChoice ? (
        <path
          d={isMain ? "M60 81 L60 101" : "M90 84.5 L90 101.5"}
          className={dividerClassName}
        />
      ) : null}
    </>
  );
}

// Same zone hues as the stack's cast comets (ZONE_ACCENTS in
// lib/motion/stack-fx.js) and the zone icon borders (styles/zone-icons.css),
// so a card reads as coming from the same place before and after it is cast.
const PSEUDO_HAND_ZONES = {
  graveyard: { rgb: "140, 255, 170" },
  exile: { rgb: "205, 165, 255" },
  library: { rgb: "120, 205, 255" },
  command: { rgb: "255, 214, 120" },
  ante: { rgb: "255, 214, 120" },
};

export default function GameCard({
  card,
  compact = false,
  isPlayable = false,
  paymentProven = true,
  hasAvailableAction = isPlayable,
  isInspected = false,
  glowKind: requestedGlowKind = null,
  pseudoHandOwnerId = null,
  pseudoHandZone = null,
  isHovered = false,
  isDragging = false,
  isNew = false,
  isBumped = false,
  bumpDirection = 0,
  variant = "battlefield",
  onClick,
  onDoubleClick,
  onKeyboardActivate,
  onKeyboardNavigation,
  onContextMenu,
  onPointerDown,
  onPointerMove,
  onPointerUp,
  onPointerCancel,
  onPointerEnter,
  onPointerLeave,
  onMouseEnter,
  onMouseLeave,
  onFocus,
  style,
  className = "",
  centerOverlay = null,
  handCircuitMode = "full",
  handNumber = null,
  hideDebugBadge = false,
  suppressTooltip = false,
  battlefieldVisualMode = "classic",
  sourceImageUrl = null,
  manaChoices = null,
  manaStripOpen = false,
  onManaChoice = null,
}) {
  const ui = useUiText();
  const { game, inspectorDebug, state, playerAccentOverrides } = useGame();
  const sourceAccent = getPlayerAccent(state?.players || [], card.owner ?? card.controller, state?.perspective, playerAccentOverrides);
  // Cards the pseudo-hand surfaces from another zone glow in their owner's
  // color so they stand apart from the real hand.
  const pseudoHandOwnerAccent = variant === "hand" && pseudoHandOwnerId != null
    ? getPlayerAccent(state?.players || [], pseudoHandOwnerId, state?.perspective, playerAccentOverrides)
    : null;
  // The zone a pseudo-hand card is played from colors its frame, matching
  // that zone's icon. A card someone else owns keeps their color, which is the more
  // important thing to know about it.
  const pseudoHandZoneKey = variant === "hand" && pseudoHandZone
    ? String(pseudoHandZone).toLowerCase()
    : null;
  const pseudoHandZoneStyle = pseudoHandZoneKey
    ? PSEUDO_HAND_ZONES[pseudoHandZoneKey] || PSEUDO_HAND_ZONES.exile
    : null;
  const pseudoHandOwnedByViewer = pseudoHandOwnerId == null
    || samePlayerId(pseudoHandOwnerId, state?.perspective);
  const pseudoHandRingRgb = pseudoHandZoneStyle && pseudoHandOwnedByViewer
    ? pseudoHandZoneStyle.rgb
    : pseudoHandOwnerAccent?.rgb;
  const castIntent = useCastTargeting();
  const targetDecision = state?.decision?.kind === "targets" ? state.decision : castIntent?.targetDecision;
  const targetingMode = Boolean(castIntent) || state?.decision?.kind === "targets";
  const targetIds = [card.id, ...(card.member_ids || [])].map(Number);
  const isLegalTarget = targetingMode && (targetDecision?.requirements || []).some((requirement) =>
    (requirement.legal_targets || []).some((target) => target.kind === "object" && targetIds.includes(Number(target.object)))
  );
  const castObjectHovered = useCastObjectHovered(targetIds);
  const isCastTargetHovered = isLegalTarget && castObjectHovered;
  const chosenObjectId = useChosenObjectIdAmong(targetIds);
  const glowKind = requestedGlowKind === "activation-source"
    ? requestedGlowKind
    : targetingMode ? (isLegalTarget ? "target-legal" : null) : requestedGlowKind;
  const showActionBorder = (hasAvailableAction || glowKind === "action-link") && !targetingMode;
  const showHandRim = variant === "hand" && showActionBorder && isPlayable && paymentProven && !pseudoHandZoneStyle;
  const [handFace, setHandFace] = useState(null);
  useEffect(() => {
    if (variant !== "hand") return undefined;
    let request = 0;
    const onActionHover = async ({detail}) => {
      if (String(detail?.objectId) !== String(card.id)) return;
      const action = detail?.action;
      if (!["cast_spell", "play_land"].includes(action?.kind)) return;
      const current = ++request;
      const label = String(action.label || "").replace(/^(Cast|Play)\s+/i, "");
      const matchesName = name => label === name || label.startsWith(`${name} (`) || label.startsWith(`${name} with `);
      if (!action.action_ref?.back_face && matchesName(card.name)) {
        setHandFace(null);
        return;
      }
      const source = card.card_faces?.length ? card : await fetchCardFaceSource(card.name).catch(() => null);
      if (current !== request || !source?.card_faces?.length || source.layout === "split") return;
      const face = action.action_ref?.back_face
        ? source.card_faces[1]
        : source.card_faces.find(face => matchesName(face.name));
      if (!face) return;
      // Keep a physical reverse face attached to its printing. The renderer
      // needs both sides to select the correct colors, art and security stamp.
      const selected = cardFrameFaceIndex({ ...source, name: face.name }) > 0
        ? { ...face, layout: source.layout, card_faces: source.card_faces, printing: card.printing ?? source.printing }
        : face;
      setHandFace({id:card.id, sourceName:card.name, face:selected, combined:Boolean(combinedFaceLayout(source))});
    };
    window.addEventListener("ironsmith:hand-action-hover", onActionHover);
    return () => { request++; window.removeEventListener("ironsmith:hand-action-hover", onActionHover); };
  }, [card, variant]);
  const shownHandFace = variant === "hand" && handFace?.id === card.id && handFace.sourceName === card.name ? handFace.face : null;
  const shownCard = shownHandFace ? {...shownHandFace, id:card.id, stable_id:card.stable_id} : card;
  // Choosing the other half of an Adventure or similar card names that half,
  // but the frame keeps printing the whole card with its own art and price.
  const shownHalf = shownHandFace && handFace.combined ? shownHandFace : null;
  const presentationCard = variant === "hand" ? handManaCostPresentation(shownHalf ? card : shownCard, state) : shownCard;
  const name = shownCard.name || "";
  const frameName = presentationCard.name || "";
  // English name stays the lookup key everywhere (art, mana parsing, DOM
  // attributes); only user-facing labels use the localized name.
  const displayName = useTranslatedCardName(name, card.oracle_id || card.oracleId || null);
  const [battlefieldAppearance] = useBattlefieldAppearance();
  const smallLand = variant === "battlefield" && battlefieldAppearance.compactCards && battlefieldAppearance.compactLands && arenaPermanentKind(card) === "land";
  const compactArtwork = variant === "battlefield" && (battlefieldAppearance.compactCards || smallLand);
  const usePortraitBattlefield = variant === "battlefield" && !compactArtwork;
  const artVersion = variant === "hand" || usePortraitBattlefield ? "normal" : "art_crop";
  const { url: resolvedArtUrl, ready: artResolved } = useScryfallImage(sourceImageUrl ? "" : frameName, artVersion);
  // A face-down permanent shows its back; when this perspective knows the
  // face (its controller, or an earlier look) the name rides on top.
  const faceDownPermanent = variant === "battlefield" && Boolean(card.face_down);
  const knownFaceDownName = faceDownPermanent
    ? knownFaceDownNames(state).get(String(card.id)) || null : null;
  const artUrl = sourceImageUrl || resolvedArtUrl;
  // Render hand text and frames locally. The selected printing still supplies
  // art/metadata; a custom card's complete print is swapped for its art crop.
  const customPrint = isCompiledCardName(frameName) ? customCardAssets(frameName) : null;
  const useHandFrame = variant === "hand";
  const frameArtUrl = customPrint?.art ? customCardImageUrl(frameName, "art_crop") : artUrl;
  const [loadedSource, setLoadedSource] = useState(null);
  const officialSource = useHandFrame && !customPrint
    ? peekHandSource(frameName) ?? (loadedSource?.name === frameName ? loadedSource.source : undefined)
    : null;
  useEffect(() => {
    if (!frameName || officialSource !== undefined) return undefined;
    let cancelled = false;
    loadHandSource(frameName).catch(() => null).then(source => {
      if (!cancelled) setLoadedSource({ name: frameName, source: source ?? null });
    });
    return () => { cancelled = true; };
  }, [frameName, officialSource]);
  const handOracleSource = customPrint
    ? (presentationCard.card_faces?.length
      ? {card_faces: presentationCard.card_faces.map(face => ({name: face.name, oracle_text: customCardAssets(face.name)?.displayOracleText}))}
      : {oracle_text: customPrint.displayOracleText, ...customPrint.printed})
    : officialSource?.name === frameName || officialSource?.card_faces?.some(face => face.name === frameName) ? officialSource : null;
  const englishFrameCard = useHandFrame ? withOfficialOracleText(presentationCard, handOracleSource) : presentationCard;
  const frameCard = useLocalizedHandFrameCard(englishFrameCard, useHandFrame && !customPrint);
  const faceIndex = cardFrameFaceIndex(presentationCard, frameArtUrl);
  const displayedFace = presentationCard.card_faces?.[faceIndex] ?? presentationCard;
  const displayedHandManaCost = shownHalf ? shownHalf.mana_cost : displayedFace.display_mana_cost ?? presentationCard.display_mana_cost
    ?? displayedFace.mana_cost ?? presentationCard.mana_cost;
  // The engine's temporary compiled wording is not the printed hand face.
  // Wait for the shared official source before requesting the first texture.
  const frame = { card: frameCard, imageUrl: frameArtUrl, pending: (!frameArtUrl && !artResolved) || (Boolean(frameName) && officialSource === undefined), faceIndex };
  useDragFrameSource(isDragging && !faceDownPermanent && (useHandFrame || usePortraitBattlefield) ? card.id : null, frame);
  const imageLoading = variant === "hand" ? "eager" : "lazy";
  const imageFetchPriority = variant === "hand" ? "high" : "auto";
  const [repairedHandArt, setRepairedHandArt] = useState(null);
  const displayedArtUrl = variant === "hand" && repairedHandArt?.source === artUrl
    ? repairedHandArt.url || artUrl
    : artUrl;
  const useArenaBattlefield = compactArtwork;
  const useTokenBattlefield = useArenaBattlefield;
  // Foil is the local deck's choice, so only the viewer's own copies shine.
  // Hand and battlefield snapshots carry no owner: they sit under their player.
  const foilMarked = useIsFoilCard(frameName);
  const isFoil = foilMarked
    && (variant === "hand" || variant === "battlefield")
    && !useTokenBattlefield
    && isViewerCard(state, card, variant);
  const count = Number(card.count);
  const groupSize = Number.isFinite(count) && count > 1 ? count : 1;
  const summoningSick = variant === "battlefield" && card?.summoning_sick === true;
  const combatSnapshot = state?.combat;
  const attacking = variant === "battlefield" && (glowKind === "attack-selected"
    || combatSnapshot?.attackers?.some(({ creature }) =>
      String(creature) === String(card.id)
      || card.member_ids?.some(id => String(id) === String(creature))));
  const keywordAura = useMemo(
    () => (variant === "battlefield" ? keywordAuraSpec(card, combatSnapshot) : null),
    [variant, card, combatSnapshot],
  );
  const ptModifiedByEffect = variant === "battlefield" && card?.pt_modified_by_effect === true;
  const battlefieldStackDepth = variant === "battlefield"
    ? Math.max(0, Math.min(groupSize, 4) - 1)
    : 0;
  const [fetchedBattlefieldMeta, setFetchedBattlefieldMeta] = useState(null);

  const handleHandArtLoad = (event) => {
    if (variant !== "hand" || displayedArtUrl !== artUrl) return;
    try {
      const repair = repairTransparentHandCorners(event.currentTarget);
      setRepairedHandArt({ source: artUrl, ...repair });
    } catch {
      setRepairedHandArt({ source: artUrl, url: null, hasIrregularCorners: false });
    }
  };

  const glowPhase = glowPhaseFromSeed(`${card.id}:${name}`);
  const auraDelay1 = `-${((glowPhase % 4200) / 1000).toFixed(3)}s`;
  const auraDelay2 = `-${(((glowPhase * 17) % 5600) / 1000).toFixed(3)}s`;
  const rotationSign = glowPhase % 2 === 0 ? -1 : 1;
  const auraRot1Pos = `${0.85 * rotationSign}deg`;
  const auraRot1Neg = `${-0.85 * rotationSign}deg`;
  const auraRot2Pos = `${1.2 * rotationSign}deg`;
  const auraRot2Neg = `${-1.2 * rotationSign}deg`;
  const stableId = card?.stable_id ?? card?.id ?? "";
  const directSemanticScore = normalizeSemanticScore(card?.semantic_score);
  if (directSemanticScore != null) {
    semanticScoreCache.set(name, directSemanticScore);
  }
  const [fetchedSemanticState, setFetchedSemanticState] = useState(() => ({
    name,
    score: semanticScoreCache.get(name) ?? null,
  }));
  const fetchedSemanticScore = fetchedSemanticState.name === name
    ? fetchedSemanticState.score
    : null;
  const semanticScore = directSemanticScore
    ?? fetchedSemanticScore
    ?? (semanticScoreCache.get(name) ?? null);
  const battlefieldCircuitActive = variant === "battlefield" && (
    isInspected
    || glowKind === "action-link"
    || glowKind === "attack-selected"
  );
  const artTreatmentClass = variant === "battlefield"
    ? "opacity-100"
    : variant === "hand"
      ? "opacity-100"
      : "opacity-72";
  const showBattlefieldCircuit = battlefieldCircuitActive;
  // Availability remains a global hand signal. Reserve the circuit treatment
  // for explicit selection/inspection so it does not erase playable-card glow.
  const showHandCircuit = variant === "hand" && (Boolean(glowKind) || isInspected);
  const showCircuitAnimation = !targetingMode && !showActionBorder && (showBattlefieldCircuit || showHandCircuit);
  const replaceGlowWithCircuit = !targetingMode && !showActionBorder && (
    (variant === "hand" && showHandCircuit)
    || (variant === "battlefield" && battlefieldCircuitActive)
  );
  const usesTopOnlyHandCircuit = variant === "hand" && handCircuitMode === "top";
  const circuitEdges = usesTopOnlyHandCircuit ? ["top"] : ["top", "right", "bottom", "left"];
  const rootRef = useRef(null);
  const entryMotionRef = useRef(null);
  const bumpMotionRef = useRef(null);
  const handUnselectMotionRef = useRef(null);
  const stackMotionRef = useRef(null);
  const stackCleanupTimersRef = useRef([]);
  const previousInspectedRef = useRef(isInspected);
  const previousGroupSizeRef = useRef(groupSize);
  const counterOverride = variant === "battlefield" ? customCardCounterOverrides(name) : null;
  const counterBadges = variant === "battlefield"
    ? aggregateCounterEntries(
      counterOverride
        || resolveCardCounters(card?.counters, card?.counter_signature ?? card?.counterSignature)
    )
      .map(buildCounterBadge)
      .filter(Boolean)
    : [];
  const powerToughnessCounterBadges = counterBadges.filter(
    (badge) => badge.variant === "power-toughness"
  );
  const standardCounterBadges = counterBadges.filter(
    (badge) => badge.variant !== "power-toughness"
      && !(useArenaBattlefield && arenaPermanentKind(card) === "planeswalker" && badge.variant === "loyalty")
  );
  const totalBattlefieldCounters = counterBadges.reduce(
    (sum, badge) => sum + (badge.sourceCount ?? badge.amount),
    0
  );
  const activeFetchedBattlefieldMeta = fetchedBattlefieldMeta?.name === name
    ? fetchedBattlefieldMeta
    : null;
  const resolvedBattlefieldCard = variant === "battlefield"
    ? {
      ...card,
      mana_cost: card.mana_cost ?? activeFetchedBattlefieldMeta?.mana_cost ?? null,
      oracle_text: String(card?.oracle_text || activeFetchedBattlefieldMeta?.oracle_text || ""),
      produced_mana: Array.isArray(card?.produced_mana)
        ? card.produced_mana
        : (Array.isArray(activeFetchedBattlefieldMeta?.produced_mana)
          ? activeFetchedBattlefieldMeta.produced_mana
          : undefined),
    }
    : card;
  const manaBattlefieldDisplays = variant === "battlefield"
    ? deriveBattlefieldManaDisplays(resolvedBattlefieldCard)
    : [];
  const symbolicBattlefieldDisplays = variant === "battlefield"
    ? deriveBattlefieldEffectSymbolDisplays(resolvedBattlefieldCard)
    : [];
  const numericPrimaryBattlefieldInfo = variant === "battlefield"
    ? battlefieldPrimaryInfo(resolvedBattlefieldCard)
    : null;
  const numericSecondaryBattlefieldInfo = variant !== "battlefield"
    ? null
    : groupSize > 1
      ? {
        kind: "number",
        label: groupSize > 99 ? "99+" : String(groupSize),
        title: `${groupSize} grouped permanents`,
      }
      : totalBattlefieldCounters > 0
        ? {
          kind: "number",
          label: totalBattlefieldCounters > 99 ? "99+" : String(totalBattlefieldCounters),
          title: `${totalBattlefieldCounters} counter${totalBattlefieldCounters === 1 ? "" : "s"}`,
        }
        : null;
  const primaryBattlefieldInfo = (
    numericPrimaryBattlefieldInfo
    || manaBattlefieldDisplays[0]
    || symbolicBattlefieldDisplays[0]
    || null
  );
  const secondaryBattlefieldInfo = numericSecondaryBattlefieldInfo
    || (!numericPrimaryBattlefieldInfo && (manaBattlefieldDisplays[1] || symbolicBattlefieldDisplays[0]))
    || null;
  const battlefieldSvgIdBase = `battlefield-${String(stableId || card?.id || name || "card")
    .replace(/[^a-zA-Z0-9_-]+/g, "-")
    .replace(/^-+|-+$/g, "") || "card"}`;
  const battlefieldBaseGradientId = `${battlefieldSvgIdBase}-base-gradient`;
  const battlefieldRingGradientId = `${battlefieldSvgIdBase}-ring-gradient`;
  const battlefieldBadgeGradientId = `${battlefieldSvgIdBase}-badge-gradient`;
  const battlefieldSideBadgeGradientId = `${battlefieldSvgIdBase}-side-badge-gradient`;
  const battlefieldImageClipId = `${battlefieldSvgIdBase}-image-clip`;
  const battlefieldMainLeftClipId = `${battlefieldSvgIdBase}-main-left-clip`;
  const battlefieldMainRightClipId = `${battlefieldSvgIdBase}-main-right-clip`;
  const battlefieldSideLeftClipId = `${battlefieldSvgIdBase}-side-left-clip`;
  const battlefieldSideRightClipId = `${battlefieldSvgIdBase}-side-right-clip`;
  const debugSimilarityLabel = semanticScore != null ? formatSemanticScore(semanticScore) : null;
  const showDebugSimilarityBadge = (
    inspectorDebug
    && !hideDebugBadge
    && variant !== "stack"
    && debugSimilarityLabel != null
  );
  const showBattlefieldHeaderOverlay = variant === "battlefield"
    && !useTokenBattlefield
    && (groupSize > 1 || showDebugSimilarityBadge);
  const debouncedOnClick = debounceClick(onClick);
  const debouncedOnPointerDown = debouncePointerDown(onPointerDown);
  const keyboardInteractive = Boolean(onKeyboardActivate || onClick);

  // Pulse counter badges when the counter signature changes — green for
  // additions, red for removals. Applied via classList so re-renders don't
  // restart the animation.
  const previousCounterStateRef = useRef(null);
  useEffect(() => {
    if (variant !== "battlefield") return undefined;
    const previous = previousCounterStateRef.current;
    const next = {
      signature: card?.counter_signature ?? "-",
      total: totalBattlefieldCounters,
    };
    previousCounterStateRef.current = next;
    if (previous == null || previous.signature === next.signature) return undefined;
    const node = rootRef.current;
    if (!node) return undefined;
    const pulseClass = next.total >= previous.total ? "counter-pulse-add" : "counter-pulse-remove";
    node.classList.remove("counter-pulse-add", "counter-pulse-remove");
    void node.offsetWidth;
    node.classList.add(pulseClass);
    const timer = window.setTimeout(() => node.classList.remove(pulseClass), 620);
    return () => {
      window.clearTimeout(timer);
      node.classList.remove(pulseClass);
    };
  }, [card?.counter_signature, totalBattlefieldCounters, variant]);

  const showTokenMaterialize = variant === "battlefield" && isNew && Boolean(card?.token);

  useEffect(() => {
    if (!inspectorDebug || !game || !name || semanticScoreCache.has(name)) return undefined;

    let cancelled = false;
    game.getCardSemanticScore(name)
      .then((rawScore) => {
        if (cancelled) return;
        const nextScore = normalizeSemanticScore(rawScore);
        if (nextScore == null) return;
        semanticScoreCache.set(name, nextScore);
        setFetchedSemanticState({ name, score: nextScore });
      })
      .catch(() => {});

    return () => {
      cancelled = true;
    };
  }, [game, inspectorDebug, name]);

  const clearStackAnimation = () => {
    const node = rootRef.current;
    if (!node) return;
    for (const timeoutId of stackCleanupTimersRef.current) {
      window.clearTimeout(timeoutId);
    }
    stackCleanupTimersRef.current = [];
    node.style.removeProperty("--card-jolt-x");
    node.style.removeProperty("--card-jolt-y");
    node.style.removeProperty("--card-jolt-rotate");
    node.style.removeProperty("--card-jolt-scale");
    node.style.removeProperty("--card-flash-brightness");
    const badge = node.querySelector(".battlefield-group-badge");
    if (badge) {
      badge.style.removeProperty("transform");
      badge.style.removeProperty("opacity");
    }
    const layers = node.querySelectorAll(".battlefield-group-stack-layer");
    for (const layer of layers) {
      layer.style.removeProperty("transform");
      layer.style.removeProperty("opacity");
      layer.removeAttribute("data-arriving");
      layer.style.removeProperty("visibility");
    }
    const enteringLayers = node.querySelectorAll(".battlefield-group-stack-layer-entering");
    for (const enteringLayer of enteringLayers) {
      enteringLayer.remove();
    }
  };

  const clearHandUnselectAnimation = () => {
    const node = rootRef.current;
    if (!node) return;
    node.style.removeProperty("--card-return-x");
    node.style.removeProperty("--card-return-y");
    node.style.removeProperty("--card-return-rotate");
    node.style.removeProperty("--card-return-scale");
    node.style.removeProperty("--card-flash-brightness");
  };

  useLayoutEffect(() => {
    const node = rootRef.current;
    if (!node || !isNew) return undefined;
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return undefined;

    cancelMotion(entryMotionRef.current);
    node.style.removeProperty("transform");
    // Apply the starting pose before paint; the timeline starts on its next tick.
    if (variant === "hand") {
      node.style.opacity = "0";
      node.style.setProperty("--card-jolt-scale", "0.96");
      node.style.setProperty("--card-jolt-y", "-80px");
    }
    entryMotionRef.current = createTimeline({ autoplay: true }).add(node, {
      keyframes: [
        {
          opacity: 0,
          "--card-jolt-scale": variant === "hand" ? 0.96 : 0.74,
          "--card-jolt-y": variant === "hand" ? "-80px" : "0px",
          "--card-jolt-rotate": variant === "hand" ? "0deg" : `${rotationSign * -6}deg`,
          duration: 0,
        },
        {
          opacity: 1,
          "--card-jolt-scale": 1,
          "--card-jolt-y": "0px",
          "--card-jolt-rotate": "0deg",
          duration: 420,
        },
      ],
      ease: variant === "hand" ? "outCubic" : uiSpring({ duration: 420, bounce: 0.28 }),
      onComplete: () => {
        node.style.removeProperty("opacity");
        node.style.removeProperty("--card-jolt-scale");
        node.style.removeProperty("--card-jolt-y");
        node.style.removeProperty("--card-jolt-rotate");
      },
    });
    // A subsequent game snapshot clears isNew; let the hand entrance finish.
    // The unmount cleanup below still cancels animations when the card leaves.
    if (variant === "hand") return undefined;
    return () => {
      cancelMotion(entryMotionRef.current);
      entryMotionRef.current = null;
      node.style.removeProperty("opacity");
      node.style.removeProperty("--card-jolt-scale");
        node.style.removeProperty("--card-jolt-y");
      node.style.removeProperty("--card-jolt-rotate");
    };
  }, [isNew, rotationSign, variant]);

  useLayoutEffect(() => {
    const node = rootRef.current;
    if (!node || !isBumped || isNew) return undefined;

    cancelMotion(bumpMotionRef.current);
    bumpMotionRef.current = animate(node, {
      keyframes: [
        {
          "--card-jolt-scale": 0.94,
          "--card-jolt-x": `${bumpDirection * 4}px`,
          duration: 110,
        },
        {
          "--card-jolt-scale": 1.025,
          "--card-jolt-x": "0px",
          duration: 120,
        },
        {
          "--card-jolt-scale": 1,
          "--card-jolt-x": "0px",
          duration: 120,
        },
      ],
      ease: "out(3)",
      onComplete: () => {
        node.style.removeProperty("--card-jolt-scale");
        node.style.removeProperty("--card-jolt-x");
      },
    });
    return () => {
      cancelMotion(bumpMotionRef.current);
      bumpMotionRef.current = null;
      node.style.removeProperty("--card-jolt-scale");
      node.style.removeProperty("--card-jolt-x");
    };
  }, [bumpDirection, isBumped, isNew]);

  useLayoutEffect(() => {
    const node = rootRef.current;
    const wasInspected = previousInspectedRef.current;
    previousInspectedRef.current = isInspected;
    if (!node || variant !== "hand") return undefined;

    if (isInspected) {
      cancelMotion(handUnselectMotionRef.current);
      handUnselectMotionRef.current = null;
      clearHandUnselectAnimation();
      return undefined;
    }

    if (!wasInspected) return undefined;

    cancelMotion(handUnselectMotionRef.current);
    handUnselectMotionRef.current = null;

    const computed = typeof window !== "undefined" ? window.getComputedStyle(node) : null;
    const selectedShiftX = parseCssPixelValue(computed?.getPropertyValue("--mobile-hand-selected-shift-x"));
    const selectedShiftY = parseCssPixelValue(computed?.getPropertyValue("--mobile-hand-selected-shift-y"));
    const inMobileBattleHand = Boolean(node.closest(".mobile-battle-self-hand"));
    const inFannedHand = Boolean(node.closest(".hand-zone-surface-mobile-fan"));
    const startX = inMobileBattleHand ? selectedShiftX : 0;
    const startY = inMobileBattleHand
      ? -Math.max(72, Math.min(128, Math.abs(selectedShiftY || 92)))
      : inFannedHand ? -22 : -14;
    const startScale = inMobileBattleHand ? 1.13 : inFannedHand ? 1.09 : 1.045;
    const startRotate = `${rotationSign * (inMobileBattleHand ? -1.2 : -2.2)}deg`;

    node.style.setProperty("--card-return-x", `${startX.toFixed(1)}px`);
    node.style.setProperty("--card-return-y", `${startY.toFixed(1)}px`);
    node.style.setProperty("--card-return-rotate", startRotate);
    node.style.setProperty("--card-return-scale", String(startScale));
    node.style.setProperty("--card-flash-brightness", "1.04");

    handUnselectMotionRef.current = animate(node, {
      keyframes: [
        {
          "--card-return-x": `${startX.toFixed(1)}px`,
          "--card-return-y": `${startY.toFixed(1)}px`,
          "--card-return-rotate": startRotate,
          "--card-return-scale": String(startScale),
          "--card-flash-brightness": 1.04,
          duration: 0,
        },
        {
          "--card-return-x": `${(startX * 0.16).toFixed(1)}px`,
          "--card-return-y": "5px",
          "--card-return-rotate": `${rotationSign * 0.55}deg`,
          "--card-return-scale": "0.988",
          "--card-flash-brightness": 0.98,
          duration: 160,
        },
        {
          "--card-return-x": "0px",
          "--card-return-y": "0px",
          "--card-return-rotate": "0deg",
          "--card-return-scale": "1",
          "--card-flash-brightness": 1,
          duration: 240,
        },
      ],
      ease: uiSpring({ duration: 400, bounce: 0.18 }),
      onComplete: () => {
        handUnselectMotionRef.current = null;
        clearHandUnselectAnimation();
      },
    });

    return () => {
      cancelMotion(handUnselectMotionRef.current);
      handUnselectMotionRef.current = null;
      clearHandUnselectAnimation();
    };
  }, [isInspected, rotationSign, variant]);

  useLayoutEffect(() => {
    const node = rootRef.current;
    const previousGroupSize = previousGroupSizeRef.current;
    previousGroupSizeRef.current = groupSize;
    if (!node || variant !== "battlefield" || groupSize <= previousGroupSize || groupSize <= 1) {
      return undefined;
    }

    cancelMotion(stackMotionRef.current);
    stackMotionRef.current = null;
    clearStackAnimation();

    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return undefined;
    const badge = node.querySelector(".battlefield-group-badge");
    const layers = Array.from(node.querySelectorAll(".battlefield-group-stack-layer"));
    const width = node.getBoundingClientRect().width || 124;
    const height = node.getBoundingClientRect().height || 96;
    const currentVisibleDepth = Math.max(0, Math.min(groupSize, 4) - 1);
    const previousVisibleDepth = Math.max(0, Math.min(previousGroupSize, 4) - 1);
    const timeline = createTimeline({ autoplay: true });

    timeline.add(node, {
      keyframes: [
        {
          "--card-jolt-y": "-1px",
          "--card-jolt-scale": 1.018,
          "--card-flash-brightness": 1.08,
          duration: 110,
        },
        {
          "--card-jolt-y": "0px",
          "--card-jolt-scale": 1,
          "--card-flash-brightness": 1,
          duration: 210,
        },
      ],
      ease: uiSpring({ duration: 320, bounce: 0.18 }),
    }, 0);

    if (badge) {
      timeline.add(badge, {
        keyframes: [
          { scale: 0.86, opacity: 0.76, duration: 0 },
          { scale: 1.18, opacity: 1, duration: 150 },
          { scale: 1, opacity: 1, duration: 170 },
        ],
        ease: uiSpring({ duration: 320, bounce: 0.24 }),
        onComplete: () => {
          badge.style.removeProperty("transform");
          badge.style.removeProperty("opacity");
        },
      }, 0);
    }

    if (currentVisibleDepth > previousVisibleDepth) {
      for (let depth = previousVisibleDepth + 1; depth <= currentVisibleDepth; depth += 1) {
        const layer = layers[depth - 1];
        if (!layer) continue;
        // Animate in place so the backing card inherits the pile's tap angle.
        if (useArenaBattlefield) {
          layer.setAttribute("data-arriving", "");
          continue;
        }
        const targetX = -depth * clamp(width * 0.03, 3, 5);
        const targetY = 0;
        const startX = targetX - clamp(width * 0.96, 184, 244);
        const startY = targetY + clamp(height * 0.09, 12, 22);
        const visibleX = targetX - clamp(width * 0.58, 104, 148);
        const visibleY = targetY + clamp(height * 0.16, 16, 30);
        const midX = targetX - clamp(width * 0.2, 32, 54);
        const midY = targetY + clamp(height * 0.08, 10, 18);
        const entryDuration = 560;
        const targetOpacity = Math.max(0.4, 0.92 - (depth * 0.11));
        const delay = 12 + ((depth - previousVisibleDepth - 1) * 42);
        const enteringLayer = layer.cloneNode(true);
        enteringLayer.classList.add("battlefield-group-stack-layer-entering");
        enteringLayer.style.zIndex = "5";
        enteringLayer.style.setProperty("--stack-enter-start-x", `${startX}px`);
        enteringLayer.style.setProperty("--stack-enter-target-x", `${targetX}px`);
        enteringLayer.style.setProperty("--stack-enter-visible-x", `${visibleX}px`);
        enteringLayer.style.setProperty("--stack-enter-mid-x", `${midX}px`);
        enteringLayer.style.setProperty("--stack-enter-target-y", `${targetY}px`);
        enteringLayer.style.setProperty("--stack-enter-start-y", `${startY}px`);
        enteringLayer.style.setProperty("--stack-enter-visible-y", `${visibleY}px`);
        enteringLayer.style.setProperty("--stack-enter-mid-y", `${midY}px`);
        enteringLayer.style.setProperty("--stack-enter-start-rotate", "-24deg");
        enteringLayer.style.setProperty("--stack-enter-visible-rotate", "-15deg");
        enteringLayer.style.setProperty("--stack-enter-mid-rotate", "-6deg");
        enteringLayer.style.setProperty("--stack-enter-target-opacity", String(targetOpacity));
        enteringLayer.style.animationDelay = `${delay}ms`;
        layer.style.visibility = "hidden";
        node.appendChild(enteringLayer);

        const cleanupTimer = window.setTimeout(() => {
          if (!node.isConnected) return;
          if (layer.isConnected) {
            layer.style.removeProperty("visibility");
          }
          if (enteringLayer.isConnected) {
            enteringLayer.remove();
          }
        }, delay + entryDuration + 50);
        stackCleanupTimersRef.current.push(cleanupTimer);
      }
    }

    stackMotionRef.current = timeline;

    return () => {
      cancelMotion(stackMotionRef.current);
      stackMotionRef.current = null;
      clearStackAnimation();
    };
  }, [groupSize, variant, useArenaBattlefield]);

  useEffect(() => () => {
    cancelMotion(entryMotionRef.current);
    entryMotionRef.current = null;
    cancelMotion(bumpMotionRef.current);
    bumpMotionRef.current = null;
    cancelMotion(handUnselectMotionRef.current);
    handUnselectMotionRef.current = null;
    cancelMotion(stackMotionRef.current);
    stackMotionRef.current = null;
    clearHandUnselectAnimation();
    clearStackAnimation();
  }, []);

  useEffect(() => {
    if (variant !== "battlefield" || !name) return undefined;
    const needsMeta = (
      card.mana_cost == null
      || !String(card?.oracle_text || "").trim()
      || !(Array.isArray(card?.produced_mana) && card.produced_mana.length > 0)
    );
    if (!needsMeta) return undefined;

    let cancelled = false;
    fetchScryfallCardMeta(name)
      .then((meta) => {
        if (cancelled) return;
        setFetchedBattlefieldMeta({
          name,
          mana_cost: meta?.mana_cost ?? null,
          oracle_text: String(meta?.oracle_text || ""),
          produced_mana: Array.isArray(meta?.produced_mana) ? meta.produced_mana : [],
        });
      })
      .catch(() => {});

    return () => {
      cancelled = true;
    };
  }, [card.mana_cost, card.oracle_text, card.produced_mana, name, variant]);

  const memberStableIds = Array.isArray(card?.member_stable_ids) && card.member_stable_ids.length > 0
    ? card.member_stable_ids
    : [stableId].filter(Boolean);

  const badges = variant === "battlefield" && card?.chosen_values?.length
    ? boardChosenValues(card.chosen_values) : null;
  // Held cards stay with the other indicators. Remembered choices follow the name.
  const renderValues = (items, placement) => items.length > 0 && (
    <div className="battlefield-chosen-values" data-placement={placement} aria-label={ui("Chosen values")}>
      {items.map(({ value, title, exiled }) => (
        <span key={value} title={title} aria-label={title} data-exiled={exiled || undefined}>
          {exiled && <ZoneIcon zone="exile" />}{value}
        </span>
      ))}
    </div>
  );
  const chosenValues = badges && renderValues(badges.filter(item => !item.exiled), "name");
  const heldCards = badges && renderValues(badges.filter(item => item.exiled), "indicators");
  const portraitMana = usePortraitBattlefield ? permanentManaColors(card, manaChoices) : [];
  const portraitStats = usePortraitBattlefield && battlefieldPowerToughness(card);
  const battlefieldIndicators = variant === "battlefield" && (
    <>
      {powerToughnessCounterBadges.length > 0 && (
        <div
          className="battlefield-counter-rail battlefield-counter-rail--power-toughness"
          aria-label={ui("Power and toughness counters")}
        >
          {powerToughnessCounterBadges.map((badge, index) => (
            <BattlefieldCounterBadge
              key={`${badge.fullLabel}-${index}`}
              badge={badge}
            />
          ))}
        </div>
      )}
      {standardCounterBadges.length > 0 && (
        <div className="battlefield-counter-rail">
          {standardCounterBadges.map((badge, index) => (
            <BattlefieldCounterBadge
              key={`${badge.fullLabel}-${index}`}
              badge={badge}
            />
          ))}
        </div>
      )}
      {arenaPermanentKind(card) === "creature" && Number(card.damage) > 0 && (
        <span className="battlefield-pt-badge battlefield-damage-badge"
          title={`${card.damage} damage marked`} aria-label={`${card.damage} damage marked`}>
          {card.damage}
        </span>
      )}
    </>
  );

  return (
    <div
      ref={rootRef}
      data-battlefield-layout={variant === "battlefield" ? battlefieldVisualMode : undefined}
      className={cn(
        "game-card grid content-start",
        showActionBorder && "card-action-available",
        showHandRim && "hand-rim-lit",
        showActionBorder && !paymentProven && "card-payment-unproven",
        targetingMode && "card-targeting-mode",
        useTokenBattlefield ? "p-0.5" : "p-1.5",
        variant === "battlefield" && "field-card",
        usePortraitBattlefield && "battlefield-portrait-card",
        useTokenBattlefield && "battlefield-token-card",
        useArenaBattlefield && "battlefield-arena-card battlefield-artwork-card",
        smallLand && "battlefield-small-land",
        variant === "hand" && "hand-card",
        pseudoHandZoneStyle && "pseudo-hand-zone-card",
        compact && "w-[96px] min-w-[96px] min-h-[134px] p-1 text-[14px]",
        !compact && variant === "hand" && "flex-1 basis-0 min-w-0 max-w-[124px] min-h-[100px]",
        !compact && variant !== "hand" && "w-[124px] min-w-[124px] min-h-[172px]",
        battlefieldStackDepth > 0 && "battlefield-grouped-card",
        card.tapped && "tapped",
        variant === "battlefield" && card.phased_out && "phased-out",
        isPlayable && !targetingMode && !glowKind && "playable",
        glowKind === "land" && "glow-land",
        glowKind === "spell" && "glow-spell",
        glowKind === "ability" && "glow-ability",
        glowKind === "activation-source" && "activation-source",
        glowKind === "mana" && "glow-mana",
        glowKind === "extra" && "glow-extra",
        glowKind === "play-from" && "glow-extra glow-play-from",
        glowKind === "instant" && "glow-instant",
        glowKind === "sorcery" && "glow-sorcery",
        glowKind === "creature" && "glow-creature",
        glowKind === "enchantment" && "glow-enchantment",
        glowKind === "battle" && "glow-battle",
        glowKind === "artifact" && "glow-artifact",
        glowKind === "planeswalker" && "glow-planeswalker",
        glowKind === "target-legal" && "target-legal",
        glowKind === "action-link" && "action-link",
        glowKind === "attack-candidate" && "attack-candidate",
        glowKind === "attack-selected" && "attack-selected",
        glowKind === "blocker-candidate" && "blocker-candidate",
        showCircuitAnimation && "card-circuit-active",
        replaceGlowWithCircuit && "card-circuit-replaces-glow",
        (isHovered || isCastTargetHovered) && "hovered",
        isInspected && "inspected",
        chosenObjectId != null && "card-chosen",
        className,
      )}
      data-object-id={card.id}
      data-attached-to-ids={card.attached_to_ids?.length ? card.attached_to_ids.join(',') : undefined}
      data-battle-protector={card.battle_protector ?? undefined}
      data-card-image-url={artUrl || ''}
      data-stable-id={stableId}
      data-member-object-ids={(Array.isArray(card.member_ids) ? card.member_ids : []).join(",")}
      data-member-stable-ids={memberStableIds.join(",")}
      data-card-name={name}
      data-hand-mana-cost={variant === "hand" ? displayedHandManaCost : undefined}
      data-foil={isFoil ? "true" : undefined}
      data-hand-irregular-corners={variant === "hand" && repairedHandArt?.source === artUrl && repairedHandArt.hasIrregularCorners ? "true" : undefined}
      title={ui(suppressTooltip || variant === "battlefield" ? undefined : (groupSize > 1 ? `${displayName} (${groupSize} grouped permanents)` : displayName))}
      role={keyboardInteractive ? "button" : undefined}
      tabIndex={keyboardInteractive ? 0 : undefined}
      aria-label={ui(keyboardInteractive ? `${displayName}${isPlayable ? ", playable" : ""}` : undefined)}
      aria-pressed={keyboardInteractive && isInspected ? true : undefined}
      aria-description={variant === "hand" && displayedHandManaCost != null ? `Mana cost preview: ${displayedHandManaCost}` : undefined}
      onClick={debouncedOnClick}
      onDoubleClick={onDoubleClick}
      onKeyDown={(event) => {
        if (!keyboardInteractive) return;
        if (["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"].includes(event.key)) {
          // Hand navigation must not jump into battlefield/decision cards that
          // happen to be mounted elsewhere in the workspace. Keep the focus
          // loop inside the nearest hand surface when one exists.
          const navigationScope = event.currentTarget.closest("[data-card-navigation-scope]");
          const cards = Array.from((navigationScope || document).querySelectorAll('.game-card[role="button"]'))
            .filter((candidate) => {
              if (candidate.offsetParent === null || candidate.hasAttribute("aria-hidden")) return false;
              // Battlefield layout transitions keep temporary cards mounted but
              // visually hidden. They must never consume an arrow-key stop.
              const candidateStyle = window.getComputedStyle(candidate);
              return candidateStyle.display !== "none" && candidateStyle.visibility !== "hidden";
            });
          const targetMode = Boolean(targetDecision);
          const navigable = targetMode
            ? cards.filter((candidate) => candidate.classList.contains("target-legal"))
            : cards;
          const pool = navigable.length > 0 ? navigable : cards;
          const currentIndex = pool.indexOf(event.currentTarget);
          if (pool.length === 0 || (pool.length < 2 && currentIndex >= 0)) return;
          const forward = event.key === "ArrowRight" || event.key === "ArrowDown";
          const isFieldNavigation = navigationScope?.dataset.cardNavigationScope === "field";
          if (isFieldNavigation && currentIndex >= 0) {
            const currentRect = event.currentTarget.getBoundingClientRect();
            const currentCenter = {
              x: currentRect.left + currentRect.width / 2,
              y: currentRect.top + currentRect.height / 2,
            };
            const isHorizontal = event.key === "ArrowLeft" || event.key === "ArrowRight";
            const direction = forward ? 1 : -1;
            const candidates = pool
              .filter((candidate) => candidate !== event.currentTarget)
              .map((candidate) => {
                const rect = candidate.getBoundingClientRect();
                const center = { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
                const primaryDelta = isHorizontal ? center.x - currentCenter.x : center.y - currentCenter.y;
                const secondaryDelta = isHorizontal ? center.y - currentCenter.y : center.x - currentCenter.x;
                if (primaryDelta * direction <= 2) return null;
                // Prefer the same row/column; only then consider a diagonal.
                return { candidate, score: Math.abs(primaryDelta) + Math.abs(secondaryDelta) * 2.4 };
              })
              .filter(Boolean)
              .sort((a, b) => a.score - b.score);
            if (candidates.length === 0) return;
            event.preventDefault();
            onKeyboardNavigation?.(event, candidates[0].candidate);
            candidates[0].candidate.focus();
            return;
          }
          const proposedIndex = currentIndex + (forward ? 1 : -1);
          // A battlefield is a spatial row/grid, not a carousel: stop at the
          // visible edge instead of silently wrapping back to another card.
          if (isFieldNavigation && currentIndex >= 0 && (proposedIndex < 0 || proposedIndex >= pool.length)) return;
          const nextIndex = currentIndex < 0
            ? (forward ? 0 : pool.length - 1)
            : isFieldNavigation
              ? proposedIndex
              : (proposedIndex + pool.length) % pool.length;
          event.preventDefault();
          onKeyboardNavigation?.(event, pool[nextIndex]);
          pool[nextIndex]?.focus();
          return;
        }
        if (event.key !== "Enter" && event.key !== " ") return;
        event.preventDefault();
        (onKeyboardActivate || onClick)?.(event);
      }}
      onContextMenu={onContextMenu}
      onPointerDown={debouncedOnPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
      onPointerCancel={onPointerCancel}
      onPointerEnter={onPointerEnter}
      onPointerLeave={onPointerLeave}
      onMouseEnter={onMouseEnter}
      onMouseLeave={onMouseLeave}
      onFocus={onFocus}
      style={{
        ...style,
        "--inspected-object-rgb": sourceAccent?.rgb || "255, 224, 131",
        ...(pseudoHandRingRgb ? { "--pseudo-hand-owner-rgb": pseudoHandRingRgb } : undefined),
        ...(pseudoHandZoneStyle ? { "--pseudo-hand-zone-rgb": pseudoHandZoneStyle.rgb } : undefined),
        "--aura-delay-1": auraDelay1,
        "--aura-delay-2": auraDelay2,
        "--aura-rot-1-pos": auraRot1Pos,
        "--aura-rot-1-neg": auraRot1Neg,
        "--aura-rot-2-pos": auraRot2Pos,
        "--aura-rot-2-neg": auraRot2Neg,
        "--circuit-delay": `-${((glowPhase % 3200) / 1000).toFixed(3)}s`,
        "--circuit-duration": `${(3.1 + ((glowPhase % 900) / 1000)).toFixed(3)}s`,
        "--circuit-accent-delay": `-${(((glowPhase * 17) % 4100) / 1000).toFixed(3)}s`,
        ...(isBumped ? { "--bump-x": `${bumpDirection * 4}px` } : undefined),
      }}
    >
      {variant === "hand" && handNumber != null && (
        <span className="hand-card-number pointer-events-none absolute left-1 top-1 z-50 flex min-w-6 h-6 items-center justify-center rounded-md border border-amber-200 bg-slate-950 px-1 text-sm font-bold text-amber-100 shadow-md" aria-hidden="true">
          {handNumber}
        </span>
      )}
      {variant === "battlefield" && battlefieldStackDepth > 0 && (
        <div className="battlefield-group-stack" aria-hidden="true"
          style={useArenaBattlefield ? { "--arena-frame": arenaFrameColor(card) } : undefined}>
          {Array.from({ length: battlefieldStackDepth }, (_, index) => (
            <div
              key={`stack-layer-${index + 1}`}
              className="battlefield-group-stack-layer"
              style={{
                "--group-stack-depth": index + 1,
                zIndex: battlefieldStackDepth - index,
              }}
            >
              {artUrl && (
                <img
                  className="battlefield-group-stack-art"
                  src={useArenaBattlefield ? cardArtCropUrl(artUrl) : artUrl}
                  alt=""
                  loading="lazy"
                  referrerPolicy="no-referrer"
                />
              )}
              <span className="battlefield-frame" aria-hidden="true" />
            </div>
          ))}
        </div>
      )}
      {attacking && <span className="combat-crest" aria-hidden="true" />}
      {/* Keep the hand's layers mounted as payment checks toggle availability. */}
      {variant === "hand" && (
        <span className={showHandRim ? "hand-rim-light" : undefined} hidden={!showHandRim} aria-hidden="true">
          {showHandRim && <span className="hand-rim-viewport" onAnimationStart={event => {
            for (const animation of event.currentTarget.getAnimations({ subtree: true })) {
              if (animation.animationName === "hand-rim-lap") alignCardAnimation(animation);
            }
          }} />}
        </span>
      )}
      {keywordAura && (
        <KeywordAura flags={keywordAura.flags} seed={keywordAura.seed} protection={keywordAura.protection} />
      )}
      {showTokenMaterialize && (
        <>
          <span className="token-materialize-ring" aria-hidden="true" />
          <span className="token-materialize-sheen" aria-hidden="true" />
        </>
      )}
      {variant !== "stack" && <span className="card-inspector-source-glow" aria-hidden="true" />}
      {pseudoHandRingRgb && <span className="card-pseudo-hand-owner-glow" aria-hidden="true" />}
      <div className="game-card-surface">
        {variant === "battlefield" && <span className="battlefield-cast-shadow" aria-hidden="true" />}
        {faceDownPermanent && (
          <span className="face-down-permanent-back" data-known-face={knownFaceDownName ? "true" : undefined} aria-hidden="true">
            <img src={FACE_DOWN_BACK_URL} alt="" draggable={false} />
            {knownFaceDownName && <span className="face-down-permanent-name">{knownFaceDownName}</span>}
          </span>
        )}
        {(usePortraitBattlefield || useHandFrame) && (
          <MiniatureCardFrame {...frame} keywordHelpers={useHandFrame && isHovered && !isDragging}
            dealing={useHandFrame && !customPrint && !isHovered && !isInspected && !isDragging} />
        )}
        {(useHandFrame || showActionBorder || isLegalTarget) && !useTokenBattlefield && (
          <span className={showActionBorder || isLegalTarget ? "card-action-border" : undefined}
            hidden={!showActionBorder && !isLegalTarget} aria-hidden="true" />
        )}
        {!useArenaBattlefield && <>{chosenValues}{heldCards}</>}
        {chosenObjectId != null && (
          <SelectionCheckBadge objectId={chosenObjectId} />
        )}
        {!useHandFrame && (variant !== "battlefield" || !useTokenBattlefield) && (
          <LoadingCardArt
            sourceKey={artUrl}
            colors={cardArtColors(resolvedBattlefieldCard)}
            pending={!artResolved}
            variant={variant === "battlefield" ? "battlefield" : "hand"}
            className={cn(
              "absolute inset-0 w-full h-full z-0 pointer-events-none",
              variant === "hand" || usePortraitBattlefield ? "object-cover object-top" : "object-fill",
              artTreatmentClass,
              variant === "battlefield" && "battlefield-art--summoning-sickness",
              summoningSick && "is-summoning-sick",
            )}
            src={displayedArtUrl}
            alt=""
            loading={imageLoading}
            fetchPriority={imageFetchPriority}
            decoding="async"
            referrerPolicy="no-referrer"
            onLoad={variant === "hand" ? handleHandArtLoad : undefined}
          />
        )}
        {variant === "battlefield" && !useTokenBattlefield && (
          <span className="battlefield-frame" aria-hidden="true" />
        )}
        {isFoil && <HoloFoil />}
        {showCircuitAnimation && (
          <div
            className={cn(
              "card-circuit-overlay",
              usesTopOnlyHandCircuit && "card-circuit-overlay-top-only",
            )}
            aria-hidden="true"
          >
            <div className="card-circuit-strip-set">
              {circuitEdges.map((edge) => (
                <span key={edge} className={`card-circuit-edge card-circuit-edge-${edge}`}>
                  <span className="card-circuit-stream card-circuit-stream-a" />
                  <span className="card-circuit-stream card-circuit-stream-b" />
                </span>
              ))}
            </div>
          </div>
        )}
        {useArenaBattlefield ? (
          <MobileArenaCardFace chosenValues={chosenValues} card={resolvedBattlefieldCard} name={displayName} artUrl={artUrl}
            pending={!artResolved} primary={numericPrimaryBattlefieldInfo}
            manaChoices={manaChoices} manaStripOpen={manaStripOpen} onManaChoice={onManaChoice}>
            {heldCards}
            {battlefieldIndicators}
          </MobileArenaCardFace>
        ) : useTokenBattlefield ? (
          <div className="battlefield-token-shell">
            <svg
              className="battlefield-token-svg"
              viewBox="14 0 94 116"
              role="img"
              aria-label={displayName}
              preserveAspectRatio="xMidYMid meet"
            >
              <defs>
                <linearGradient id={battlefieldBaseGradientId} x1="0" y1="0" x2="1" y2="1">
                  <stop offset="0%" stopColor="#c8cdd3" />
                  <stop offset="38%" stopColor="#7d8691" />
                  <stop offset="72%" stopColor="#39424d" />
                  <stop offset="100%" stopColor="#191f26" />
                </linearGradient>
                <linearGradient id={battlefieldRingGradientId} x1="0" y1="0" x2="0" y2="1">
                  <stop offset="0%" stopColor="#edf1f5" />
                  <stop offset="28%" stopColor="#b1b8c0" />
                  <stop offset="62%" stopColor="#5a636e" />
                  <stop offset="100%" stopColor="#1b2129" />
                </linearGradient>
                <linearGradient id={battlefieldBadgeGradientId} x1="0" y1="0" x2="0" y2="1">
                  <stop offset="0%" stopColor="#5a616c" />
                  <stop offset="48%" stopColor="#2a313a" />
                  <stop offset="100%" stopColor="#10151b" />
                </linearGradient>
                <linearGradient id={battlefieldSideBadgeGradientId} x1="0" y1="0" x2="0" y2="1">
                  <stop offset="0%" stopColor="#646c77" />
                  <stop offset="52%" stopColor="#313843" />
                  <stop offset="100%" stopColor="#12171d" />
                </linearGradient>
                <clipPath id={battlefieldImageClipId}>
                  <circle cx="60" cy="45" r="38" />
                </clipPath>
                <clipPath id={battlefieldMainLeftClipId}>
                  <rect x="48" y="78" width="12" height="26" />
                </clipPath>
                <clipPath id={battlefieldMainRightClipId}>
                  <rect x="60" y="78" width="12" height="26" />
                </clipPath>
                <clipPath id={battlefieldSideLeftClipId}>
                  <rect x="77" y="83.5" width="13" height="19" />
                </clipPath>
                <clipPath id={battlefieldSideRightClipId}>
                  <rect x="90" y="83.5" width="13" height="19" />
                </clipPath>
              </defs>

              <path
                d="M24 72 Q60 82 96 72 L86 100 L60 114 L34 100 Z"
                className="battlefield-token-base"
                fill={`url(#${battlefieldBaseGradientId})`}
              />

              <path
                d="M28 75 Q60 84 92 75"
                className="battlefield-token-base-edge"
              />

              <circle
                cx="60"
                cy="45"
                r="42"
                fill={`url(#${battlefieldRingGradientId})`}
                className="battlefield-token-ring"
              />

              <circle
                cx="60"
                cy="45"
                r="38"
                className="battlefield-token-inner-ring"
              />

              <path
                d="M33 22 A34 34 0 0 1 87 22"
                className="battlefield-token-ring-glint"
              />

              {(
                <LoadingCardArt
                  svg
                  sourceKey={artUrl}
                  src={artUrl}
                  colors={cardArtColors(resolvedBattlefieldCard)}
                  pending={!artResolved}
                  variant="battlefield"
                  x="22"
                  y="7"
                  width="76"
                  height="76"
                  clipPath={`url(#${battlefieldImageClipId})`}
                  preserveAspectRatio="xMidYMid slice"
                />
              )}

              <polygon
                points="60,78 71,84.5 71,97 60,103.5 49,97 49,84.5"
                className="battlefield-token-main-badge"
                fill={`url(#${battlefieldBadgeGradientId})`}
              />

              {renderBattlefieldTokenBadgeContent(primaryBattlefieldInfo, "main", {
                mainLeft: battlefieldMainLeftClipId,
                mainRight: battlefieldMainRightClipId,
                sideLeft: battlefieldSideLeftClipId,
                sideRight: battlefieldSideRightClipId,
              })}

              {secondaryBattlefieldInfo ? (
                <>
                  <rect
                    x="77"
                    y="83.5"
                    width="26"
                    height="19"
                    rx="3.5"
                    className="battlefield-token-side-badge"
                    fill={`url(#${battlefieldSideBadgeGradientId})`}
                  />
                  {renderBattlefieldTokenBadgeContent(secondaryBattlefieldInfo, "side", {
                    mainLeft: battlefieldMainLeftClipId,
                    mainRight: battlefieldMainRightClipId,
                    sideLeft: battlefieldSideLeftClipId,
                    sideRight: battlefieldSideRightClipId,
                  })}
                </>
              ) : null}
            </svg>

            {primaryBattlefieldInfo ? (
              <span className="sr-only">
                {ui(primaryBattlefieldInfo.title)}
              </span>
            ) : null}
            {secondaryBattlefieldInfo ? (
              <span className="sr-only">
                {ui(secondaryBattlefieldInfo.title)}
              </span>
            ) : null}
          </div>
        ) : variant === "hand" ? (
          showDebugSimilarityBadge ? (
            <span
              className="absolute right-1.5 top-1 z-2 rounded-none border border-[#6aa6d5]/50 bg-[rgba(7,13,20,0.88)] px-1 py-0.5 text-[10px] font-semibold leading-none tracking-wide text-[#bfe5ff] shadow-[0_2px_6px_rgba(0,0,0,0.32)]"
              title={ui("Similarity score: {0}", { 0: debugSimilarityLabel })}
            >
              {ui(debugSimilarityLabel)}
            </span>
          ) : null
        ) : showBattlefieldHeaderOverlay ? (
          <div className="battlefield-header">
            <span className="battlefield-header-copy">
              <BattlefieldGroupBadge count={groupSize} />
            </span>
            <span className="flex items-center gap-1">
              {showDebugSimilarityBadge && (
                <span
                  className="rounded-none border border-[#6aa6d5]/50 bg-[rgba(7,13,20,0.88)] px-1 py-0.5 text-[10px] font-semibold leading-none tracking-wide text-[#bfe5ff] shadow-[0_2px_6px_rgba(0,0,0,0.32)]"
                  title={ui("Similarity score: {0}", { 0: debugSimilarityLabel })}
                >
                  {ui(debugSimilarityLabel)}
                </span>
              )}
            </span>
          </div>
        ) : null}

        {variant === "battlefield" && centerOverlay && (
          <div className="pointer-events-none absolute inset-0 z-[4] flex items-center justify-center">
            <div className="pointer-events-auto">
              {centerOverlay}
            </div>
          </div>
        )}

        {(portraitMana.length > 0 || portraitStats) && (
          <div className="battlefield-footer">
            {portraitMana.length > 0 && <LandManaStrip colors={portraitMana} choices={manaChoices}
              open={manaStripOpen} cardName={displayName} onChoose={onManaChoice} />}
            {portraitStats && <span
              className={cn(
                "battlefield-pt-badge",
                ptModifiedByEffect && "battlefield-pt-badge--modified",
                summoningSick && "battlefield-pt-badge--summoning-sick",
              )}
              title={summoningSick
                ? ui("Summoning sickness")
                : ptModifiedByEffect ? ui("Power/Toughness modified by an effect") : undefined}
            >
              {portraitStats}
            </span>}
          </div>
        )}

        {variant !== "hand" && variant !== "battlefield" && card.power_toughness && (
          <span className="absolute bottom-1 right-1 bg-[rgba(16,24,35,0.92)] text-[#f5d08b] text-[13px] font-bold leading-none px-1 py-0.5 rounded-none z-2 tracking-wide">
            {card.power_toughness}
          </span>
        )}

      </div>
      {!useArenaBattlefield && battlefieldIndicators}
    </div>
  );
}
