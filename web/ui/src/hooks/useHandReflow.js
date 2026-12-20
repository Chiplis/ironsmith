import { useEffect, useLayoutEffect, useRef } from "react";

/** Slide retained hand wrappers without cloning, scaling, or fading the fan. */
export default function useHandReflow(rootRef, signature, disabled = false) {
  const positionsRef = useRef(new Map());
  const animationsRef = useRef(new Map());

  useLayoutEffect(() => {
    const root = rootRef.current;
    if (!root) return;
    const previous = positionsRef.current;
    const animations = animationsRef.current;
    const enabled = !disabled && !window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    // Read every interrupted slide before cancelling any of them. Likewise,
    // measure the entire settled fan before starting the first new slide.
    if (enabled) {
      for (const node of animations.keys()) {
        const prior = previous.get(node);
        if (!prior || !root.contains(node)) continue;
        const [x, y] = getComputedStyle(node).translate.split(" ").map(parseFloat);
        prior.x += x || 0;
        prior.y += y || 0;
      }
    }
    for (const animation of animations.values()) animation.cancel();
    animations.clear();
    const next = new Map();
    positionsRef.current = next;
    if (!enabled) return;
    for (const node of root.querySelectorAll(".hand-layout-item")) {
      const { x, y } = node.getBoundingClientRect();
      next.set(node, { x, y });
    }
    for (const [node, rect] of next) {
      const prior = previous.get(node);
      if (!prior) continue;
      const dx = prior.x - rect.x;
      const dy = prior.y - rect.y;
      if (Math.abs(dx) < 0.5 && Math.abs(dy) < 0.5) continue;
      const animation = node.animate([
        { translate: `${dx}px ${dy}px` },
        { translate: "0px 0px" },
      ], { duration: 220, easing: "cubic-bezier(0.2, 0.8, 0.2, 1)" });
      animations.set(node, animation);
      animation.onfinish = () => {
        if (animations.get(node) === animation) animations.delete(node);
      };
    }
  }, [disabled, rootRef, signature]);

  useEffect(() => () => {
    for (const animation of animationsRef.current.values()) animation.cancel();
    animationsRef.current.clear();
    positionsRef.current.clear();
  }, []);
}
