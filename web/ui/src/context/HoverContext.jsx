/* eslint-disable react-refresh/only-export-components */
import { createContext, useContext, useState, useCallback, useEffect, useMemo, useLayoutEffect, useRef } from "react";

const HoverStateContext = createContext(undefined);
const HoverLinkedObjectsContext = createContext(undefined);
const ActiveHoverLinkedObjectsContext = createContext(undefined);
const AnchoredCardPreviewContext = createContext(undefined);
const HoverActionsContext = createContext(undefined);
const CardPreviewSuppressedContext = createContext(false);
const CardPreviewSuppressionActionsContext = createContext(null);

// Long enough for the pointer to cross from an anchor into the frame it opened,
// short enough that a preview never lingers once the pointer has gone.
const ANCHORED_PREVIEW_CLOSE_DELAY_MS = 220;

// Target and priority controls both clear their highlights on unmount.
// Keep the context stable when that cleanup leaves the same cards lit.
function linkedObjectsUpdate(objectIds) {
  const next = new Set(Array.from(objectIds || []).filter(id => id != null).map(String));
  return previous => previous.size === next.size && [...next].every(id => previous.has(id))
    ? previous
    : next;
}

function clearLinkedObjects(previous) {
  return previous.size ? new Set() : previous;
}

function normalizeAnchorRect(anchor) {
  const rect = typeof anchor?.getBoundingClientRect === "function"
    ? anchor.getBoundingClientRect()
    : anchor;
  if (!rect) return null;
  const left = Number(rect.left);
  const top = Number(rect.top);
  const right = Number(rect.right);
  const bottom = Number(rect.bottom);
  if (![left, top, right, bottom].every(Number.isFinite)) return null;
  return {
    left,
    top,
    right,
    bottom,
    width: Number.isFinite(Number(rect.width)) ? Number(rect.width) : Math.max(0, right - left),
    height: Number.isFinite(Number(rect.height)) ? Number(rect.height) : Math.max(0, bottom - top),
  };
}

export function HoverProvider({ children }) {
  const [previewSuppressors, setPreviewSuppressors] = useState(0);
  const [hoveredObjectId, setHoveredObjectId] = useState(null);
  const [hoveredLinkedObjectIds, setHoveredLinkedObjectIds] = useState(() => new Set());
  const [previewLinkedObjectIds, setPreviewLinkedObjectIds] = useState(() => new Set());
  const [anchoredCardPreview, setAnchoredCardPreview] = useState(null);

  const hoverCard = useCallback((objectId) => {
    setHoveredObjectId(objectId != null ? String(objectId) : null);
  }, []);

  const setHoverLinkedObjects = useCallback((objectIds) => {
    setHoveredLinkedObjectIds(linkedObjectsUpdate(objectIds));
  }, []);

  const clearHoverLinkedObjects = useCallback(() => {
    setHoveredLinkedObjectIds(clearLinkedObjects);
  }, []);

  const setPreviewLinkedObjects = useCallback((objectIds) => {
    setPreviewLinkedObjectIds(linkedObjectsUpdate(objectIds));
  }, []);

  const clearPreviewLinkedObjects = useCallback(() => {
    setPreviewLinkedObjectIds(clearLinkedObjects);
  }, []);

  const anchoredClearTimerRef = useRef(null);

  const cancelAnchoredCardPreviewClear = useCallback(() => {
    if (anchoredClearTimerRef.current == null) return;
    clearTimeout(anchoredClearTimerRef.current);
    anchoredClearTimerRef.current = null;
  }, []);

  const showAnchoredCardPreview = useCallback((objectId, anchor, options = null) => {
    const anchorRect = normalizeAnchorRect(anchor);
    if (objectId == null || !anchorRect) return;
    cancelAnchoredCardPreviewClear();
    setAnchoredCardPreview({
      objectId: String(objectId),
      anchorRect,
      placement: options?.placement || "default",
    });
  }, [cancelAnchoredCardPreviewClear]);

  const clearAnchoredCardPreview = useCallback(() => {
    cancelAnchoredCardPreviewClear();
    setAnchoredCardPreview(null);
  }, [cancelAnchoredCardPreviewClear]);

  // Leaving the anchor is not the same as dismissing the preview: the pointer
  // is often on its way into the frame to scroll it or click inside it. Hold
  // the preview open briefly so entering the frame can call the close off.
  const scheduleAnchoredCardPreviewClear = useCallback((delayMs = ANCHORED_PREVIEW_CLOSE_DELAY_MS) => {
    cancelAnchoredCardPreviewClear();
    anchoredClearTimerRef.current = setTimeout(() => {
      anchoredClearTimerRef.current = null;
      setAnchoredCardPreview(null);
    }, delayMs);
  }, [cancelAnchoredCardPreviewClear]);

  useEffect(() => cancelAnchoredCardPreviewClear, [cancelAnchoredCardPreviewClear]);

  const clearHover = useCallback(() => {
    setHoveredObjectId(null);
    setHoveredLinkedObjectIds(clearLinkedObjects);
  }, []);

  const actions = useMemo(
    () => ({
      hoverCard,
      clearHover,
      setHoverLinkedObjects,
      clearHoverLinkedObjects,
      setPreviewLinkedObjects,
      clearPreviewLinkedObjects,
      showAnchoredCardPreview,
      clearAnchoredCardPreview,
      scheduleAnchoredCardPreviewClear,
      cancelAnchoredCardPreviewClear,
    }),
    [
      hoverCard,
      clearHover,
      setHoverLinkedObjects,
      clearHoverLinkedObjects,
      setPreviewLinkedObjects,
      clearPreviewLinkedObjects,
      showAnchoredCardPreview,
      clearAnchoredCardPreview,
      scheduleAnchoredCardPreviewClear,
      cancelAnchoredCardPreviewClear,
    ]
  );

  const linkedObjectIds = useMemo(
    () => new Set([...hoveredLinkedObjectIds, ...previewLinkedObjectIds]),
    [hoveredLinkedObjectIds, previewLinkedObjectIds]
  );

  return (
    <HoverStateContext.Provider value={hoveredObjectId}>
      <HoverLinkedObjectsContext.Provider value={linkedObjectIds}>
        <ActiveHoverLinkedObjectsContext.Provider value={hoveredLinkedObjectIds}>
        <AnchoredCardPreviewContext.Provider value={anchoredCardPreview}>
          <HoverActionsContext.Provider value={actions}>
            <CardPreviewSuppressionActionsContext.Provider value={setPreviewSuppressors}>
              <CardPreviewSuppressedContext.Provider value={previewSuppressors > 0}>
                {children}
              </CardPreviewSuppressedContext.Provider>
            </CardPreviewSuppressionActionsContext.Provider>
          </HoverActionsContext.Provider>
        </AnchoredCardPreviewContext.Provider>
      </ActiveHoverLinkedObjectsContext.Provider>
      </HoverLinkedObjectsContext.Provider>
    </HoverStateContext.Provider>
  );
}

export function useHoveredObjectId() {
  const hoveredObjectId = useContext(HoverStateContext);
  if (hoveredObjectId === undefined) {
    throw new Error("useHoveredObjectId must be inside HoverProvider");
  }
  return hoveredObjectId;
}

export function useAnchoredCardPreview() {
  const preview = useContext(AnchoredCardPreviewContext);
  if (preview === undefined) {
    throw new Error("useAnchoredCardPreview must be inside HoverProvider");
  }
  return preview;
}

export function useHoverActions() {
  const ctx = useContext(HoverActionsContext);
  if (!ctx) throw new Error("useHoverActions must be inside HoverProvider");
  return ctx;
}

export function useHover() {
  const hoveredObjectId = useHoveredObjectId();
  const hoveredLinkedObjectIds = useContext(HoverLinkedObjectsContext);
  const activeHoveredLinkedObjectIds = useContext(ActiveHoverLinkedObjectsContext);
  if (hoveredLinkedObjectIds === undefined) {
    throw new Error("useHover must be inside HoverProvider");
  }
  const {
    hoverCard,
    clearHover,
    setHoverLinkedObjects,
    clearHoverLinkedObjects,
    setPreviewLinkedObjects,
    clearPreviewLinkedObjects,
    showAnchoredCardPreview,
    clearAnchoredCardPreview,
    scheduleAnchoredCardPreviewClear,
    cancelAnchoredCardPreviewClear,
  } = useHoverActions();
  return {
    hoveredObjectId,
    hoveredLinkedObjectIds,
    activeHoveredLinkedObjectIds,
    hoverCard,
    clearHover,
    setHoverLinkedObjects,
    clearHoverLinkedObjects,
    setPreviewLinkedObjects,
    clearPreviewLinkedObjects,
    showAnchoredCardPreview,
    clearAnchoredCardPreview,
    scheduleAnchoredCardPreviewClear,
    cancelAnchoredCardPreviewClear,
  };
}

// Multiple board rows may overlap briefly while a hover popover changes anchors.
// Count mounted suppressors so closing one cannot reveal an inspector under another.
export function useSuppressCardPreview(enabled = true) {
  const setSuppressors = useContext(CardPreviewSuppressionActionsContext);
  useLayoutEffect(() => {
    if (!enabled || !setSuppressors) return undefined;
    setSuppressors(count => count + 1);
    return () => setSuppressors(count => Math.max(0, count - 1));
  }, [enabled, setSuppressors]);
}

export function useCardPreviewSuppressed() {
  return useContext(CardPreviewSuppressedContext);
}
