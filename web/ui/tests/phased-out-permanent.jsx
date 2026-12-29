import {createRoot} from 'react-dom/client';
import {GameContext} from '../src/context/GameContext.shared';
import {HoverProvider} from '../src/context/HoverContext';
import {DragProvider} from '../src/context/DragContext';
import {CombatArrowProvider} from '../src/context/CombatArrowContext';
import {I18nProvider} from '../src/i18n/I18nContext';
import {TooltipProvider} from '../src/components/ui/tooltip';
import GameCard from '../src/components/cards/GameCard';
import '../src/index.css';

const bear = {name: 'Test Bear', type_line: 'Creature — Bear', card_types: ['creature'], lane: 'creatures',
  power_toughness: '2/2', oracle_text: '', colors: ['green'], color_identity: ['G'], counters: []};
const cases = [
  {id: 1}, {id: 2, phased_out: true}, {id: 3, phased_out: true, tapped: true},
  {id: 4, phased_out: true, className: 'battlefield-row-card--drag-source'},
];
const art = document.createElement('canvas'); art.width = art.height = 100;
art.getContext('2d').fillStyle = '#4c7630'; art.getContext('2d').fillRect(0, 0, 100, 100);
const state = {snapshot_id: 1, perspective: 0, active_player: 0, players: [{id: 0, name: 'Alice', battlefield: []}], decision: null};

export function Fixture() {
  return <I18nProvider><GameContext.Provider value={{state, playerAccentOverrides: {}}}>
    <HoverProvider><DragProvider><CombatArrowProvider><TooltipProvider>
      <main style={{display: 'flex', flexWrap: 'wrap', gap: 40, padding: 40, background: '#39536b', minHeight: 640}}>
        {['portrait', 'mobile-arena'].flatMap(mode => cases.map(({className, ...card}) =>
          <GameCard key={`${mode}-${card.id}`} card={{...bear, ...card, stable_id: card.id}} variant="battlefield"
            battlefieldVisualMode={mode} className={`battlefield-row-card ${className ?? ''}`} sourceImageUrl={art.toDataURL()}
            style={{width: 170, minWidth: 170, height: 238, position: 'relative', flex: 'none'}}/>))}
      </main>
    </TooltipProvider></CombatArrowProvider></DragProvider></HoverProvider>
  </GameContext.Provider></I18nProvider>;
}
createRoot(document.getElementById('root')).render(<Fixture/>);
