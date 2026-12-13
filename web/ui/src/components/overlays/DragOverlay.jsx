import { useLayoutEffect, useRef } from "react";
import { copyPaintedFace, heldCardMotion } from "@/lib/motion/held-card";
import "./held-card.css";
import GameCard from "@/components/cards/GameCard";
import useBattlefieldAppearance from "@/hooks/useBattlefieldAppearance";
import { useDragState } from "@/context/DragContext";
import useScryfallImageUrl from "@/hooks/useScryfallImageUrl";
import {
  battlefieldGridSlotAtPoint,
  battlefieldGridContentBounds,
  battlefieldPlacementForDrag,
} from "@/lib/battlefield-layout";
import { rectBoundaryPointToward } from "@/lib/hand-drag-intent";

const GLOW_COLORS = {
  land: "#59d6a6",
  spell: "#64a9ff",
  ability: "#e0e8f0",
  instant: "#50dcf0",
  sorcery: "#b464ff",
  creature: "#f0be50",
  enchantment: "#f064b4",
  battle: "#f0503c",
  artifact: "#bed2e6",
  planeswalker: "#f7a040",
  extra: "#ae76ff",
};

function pointInsideRect(x, y, rect) {
  return Boolean(
    rect
    && x >= rect.left
    && x <= rect.right
    && y >= rect.top
    && y <= rect.bottom
  );
}

function placementTargetAtPoint(x, y) {
  if (typeof document === "undefined") return null;
  const grid = document.querySelector('[data-battlefield-drop-grid="true"]');
  const gridRect = grid?.getBoundingClientRect?.();
  if (!pointInsideRect(x, y, gridRect)) return null;

  const styles = window.getComputedStyle(grid);
  const cardWidth = Number.parseFloat(styles.getPropertyValue("--bf-card-width")) || 72;
  const cardHeight = Number.parseFloat(styles.getPropertyValue("--bf-card-height")) || 101;
  const gap = Number.parseFloat(styles.columnGap) || 0;
  const rowGap = Number.parseFloat(styles.rowGap) || 0;
  const overlap = Number.parseFloat(styles.getPropertyValue("--bf-card-overlap")) || 0;
  const slot = battlefieldGridSlotAtPoint({
    x: x + grid.scrollLeft,
    y: y + grid.scrollTop,
    ...battlefieldGridContentBounds(grid, styles),
    rows: Number(grid.dataset.battlefieldGridRows),
    columns: Number(grid.dataset.battlefieldGridColumns),
    cardWidth,
    cardHeight,
    gap,
    rowGap,
    overlap,
  });
  const slotElement = grid.dataset.placementAutomatic === "true"
    ? grid.querySelector('[data-battlefield-drop-slot][data-active="true"]')
    : slot
    ? grid.querySelector(
      `[data-battlefield-drop-slot][data-row="${slot.row}"][data-column="${slot.column}"]`
    )
    : null;
  const slotRect = slotElement?.getBoundingClientRect?.();
  return {
    inside: true,
    x: slotRect ? slotRect.left + (slotRect.width / 2) : x,
    y: slotRect ? slotRect.top + (slotRect.height / 2) : y,
  };
}

// The hand card's face is a frame it laid out and painted itself, so the ghost
// copies that painted face rather than fetching a print of its own: it shows
// on the first frame and looks like the card that was picked up. Canvases
// clone blank, so their pixels are copied across.
function cloneHandCardFace(objectId) {
  const id = CSS.escape(String(objectId));
  const frame = document.querySelector(
    `.game-card.hand-card[data-object-id="${id}"] .game-card-surface > .battlefield-prepared-frame`
  );
  if (!frame) return null;
  const clone = copyPaintedFace(frame);
  clone.removeAttribute("inert");
  return clone;
}

function HandCardFaceGhost({ objectId, width, height, fallback }) {
  const host = useRef(null);
  const fallbackHost = useRef(null);
  useLayoutEffect(() => {
    const element = host.current;
    const fallbackElement = fallbackHost.current;
    const clone = element ? cloneHandCardFace(objectId) : null;
    if (!clone) return undefined;
    element.replaceChildren(clone);
    const composition = clone.querySelector(".battlefield-prepared-frame__composition");
    if (composition) {
      const scale = Math.min(width / composition.offsetWidth, height / composition.offsetHeight);
      composition.style.transform = `translate(-50%, -50%) scale(${scale})`;
      composition.style.visibility = "visible";
    }
    if (fallbackElement) fallbackElement.hidden = true;
    return () => {
      element.replaceChildren();
      if (fallbackElement) fallbackElement.hidden = false;
    };
  }, [objectId, width, height]);
  return (
    <>
      <div ref={host} className="absolute inset-0" />
      <div ref={fallbackHost} className="h-full w-full">{fallback}</div>
    </>
  );
}

function placementArrowPath(source, target) {
  const startX = source.x;
  const startY = source.y;
  const endX = target.x;
  const endY = target.y;
  const rise = Math.max(76, Math.min(220, Math.abs(startY - endY) * 0.42));
  const bend = Math.max(-180, Math.min(180, (endX - startX) * 0.24));
  return `M ${startX} ${startY} C ${startX + bend} ${startY - rise}, ${endX - bend} ${endY + rise * 0.45}, ${endX} ${endY}`;
}

export default function DragOverlay() {
  const dragState = useDragState();
  const [appearance] = useBattlefieldAppearance();
  const held = useRef(null);
  const motion = useRef(null);
  const placement = dragState && battlefieldPlacementForDrag(dragState);
  const isBattlefieldMove = placement?.kind === "move_battlefield";
  const heldId = !dragState?.castIntent && !dragState?.keyboard && !isBattlefieldMove
    ? dragState?.objectId : null;
  useLayoutEffect(() => {
    if (heldId == null || !held.current) return;
    const controller = heldCardMotion(held.current);
    motion.current = controller;
    return () => { controller.dispose(); motion.current = null; };
  }, [heldId]);
  useLayoutEffect(() => {
    if (dragState) motion.current?.move(dragState.currentX, dragState.currentY);
  }, [dragState]);
  const imageUrl = useScryfallImageUrl(dragState?.cardName || "", "normal");
  if (!dragState) return null;

  const {
    cardName,
    glowKind,
    currentX,
    currentY,
    sourceRect,
    sourceContainerRect,
    hiddenSourcePoint,
    startX,
    startY,
    castIntent,
    keyboard,
  } = dragState;
  const placementTarget = placement ? placementTargetAtPoint(currentX, currentY) : null;
  const color = castIntent ? "#67c7ff" : (GLOW_COLORS[glowKind] || "#c8d2dc");
  const sourcePoint = castIntent?.sourcePoint || hiddenSourcePoint || rectBoundaryPointToward(
    sourceContainerRect || sourceRect,
    startX,
    startY,
    currentX,
    currentY,
  );
  // Pointer drags carry the full card. Keyboard placement and targeted
  // casts point an arrow at the destination.
  const placingPermanent = !isBattlefieldMove && Boolean(placement);
  const overPlacementGrid = placingPermanent && !keyboard && Boolean(placementTarget?.inside);
  const arrowTarget = castIntent
    ? { x: currentX, y: currentY }
    : (placingPermanent && keyboard
      ? (placementTarget?.inside ? placementTarget : { x: currentX, y: currentY })
      : null);

  if (arrowTarget) {
    const path = placementArrowPath(sourcePoint, arrowTarget);
    return (
      <svg
        className={`${castIntent ? "cast-intent-drag-arrow" : "placement-drag-arrow"} fixed inset-0 h-screen w-screen pointer-events-none`}
        viewBox={`0 0 ${window.innerWidth} ${window.innerHeight}`}
        aria-hidden="true"
      >
        <defs>
          <filter id="hand-drag-arrow-glow" x="-50%" y="-50%" width="200%" height="200%">
            <feGaussianBlur stdDeviation="3" result="blur" />
            <feMerge>
              <feMergeNode in="blur" />
              <feMergeNode in="SourceGraphic" />
            </feMerge>
          </filter>
          <marker
            id="hand-drag-arrowhead"
            viewBox="0 0 12 12"
            refX="10"
            refY="6"
            markerWidth="7"
            markerHeight="7"
            orient="auto-start-reverse"
          >
            <path d="M 0 1 L 11 6 L 0 11 z" fill={color} />
          </marker>
        </defs>
        <path
          className="placement-drag-arrow__shadow"
          d={path}
          fill="none"
          stroke="rgba(0,0,0,0.72)"
          strokeWidth="7"
          strokeLinecap="round"
        />
        <path
          className="placement-drag-arrow__line"
          d={path}
          fill="none"
          stroke={color}
          strokeWidth="3"
          strokeLinecap="round"
          strokeDasharray="11 9"
          markerEnd="url(#hand-drag-arrowhead)"
          filter="url(#hand-drag-arrow-glow)"
        />
      </svg>
    );
  }

  const width = isBattlefieldMove
    ? Math.max(88, Math.min(148, Number(sourceRect?.width) || 112))
    : Math.max(88, Math.min(216, window.innerHeight * .29, window.innerWidth * .26));
  const compactMove = isBattlefieldMove && appearance.compactCards;
  const height = compactMove ? width * ((sourceRect?.height || width) / (sourceRect?.width || width)) : width * (88 / 63);
  const rotation = Math.max(-7, Math.min(7, (currentX - startX) * 0.035));

  return (
    <div
      className="fixed z-[998] pointer-events-none"
      style={{ left: currentX, top: currentY }}
      aria-hidden="true"
    >
      <div
        ref={isBattlefieldMove ? null : held}
        data-held-card={isBattlefieldMove ? undefined : heldId}
        data-over-field={overPlacementGrid || undefined}
        data-compact-drag={compactMove || undefined}
        className={`dragged-full-card overflow-hidden rounded-[5%]${isBattlefieldMove ? " dragged-full-card--battlefield-move" : ""}`}
        style={{
          width,
          height,
          transform: isBattlefieldMove ? `translate(-50%, -58%) rotate(${rotation}deg)` : undefined,
          border: isBattlefieldMove ? `2px solid ${color}` : undefined,
          boxShadow: isBattlefieldMove ? `0 0 24px ${color}88, 0 18px 36px rgba(0,0,0,0.62)` : undefined,
          opacity: isBattlefieldMove ? 0.66 : 1,
        }}
      >
        {compactMove ? (
          <GameCard card={dragState.card} suppressTooltip style={{width: "100%", height: "100%", "--bf-card-width": `${width}px`, "--bf-card-height": `${height}px`}} />
        ) : (
          <HandCardFaceGhost
            objectId={dragState.objectId}
            width={width}
            height={height}
            fallback={imageUrl ? (
              <img className="h-full w-full object-cover" src={imageUrl} alt={cardName} draggable="false" />
            ) : (
              <div className="flex h-full w-full items-start bg-[#0b1119] p-2 text-[12px] font-bold text-[#d8e8ff]">
                {cardName}
              </div>
            )}
          />
        )}
      </div>
    </div>
  );
}
