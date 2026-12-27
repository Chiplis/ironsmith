import { useLayoutEffect, useRef } from "react";

const GAP = 12;
const FOOTPRINTS = ".game-card, .battlefield-row-card, .battlefield-counter-rail, .battlefield-group-badge, .battlefield-token-side-badge";

// Keep resting fans outside occupied battlefield space: ours below, opponents above. Hover, keyboard
// inspection, and explicitly opening the hand retain their floating behavior.
export default function useHandBattlefieldClearance(handRef, layoutKey, suspended, placement = "below") {
  const restingOffset = useRef(0);
  useLayoutEffect(() => {
    const above = placement === "above";
    const shell = above ? handRef.current : handRef.current?.closest(".hand-reveal-shell");
    if (!shell || suspended) return undefined;
    const doc = shell.ownerDocument;
    const view = doc.defaultView;
    const scope = above ? shell.closest("[data-opponent-zone]") || doc : doc;
    let offset = 0;
    let frame = 0;
    let settledTimer;
    const previousTranslate = shell.style.translate;
    const translate = next => {
      if (offset === next) return;
      offset = next;
      shell.style.translate = offset ? `0 ${offset}px` : previousTranslate;
    };

    // Hover suspends clearance. When it ends the card is still enlarged, so
    // measuring it now would push the entire fan down by the preview height.
    // Follow its return to the last resting clearance before measuring again.
    const returnTransitions = above ? [] : shell.getAnimations({ subtree: true }).filter(animation =>
      animation.transitionProperty === "transform" && animation.effect.target.matches(".hand-card")
    );

    const rectOf = element => {
      if (!element.checkVisibility({ checkVisibilityCSS: true, checkOpacity: true })) return null;
      const rect = element.getBoundingClientRect();
      return rect.width && rect.height ? rect : null;
    };
    const measure = () => {
      frame = 0;
      if (returnTransitions.length) {
        // A quick sweep across the fan can reverse some cards early. Follow
        // the slowest return so the hand never jumps between two timelines.
        let progress = null;
        for (const transition of returnTransitions) {
          if (transition.playState !== "running") continue;
          progress = Math.min(progress ?? 1, transition.effect.getComputedTiming().progress ?? 0);
        }
        // The spring crosses 100% before it finishes settling.
        if (progress !== null) {
          translate(Math.round(restingOffset.current * progress));
          frame = view.requestAnimationFrame(measure);
          return;
        }
        returnTransitions.length = 0;
      }
      const obstacles = [];
      for (const field of scope.querySelectorAll(".battlefield-row")) {
        const rect = rectOf(field);
        if (!rect) continue;
        if (field.battlefieldScene) {
          const { scrollLeft, scrollTop, clientWidth, clientHeight } = field;
          for (const bounds of field.battlefieldScene.bounds()) {
            const clipped = {
              left: rect.left + Math.max(0, bounds.left - scrollLeft),
              right: rect.left + Math.min(clientWidth, bounds.right - scrollLeft),
              top: rect.top + Math.max(0, bounds.top - scrollTop),
              bottom: rect.top + Math.min(clientHeight, bounds.bottom - scrollTop),
            };
            if (clipped.left < clipped.right && clipped.top < clipped.bottom) obstacles.push(clipped);
          }
        } else {
          for (const element of field.querySelectorAll(FOOTPRINTS)) {
            const bounds = rectOf(element);
            if (bounds) obstacles.push(bounds);
          }
        }
      }
      for (const element of scope.querySelectorAll(".zone-pile-slot, .battlefield-overlay-zone")) {
        if (shell.contains(element)) continue;
        const bounds = rectOf(element);
        if (bounds) obstacles.push(bounds);
      }
      let next = 0;
      for (const card of shell.querySelectorAll(above ? ".opponent-hand-card" : ".game-card.hand-card")) {
        const rect = rectOf(card);
        if (!rect) continue;
        // Remove our own translation before solving, avoiding feedback that
        // would otherwise alternate between overlapping and clear frames.
        const top = rect.top - offset;
        const bottom = rect.bottom - offset;
        for (const obstacle of obstacles) {
          if (rect.left < obstacle.right + GAP && rect.right > obstacle.left - GAP) {
            if (above && top < obstacle.bottom + GAP) {
              next = Math.min(next, obstacle.top - GAP - bottom);
            } else if (!above && bottom > obstacle.top - GAP) {
              next = Math.max(next, obstacle.bottom + GAP - top);
            }
          }
        }
      }
      next = above ? Math.min(0, Math.floor(next)) : Math.max(0, Math.ceil(next));
      restingOffset.current = next;
      const moved = next !== offset;
      translate(next);
      if (moved) frame = view.requestAnimationFrame(measure);
    };
    const requestMeasure = () => {
      if (!frame) frame = view.requestAnimationFrame(measure);
    };
    // Scene motion already signals each frame. For CSS transitions, follow
    // changes in clearance and check the final pose after the spring settles.
    const schedule = () => {
      requestMeasure();
      view.clearTimeout(settledTimer);
      settledTimer = view.setTimeout(requestMeasure, 500);
    };
    // Sheets and dialogs (the lobby, deck browsers, settings) never move the
    // battlefield; their own rendering and scrolling must not make every hand
    // re-measure the board each frame.
    const inDialog = target => Boolean((target?.nodeType === 1 ? target : target?.parentElement)
      ?.closest?.('[role="dialog"], [role="alertdialog"]'));
    const mutations = new MutationObserver(records => {
      // Scene bounds change on battlefield-layout-fitted. Decorative motion
      // inside a card (e.g. flying) must not keep both hands measuring forever.
      if (records.some(({ target, attributeName }) =>
        !(target === shell && attributeName === "style") && !target.closest?.(".battlefield-scene")
        && !inDialog(target)
        && (!above || scope.contains(target) || target.contains(scope))
      )) schedule();
    });
    const scrolled = event => { if (!inDialog(event.target)) schedule(); };
    mutations.observe(doc.body, { subtree: true, childList: true, attributes: true, attributeFilter: ["class", "style", "data-open"] });
    const resize = new ResizeObserver(schedule);
    resize.observe(doc.documentElement);
    resize.observe(shell);
    view.addEventListener("resize", schedule);
    doc.addEventListener("scroll", scrolled, true);
    view.addEventListener("ironsmith:battlefield-layout-fitted", schedule);
    schedule();
    return () => {
      view.cancelAnimationFrame(frame);
      view.clearTimeout(settledTimer);
      mutations.disconnect();
      resize.disconnect();
      view.removeEventListener("resize", schedule);
      doc.removeEventListener("scroll", scrolled, true);
      view.removeEventListener("ironsmith:battlefield-layout-fitted", schedule);
      shell.style.translate = previousTranslate;
    };
  }, [handRef, layoutKey, suspended, placement]);
}
