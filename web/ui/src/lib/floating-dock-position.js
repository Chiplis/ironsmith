const BRAND_RESERVE = 200;
const HAND_GAP = 16;
const FOCUSED_HUD_MIN_VIEWPORT = 721;

/**
 * Horizontal room the desktop hand leaves free at its right for the brand and
 * the zone column in the bottom-right corner. The decision buttons stand in
 * the middle strip's action column, so the hand owes them nothing.
 */
export function handSideReserve(viewportWidth) {
  if (!(viewportWidth >= FOCUSED_HUD_MIN_VIEWPORT)) return 24;
  return BRAND_RESERVE + HAND_GAP;
}
