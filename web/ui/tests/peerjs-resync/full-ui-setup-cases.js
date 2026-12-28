import {
  assert,
  assertNoFullUiSyncFailures,
  assertNoPageErrors,
  castFromHand,
  chromium,
  clickAnyFullUiProgressAction,
  closePeerServer,
  consultForMissingCard,
  freePort,
  FULL_UI_RECONNECT_DISCONNECT_MS,
  handNames,
  offeredAction,
  onBattlefield,
  openFullUiPage,
  priorityCommand,
  selectObjects,
  sleep,
  startFullUiPeerMatch,
  startHarnessServer,
  startPeerServer,
  test,
  waitForFullUiPair,
  waitForFullUiSnapshot,
  waitForFullUiSync,
  waitForNamedVisibleHand,
  withFullUiMatch,
  withTimeout,
} from "../peerjs-resync-harness.js";

test("full UI PeerJS 60-Mountain match lets both players play hidden-deck lands without opening mismatch", { timeout: 2700000 }, async () => {
  await withFullUiMatch({ hostDeckText: "60 Mountain", guestDeckText: "60 Mountain" }, async match => {
    const { views } = await match.playUntil("both players play a Mountain", ({ state, seat, views }) => {
      if (views.every(view => [0, 1].every(player => onBattlefield(view.state, player, "Mountain") === 1))) return true;
      const land = !onBattlefield(state, seat, "Mountain") && offeredAction(state, "play_land", "Mountain");
      return land ? priorityCommand(land) : undefined;
    });
    for (const { state } of views) assert.ok(state.players.every(player => player.battlefield.every(card => card.name === "Mountain")));
  });
});

test("full UI PeerJS real WASM game resumes after 15s reconnects and host takeover", { timeout: 420000 }, async () => {
  const peerPort = await freePort();
  const peerServer = await startPeerServer(peerPort);
  const { vite, baseUrl } = await startHarnessServer(peerPort);
  const browser = await chromium.launch();
  const hostContext = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
  const guestContext = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
  let hostPage = null;
  let guestPage = null;

  try {
    const started = await startFullUiPeerMatch({
      baseUrl,
      hostContext,
      guestContext,
      hostDeckText: "60 Mountain",
      guestDeckText: "60 Mountain",
      hostName: "Host",
      guestName: "Guest",
      hostLabel: "host-real-reconnect-ui",
      guestLabel: "guest-real-reconnect-ui",
    });
    hostPage = started.hostPage;
    guestPage = started.guestPage;
    const { lobbyCode, hostDeck, guestDeck } = started;

    const initialMatch = await waitForFullUiSync(
      hostPage,
      guestPage,
      "clients should be synced before disconnect checks",
      120000,
    );

    await guestPage.close();
    guestPage = null;
    const guestDisconnectedAt = Date.now();
    await sleep(FULL_UI_RECONNECT_DISCONNECT_MS);
    assert.ok(Date.now() - guestDisconnectedAt >= 15000, "guest should remain disconnected for at least 15 seconds");
    await waitForFullUiSnapshot(
      hostPage,
      (snap) => snap.multiplayer.role === "host"
        && snap.multiplayer.players.some((player) => Number(player.index) === 1 && player.connected === false),
      "host should mark the guest offline during the 15 second disconnect",
      30000,
    );

    guestPage = await openFullUiPage(
      guestContext,
      `${baseUrl}/?lobby=${encodeURIComponent(lobbyCode)}&name=Guest&deck=${guestDeck}`,
      "guest-real-reconnect-ui-2",
    );
    await waitForFullUiSnapshot(
      guestPage,
      (snap) => snap.multiplayer.matchStarted
        && snap.multiplayer.role === "client"
        && snap.multiplayer.localPlayerIndex === 1
        && Number(snap.multiplayer.lastAppliedSequence) >= Number(initialMatch.guest.multiplayer.lastAppliedSequence),
      "guest should reconnect after 15 seconds and resume the real WASM match",
      120000,
    );
    const afterGuestReconnect = await waitForFullUiSync(
      hostPage,
      guestPage,
      "guest reconnect should converge with the host",
      120000,
    );

    await hostPage.close();
    hostPage = null;
    const hostDisconnectedAt = Date.now();
    await sleep(FULL_UI_RECONNECT_DISCONNECT_MS);
    assert.ok(Date.now() - hostDisconnectedAt >= 15000, "host should remain disconnected for at least 15 seconds");
    const promotedGuest = await waitForFullUiSnapshot(
      guestPage,
      (snap) => snap.multiplayer.role === "host"
        && snap.multiplayer.localPlayerIndex === 1
        && snap.multiplayer.localPeerId === lobbyCode
        && snap.multiplayer.hostPeerId === lobbyCode,
      "guest should take over as host after the original host disconnects",
      60000,
    );
    assert.equal(promotedGuest.multiplayer.players.find((player) => Number(player.index) === 0)?.connected, false);

    hostPage = await openFullUiPage(
      hostContext,
      `${baseUrl}/?lobby=${encodeURIComponent(lobbyCode)}&name=Host&deck=${hostDeck}`,
      "host-real-reconnect-ui-2",
    );
    await waitForFullUiSnapshot(
      hostPage,
      (snap) => snap.multiplayer.matchStarted
        && snap.multiplayer.role === "client"
        && snap.multiplayer.localPlayerIndex === 0
        && Number(snap.multiplayer.lastAppliedSequence) >= Number(afterGuestReconnect.host.multiplayer.lastAppliedSequence),
      "original host should reconnect to the promoted guest host",
      120000,
    );
    const afterHostReconnect = await waitForFullUiPair(
      hostPage,
      guestPage,
      (host, guest) => host?.multiplayer?.matchStarted
        && guest?.multiplayer?.matchStarted
        && Number(host?.multiplayer?.lastAppliedSequence) === Number(guest?.multiplayer?.lastAppliedSequence)
        && host.multiplayer.role === "client"
        && guest.multiplayer.role === "host"
        && host.multiplayer.players.some((player) =>
          Number(player.index) === 1
          && String(player.routePeerId || player.currentPeerId || player.peerId || "") === lobbyCode
        ),
      "original host reconnect should converge with promoted host routing",
      120000,
    );
    assert.equal(afterHostReconnect.guest.multiplayer.role, "host");
    assert.equal(afterHostReconnect.host.multiplayer.role, "client");
    const hostViewPromotedHost = afterHostReconnect.host.multiplayer.players.find(
      (player) => Number(player.index) === 1
    );
    assert.equal(
      hostViewPromotedHost?.routePeerId || hostViewPromotedHost?.currentPeerId || hostViewPromotedHost?.peerId,
      lobbyCode,
      "reconnected original host should route ziffle requests for the promoted host through the live host peer",
    );
    const reconnectedHostHand = await waitForNamedVisibleHand(
      hostPage,
      "original host should see named hand cards after reconnecting to the promoted host",
      120000,
      (snap) => snap?.multiplayer?.matchStarted
        && snap.multiplayer.role === "client"
        && Number(snap.multiplayer.localPlayerIndex) === 0
        && Number(snap.state?.perspective) === 0,
    );
    assert.equal(
      reconnectedHostHand.filter((name) => /^Hidden Card$/i.test(name)).length,
      0,
      `expected original host hand to be revealed after reconnect: ${JSON.stringify(reconnectedHostHand)}`
    );

    const beforeResumeSequence = Number(afterHostReconnect.host.multiplayer.lastAppliedSequence || 0);
    const beforeResumeSnapshot = Number(afterHostReconnect.host.state.snapshot_id || 0);
    await clickAnyFullUiProgressAction([hostPage, guestPage], "post takeover resume action", 120000);
    const afterResume = await waitForFullUiPair(
      hostPage,
      guestPage,
      (host, guest) => Number(host.multiplayer.lastAppliedSequence) === Number(guest.multiplayer.lastAppliedSequence)
        && (
          Number(host.multiplayer.lastAppliedSequence || 0) > beforeResumeSequence
          || Number(host.state.snapshot_id || 0) > beforeResumeSnapshot
        ),
      "match should accept another real action after host takeover and reconnect",
      120000,
    );
    assert.ok(
      Number(afterResume.host.multiplayer.lastAppliedSequence || 0) > beforeResumeSequence
        || Number(afterResume.host.state.snapshot_id || 0) > beforeResumeSnapshot,
      "expected the real WASM game to advance after host takeover reconnect",
    );

    await assertNoFullUiSyncFailures(hostPage, guestPage);
    assertNoPageErrors(hostPage, guestPage);
  } finally {
    await withTimeout(Promise.allSettled([
      hostContext.close(),
      guestContext.close(),
      browser.close(),
    ]), 10000);
    await withTimeout(vite.close(), 10000);
    await closePeerServer(peerServer);
  }
});

// Every mulligan checks that the seat sees its whole redrawn hand by name, and
// that both seats keep agreeing while the cards go to the bottom.
for (const [title, taken] of [
  ["Mulligan redraw stays synced", [1, 0]],
  ["guest Mulligan redraw stays synced", [0, 1]],
  ["repeated host Mulligans stay synced", [4, 0]],
  ["both players Mulligan then host remulligans stays synced", [2, 1]],
]) {
  test(`full UI PeerJS ${title}`, { timeout: 2700000 }, async () => {
    const deck = "30 Swamp\n30 Island";
    await withFullUiMatch({ hostDeckText: deck, guestDeckText: deck, actor: taken[0] ? 0 : 1,
      hands: taken.map(least => ({ least })) }, async match => {
      assert.deepEqual(match.mulligans, taken);
      const { views } = await match.playUntil("the game begins", ({ state }) => state.turn_number >= 1
        && state.decision.kind === "priority" && Boolean(offeredAction(state, "pass_priority")));
      for (const [viewer, { state }] of views.entries()) {
        assert.deepEqual(state.players.map(player => player.hand_size), taken.map(count => 7 - count), `seat ${viewer} sees the hand sizes`);
        assert.deepEqual(state.players.map(player => player.library_size), taken.map(count => 53 + count));
        assert.ok(handNames(state).every(name => /^(Swamp|Island)$/.test(name)), `seat ${viewer} still knows its hand`);
      }
    });
  });
}

const CAVERNS = "Gemstone Caverns";
const CAVERNS_DECK = `4 ${CAVERNS}\n56 Wastes`;

/** The guest, playing second, begins the game with Gemstone Caverns. */
async function beginWithCaverns(match) {
  let begun = false;
  await match.playUntil("the guest begins with Gemstone Caverns", ({ state, seat, views }) => {
    const { decision } = state;
    if (seat === 1 && decision.kind === "select_objects" && /exile for Gemstone Caverns/i.test(decision.description)) {
      const cards = decision.candidates.filter(card => card.legal !== false);
      assert.ok(cards.every(card => card.name !== "Hidden Card"));
      const spare = cards.find(card => card.name !== CAVERNS);
      assert.ok(spare, "a spare card can be exiled");
      begun = true;
      return selectObjects([spare]);
    }
    if (begun && views.every(view => onBattlefield(view.state, 1, CAVERNS) === 1)) return true;
    const begin = seat === 1 && !begun && decision.kind === "priority"
      && decision.actions.find(action => /begin with Gemstone Caverns/i.test(action.label));
    return begin ? priorityCommand(begin) : undefined;
  });
  const { views } = await match.settled();
  for (const { state } of views) {
    assert.deepEqual(state.players[1].exile_cards.map(card => card.name), ["Wastes"]);
    assert.equal(state.players[1].hand_size, 7 - match.mulligans[1] - 2);
  }
}

test("full UI PeerJS Gemstone Caverns pregame action stays synced", { timeout: 2700000 }, async () => {
  // Two Caverns in one hand of a legal deck needs a chosen deal.
  await withFullUiMatch({ seed: 8, hostDeckText: "60 Mountain", guestDeckText: CAVERNS_DECK, actor: 1, startingSeat: 0,
    hands: [{}, { cards: [CAVERNS, CAVERNS] }] }, async match => {
    let kept = false;
    let begun = 0;
    const { views } = await match.playUntil("two pregame Caverns meet the legend rule", ({ state, seat, views }) => {
      const { decision } = state;
      if (kept && views.every(view => onBattlefield(view.state, 1, CAVERNS) === 1 && view.state.decision.kind === "priority")) return true;
      if (seat !== 1) return undefined;
      if (decision.kind === "select_objects") {
        const legend = /legend rule/i.test(decision.description);
        assert.ok(legend || /exile for Gemstone Caverns/i.test(decision.description), decision.description);
        if (legend) { assert.equal(begun, 2); kept = true; } else begun += 1;
        const choice = decision.candidates.find(card => card.legal !== false && (card.name === CAVERNS) === legend);
        assert.ok(choice, JSON.stringify(decision.candidates));
        return selectObjects([choice]);
      }
      const begin = decision.kind === "priority" && decision.actions.find(action => /begin with Gemstone Caverns/i.test(action.label));
      return begin ? priorityCommand(begin) : undefined;
    });
    for (const { state } of views) {
      assert.deepEqual(state.players[1].exile_cards.flatMap(card => Array(card.count || 1).fill(card.name)), ["Wastes", "Wastes"]);
      assert.equal(state.players[1].graveyard_size, 1, "the other Caverns went to the graveyard");
    }
  });
});

test("full UI PeerJS Gemstone Caverns after guest mulligans publishes its opening", { timeout: 2700000 }, async () => {
  await withFullUiMatch({ hostDeckText: "60 Mountain", guestDeckText: CAVERNS_DECK, actor: 1, startingSeat: 0,
    hands: [{}, { cards: [CAVERNS], least: 2, most: 5 }] }, match => beginWithCaverns(match));
});

test("full UI PeerJS Gemstone Caverns after both players mulligan remaps pregame source", { timeout: 2700000 }, async () => {
  await withFullUiMatch({ hostDeckText: "4 Demonic Consultation\n56 Swamp", guestDeckText: CAVERNS_DECK, startingSeat: 0,
    hands: [{ cards: ["Swamp", "Demonic Consultation"], least: 1, most: 5 }, { cards: [CAVERNS], least: 1, most: 5 }] }, async match => {
    await beginWithCaverns(match);
    await castFromHand(match, 0, "Demonic Consultation");
    const { views } = await match.settled();
    for (const { state } of views) assert.equal(onBattlefield(state, 0, "Swamp"), 1);
    await consultForMissingCard(match, 0);
  });
});
