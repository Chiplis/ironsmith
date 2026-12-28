import {
  assert,
  castFromHand,
  chromium,
  closePeerServer,
  consultForMissingCard,
  develop,
  freePort,
  fs,
  fullUiSnapshot,
  handNames,
  offeredAction,
  onBattlefield,
  path,
  priorityCommand,
  resolved,
  selectObjects,
  shownOpponentHand,
  shownZoneCards,
  startFullUiPeerMatch,
  startHarnessServer,
  startPeerServer,
  submitFullUiMultiplayerCommand,
  targetPlayer,
  test,
  UI_ROOT,
  visibleBodyText,
  waitForFullUiSequenceAdvance,
  waitForVisibleBodyText,
  withFullUiMatch,
} from "../peerjs-resync-harness.js";

const CONSULTATION = { deck: "4 Demonic Consultation\n56 Swamp", hand: { cards: ["Swamp", "Demonic Consultation"] } };
const MOUNTAINS = "60 Mountain";

const boardCard = (state, seat, name) => (state.players[seat].battlefield || []).find(card => card.name === name);

for (const [actor, role] of ["", "guest "].entries()) {
  test(`full UI PeerJS ${role}casting Demonic Consultation after playing Swamp keeps hidden openings synced`, { timeout: 2700000 }, async () => {
    const decks = [CONSULTATION.deck, MOUNTAINS], hands = [CONSULTATION.hand, {}];
    if (actor) { decks.reverse(); hands.reverse(); }
    await withFullUiMatch({ hostDeckText: decks[0], guestDeckText: decks[1], hands, actor }, async match => {
      await castFromHand(match, actor, "Demonic Consultation");
      const { views } = await match.settled();
      for (const { state } of views) assert.equal(onBattlefield(state, actor, "Swamp"), 1);
    });
  });
}

test("full UI PeerJS guest Demonic Consultation missing name exiles the library without desync", { timeout: 2700000 }, async () => {
  await withFullUiMatch({ hostDeckText: MOUNTAINS, guestDeckText: CONSULTATION.deck, hands: [{}, CONSULTATION.hand], actor: 1 }, async match => {
    await castFromHand(match, 1, "Demonic Consultation");
    await consultForMissingCard(match, 1);
  });
});

test("full UI PeerJS host Demonic Consultation missing name after mulligan keeps ziffle openings linked", { timeout: 2700000 }, async () => {
  await withFullUiMatch({ hostDeckText: CONSULTATION.deck, guestDeckText: MOUNTAINS,
    hands: [{ ...CONSULTATION.hand, least: 1, most: 3 }] }, async match => {
    assert.ok(match.mulligans[0] >= 1);
    await castFromHand(match, 0, "Demonic Consultation");
    await consultForMissingCard(match, 0);
  });
});

test("full UI PeerJS Selvala after host mulligans reveals ziffle libraries without desync", { timeout: 2700000 }, async () => {
  const SELVALA = "Selvala, Explorer Returned";
  const deck = `4 ${SELVALA}\n28 Forest\n28 Plains`;
  const screenshots = path.join(UI_ROOT, "test-results", "selvala-mulligan-e2e");
  fs.rmSync(screenshots, { recursive: true, force: true });
  fs.mkdirSync(screenshots, { recursive: true });
  await withFullUiMatch({ hostDeckText: deck, guestDeckText: deck,
    hands: [{ cards: [SELVALA, "Forest", "Plains"], least: 2, most: 4 }] }, async match => {
    const capture = step => Promise.all(match.pages.map((page, seat) =>
      page.screenshot({ path: path.join(screenshots, `${step}-p${seat + 1}.png`) })));
    assert.ok(match.mulligans[0] >= 2);
    await match.playUntil("Selvala resolves", now => onBattlefield(now.state, 0, SELVALA) === 1 || develop(now, 0, SELVALA));
    await capture("selvala-on-battlefield");

    let before = null;
    const { views } = await match.playUntil("parley resolves", now => {
      const { state, seat } = now;
      if (before && resolved(now)) return true;
      const selvala = boardCard(state, 0, SELVALA);
      const parley = !before && selvala && seat === 0 && offeredAction(state, "activate_ability", SELVALA);
      if (!parley) return before ? undefined : develop(now, 0, SELVALA);
      before = state.players.map(player => player.library_size);
      return priorityCommand(parley);
    });
    // Parley reveals the top card of both libraries, then each player draws it.
    const revealed = views.map(({ state }) => (state.viewed_cards?.cards || []).map(card => card.name));
    assert.equal(revealed[0].length, 2, "both top cards are revealed");
    assert.deepEqual(revealed[1], revealed[0], "both seats see the same reveal");
    assert.ok(revealed[0].every(name => [SELVALA, "Forest", "Plains"].includes(name)), `real cards are revealed: ${revealed[0]}`);
    for (const [seat, { state }] of views.entries()) {
      assert.equal(state.viewed_cards.visibility, "public");
      assert.deepEqual(state.players.map(player => player.library_size), before.map(size => size - 1));
      const shown = await shownOpponentHand(match.pages[seat], seat);
      assert.ok(shown.length === 1 && revealed[0].includes(shown[0]),
        `seat ${seat} sees the card its opponent revealed and drew: ${shown}`);
    }
    await capture("after-parley");
  });
});

test("full UI Verified peers start with sealed decks and keep an opening hand", { timeout: 360000 }, async () => {
  const peerPort = await freePort();
  const peerServer = await startPeerServer(peerPort);
  const { vite, baseUrl } = await startHarnessServer(peerPort, {
    VITE_PEER_HEARTBEAT_INTERVAL_MS: "3000",
    VITE_PEER_HEARTBEAT_TIMEOUT_MS: "45000",
  });
  const browser = await chromium.launch();
  try {
    const hostContext = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
    const guestContext = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
    const { hostPage, guestPage } = await startFullUiPeerMatch({
      baseUrl, hostContext, guestContext, securityMode: "verified",
      hostDeckText: "52 Island\n4 Mystical Tutor\n4 Opt", guestDeckText: "60 Mountain",
    });
    const pages = [hostPage, guestPage];
    const snapshots = await Promise.all(pages.map(page => fullUiSnapshot(page)));
    for (const snapshot of snapshots) {
      assert.equal(snapshot.multiplayer.securityMode, "verified");
      assert.equal(snapshot.multiplayer.matchStarted, true);
    }
    const seat = snapshots[0].state.decision.player;
    const keep = snapshots[seat].state.decisionActions.find(action => action.action_ref.kind === "keep_opening_hand");
    assert.ok(keep, "the starting player may keep the opening hand");
    await submitFullUiMultiplayerCommand(pages[seat], {
      type: "priority_action", action_ref: keep.action_ref,
    }, "Keep opening hand", { timeoutMs: 150000, routeRetryAttempts: 1 });
    await waitForFullUiSequenceAdvance(hostPage, guestPage, snapshots[0].multiplayer.lastAppliedSequence,
      "both verified peers apply the opening-hand choice");
  } finally {
    await browser.close();
    await vite.close();
    await closePeerServer(peerServer);
  }
});

test("full UI PeerJS Mystical Tutor resolves into a searchable hidden library choice", { timeout: 2700000 }, async () => {
  const TUTOR = "Mystical Tutor";
  await withFullUiMatch({ seed: 2, hostDeckText: `52 Island\n4 ${TUTOR}\n4 Opt`, guestDeckText: MOUNTAINS,
    hands: [{ cards: [TUTOR, "Island"] }] }, async match => {
    await castFromHand(match, 0, TUTOR);
    let found = null;
    const { views } = await match.playUntil(`${TUTOR} resolves`, now => {
      const { state: { decision }, seat, views } = now;
      if (found && resolved(now)) return true;
      if (decision.kind !== "select_objects" || found) return undefined;
      assert.equal(seat, 0);
      assert.match([decision.description, decision.reason, decision.source_name].join(" "), /search|Mystical Tutor/i);
      found = decision.candidates.find(card => card.legal !== false && [TUTOR, "Opt"].includes(card.name));
      assert.ok(found, `the searcher sees an eligible instant: ${JSON.stringify(decision)}`);
      assert.deepEqual(views[1].state.decision.candidates || [], [], "the guest cannot count or identify the matches");
      return selectObjects([found]);
    });
    for (const { state } of views) assert.equal(state.players[0].graveyard_size, 1, "both seats see Mystical Tutor resolved");
  });
});

const PROBE = { seed: 15, hostDeckText: "4 Gitaxian Probe\n56 Island", guestDeckText: MOUNTAINS };

test("full UI PeerJS Gitaxian Probe shows the targeted player's hand to the caster", { timeout: 2700000 }, async () => {
  await withFullUiMatch({ ...PROBE, hands: [{ cards: ["Gitaxian Probe", "Island"] }] }, async match => {
    await castFromHand(match, 0, "Gitaxian Probe");
    const theirs = handNames((await match.settled()).views[1].state);
    const { views } = await match.playUntil("Gitaxian Probe resolves", now => resolved(now) || undefined);
    assert.equal(views[1].state.players[0].graveyard_size, 1);
    const seen = views[0].state.viewed_cards;
    assert.equal(seen?.visibility, "private");
    assert.deepEqual(seen.cards.map(card => card.name).sort(), theirs.sort(), "the caster sees exactly the cards in that hand");
    assert.deepEqual((await shownOpponentHand(match.pages[0], 0)).sort(), theirs, "and the page shows them face up");
    assert.deepEqual(await shownOpponentHand(match.pages[1], 1), [], "nobody else's hand is shown");
  });
});

test("full UI PeerJS cancelling an in-progress cast stays synced", { timeout: 2700000 }, async () => {
  await withFullUiMatch({ ...PROBE, hands: [{ cards: ["Gitaxian Probe", "Island"] }] }, async match => {
    // The caster is asked for a target before the spell is really cast.
    const casting = await match.playUntil("Gitaxian Probe asks for its target", now =>
      now.seat === 0 && now.state.decision.kind === "targets" || develop(now, 0, "Gitaxian Probe"));
    const guestBefore = casting.views[1].state;
    // The page ignores a cancel right after the cast began, so press it again
    // for as long as the target is still being asked for.
    await match.pages[0].evaluate(async () => {
      const api = window.__ironsmithE2E;
      for (const end = Date.now() + 60000; api.visibleState().decision?.kind === "targets" && Date.now() < end;) {
        await api.cancelDecision();
        await new Promise(resolve => setTimeout(resolve, 250));
      }
    });
    const { seat, state, views } = await match.settled(casting.keys);
    assert.equal(seat, 0);
    assert.equal(state.decision.kind, "priority");
    for (const view of views) {
      assert.equal(view.state.stack_size, 0, "nothing is on the stack");
      assert.equal(view.state.players[0].hand_size, guestBefore.players[0].hand_size + (guestBefore.stack_size ? 1 : 0));
    }
    assert.ok(handNames(state).includes("Gitaxian Probe"), "the spell is back in hand");
    // The match goes on, and the same spell can be cast for real.
    await castFromHand(match, 0, "Gitaxian Probe");
  });
});

for (const [actor, title] of [
  "Mishra's Bauble shows the targeted player's library top card to its controller",
  "guest Mishra's Bauble shows the host's library top card to its controller",
].entries()) {
  test(`full UI PeerJS ${title}`, { timeout: 2700000 }, async () => {
    const BAUBLE = "Mishra's Bauble", owner = 1 - actor;
    const decks = [`4 ${BAUBLE}\n56 Wastes`, "60 Mountain"], hands = [{ cards: [BAUBLE] }, {}];
    if (actor) { decks.reverse(); hands.reverse(); }
    await withFullUiMatch({ hostDeckText: decks[0], guestDeckText: decks[1], hands, actor }, async match => {
      await match.playUntil("Mishra's Bauble resolves", now =>
        onBattlefield(now.state, actor, BAUBLE) === 1 || develop(now, actor, BAUBLE));
      let aimed = false;
      await match.playUntil("Mishra's Bauble looks at the library", now => {
        const { state, seat } = now;
        if (aimed && resolved(now) && !onBattlefield(state, actor, BAUBLE)) return true;
        if (seat !== actor) return undefined;
        if (state.decision.kind === "targets") { aimed = true; return targetPlayer(owner); }
        const action = !aimed && offeredAction(state, "activate_ability");
        return action ? priorityCommand(action) : undefined;
      });
      assert.deepEqual(await shownZoneCards(match.pages[actor], owner, "library"), ["Mountain, 1 from the top"],
        "the Bauble's controller sees the top card");
      const disclosures = await Promise.all(match.pages.map(async page =>
        (await page.evaluate(() => window.__ironsmithE2E.auditTranscript()))?.privateViewDisclosures || []));
      assert.ok(disclosures[actor].some(entry => Number(entry.owner ?? entry.payload?.owner) === owner
        && Number(entry.viewer ?? entry.payload?.viewer) === actor && JSON.stringify(entry.payload || {}).includes("Mountain")),
      `the viewer holds the disclosure of the card it saw: ${JSON.stringify(disclosures[actor])}`);
      assert.deepEqual(disclosures[owner], [], "the library's owner never learns the card");
    });
  });
}

test("full UI PeerJS guest Claws of Gix sacrificing itself stays synced", { timeout: 2700000 }, async () => {
  const CLAWS = "Claws of Gix";
  await withFullUiMatch({ hostDeckText: MOUNTAINS, guestDeckText: `4 ${CLAWS}\n56 Wastes`,
    hands: [{}, { cards: [CLAWS, "Wastes"] }], actor: 1 }, async match => {
    const { views } = await match.playUntil("Claws of Gix sacrifices itself", now => {
      const { state, seat, views } = now;
      if (views.every(view => view.state.players[1].life === 21)) return true;
      if (seat !== 1) return undefined;
      const claws = boardCard(state, 1, CLAWS);
      if (state.decision.kind === "select_objects" && /sacrifice/i.test(state.decision.description)) {
        const itself = state.decision.candidates.find(card => card.legal !== false && Number(card.id) === Number(claws.id));
        assert.ok(itself, "Claws of Gix can sacrifice itself");
        return selectObjects([itself]);
      }
      const activation = claws && !state.stack_size && offeredAction(state, "activate_ability");
      return activation ? priorityCommand(activation) : develop(now, 1, CLAWS);
    });
    for (const { state } of views) {
      assert.equal(onBattlefield(state, 1, CLAWS), 0);
      assert.equal(state.players[1].graveyard_size, 1);
      assert.equal(state.stack_size, 0);
    }
  });
});

for (const [actor, role] of ["", "guest "].entries()) {
  test(`full UI PeerJS ${role}Urza's Saga chapter III search puts a 0-cost artifact onto the battlefield`, { timeout: 2700000 }, async () => {
    const SAGA = "Urza's Saga", BAUBLE = "Mishra's Bauble";
    const decks = [`4 ${SAGA}\n4 ${BAUBLE}\n4 Mind Stone\n48 Wastes`, MOUNTAINS], hands = [{ cards: [SAGA] }, {}];
    if (actor) { decks.reverse(); hands.reverse(); }
    await withFullUiMatch({ hostDeckText: decks[0], guestDeckText: decks[1], hands, actor }, async match => {
      let found = null;
      const { views } = await match.playUntil("chapter III finds Mishra's Bauble", now => {
        const { state, seat, views } = now;
        if (found && resolved(now) && views.every(view => onBattlefield(view.state, actor, BAUBLE) === 1)) return true;
        const { decision } = state;
        if (seat !== actor) return undefined;
        if (decision.kind === "select_objects" && !decision.private_gate && !/discard/i.test(decision.description)) {
          found = decision.candidates.find(card => card.legal !== false && card.name === BAUBLE);
          assert.ok(found, `the search offers the Bauble by name: ${JSON.stringify(decision)}`);
          return selectObjects([found]);
        }
        const land = !onBattlefield(state, actor, SAGA) && !found && offeredAction(state, "play_land", SAGA);
        return land ? priorityCommand(land) : undefined;
      }, { timeoutMs: 1800000 });
      for (const { state } of views) assert.equal(onBattlefield(state, actor, SAGA), 0, "the finished Saga is sacrificed");
    });
  });
}

test("full UI PeerJS Tainted Pact resolution reveals choices and stays synced", { timeout: 2700000 }, async () => {
  const PACT = "Tainted Pact";
  await withFullUiMatch({ hostDeckText: `4 ${PACT}\n28 Swamp\n28 Snow-Covered Swamp`, guestDeckText: MOUNTAINS,
    hands: [{ cards: [PACT] }] }, async match => {
    await castFromHand(match, 0, PACT);
    // Keep nothing: Tainted Pact goes on until it exiles a name twice.
    const offered = [];
    const { views } = await match.playUntil("Tainted Pact stops at a duplicate", async now => {
      const { state: { decision }, seat } = now;
      if (offered.length && resolved(now)) return true;
      if (decision.kind !== "select_options") return undefined;
      assert.equal(seat, 0);
      const name = JSON.stringify(decision).match(/put ([^"?]+?) into your hand/i)?.[1];
      assert.ok(name && name !== "Hidden Card", `the choice names the card: ${JSON.stringify(decision)}`);
      if (offered.at(-1) !== name) offered.push(name);
      await waitForVisibleBodyText(match.pages[0], new RegExp(`Put ${name} into your hand`, "i"), "the page asks about that card", 30000);
      const no = decision.options.find(option => /^no\b/i.test(option.description));
      assert.ok(no, JSON.stringify(decision.options));
      return { type: "select_options", option_indices: [no.index] };
    });
    assert.equal(new Set(offered).size, offered.length, "every offered card had a new name");
    for (const { state } of views) {
      const exiled = state.players[0].exile_cards.flatMap(card => Array(Math.max(1, Number(card.count) || 1)).fill(card.name));
      assert.equal(exiled.length, offered.length + 1);
      assert.deepEqual([...new Set(exiled)].sort(), [...offered].sort(), "the last exiled card repeats a name");
      assert.equal(state.players[0].graveyard_size, 1);
    }
    const exiled = views[0].state.players[0].exile_cards.map(card => card.name).sort();
    for (const page of match.pages) {
      assert.deepEqual((await shownZoneCards(page, 0, "exile")).sort(), exiled, "the exile pile shows every card by name");
      assert.doesNotMatch(await visibleBodyText(page), /Hidden Card|Card #\d+/i);
    }
  });
});
