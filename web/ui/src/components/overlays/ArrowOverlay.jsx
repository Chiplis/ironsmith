import { useEffect, useLayoutEffect, useMemo, useRef } from "react";
import { useStackCast } from "@/context/StackCastContext";
import { useCombatArrows } from "@/context/useCombatArrows";
import { cancelMotion } from "@/lib/motion/anime";
import { animateEffect as animate } from "@/lib/motion/native-effects";
import { getCardElement, getCardRect, getPlayerTargetRect, centerOf } from "@/hooks/useCardPositions";

const ARROW_DASH_ARRAY = "12 6";
const STACK_ROUTE_GAP = 6;
const TARGETING_ARROW_OPACITY = 0.92;
// Dark halo so arrows stay legible over busy battlefield art.
const ARROW_HALO_FILTER = "drop-shadow(0 0 1.5px rgba(0, 0, 0, 0.85)) drop-shadow(0 0 5px rgba(0, 0, 0, 0.45))";
const PLAYER_TARGET_GAP = 16;
// Keep persistent stack-target arrows unfiltered. SVG glow filters were causing
// overlapped stack entries to render markedly darker in some browsers after
// target submission, when the confirmed arrow remains visible during payment.

function readArrowAnchorGap(el, fallback) {
  const raw = el?.getAttribute("data-arrow-anchor-gap");
  const parsed = Number.parseFloat(raw ?? "");
  return Number.isFinite(parsed) ? parsed : fallback;
}

function curvedArrowPath(x1, y1, x2, y2) {
  const dx = x2 - x1;
  const dy = y2 - y1;
  const dist = Math.sqrt(dx * dx + dy * dy);
  if (dist < 1) return `M ${x1} ${y1} L ${x2} ${y2}`;
  const bow = dist * 0.18;
  const nx = -dy / dist;
  const ny = dx / dist;
  const cx = (x1 + x2) / 2 + nx * bow;
  const cy = (y1 + y2) / 2 + ny * bow;
  return `M ${x1} ${y1} Q ${cx} ${cy} ${x2} ${y2}`;
}

function stackedRoutedArrowPath(from, to, fromRect, toRect) {
  const baseY = Math.max(fromRect.bottom, toRect.bottom) + STACK_ROUTE_GAP;
  const span = Math.abs(to.x - from.x);
  const horizontalLead = Math.max(26, Math.min(72, span * 0.32));
  const verticalDip = Math.max(14, Math.min(44, span * 0.15));
  const c1x = from.x + (to.x >= from.x ? horizontalLead : -horizontalLead);
  const c1y = baseY + verticalDip;
  const c2x = to.x - (to.x >= from.x ? horizontalLead : -horizontalLead);
  const c2y = baseY + verticalDip;
  return `M ${from.x} ${from.y} C ${c1x} ${c1y}, ${c2x} ${c2y}, ${to.x} ${to.y}`;
}

function rectBottomAnchor(rect, gap = 0) {
  return {
    x: (rect.left + rect.right) / 2,
    y: rect.bottom + gap,
  };
}

function segmentEntryOnRect(from, to, rect) {
  const dx = to.x - from.x;
  const dy = to.y - from.y;
  const left = rect.left;
  const right = rect.right;
  const top = rect.top;
  const bottom = rect.bottom;
  let u1 = 0;
  let u2 = 1;

  const clip = (p, q) => {
    if (p === 0) return q >= 0;
    const r = q / p;
    if (p < 0) {
      if (r > u2) return false;
      if (r > u1) u1 = r;
      return true;
    }
    if (r < u1) return false;
    if (r < u2) u2 = r;
    return true;
  };

  if (
    !clip(-dx, from.x - left) ||
    !clip(dx, right - from.x) ||
    !clip(-dy, from.y - top) ||
    !clip(dy, bottom - from.y)
  ) {
    return null;
  }

  return {
    x: from.x + dx * u1,
    y: from.y + dy * u1,
  };
}

function segmentExitOnRect(from, to, rect) {
  const dx = to.x - from.x;
  const dy = to.y - from.y;
  const left = rect.left;
  const right = rect.right;
  const top = rect.top;
  const bottom = rect.bottom;
  let u1 = 0;
  let u2 = 1;

  const clip = (p, q) => {
    if (p === 0) return q >= 0;
    const r = q / p;
    if (p < 0) {
      if (r > u2) return false;
      if (r > u1) u1 = r;
      return true;
    }
    if (r < u1) return false;
    if (r < u2) u2 = r;
    return true;
  };

  if (
    !clip(-dx, from.x - left) ||
    !clip(dx, right - from.x) ||
    !clip(-dy, from.y - top) ||
    !clip(dy, bottom - from.y)
  ) {
    return null;
  }

  return {
    x: from.x + dx * u2,
    y: from.y + dy * u2,
  };
}

function pointBeforeRect(from, rect, gap = 10) {
  const targetCenter = centerOf(rect);
  const entry = segmentEntryOnRect(from, targetCenter, rect);
  if (!entry) return targetCenter;
  const vx = entry.x - from.x;
  const vy = entry.y - from.y;
  const len = Math.hypot(vx, vy);
  if (len < 1e-3) return entry;
  return {
    x: entry.x - (vx / len) * gap,
    y: entry.y - (vy / len) * gap,
  };
}

function pointAfterRect(rect, to, gap = 10) {
  const sourceCenter = centerOf(rect);
  const exit = segmentExitOnRect(sourceCenter, to, rect);
  if (!exit) return sourceCenter;
  const vx = to.x - sourceCenter.x;
  const vy = to.y - sourceCenter.y;
  const len = Math.hypot(vx, vy);
  if (len < 1e-3) return exit;
  return {
    x: exit.x + (vx / len) * gap,
    y: exit.y + (vy / len) * gap,
  };
}

function stackToBoardArrowPath(fromRect, toRect, targetGap = 9) {
  const from = rectBottomAnchor(fromRect, 2);
  const to = pointBeforeRect(from, toRect, targetGap);
  return curvedArrowPath(from.x, from.y, to.x, to.y);
}

function calculatePaths(arrows) {
    const result = [];
    for (const arrow of arrows) {
      const fromEl = getCardElement(arrow.fromId);
      const fromRect = getCardRect(arrow.fromId);
      let toRect = null;
      let toEl = null;
      let targetIsPlayerAnchor = false;
      if (arrow.toPlayerId != null) {
        toRect = getPlayerTargetRect(arrow.toPlayerId);
        targetIsPlayerAnchor = !!toRect;
      } else if (arrow.toId != null) {
        toEl = getCardElement(arrow.toId);
        toRect = getCardRect(arrow.toId);
        if (!toRect && arrow.toFallbackPlayerId != null) {
          toRect = getPlayerTargetRect(arrow.toFallbackPlayerId);
          targetIsPlayerAnchor = !!toRect;
        }
      }
      if (!fromRect || !toRect || !fromEl) continue;

      const sourceCenter = centerOf(fromRect);
      const sourceIsStackAnchor = fromEl.getAttribute("data-arrow-anchor") === "stack";
      const targetIsStackAnchor = toEl?.getAttribute("data-arrow-anchor") === "stack";
      const targetGap = targetIsStackAnchor
        ? readArrowAnchorGap(toEl, 14)
        : targetIsPlayerAnchor
          ? PLAYER_TARGET_GAP
          : 9;
      const initialTo = targetIsPlayerAnchor || targetIsStackAnchor
        ? pointBeforeRect(sourceCenter, toRect, targetGap)
        : centerOf(toRect);
      // A stack entry pulled out beside the top card (the compact
      // appearance's card pile) takes a straight shot across the gap.
      if (sourceIsStackAnchor && toEl?.getAttribute("data-arrow-route") === "direct") {
        const directFrom = pointAfterRect(fromRect, centerOf(toRect), 4);
        const directTo = pointBeforeRect(directFrom, toRect, targetGap);
        result.push({ d: curvedArrowPath(directFrom.x, directFrom.y, directTo.x, directTo.y), color: arrow.color || "#ff3b30", key: arrow.key });
        continue;
      }
      const stackToStack = sourceIsStackAnchor && targetIsStackAnchor;
      const stackToBoard = sourceIsStackAnchor && !targetIsStackAnchor;
      const from = stackToStack || stackToBoard
        ? rectBottomAnchor(fromRect, 2)
        : (
          sourceIsStackAnchor
            ? pointAfterRect(fromRect, initialTo, 10)
            : sourceCenter
        );
      const to = stackToStack
        ? rectBottomAnchor(toRect, 2)
        : (
          targetIsPlayerAnchor || targetIsStackAnchor
            ? pointBeforeRect(from, toRect, targetGap)
            : centerOf(toRect)
        );
      const d = stackToStack
        ? stackedRoutedArrowPath(from, to, fromRect, toRect)
        : stackToBoard
          ? stackToBoardArrowPath(fromRect, toRect, targetGap)
        : curvedArrowPath(from.x, from.y, to.x, to.y);
      result.push({ d, color: arrow.color || "#ff3b30", key: arrow.key });
    }
    return result;
}


export default function ArrowOverlay() {
  const { arrows: allArrows, dragArrow, dragArrowRef } = useCombatArrows();
  const livePathRef = useRef(null);
  const pathRefs = useRef(new Map());
  const pathAnimationsRef = useRef(new Map());
  const animatedKeysRef = useRef(new Set());
  // DragOverlay keeps the hand arrow mounted while the target decision
  // drives its tip. Only draw a second live path for ordinary decisions.
  const { droppedEntry, travelling } = useStackCast();
  // Hide only this arrival's paths. Existing spells keep their target lines.
  const flyingId = travelling ? String(droppedEntry.id) : null;
  const arrows = useMemo(() => flyingId == null ? allArrows
    : allArrows.filter(arrow => String(arrow.fromId) !== flyingId), [allArrows, flyingId]);
  const showLive = Boolean(dragArrow && String(dragArrow.fromId) !== flyingId);
  const overlayActive = arrows.length > 0 || showLive;
  const paths = arrows.map((arrow) => ({ ...arrow, d: "", color: arrow.color || "#ff3b30" }));
  const pathKeys = useMemo(() => arrows.map((arrow) => arrow.key), [arrows]);

  useEffect(() => {
    if (!overlayActive) return;

    let frameId = 0;
    const recalc = () => {
      const measured = new Map(calculatePaths(arrows).map((path) => [path.key, path]));
      for (const arrow of arrows) {
        const path = measured.get(arrow.key) || { key: arrow.key, d: "" };
        const node = pathRefs.current.get(path.key);
        if (node && node.getAttribute("d") !== path.d) node.setAttribute("d", path.d);
      }
      const live = dragArrowRef.current;
      const node = livePathRef.current;
      if (live && node) {
        const fromEl = getCardElement(live.fromId);
        const rect = getCardRect(live.fromId);
        const from = rect && (fromEl?.getAttribute("data-arrow-anchor") === "stack"
          ? pointAfterRect(rect, { x: live.x, y: live.y }, 10) : centerOf(rect));
        const d = from ? curvedArrowPath(from.x, from.y, live.x, live.y) : "";
        if (node.getAttribute("d") !== d) node.setAttribute("d", d);
      }
    };
    const tick = () => {
      recalc();
      frameId = window.requestAnimationFrame(tick);
    };

    frameId = window.requestAnimationFrame(tick);
    window.addEventListener("resize", recalc);
    window.addEventListener("scroll", recalc, true);
    return () => {
      if (frameId) {
        window.cancelAnimationFrame(frameId);
      }
      window.removeEventListener("resize", recalc);
      window.removeEventListener("scroll", recalc, true);
    };
  }, [overlayActive, arrows, dragArrowRef]);

  useLayoutEffect(() => {
    const animationStore = pathAnimationsRef.current;
    const nextKeys = new Set(pathKeys);

    for (const [key, animation] of animationStore.entries()) {
      if (nextKeys.has(key)) continue;
      cancelMotion(animation);
      animationStore.delete(key);
      animatedKeysRef.current.delete(key);
      pathRefs.current.delete(key);
    }

    for (const key of pathKeys) {
      if (animatedKeysRef.current.has(key)) continue;
      const node = pathRefs.current.get(key);
      if (!node) continue;

      const animation = animate(node, {
        opacity: [0, 1],
        ease: "out(3)",
        duration: 220,
      });
      animationStore.set(key, animation);
      animatedKeysRef.current.add(key);
    }

    return () => {
      for (const animation of animationStore.values()) {
        cancelMotion(animation);
      }
      animationStore.clear();
    };
  }, [pathKeys]);

  const dragPath = showLive ? { d: "", color: dragArrow.color || "#ff3b30" } : null;

  if (paths.length === 0 && !dragPath) return null;

  return (
    <svg
      className="action-arrow-overlay fixed inset-0 isolate h-full w-full pointer-events-none"
      style={{ overflow: "visible" }}
    >
      <defs>
        <filter id="arrow-glow" x="-50%" y="-50%" width="200%" height="200%">
          <feGaussianBlur in="SourceGraphic" stdDeviation="3" result="blur" />
          <feMerge>
            <feMergeNode in="blur" />
            <feMergeNode in="SourceGraphic" />
          </feMerge>
        </filter>
        <marker
          id="arrowhead-confirmed"
          markerUnits="userSpaceOnUse"
          markerWidth="16"
          markerHeight="14"
          refX="13"
          refY="7"
          orient="auto"
        >
          <polygon points="0 0, 16 7, 0 14, 4 7" fill="context-stroke" />
        </marker>
        <marker
          id="arrowhead-drag"
          markerUnits="userSpaceOnUse"
          markerWidth="18"
          markerHeight="16"
          refX="15"
          refY="8"
          orient="auto"
        >
          <polygon points="0 0, 18 8, 0 16, 5 8" fill="context-stroke" />
        </marker>
        <marker
          id="arrow-origin"
          markerUnits="userSpaceOnUse"
          markerWidth="12"
          markerHeight="12"
          refX="6"
          refY="6"
        >
          <circle cx="6" cy="6" r="4" fill="context-stroke" stroke="rgba(0, 0, 0, 0.6)" strokeWidth="1.5" />
        </marker>
      </defs>

      {/* Confirmed arrows */}
      {paths.map((p) => (
        <path
          key={p.key}
          ref={(node) => {
            if (node) {
              pathRefs.current.set(p.key, node);
            } else {
              pathRefs.current.delete(p.key);
            }
          }}
          d={p.d}
          fill="none"
          stroke={p.color}
          strokeWidth={3.5}
          strokeLinecap="round"
          strokeDasharray={p.key.startsWith("atk-") || p.key.startsWith("blk-") ? ARROW_DASH_ARRAY : undefined}
          opacity={TARGETING_ARROW_OPACITY}
          style={{ filter: ARROW_HALO_FILTER }}
          markerStart="url(#arrow-origin)"
          markerEnd="url(#arrowhead-confirmed)"
        />
      ))}

      {/* Live drag arrow */}
      {dragPath && (
        <path
          ref={livePathRef}
          d={dragPath.d}
          fill="none"
          stroke={dragPath.color}
          strokeWidth={3.5}
          strokeLinecap="round"
          strokeDasharray={[
            "#ff6b5f",
            "#ff8b63",
            "#ff3b30",
            "#3b82f6",
          ].includes(String(dragPath.color || "").toLowerCase()) ? ARROW_DASH_ARRAY : undefined}
          filter="url(#arrow-glow)"
          opacity={TARGETING_ARROW_OPACITY}
          markerStart="url(#arrow-origin)"
          markerEnd="url(#arrowhead-drag)"
        />
      )}
    </svg>
  );
}
