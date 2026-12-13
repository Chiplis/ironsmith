import { createRoot } from 'react-dom/client';
import { GameContext } from '../src/context/GameContext.shared';
import { HoverProvider } from '../src/context/HoverContext';
import { DragProvider } from '../src/context/DragContext';
import { CombatArrowProvider } from '../src/context/CombatArrowContext';
import { ObjectSelectionProvider } from '../src/context/ObjectSelectionContext';
import { I18nProvider } from '../src/i18n/I18nContext';
import { TooltipProvider } from '../src/components/ui/tooltip';
import CardGlintZonePreparation from '../src/components/cards/CardGlintZonePreparation';
import GameCard from '../src/components/cards/GameCard';
import ArrowOverlay from '../src/components/overlays/ArrowOverlay';
import GameEffectAnimations from '../src/components/overlays/GameEffectAnimations';
import TargetsDecision from '../src/components/decisions/TargetsDecision';
import CardStackPile from '../src/components/right-rail/CardStackPile';
import { cardGlintPreparationCards, prepareCardGlintFace } from '../src/lib/card-glint/preparation.mjs';
import { peekCardGlintFrame } from '../src/lib/card-glint/session.mjs';
import '../src/index.css';

const root = createRoot(document.getElementById('root'));
const game = { objectDetails: async id => window.current.details[String(id)] };
window.showSnapshot = snapshot => {
  window.current = snapshot;
  const { state } = snapshot;
  const hand = state.players[0].hand_cards[0];
  root.render(<I18nProvider><GameContext.Provider value={{ state, game, playerAccentOverrides: {}, dispatch: command => { window.submitted = command; } }}>
    <CardGlintZonePreparation />
    <HoverProvider><DragProvider><CombatArrowProvider><ObjectSelectionProvider><TooltipProvider>
      {hand && <GameCard variant="hand" card={hand} style={{ width: 190, height: 265 }} />}
      {state.decision?.kind === 'targets' && <>
        <ArrowOverlay />
        <div style={{width: 380}}><TargetsDecision decision={state.decision} canAct /></div>
      </>}
      {snapshot.mobile ? <GameEffectAnimations stackPile={false} /> : <CardStackPile onInspectObject={() => {}} />}
    </TooltipProvider></ObjectSelectionProvider></CombatArrowProvider></DragProvider></HoverProvider>
  </GameContext.Provider></I18nProvider>);
};
window.warmed = async () => {
  const cards = cardGlintPreparationCards(window.current.state);
  const faces = await Promise.all(cards.map(card => prepareCardGlintFace(card, {
    resolveDetails: card => game.objectDetails(card.id),
  })));
  return faces.some(face => face.typeLine === 'Activated ability') && faces.every(face => peekCardGlintFrame(face));
};
window.frames = [];
new MutationObserver(() => {
  const card = document.querySelector('.card-stack-face');
  if (!card) return;
  const canvas = card.querySelector('canvas[data-card-glint-frame]');
  const frame = [
    canvas?.dataset.cardGlintFrame, canvas?.dataset.cardGlintColors,
    Boolean(card.querySelector('.simple-card-frame')), card.querySelector('.card-glint-pending-colors')?.textContent,
  ].join('/');
  if (window.frames.at(-1) !== frame) window.frames.push(frame);
}).observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ['data-card-glint-frame', 'data-card-glint-colors'] });
