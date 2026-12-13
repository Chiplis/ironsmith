import test from 'node:test';
import assert from 'node:assert/strict';
import { WasmGame, registerCatalogCards, passPriority } from './fixtures/rules-audit-game.mjs';
import { finishPuzzlePregame } from './fixtures/native-game-setup.mjs';
import { cardFrameSnapshot } from '../src/lib/card-frame-snapshot.mjs';
import { cardGlintFace } from '../src/lib/card-glint/card.mjs';
import { interactiveRulesView } from '../src/lib/inspector-ability-lines.js';
import { groupManaAbilities } from '../src/lib/group-mana-abilities.js';
import { landManaChoices } from '../src/lib/land-mana-choices.js';

test('a returned Old-Growth Troll loses its stats and grants separate Forest actions', () => {
  const game = new WasmGame();
  try {
    const name = 'Old-Growth Troll';
    registerCatalogCards(game, ['Mountain', 'Forest', name]);
    game.resetEmpty(['Alice', 'Bob'], 20, 5);
    game.addCardToZone(0, 'Forest', 'battlefield', true);
    game.addCardToZone(0, 'Mountain', 'battlefield', true); // Pays for the token ability.
    const troll = game.addCardToZone(0, name, 'battlefield', true);
    const before = game.objectDetails(BigInt(troll));
    assert.deepEqual([before.power, before.toughness], [4, 4]);
    game.addObjectCountersForSetup(BigInt(troll), '-1/-1', 4);
    const start = finishPuzzlePregame(game);
    assert.equal(start.stack_objects[0].name, name);
    passPriority(game);
    const state = passPriority(game);
    const field = state.players[0].battlefield;
    const aura = field.find(card => card.name === name);
    const details = game.objectDetails(BigInt(aura.id));
    assert.match(details.type_line, /Enchantment.*Aura/);
    assert.equal(aura.power_toughness, undefined);
    assert.equal(aura.power_toughness_without_counters, undefined);
    assert.match(details.characteristic_signature, /^pt:-\/-$/m);
    const face = cardGlintFace(JSON.parse(cardFrameSnapshot({ ...aura, ...details })));
    assert.equal(details.power, undefined);
    assert.equal(details.toughness, undefined);
    assert.equal(face.power, undefined);
    assert.equal(face.toughness, undefined);

    const forest = field.find(card => card.name === 'Forest');
    const land = game.objectDetails(BigInt(forest.id));
    const lines = [
      '{T}: Add {G}.',
      '{T}: Add {G}{G}.',
      '{1}, {T}, Sacrifice this land: Create a tapped 4/4 green Troll Warrior creature token with trample.',
    ];
    assert.deepEqual(land.compiled_text, lines);
    assert.deepEqual(land.ability_lines.map(line => line.text), lines);
    const actions = state.decision.actions.filter(action => action.object_id === forest.id)
      .sort((a, b) => a.ability_index - b.ability_index);
    assert.deepEqual(actions.map(action => action.label), lines.map(line => 'Activate Forest: ' + line));
    const text = JSON.parse(cardFrameSnapshot({ ...forest, ...land })).oracle_text;
    const view = groupManaAbilities(interactiveRulesView(text, text, actions, [], land.ability_lines));
    assert.deepEqual(view.lines, lines);
    assert.deepEqual(lines.map((_, i) => view.actions.get(i)), actions.map(action => [action]));
    assert.deepEqual(landManaChoices(actions).map(choice => choice.action), actions.slice(0, 2));
    const double = view.actions.get(1)[0];
    const tapped = game.dispatch({ type: 'priority_action', action_ref: double.action_ref });
    assert.equal(tapped.players[0].mana_pool.green, 2);
  } finally {
    game.free();
  }
});
