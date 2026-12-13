import test from 'node:test';
import assert from 'node:assert/strict';
import { handActivation, previewHandPayment, finishHandPayment } from '../src/lib/hand-activation-payment.js';
import { inRuntimeBranch } from '../src/lib/runtime-branches.js';
import { WasmGame, registerCatalogCards } from './fixtures/rules-audit-game.mjs';
import { finishPuzzlePregame, passToFirstMain } from './fixtures/native-game-setup.mjs';

test('a private cycling proposal leaves the opposing view and public checkpoint unchanged until Pay', async () => {
  const game = new WasmGame();
  try {
    const card = 'Lórien Revealed';
    registerCatalogCards(game, [card, 'Island']);
    game.resetEmpty(['Alice', 'Bob'], 20, 1);
    game.addCardToZone(0, 'Island', 'battlefield', true);
    game.addCardToZone(0, card, 'hand', true);
    finishPuzzlePregame(game, { filler: 'Island' });
    const base = passToFirstMain(game);
    const action = base.decision.actions.find(a => a.kind === 'activate_ability');
    const activation = handActivation(base, { type: 'priority_action', action_index: action.index });
    assert.deepEqual(activation.action_ref, action.action_ref);
    const checkpoint = game.exportPublicAuditCheckpoint();
    const preview = await previewHandPayment({
      async forkRuntimeBranch() {
        const handle = game.createRuntimeSavepoint();
        return {
          dispatch: command => inRuntimeBranch(game, handle, () => game.dispatch(command)),
          release: () => assert.ok(game.releaseRuntimeSavepoint(handle)),
        };
      },
    }, base, activation);
    assert.equal(preview.cancelable, true);
    assert.deepEqual(game.exportPublicAuditCheckpoint(), checkpoint);
    game.setPerspective(1);
    assert.deepEqual(game.uiState().players[0].hand_cards, []);
    game.setPerspective(0);
    const announced = game.dispatch(activation);
    assert.equal(announced.cancelable, false);
    game.setPerspective(1);
    assert.equal(game.uiState().players[0].hand_cards[0].name, card);
    game.setPerspective(0);
    const { plan_id, request_hash } = preview.mana_payment;
    const confirm = { type: 'mana_payment', response: { action: 'confirm', plan_id, request_hash } };
    for (const stale of [preview, { ...announced, mana_payment: { ...announced.mana_payment, plan_id: 'stale' } }]) {
      await finishHandPayment(stale, preview.__handPayment, confirm, () => assert.fail('unaccepted or changed plan'));
    }
    const paid = await finishHandPayment(announced, preview.__handPayment, confirm, command => game.dispatch(command));
    assert.equal(paid.stack_size, 1);
    assert.equal(paid.players[0].graveyard_cards[0].name, card);
    assert.equal(paid.cancelable, false);
  } finally { game.free(); }
});
