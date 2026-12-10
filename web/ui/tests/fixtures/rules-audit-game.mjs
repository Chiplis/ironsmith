import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {cardRouteKey} from '../../src/lib/card-asset-cache.js';

const pkg = new URL(process.env.IRONSMITH_TEST_ENGINE || '../../../wasm_demo/pkg/engine.js', import.meta.url);
const {default: init, WasmGame} = await import(pkg.href);
await init({module_or_path: await readFile(new URL('engine_bg.wasm', pkg))});
const assets = new URL('../../public/cards/', import.meta.url);
async function readPackage(route) {
  return JSON.parse(await readFile(new URL(route + '.json', assets), 'utf8'));
}
async function register(game, names) {
  const packages = await Promise.all(names.map(name => readPackage(cardRouteKey(name))));
  assert.deepEqual(JSON.parse(game.registerExternalCardSourcesJson(JSON.stringify(packages))).failed, []);
}

function registerCatalogCards(game, names) {
  const packages = names.map(name => {
    const source = game.getEmbeddedCardSourceJson(cardRouteKey(name));
    assert.ok(source, `Missing from the packaged catalog: ${name}`);
    return JSON.parse(source);
  });
  assert.deepEqual(JSON.parse(game.registerExternalCardSourcesJson(JSON.stringify(packages))).failed, []);
}

function castWithOmniscience(game, state, id) {
  const action = state.decision.actions.find(({action_ref: ref}) =>
    ref.kind === 'cast_spell' && Number(ref.spell_id) === Number(id) && ref.casting_method.kind === 'play_from');
  assert.ok(action);
  return game.dispatch({type:'priority_action', action_ref:action.action_ref});
}

function passPriority(game) {
  return game.dispatch({type:'priority_action', action_ref:{kind:'pass_priority'}});
}

export {WasmGame, readPackage, register, registerCatalogCards, castWithOmniscience, passPriority};
