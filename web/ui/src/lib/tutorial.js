// The guided first game: a fixed two-player board, the steps that walk a new
// player through it, and the small store the phase strip reads to show them.
import { priorityStopMode } from './priority-stops.js';

const LIBRARY = ['Forest', 'Mountain', 'Grizzly Bears', 'Forest', 'Shock', 'Mountain', 'Runeclaw Bear', 'Forest', 'Giant Growth', 'Mountain'];
const OPPONENT_LIFE = 12;
const OPPONENT_BATTLEFIELD = ['Plains', 'Plains', 'Elite Vanguard'];

// The learner starts in their first main phase with one of everything the
// steps ask for: a land drop, a creature, a targeted instant and a trick.
export function tutorialPuzzle(playerName = 'You', opponentName = 'Bob') {
  return {
    version: 1,
    players: [
      { name: playerName, life: 20, zones: {
        battlefield: ['Forest', 'Forest', 'Mountain', 'Grizzly Bears'],
        hand: ['Forest', 'Runeclaw Bear', 'Lightning Bolt', 'Giant Growth'],
        library: LIBRARY,
      } },
      { name: opponentName, life: OPPONENT_LIFE, zones: {
        battlefield: OPPONENT_BATTLEFIELD,
        library: Array(10).fill('Plains'),
      } },
    ],
  };
}

const TUTORIAL_CARDS = new Set([...LIBRARY, 'Lightning Bolt', ...OPPONENT_BATTLEFIELD]);
const names = cards => (Array.isArray(cards) ? cards : []).map(card => String(card?.name || ''));
const sameSeat = (a, b) => a != null && b != null && Number(a) === Number(b);

// Reads the tutorial table out of a UI state, or null once another game (a
// reset, a puzzle, a lobby) has replaced it.
export function tutorialSeats(state) {
  const players = state?.players;
  if (!Array.isArray(players) || players.length !== 2) return null;
  const [me, opponent] = players;
  const visible = [...names(me.battlefield), ...names(me.hand_cards), ...names(opponent.battlefield)];
  if (!visible.length || !visible.every(name => TUTORIAL_CARDS.has(name))) return null;
  return { me, opponent };
}

const inHand = (seats, name) => names(seats.me.hand_cards).includes(name);
const stackEmpty = state => !(state.stack_objects?.length || Number(state.stack_size) > 0);
const settled = state => stackEmpty(state) && state.decision?.kind !== 'mana_payment';
const secondTurn = (state, seats) => Number(state.turn_number) >= 3
  || (Number(state.turn_number) === 2 && sameSeat(state.active_player, seats.me.id));

// Body text takes the opponent's name as {0}. A step with `done` is an action
// to perform; it is ticked off when the table shows it happened. Keep each
// body under about 180 characters: it has three lines of the strip to fit in.
export const TUTORIAL_STEPS = [
  { title: 'Welcome',
    body: 'This is a practice table. You sit at the bottom; {0}, an automated opponent, sits across from you. Every step appears right here, so follow along at your own pace.' },
  { title: 'The table',
    body: 'Life totals sit beside each name. The piles on the right edge are each library, graveyard and exile; click one to look inside. Hover any card to read it up close.' },
  { title: 'The turn strip',
    body: 'The strip to the left follows the turn phase by phase; the lit icon is where the game is now. The names at its far left show whose turn it is and who has priority.' },
  { title: 'Play a land',
    body: 'Glowing cards in your hand can be played right now. Drag the Forest onto the table, or double-click it. You get one land per turn.',
    done: (state, seats) => !inHand(seats, 'Forest') || secondTurn(state, seats) },
  { title: 'Cast a creature',
    body: 'Drag Runeclaw Bear onto the table. A payment bar opens over this strip with lands already chosen; press Pay. {0} has no answer, so the spell resolves at once.',
    done: (state, seats) => !inHand(seats, 'Runeclaw Bear') && settled(state) },
  { title: 'Aim a spell',
    body: 'Drag Lightning Bolt onto {0}\'s Elite Vanguard to target it. This time press Pay & Hold: you keep priority, and the spell waits on the stack.',
    done: (state, seats) => !inHand(seats, 'Lightning Bolt') && state.decision?.kind !== 'mana_payment' },
  { title: 'The stack',
    body: 'Spells wait on the stack, shown at the left, so that players can respond; the newest one resolves first. Press Resolve, or Space, to let the Bolt land.',
    done: (state, seats) => !inHand(seats, 'Lightning Bolt') && settled(state) },
  { title: 'The main button',
    body: 'The purple button at the right of this strip always names your next move, and Space presses it. Pass moves on to the next stop; End Turn skips the rest of your turn.' },
  { title: 'Attack',
    body: 'Press Pass to move to combat. Click Grizzly Bears to send it at {0}, then confirm on the same button. Runeclaw Bear just arrived, so it cannot attack this turn.',
    done: (state, seats) => secondTurn(state, seats) || !sameSeat(state.active_player, seats.me.id)
      || (seats.me.battlefield || []).some(card => card?.name === 'Grizzly Bears' && card.tapped) },
  { title: 'Blocking',
    body: 'When someone attacks you, the game pauses the same way: pick which of your creatures block which attackers, then confirm. Damage is dealt once everyone passes.' },
  { title: 'Stops',
    body: 'The dots under each phase are stops, where the game pauses for you, one per player\'s turn. Click a dot to cycle it: hollow is off, white stops if you can act, filled stops every time.' },
  { title: 'Set a stop',
    body: 'Find End on the strip. Click the dot in {0}\'s colour until it is filled. This makes the game pause at the end of {0}\'s turn even if you have no play.',
    done: (state, seats, stops) => priorityStopMode(stops || {}, 'phase:End', seats.opponent.id, seats.me.id) === 'always' },
  { title: 'End your turn',
    body: 'Press End Turn. By default, the game pauses during {0}\'s first main phase if you can act. The stop you set also pauses the game at the end of the turn.',
    done: (state, seats) => secondTurn(state, seats) || (sameSeat(state.active_player, seats.opponent.id)
      && state.decision?.kind === 'priority' && sameSeat(state.decision.player, seats.me.id)) },
  { title: 'Respond',
    body: 'It is {0}\'s turn, yet you have priority. Instants can be cast whenever you do: drag Giant Growth onto one of your bears and pay for it, or simply pass.',
    done: (state, seats) => secondTurn(state, seats) || (!inHand(seats, 'Giant Growth') && settled(state)) },
  { title: 'A new turn',
    body: 'Keep passing until your turn begins. Your lands untap and you draw a card. Untap, draw, main phase, combat, second main phase, end: every turn follows that loop.',
    done: (state, seats) => secondTurn(state, seats) },
  { title: 'Going faster',
    body: 'Right-click a dot for yields and advanced stops. Keys help too: 1 or Space presses the main button and 6 yields through the turn. Press ? to list every shortcut.' },
  { title: 'Make it yours',
    body: 'Click IronSmith, to the right, for the menu. Play starts games and lobbies, Table shares or reloads this one, and Settings covers controls, graphics and card display.' },
  { title: 'Play for real',
    body: 'Lobby, at the bottom left, hosts and joins multiplayer games; Build is for decks and custom cards. Real games open by keeping or redrawing your hand. Have fun!' },
];

// mode: idle (legend) | prompt | loading | active.
let snapshot = { mode: 'idle', step: 0, done: [], error: null };
const listeners = new Set();
let loader = null;
function update(patch) {
  snapshot = { ...snapshot, ...patch };
  for (const listener of listeners) listener();
}
export const getTutorial = () => snapshot;
export function subscribeTutorial(listener) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}
// The shell owns loading a board; it registers how while it is mounted.
export function setTutorialLoader(next) {
  loader = next;
  return () => { if (loader === next) loader = null; };
}
export const openTutorialPrompt = () => update({ mode: 'prompt', error: null });
export const closeTutorial = () => update({ mode: 'idle', step: 0, done: [], error: null });
export async function startTutorial(playerName, opponentName) {
  if (snapshot.mode === 'loading') return;
  update({ mode: 'loading', error: null });
  let loaded = false;
  try {
    loaded = Boolean(await loader?.(tutorialPuzzle(playerName, opponentName)));
  } catch { /* reported as the same failure below */ }
  if (snapshot.mode !== 'loading') return;
  update(loaded ? { mode: 'active', step: 0, done: [] }
    : { mode: 'prompt', error: 'The tutorial could not start. Leave any lobby and try again.' });
}
export function goToTutorialStep(step) {
  if (snapshot.mode !== 'active') return;
  update({ step: Math.max(0, Math.min(TUTORIAL_STEPS.length - 1, step)) });
}
export function markTutorialStepDone(step) {
  if (snapshot.mode !== 'active' || snapshot.done.includes(step)) return;
  update({ done: [...snapshot.done, step] });
}
