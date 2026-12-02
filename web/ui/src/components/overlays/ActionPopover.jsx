import useUiText from "@/i18n/useUiText";
import { createPortal } from "react-dom";
import { Check } from "lucide-react";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useHoverActions } from "@/context/HoverContext";
import { SymbolText } from "@/lib/mana-symbols";
import { buildPriorityActionGroups } from "@/lib/priority-action-groups";

/** Strip "Activate CardName: " or "Cast CardName" prefix for compact display. */
function stripActionPrefix(label) {
  if (/^Activate now\b/i.test(label)) return label;
  const activateMatch = label.match(/^Activate\s+.+?:\s*(.+)$/i);
  if (activateMatch) return activateMatch[1];
  return label;
}

/**
 * Announce the hovered option's card to the hand. A hand that is showing the
 * card answers by claiming the hover, so the caller can tell whether the card
 * already has a readable surface on screen. Returns true when it was claimed.
 */
function dispatchHandActionHover(objectId = null, action = null) {
  if (typeof window === "undefined") return false;
  const detail = { action, objectId: objectId != null ? String(objectId) : null, claimed: false };
  window.dispatchEvent(new CustomEvent("ironsmith:hand-action-hover", { detail }));
  return detail.claimed === true;
}

export default function ActionPopover({
  anchorRect,
  actions,
  onAction,
  onClose,
  title = null,
  subtitle = null,
  variant = "light",
  tone = "default",
  collapseEquivalentActions = true,
  previewCards = true,
  highlightObjects = false,
  fitViewport = false,
  // "dropdown" hangs the menu off the anchor's bottom edge, flush with it
  // and at least as wide, like a select; "end" lines up their right edges.
  placement = "bubble",
  dropdownAlign = "start",
  disabled = false,
  anchorElement = null,
  focusOnOpen = false,
  numberHotkeys = false,
  ariaLabel = null,
  onMouseEnter = null,
  onMouseLeave = null,
}) {
  const ui = useUiText();
  const ref = useRef(null);
  const openedAtRef = useRef(0);
  const closeTimerRef = useRef(null);
  const { hoverCard, clearHover, setHoverLinkedObjects } = useHoverActions();
  const [phase, setPhase] = useState("entering");
  const [hoveredIdx, setHoveredIdx] = useState(-1);
  const [measuredHeight, setMeasuredHeight] = useState(null);

  useLayoutEffect(() => {
    if (!fitViewport || !ref.current) return;
    const observer = new ResizeObserver(([entry]) => {
      setMeasuredHeight(entry.target.offsetHeight);
    });
    observer.observe(ref.current);
    return () => observer.disconnect();
  }, [fitViewport]);

  useEffect(() => {
    openedAtRef.current = Date.now();
    const raf = requestAnimationFrame(() => setPhase("open"));
    return () => {
      cancelAnimationFrame(raf);
      clearTimeout(closeTimerRef.current);
      dispatchHandActionHover(null);
      clearHover();
    };
  }, [clearHover]);

  // The lifted hand card and the frame preview are two answers to the same
  // question, so only one of them runs: the preview is for options whose card
  // no hand is showing.
  const previewActionCard = useCallback((objectId, action) => {
    const liftedInHand = dispatchHandActionHover(objectId, action);
    if (objectId && !liftedInHand) hoverCard(objectId);
    else clearHover();
  }, [clearHover, hoverCard]);

  const handleClose = useCallback(() => {
    if (phase === "exiting") return;
    setHoveredIdx(-1);
    clearHover();
    dispatchHandActionHover(null);
    setPhase("exiting");
    closeTimerRef.current = setTimeout(onClose, 250);
  }, [clearHover, onClose, phase]);

  useEffect(() => {
    function handleClickOutside(e) {
      if (ref.current && !ref.current.contains(e.target) && !anchorElement?.contains(e.target)) {
        handleClose();
      }
    }
    function handleEscape(e) {
      if (e.key === "Escape") { handleClose(); anchorElement?.focus(); }
    }
    document.addEventListener("pointerdown", handleClickOutside);
    document.addEventListener("keydown", handleEscape);
    return () => {
      document.removeEventListener("pointerdown", handleClickOutside);
      document.removeEventListener("keydown", handleEscape);
    };
  }, [anchorElement, handleClose]);

  // Rows the player cannot pick would trap the keyboard on open and swallow a
  // step of the arrow walk, so both skip them.
  const actionRows = useCallback(
    () => Array.from(ref.current?.querySelectorAll('[data-action-row]:not([aria-disabled="true"])') || []),
    [],
  );

  useEffect(() => {
    if (focusOnOpen && phase === "open") actionRows()[0]?.focus();
  }, [actionRows, focusOnOpen, phase]);

  // Number keys pick a row by its badge, like the numbered hand. Capture runs
  // ahead of the hand's own digit shortcut, which would select a card instead.
  const chooseRef = useRef(null);
  useEffect(() => {
    if (!numberHotkeys) return undefined;
    const onKeyDown = (event) => {
      if (event.defaultPrevented || event.isComposing || event.repeat
        || event.ctrlKey || event.altKey || event.metaKey || event.shiftKey
        || !/^[1-9]$/.test(event.key)
        || event.target?.closest?.('input, textarea, select, [contenteditable]:not([contenteditable="false"])')) return;
      if (chooseRef.current?.(Number(event.key) - 1)) {
        event.preventDefault();
        event.stopPropagation();
      }
    };
    document.addEventListener("keydown", onKeyDown, true);
    return () => document.removeEventListener("keydown", onKeyDown, true);
  }, [numberHotkeys]);

  const palette = useMemo(
    () => (
      variant === "game"
        ? {
          panel: "var(--ui-surface-raised, #211f1c)",
          titleText: "var(--ui-text-primary, #f3ead8)",
          subtitleText: "var(--ui-text-secondary, #c4b79f)",
          rowText: "var(--ui-text-primary, #f3ead8)",
          rowDivider: "rgba(205, 180, 132, 0.14)",
          rowHoverBg: "#383021",
          rowHoverText: "#ffe3a3",
          tail: "var(--ui-surface-raised, #211f1c)",
          tailHover: "#383021",
          ...(tone === "flat" ? {
            panel: "#0e1013", titleText: "#e1e2e5", subtitleText: "#94979e",
            rowText: "#c2c5cc", rowDivider: "#292c31", rowHoverBg: "#24272e",
            rowHoverText: "#fff", tail: "#0e1013", tailHover: "#24272e",
          } : {}),
        }
        : {
          panel: "#f0f0f0",
          titleText: "#1a1a1a",
          subtitleText: "#444",
          rowText: "#1a1a1a",
          rowDivider: "#d8d8d8",
          rowHoverBg: "#1a1a1a",
          rowHoverText: "#ffffff",
          tail: "#f0f0f0",
          tailHover: "#1a1a1a",
        }
    ),
    [variant, tone]
  );
  const dropdown = placement === "dropdown";
  const popoverWidth = Math.min(dropdown ? Math.max(anchorRect.width, 220) : variant === "game" ? 292 : 260, window.innerWidth - 24);
  const rowHeight = 34;
  const headerHeight = (title || subtitle) ? (subtitle ? 58 : 40) : 0;
  const actionGroups = useMemo(
    () => (
      collapseEquivalentActions
        ? buildPriorityActionGroups(actions)
        : (actions || []).map((action, actionIndex) => ({
          key: `action-${action?.index ?? actionIndex}-${action?.kind || "unknown"}`,
          label: action?.label || "Action",
          firstAction: action,
          hoverObjectId: action?.object_id ?? null,
        }))
    ),
    [actions, collapseEquivalentActions]
  );
  chooseRef.current = (index) => {
    const action = actionGroups[index]?.firstAction;
    if (!action || disabled || action.disabled === true) return false;
    if ((Date.now() - openedAtRef.current) < 160) return true;
    dispatchHandActionHover(null);
    clearHover();
    onAction(action);
    return true;
  };
  const estimatedHeight = (actionGroups.length * rowHeight) + headerHeight + 16;
  const popoverHeight = fitViewport
    ? Math.min(measuredHeight ?? estimatedHeight, window.innerHeight - 16)
    : estimatedHeight;
  const anchorCenterX = anchorRect.left + anchorRect.width / 2;
  const maxLeft = window.innerWidth - 16;
  const left = Math.max(8, Math.min(dropdown
    ? (dropdownAlign === "end" ? anchorRect.right - popoverWidth : anchorRect.left)
    : anchorCenterX - popoverWidth / 2, maxLeft - popoverWidth));
  const viewportHeight = window.innerHeight;
  const spaceAbove = anchorRect.top - 8;
  const spaceBelow = viewportHeight - anchorRect.bottom - 8;
  // A dropdown opens downward whenever it fits; a bubble prefers to sit above.
  const placeAbove = dropdown ? spaceBelow < popoverHeight && spaceAbove > spaceBelow
    : spaceAbove >= popoverHeight || spaceAbove > spaceBelow;
  const anchorGap = dropdown ? -1 : 14;
  const preferredTop = placeAbove
    ? Math.max(8, anchorRect.top - popoverHeight - anchorGap)
    : Math.min(viewportHeight - popoverHeight - 8, anchorRect.bottom + anchorGap);
  const top = fitViewport
    ? Math.max(8, Math.min(preferredTop, viewportHeight - popoverHeight - 8))
    : preferredTop;
  const tailLeft = Math.max(16, Math.min(anchorCenterX - left, popoverWidth - 16));

  const originX = tailLeft;
  const isOpen = phase === "open";

  // Tail color matches last row when hovered
  const lastIdx = actionGroups.length - 1;
  const tailColor = hoveredIdx === lastIdx ? palette.tailHover : palette.tail;
  const tailSize = 11;
  const yOrigin = placeAbove ? "100%" : "0%";

  return createPortal(
    <div
      ref={ref}
      className="fixed z-[32000]"
      data-action-popover="true"
      role={ariaLabel ? "dialog" : undefined}
      aria-label={ui(ariaLabel || undefined)}
      onMouseEnter={onMouseEnter}
      onMouseLeave={onMouseLeave}
      onFocus={onMouseEnter}
      onPointerDown={event => event.stopPropagation()}
      onClick={event => event.stopPropagation()}
      data-action-count={actionGroups.length}
      style={{
        fontFamily: variant === "game" ? "var(--ironsmith-ui-font, 'Rajdhani'), system-ui, sans-serif" : undefined,
        left: `${left}px`,
        top: `${top}px`,
        filter: "drop-shadow(0 4px 12px rgba(0,0,0,0.4))",
        transformOrigin: dropdown ? `0 ${yOrigin}` : `${originX}px ${yOrigin}`,
        // A dropdown unrolls from the edge it hangs on; a bubble pops.
        transform: isOpen
          ? "scaleY(1) scaleX(1)"
          : dropdown ? "scaleY(0.6)" : `translateY(${placeAbove ? "6px" : "-6px"}) scaleY(0.2) scaleX(0.6)`,
        opacity: isOpen ? 1 : 0,
        transition: dropdown ? "transform 140ms ease-out, opacity 120ms ease"
          : "transform 250ms cubic-bezier(0.34, 1.56, 0.64, 1), opacity 200ms ease",
      }}
    >
      <div
        className="min-w-[200px] rounded-none overflow-hidden"
        style={{
          width: `${popoverWidth}px`,
          maxHeight: fitViewport ? "calc(100dvh - 16px)" : undefined,
          overflowY: fitViewport ? "auto" : undefined,
          overscrollBehavior: fitViewport ? "contain" : undefined,
          background: palette.panel,
          border: tone === "flat" ? "1px solid #2c2e33" : variant === "game" ? "1px solid var(--ui-border-strong, rgba(218, 188, 126, 0.42))" : "none",
        }}
      >
        {(title || subtitle) && (
          <div
            className="px-3 py-2"
            style={{
              borderBottom: `1px solid ${palette.rowDivider}`,
              background: variant === "game" ? "var(--ui-surface-control, #2b2823)" : "rgba(255,255,255,0.82)",
            }}
          >
            {title && (
              <div className="text-[13px] font-bold leading-tight" style={{ color: palette.titleText }}>
                {ui(title)}
              </div>
            )}
            {subtitle && (
              <div className="mt-0.5 text-[12px] leading-snug" style={{ color: palette.subtitleText }}>
                {ui(subtitle)}
              </div>
            )}
          </div>
        )}
        {actionGroups.map((group, i) => {
          const action = group.firstAction;
          const rowDisabled = disabled || action?.disabled === true;
          const objId = group.hoverObjectId != null
            ? String(group.hoverObjectId)
            : action?.object_id != null ? String(action.object_id) : null;
          const isFirst = i === 0;
          const showDivider = !isFirst || Boolean(title || subtitle);
          return (
            <div
              key={group.key}
              data-action-row=""
              className="px-3 py-2 cursor-pointer select-none transition-colors duration-150"
              style={{
                fontSize: variant === "game" ? "12px" : "14px",
                minHeight: fitViewport ? "44px" : undefined,
                fontWeight: variant === "game" ? 600 : 700,
                opacity: rowDisabled ? 0.5 : 1,
                lineHeight: 1.4,
                color: palette.rowText,
                borderTop: showDivider ? `1px solid ${palette.rowDivider}` : undefined,
                background: hoveredIdx === i ? palette.rowHoverBg : "transparent",
              }}
              onClick={(e) => {
                if (rowDisabled || (Date.now() - openedAtRef.current) < 160) return;
                e.preventDefault();
                e.stopPropagation();
                dispatchHandActionHover(null);
                clearHover();
                onAction(action);
              }}
              onMouseEnter={() => {
                setHoveredIdx(i);
                if (highlightObjects) { dispatchHandActionHover(objId, action); setHoverLinkedObjects(objId ? [objId] : []); }
                else if (previewCards) previewActionCard(objId, action);
              }}
              onMouseLeave={() => {
                setHoveredIdx(-1);
                clearHover();
                dispatchHandActionHover(null);
              }}
              onFocus={() => {
                setHoveredIdx(i);
                if (highlightObjects) { dispatchHandActionHover(objId, action); setHoverLinkedObjects(objId ? [objId] : []); }
                else if (previewCards) previewActionCard(objId, action);
              }}
              onBlur={() => {
                setHoveredIdx(-1);
                clearHover();
                dispatchHandActionHover(null);
              }}
              onKeyDown={(event) => {
                if (["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) {
                  if (event.currentTarget !== event.target) return;
                  const rows = actionRows();
                  if (rows.length === 0) return;
                  event.preventDefault();
                  const current = rows.indexOf(event.currentTarget);
                  const step = event.key === "ArrowDown" ? 1 : -1;
                  const next = event.key === "Home" ? 0
                    : event.key === "End" ? rows.length - 1
                    : (current + step + rows.length) % rows.length;
                  rows[next]?.focus();
                  return;
                }
                if (event.key === "Enter" || event.key === " ") {
                  if (rowDisabled || (Date.now() - openedAtRef.current) < 160) return;
                  event.preventDefault();
                  dispatchHandActionHover(null);
                  clearHover();
                  onAction(action);
                }
              }}
              role="button"
              aria-keyshortcuts={numberHotkeys && i < 9 ? String(i + 1) : undefined}
              aria-disabled={rowDisabled || undefined}
              aria-pressed={typeof action.selected === "boolean" ? action.selected : undefined}
              tabIndex={rowDisabled ? -1 : 0}
            >
              <div
                style={{
                  color: hoveredIdx === i ? palette.rowHoverText : palette.rowText,
                  transition: "color 180ms ease",
                }}
              >
                <span className="flex items-center gap-2">{numberHotkeys && i < 9 && (
                  <span className="action-row-number flex h-5 min-w-5 shrink-0 items-center justify-center rounded-md border border-amber-200 bg-slate-950 px-1 text-xs font-bold text-amber-100" aria-hidden="true">{i + 1}</span>
                )}<span className="min-w-0 flex-1"><SymbolText text={stripActionPrefix(group.label || action.label)} /></span>{action.selected && <Check size={15} aria-hidden="true" className="shrink-0" />}</span>
              </div>
            </div>
          );
        })}
      </div>
      {/* Speech bubble tail */}
      {dropdown ? null : <div
        className="absolute"
        style={{
          left: `${tailLeft}px`,
          [placeAbove ? "bottom" : "top"]: `-${tailSize + 1}px`,
          transform: "translateX(-50%)",
          width: 0,
          height: 0,
          borderLeft: `${tailSize}px solid transparent`,
          borderRight: `${tailSize}px solid transparent`,
          borderTop: placeAbove ? `${tailSize + 1}px solid ${tailColor}` : "none",
          borderBottom: placeAbove ? "none" : `${tailSize + 1}px solid ${tailColor}`,
          transition: "transform 200ms ease, opacity 200ms ease",
        }}
      />}
    </div>,
    document.body
  );
}
