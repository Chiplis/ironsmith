import { useEffect, useEffectEvent, useState } from 'react';
import { scryfallImageUrl, peekScryfallPrintingMetadata } from '../lib/scryfall.js';
import { createSoundTracker } from '../lib/audio/game-sounds.js';
import { useDragMotionStore } from '../context/DragContext.jsx';
import { followCard } from '../lib/audio/drag-sounds.js';
import { attachSoundControls, playCue, playHoverCue, playImpact, playSwish } from '../lib/audio/player.js';
import { cardImpact } from '../lib/motion/card-impact.js';

export default function useGameSounds(state, suspended, heldId, hoveredId) {
  // Use only metadata already loaded for a visible card, never fetch for sound.
  const [advance] = useState(() => createSoundTracker(name =>
    peekScryfallPrintingMetadata(scryfallImageUrl(name))?.type_line));
  const motion = useDragMotionStore();
  useEffect(attachSoundControls, []);
  useEffect(() => {
    const cues = advance(state, suspended, (candidates, key) => ({ candidates, key }));
    for (const { candidates, key } of cues.slice(0, 4)) {
      if (!key) {
        playCue(...candidates);
        continue;
      }
      // The first stack entry mounts in a second layout pass after measuring
      // the dock. Let both passes finish before falling back to immediate audio.
      queueMicrotask(() => {
        const impact = cardImpact(state, key);
        if (impact) playImpact(candidates, impact, key.startsWith('stack:') ? 200 : 110);
        else playCue(...candidates);
      });
    }
  }, [advance, state, suspended]);
  useEffect(() => {
    if (!suspended && motion) return followCard(motion, playCue, playSwish);
  }, [motion, suspended]);
  const playHover = useEffectEvent(id => {
    const onField = state?.players?.some(player => player.battlefield?.some(card =>
      String(card.id) === id || card.member_ids?.some(member => String(member) === id)));
    if (!onField) playHoverCue(id);
  });
  useEffect(() => {
    if (!suspended && heldId == null && hoveredId != null) playHover(String(hoveredId));
  }, [hoveredId, heldId, suspended]);
}
