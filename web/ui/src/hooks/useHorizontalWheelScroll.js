import { useCallback, useEffect, useRef } from "react";

export default function useHorizontalWheelScroll(enabled) {
  const nodeRef = useRef(null);

  const attachRef = useCallback((node) => {
    nodeRef.current = node;
  }, []);

  const handleWheel = useCallback(
    (event) => {
      if (!enabled || event.defaultPrevented || event.ctrlKey) return;
      const node = nodeRef.current;
      if (!node) return;
      if (node.scrollWidth <= node.clientWidth + 1) return;
      // Desktop choices overflow their inner list into the scrolling window.
      // Let its wheel listener handle the gesture instead of consuming it here.
      if (getComputedStyle(node).overflowX === "visible") return;

      const primaryDelta =
        Math.abs(event.deltaX) > Math.abs(event.deltaY)
          ? event.deltaX
          : event.deltaY;
      if (Math.abs(primaryDelta) < 0.5) return;

      event.preventDefault();
      node.scrollBy({
        left: primaryDelta,
        behavior: "auto",
      });
    },
    [enabled],
  );

  useEffect(() => {
    const node = nodeRef.current;
    if (!enabled || !node) return undefined;

    node.addEventListener("wheel", handleWheel, { passive: false });
    return () => {
      node.removeEventListener("wheel", handleWheel);
    };
  }, [enabled, handleWheel]);

  return attachRef;
}
