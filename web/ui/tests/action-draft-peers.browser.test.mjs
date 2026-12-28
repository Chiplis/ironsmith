import {
  assert, chromium, freePort, startPeerServer, closePeerServer, startHarnessServer,
  startFullUiPeerMatch, fullUiSnapshot, waitForFullUiPair, assertNoPageErrors,
  assertNoFullUiSyncFailuresWithDebug, test,
} from './peerjs-resync-harness.js';

// Everything a peer could learn an action from, by its name on the wire.
const ACTION_TRAFFIC = /provisional_action|apply_action|trusted_command|action_intent|crypto_material_request|ziffle_reveal/;

// `live` is what the player sees; `agreed` is the match every seat shares.
const live = page => page.evaluate(() => window.__ironsmithE2E.visibleState());
const agreed = page => page.evaluate(() => {
  const state = window.__ironsmithE2E.visibleState();
  return state.__actionDraft?.base ?? state;
});
const dispatch = (page, command) => page.evaluate(next => window.__ironsmithE2E.dispatch(next), command);
const sent = page => page.evaluate(() => window.__sentText);
const checkpoint = page => page.evaluate(async () => {
  // __perf is the worker's own timing, not part of the game.
  const { __perf, ...state } = await window.__ironsmithE2E.publicCheckpoint();
  return state;
});
const trace = (...parts) => { if (process.env.IRONSMITH_TEST_TRACE) console.log(new Date().toISOString(), ...parts); };
const settle = ms => new Promise(resolve => setTimeout(resolve, ms));

async function until(read, accept, label, timeout = 60000) {
  const end = Date.now() + timeout;
  let value;
  while (Date.now() < end) {
    value = await read();
    if (accept(value)) return value;
    await settle(150);
  }
  throw new Error(`${label}: ${JSON.stringify({ payment: value?.mana_payment, decision: value?.decision,
    battlefield: value?.players?.[0].battlefield.map(card => [card.name, card.tapped, card.count]) })?.slice(0, 2500)}`);
}

async function match(t, securityMode, hostDeckText) {
  const peerPort = await freePort();
  const peerServer = await startPeerServer(peerPort);
  t.after(() => closePeerServer(peerServer));
  const { vite, baseUrl } = await startHarnessServer(peerPort,
    { VITE_PEER_HEARTBEAT_TIMEOUT_MS: '30000' });
  t.after(() => vite.close());
  const browser = await chromium.launch();
  t.after(() => browser.close());
  const contexts = [];
  for (let seat = 0; seat < 2; seat++) {
    const context = await browser.newContext({ viewport: { width: 1600, height: 1000 }, reducedMotion: 'reduce' });
    await context.route('**/lobbies', route => route.fulfill({ contentType: 'application/json', body: '{"lobbies":[]}',
      headers: { 'Access-Control-Allow-Origin': '*' } }));
    await context.addInitScript(() => {
      window.__sentText = '';
      const { send } = RTCDataChannel.prototype;
      RTCDataChannel.prototype.send = function (data) {
        const bytes = typeof data === 'string' ? new TextEncoder().encode(data) : new Uint8Array(data.buffer ?? data);
        window.__sentText += new TextDecoder('latin1').decode(bytes);
        return send.call(this, data);
      };
    });
    contexts.push(context);
  }
  const { hostPage: host, guestPage: guest } = await startFullUiPeerMatch({ baseUrl,
    hostContext: contexts[0], guestContext: contexts[1], securityMode, hostDeckText, guestDeckText: '60 Island' });
  assert.equal((await fullUiSnapshot(host)).multiplayer.securityMode, securityMode);
  // Full control: only the test decides when the host passes.
  await until(() => host.evaluate(() => {
    const button = document.querySelector('.player-full-control');
    if (button?.getAttribute('aria-pressed') === 'false') button.click();
    return button?.getAttribute('aria-pressed') === 'true';
  }), Boolean, 'full control');
  return { host, guest };
}

const clicked = new WeakMap();
async function passFor({ host, guest }) {
  for (const [seat, page] of [host, guest].entries()) {
    const own = await live(page);
    trace(seat, own.turn_number, own.step ?? own.phase, own.decision?.player, own.decision?.kind);
    if (own.decision?.player !== seat) continue;
    // One click per decision: a second one could land on whatever comes next.
    const { multiplayer: { lastAppliedSequence, submittingAction } } = await fullUiSnapshot(page);
    const key = [lastAppliedSequence, own.decision.kind, own.turn_number, own.step].join();
    const last = clicked.get(page);
    if (submittingAction || last?.key === key && Date.now() - last.at < 5000) continue;
    clicked.set(page, { key, at: Date.now() });
    if (own.decision.kind === 'select_objects') {
      const { min = 0, candidates } = own.decision;
      await dispatch(page, { type: 'select_objects', object_ids: candidates.filter(card => card.legal !== false)
        .slice(0, min).map(card => card.id) }).catch(() => {});
    } else if (own.decision.kind === 'attackers') {
      await dispatch(page, { type: 'declare_attackers', declarations: [] }).catch(() => {});
    } else if (own.decision.kind === 'blockers') {
      await dispatch(page, { type: 'declare_blockers', declarations: [] }).catch(() => {});
    } else if (own.decision.kind === 'priority') {
      const action = ['keep_opening_hand', 'continue_pregame', 'begin_game', 'pass_priority']
        .map(kind => own.decision.actions.find(entry => entry.kind === kind)).find(Boolean);
      if (action) await dispatch(page, { type: 'priority_action', action_ref: action.action_ref }).catch(() => {});
    }
  }
}

// Keep both hands and pass until the host may act in an empty main phase.
async function hostMainPhase({ host, guest }) {
  const end = Date.now() + 90000;
  while (Date.now() < end) {
    const state = await live(host);
    if (state.decision?.kind === 'priority' && state.decision.player === 0 && state.active_player === 0
      && /main/i.test(`${state.phase} ${state.step}`) && state.stack_size === 0
      && !state.decision.actions.some(action => action.kind === 'keep_opening_hand')) return state;
    await passFor({ host, guest });
    await settle(250);
  }
  const seen = await Promise.all([host, guest].map(async page => {
    const { decision, phase, step, turn_number: turn, active_player: active } = await live(page);
    const { status, multiplayer } = await fullUiSnapshot(page);
    return { phase, step, turn, active, player: decision?.player, kind: decision?.kind, prompt: JSON.stringify(decision).slice(0, 400),
      actions: decision?.actions?.map(action => action.kind), status, head: multiplayer.lastAppliedSequence };
  }));
  throw new Error(`never reached the host's main phase: ${JSON.stringify(seen)}`);
}

// Play lands and take turns until the host has what a scenario needs.
async function hostTurnWith(pair, ready) {
  // The host may be asked something else before it can act, so count time.
  for (const end = Date.now() + 150000; Date.now() < end;) {
    let state = await hostMainPhase(pair);
    const land = offered(state, 'play_land');
    if (land) {
      await act(pair.host, { type: 'priority_action', action_ref: land.action_ref },
        next => !next.decision?.actions?.some(action => action.kind === 'play_land'), 'land played');
      await synced(pair, 'land played');
      state = await hostMainPhase(pair);
    }
    // Whether an action can be paid for is worked out after priority arrives.
    state = await until(() => live(pair.host), next => next.decision?.kind !== 'priority'
      || next.decision.analysis_complete !== false, 'priority analysis', 20000);
    if (state.decision?.kind !== 'priority') continue;
    if (ready(state)) return state;
    trace('offered', state.turn_number, state.decision.actions.map(action =>
      `${action.label}|${action.payment_proven}|${action.action_ref.casting_method?.kind ?? ''}`).join('; '),
      '| hand:', JSON.stringify(state.players[0].hand_cards?.map(card => card.name)));
    await dispatch(pair.host, { type: 'priority_action', action_ref: offered(state, 'pass_priority').action_ref });
    await until(async () => { await passFor(pair); return live(pair.host); },
      next => next.turn_number !== state.turn_number, 'the turn ends', 60000);
  }
  throw new Error('the needed cards never came up');
}

const synced = ({ host, guest }, label) => waitForFullUiPair(host, guest, (a, b) =>
  a.multiplayer.lastAppliedSequence === b.multiplayer.lastAppliedSequence
  && !a.multiplayer.pendingVerification && !b.multiplayer.pendingVerification
  && !a.multiplayer.submittingAction && !b.multiplayer.submittingAction, label, 60000);

const offered = (state, kind, name) => state.decision.actions.find(action =>
  action.kind === kind && (!name || action.label.includes(name)));

// The UI ignores input aimed at a state it has not rendered yet: click again.
async function act(page, command, done, label) {
  return until(async () => {
    const state = await live(page);
    if (done(state)) return state;
    await dispatch(page, command);
    return live(page);
  }, done, label, 20000);
}

// The UI may answer questions of its own first, such as a Splice offer when
// the hand holds nothing to splice.
async function start(page, action, prompt = 'mana_payment') {
  await act(page, { type: 'priority_action', action_ref: action.action_ref },
    state => state.decision?.kind !== 'priority', `${action.label} starts`);
  return until(() => live(page), state => state.decision?.kind === prompt, `${action.label}: ${prompt}`, 20000);
}

const aim = page => act(page, { type: 'select_targets', targets: [{ kind: 'player', player: 1 }] },
  state => state.decision?.kind === 'mana_payment', 'payment');

async function pay(page) {
  const state = await until(() => live(page), next => next.decision?.kind === 'mana_payment'
    && next.mana_payment?.can_confirm, 'a payable plan');
  await act(page, { type: 'mana_payment', response: { action: 'confirm',
    plan_id: state.mana_payment.plan_id, request_hash: state.mana_payment.request_hash } },
  next => next.decision?.kind !== 'mana_payment', 'paid');
}

// Run `act` on the host and prove that the guest cannot tell it happened.
async function unseen(pair, label, act) {
  trace(label);
  const { host, guest } = pair;
  await synced(pair, `${label}: settled before`);
  const before = await fullUiSnapshot(guest);
  const unchanged = await checkpoint(guest);
  await host.evaluate(() => { window.__sentText = ''; });
  await act();
  await settle(1200);
  assert.doesNotMatch(await sent(host), ACTION_TRAFFIC, `${label}: nothing about it is sent`);
  assert.equal((await fullUiSnapshot(guest)).multiplayer.lastAppliedSequence, before.multiplayer.lastAppliedSequence, label);
  assert.deepEqual(await checkpoint(guest), unchanged, `${label}: guest state`);
  for (const [page, whose] of [[host, 'host'], [guest, 'guest']]) {
    const match = await agreed(page);
    assert.equal(match.decision?.kind, 'priority', `${label}: the ${whose}'s match is still at priority`);
    assert.equal(match.stack_size, 0);
  }
  assert.equal((await live(guest)).decision?.kind, 'priority', label);
}

async function cancel(page) {
  return until(async () => {
    const state = await live(page);
    if (state.decision?.kind === 'priority') return state;
    await page.evaluate(() => window.__ironsmithE2E.cancelDecision());
    return live(page);
  }, state => state.decision?.kind === 'priority', 'cancelled', 20000);
}

for (const securityMode of ['verified', 'trusted']) {
  test(`${securityMode}: a spell or special action stays private until it is paid`, { timeout: 480000 }, async t => {
    const pair = await match(t, securityMode, ['28 Mountain', ...['Demon Bolt', 'Crush the Weak', 'Dual Strike',
      'Dwarven Reinforcements', 'Doomskar Titan', 'Lightning Bolt', 'Shock', 'Lava Spike'].map(name => `4 ${name}`)].join('\n'));
    const { host, guest } = pair;
    const burn = state => ['Lightning Bolt', 'Shock', 'Lava Spike'].map(name => offered(state, 'cast_spell', name)).find(Boolean);
    const state = await hostTurnWith(pair, next => offered(next, 'special_action') && burn(next)
      && next.players[0].battlefield.length > 0);

    await unseen(pair, 'unaffordable foretell', async () => {
      const prompt = await start(host, offered(state, 'special_action'));
      assert.equal(prompt.cancelable, true);
    });
    await unseen(pair, 'cancelled foretell', () => cancel(host));

    const spell = burn(await live(host));
    await unseen(pair, 'a spell up to its payment', async () => {
      await start(host, spell, 'targets');
      await aim(host);
    });
    await unseen(pair, 'cancelled spell', () => cancel(host));
    await start(host, burn(await live(host)), 'targets');
    await aim(host);
    await pay(host);
    for (const page of [host, guest]) await until(() => live(page), next => next.stack_size === 1, 'on both stacks');
    await synced(pair, 'spell agreed');
    assert.deepEqual(await checkpoint(guest),
      await checkpoint(host));
    await assertNoFullUiSyncFailuresWithDebug('private actions must not desync', host, guest);
    assertNoPageErrors(host, guest);
  });

  test(`${securityMode}: abilities and turning a card face up stay private until paid`, { timeout: 480000 }, async t => {
    const morphs = ['Battering Craghorn', 'Skirk Marauder', 'Skirk Commando', 'Fortune Thief',
      'Snapping Thragg', 'Charging Slateback', 'Goblin Taskmaster'];
    const pair = await match(t, securityMode, ['24 Mountain', ...[...morphs, 'Forgotten Cave', 'Smoldering Crater'].map(name => `4 ${name}`)].join('\n'));
    const { host, guest } = pair;
    const faceDown = state => state.decision.actions.find(action => action.kind === 'cast_spell'
      && action.payment_proven !== false && JSON.stringify(action.action_ref).includes('face_down'));
    let state = await hostTurnWith(pair, faceDown);

    const cycle = offered(state, 'activate_ability');
    if (cycle) {
      await unseen(pair, 'cycling up to its payment', () => start(host, cycle));
      await unseen(pair, 'cancelled cycling', () => cancel(host));
    }
    await start(host, faceDown(await live(host)));
    await pay(host);
    await synced(pair, 'face-down spell cast');
    state = await hostMainPhase(pair);
    const reveal = offered(state, 'turn_face_up');
    assert.ok(reveal, 'the face-down creature can be turned up without the mana for it');

    await unseen(pair, 'turning up to its payment', async () => {
      const prompt = await start(host, reveal);
      assert.equal(prompt.cancelable, true, 'nobody has seen the card yet');
    });
    await unseen(pair, 'cancelled turn-up', () => cancel(host));
    const publicly = next => morphs.some(name => JSON.stringify(next.players[0].battlefield).includes(name));
    assert.ok(!publicly(await live(guest)));

    // Paying for it is what reveals it.
    await hostTurnWith(pair, next => offered(next, 'turn_face_up')?.payment_proven);
    await start(host, offered(await live(host), 'turn_face_up'));
    await pay(host);
    for (const page of [host, guest]) await until(() => live(page), publicly, 'revealed once paid');
    await synced(pair, 'turn-up agreed');
    assert.deepEqual(await checkpoint(guest),
      await checkpoint(host));
    await assertNoFullUiSyncFailuresWithDebug('private abilities must not desync', host, guest);
    assertNoPageErrors(host, guest);
  });
}
