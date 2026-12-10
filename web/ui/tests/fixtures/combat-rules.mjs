import assert from 'node:assert/strict';
import test from 'node:test';
import {finishPuzzlePregame} from './native-game-setup.mjs';
import {WasmGame, castWithOmniscience, passPriority, registerCatalogCards} from './rules-audit-game.mjs';

function scenario(title, cards, run) {
  test(title, () => {
    const game = new WasmGame();
    try {
      registerCatalogCards(game, [...new Set(['Mountain', 'Fervor', 'Grizzly Bears', ...cards])]);
      run(game);
    } finally {
      game.free();
    }
  });
}

function reset(game, {players = 2, team = false, range} = {}) {
  game.resetEmpty(['Alice', 'Carol', 'Bob', 'Dan'].slice(0, players), 20, 4);
  if (team) {
    game.setTeams([[0, 1], [2, 3]]);
    game.setSharedTeamTurns(true);
  }
  if (range) game.setLimitedRangeOfInfluence(range);
}

const add = (game, seat, name, zone = 'battlefield') => Number(game.addCardToZone(seat, name, zone, true));
const player = player => ({kind: 'player', player});
const planeswalker = object => ({kind: 'planeswalker', object});
const attack = (game, declarations) => game.dispatch({
  type: 'declare_attackers', declarations: declarations.map(([creature, target]) => ({creature, target})),
});
const block = (game, declarations) => game.dispatch({
  type: 'declare_blockers', declarations: declarations.map(([blocker, blocking]) => ({blocker, blocking})),
});
function advance(game, state, decision) {
  for (let i = 0; i < 90 && state.decision?.kind === 'priority'; i++) state = passPriority(game);
  assert.equal(state.decision?.kind, decision);
  return state;
}
function beginCombat(game, players = 2) {
  return advance(game, finishPuzzlePregame(game, {players}), 'attackers');
}
function phaseOut(game, state, spell, source, seat = 1) {
  while (state.decision.kind === 'priority' && state.decision.player !== seat) state = passPriority(game);
  state = castWithOmniscience(game, state, spell);
  assert.equal(state.decision.kind, 'targets');
  state = game.dispatch({type: 'select_targets', targets: [{kind: 'object', object: source}]});
  for (let i = 0; i < 30 && state.stack_objects.length && state.decision.kind === 'priority'; i++) {
    state = passPriority(game);
  }
  const object = game.exportPublicAuditCheckpoint().objects.find(o => Number(o.id) === source);
  assert.equal(object?.phasedOut, true);
  return state;
}

export {add, advance, attack, beginCombat, block, phaseOut, planeswalker, player, reset, scenario};
