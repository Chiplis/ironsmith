import { getDiagnosticsSnapshot } from "/src/lib/action-diagnostics.js";
import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import "/src/hooks/peer-lobby/browser-peers.js";
import { usePeerLobby } from "/src/hooks/usePeerLobby.js";
import { UI_NOTICE_EVENT } from "/src/lib/ui-notices.js";

const ZIFFLE_PUBLIC_OPEN_OBJECT_ID = 4242;
const ZIFFLE_PUBLIC_OPEN_POSITION = 53;
const ZIFFLE_PUBLIC_OPEN_CARD = "Mystical Tutor";
const ZIFFLE_OPENED_LAND_OBJECT_ID = 4343;
const ZIFFLE_OPENED_LAND_POSITION = 54;
const ZIFFLE_OPENED_LAND_CARD = "Island";
const POST_PUBLIC_OPEN_OBJECT_ID = 4444;
const POST_PUBLIC_OPEN_CARD = "Mystical Tutor";
const LATE_PUBLIC_OPEN_OBJECT_ID = 4545;
const LATE_PUBLIC_OPEN_CARD = "Mountain";
const SHUFFLED_LIBRARY_POSITIONS = [10, 11, 12];
// Original slots this page may know: its own from the private manifest, other
// seats' only once their reveal token arrived. Shared by runtime branches.
const revealedOriginalSlots = new Map();

function createFakeGame() {
  let matchConfig = null;
  let perspective = 0;
  let actionSequence = 0;
  let gameOver = null;
  let nextObjectId = 1000;
  let battlefield = [];
  let addedHands = new Map();
  let zifflePublicOpenRevealed = false;
  let ziffleOpenedLandRevealed = false;
  let openedLandCommitment = "";
  let postPublicOpenDispatched = false;
  let latePublicOpenDispatched = false;
  let omitOwnerOpenedLandPosition = false;
  let failOpenedLandExport = false;
  let failCheckpointExport = false;
  let includeOpenedLandInCheckpointHand = false;
  const syncEvents = [];
  const readCommittedFixtureState = () => {
      const openedLandVisibleToLocal = Number(perspective) === 0 || ziffleOpenedLandRevealed;
      const openedLandHiddenCard = openedLandVisibleToLocal
        ? {
            owner: 0,
            slot: originalSlotForPosition(ZIFFLE_OPENED_LAND_POSITION),
            commitment: openedLandSlotCommitment(),
            ...(!omitOwnerOpenedLandPosition
              ? {
                  publicSlot: ZIFFLE_OPENED_LAND_POSITION,
                  publicCommitment: ziffleCommitmentForPosition(ZIFFLE_OPENED_LAND_POSITION),
                }
              : {}),
          }
        : {
            owner: 0,
            slot: ZIFFLE_OPENED_LAND_POSITION,
            commitment: ziffleCommitmentForPosition(ZIFFLE_OPENED_LAND_POSITION),
          };
      return {
        matchConfig: JSON.parse(JSON.stringify(matchConfig || {})),
        perspective,
        actionSequence,
        players: (matchConfig?.playerNames || ["Host", "Guest"]).map((_, index) => ({
          id: index,
          hand: includeOpenedLandInCheckpointHand && index === 0
            ? [ZIFFLE_OPENED_LAND_OBJECT_ID]
            : [],
          library: index === 0 ? [ZIFFLE_PUBLIC_OPEN_OBJECT_ID, ZIFFLE_OPENED_LAND_OBJECT_ID] : [],
        })),
        objects: [
          {
            id: ZIFFLE_PUBLIC_OPEN_OBJECT_ID,
            owner: 0,
            zone: "library",
            hiddenCard: {
              owner: 0,
              slot: ZIFFLE_PUBLIC_OPEN_POSITION,
              commitment: zifflePublicOpenCommitment(),
            },
          },
          {
            id: ZIFFLE_OPENED_LAND_OBJECT_ID,
            owner: 0,
            zone: "hand",
            hiddenCard: openedLandHiddenCard,
          },
        ],
        battlefield: JSON.parse(JSON.stringify(battlefield)),
      };
  };
  const instrumentation = {
    exportPublicAuditCheckpoint: 0,
    getHiddenCardState: 0,
    createRuntimeSavepoint: 0,
    revealHiddenSlot: 0,
    postPublicOpenRevealSlot: 0,
    latePublicOpenRevealSlot: 0,
    startMatch: 0,
  };

  const seatKeySalt = Math.random().toString(16).slice(2, 10);
  // Distinct for distinct labels, as real digests are.
  const fakeHex = (label) => Array.from({ length: 8 }, (_, word) => {
    let hash = 0x811c9dc5 ^ word;
    for (const char of `${word}:${label || "fixture"}`) {
      hash = Math.imul(hash ^ char.charCodeAt(0), 0x01000193) >>> 0;
    }
    return hash.toString(16).padStart(8, "0");
  }).join("");
  const fakeDeckHash = ({ context = "fixture", deckCount = 60, steps = [] }) =>
    fakeHex(`verified:${context}:${deckCount}:${steps.length}`);

  const buildState = () => {
    const playerNames = matchConfig?.playerNames?.length
      ? matchConfig.playerNames
      : ["Host", "Guest"];
    const actor = actionSequence % Math.max(1, playerNames.length);
    const handCardsByPlayer = playerNames.map((_, index) =>
      (addedHands.get(index) || []).map((card) => ({ ...card }))
    );
    const actions = [
      {
        index: 0,
        kind: "test_priority_action",
        action_ref: {
          kind: "test_priority_action",
          actor,
          sequence: actionSequence,
        },
      },
      {
        index: 1,
        kind: "ziffle_shuffle_action",
        action_ref: {
          kind: "ziffle_shuffle_action",
          actor,
          sequence: actionSequence,
        },
      },
      {
        index: 2,
        kind: "ziffle_public_open_action",
        action_ref: {
          kind: "ziffle_public_open_action",
          actor,
          sequence: actionSequence,
        },
      },
      {
        index: 3,
        kind: "play_land",
        object_id: ZIFFLE_OPENED_LAND_OBJECT_ID,
        action_ref: {
          kind: "play_land",
          land_id: ZIFFLE_OPENED_LAND_OBJECT_ID,
          actor,
          sequence: actionSequence,
        },
      },
      {
        index: 4,
        kind: "post_public_open_action",
        action_ref: {
          kind: "post_public_open_action",
          actor,
          sequence: actionSequence,
        },
      },
      {
        index: 5,
        kind: "late_public_open_action",
        action_ref: {
          kind: "late_public_open_action",
          actor,
          sequence: actionSequence,
        },
      },
    ];
    for (const card of handCardsByPlayer[actor] || []) {
      actions.push({
        index: actions.length,
        kind: "cast_spell",
        object_id: card.id,
        action_ref: {
          kind: "cast_spell",
          spell_id: card.id,
          from_zone: "hand",
          casting_method: { kind: "normal" },
        },
      });
    }
    const cryptoRequirements = latePublicOpenDispatched
      ? [
          {
            id: "fixture-late-public-open",
            type: "public_open",
            owner: 0,
            zone: "hidden_zone",
            ...committedSlotFields(LATE_PUBLIC_OPEN_CARD),
            objectId: LATE_PUBLIC_OPEN_OBJECT_ID,
            card: LATE_PUBLIC_OPEN_CARD,
          },
        ]
      : [];
    return {
      snapshot_id: actionSequence,
      perspective,
      game_over: gameOver,
      crypto_requirements: cryptoRequirements,
      players: playerNames.map((name, index) => ({
        id: index,
        name,
        life: Number(matchConfig?.startingLife || 20),
        hand_cards: handCardsByPlayer[index] || [],
        graveyard_cards: [],
        exile_cards: [],
        command_cards: [],
        sideboard_cards: [],
        battlefield: index === 0
          ? battlefield.map((card) => ({ ...card }))
          : [],
      })),
      decision: {
        kind: "priority",
        player: actor,
        actions,
      },
    };
  };

  const stableStringify = (value) => {
    if (value === null || typeof value !== "object") return JSON.stringify(value);
    if (Array.isArray(value)) return `[${value.map(stableStringify).join(",")}]`;
    const keys = Object.keys(value).sort();
    return `{${keys.map((key) => `${JSON.stringify(key)}:${stableStringify(value[key])}`).join(",")}}`;
  };

  const actionRefAvailable = (command) => {
    if (command?.type !== "priority_action" || !command.action_ref) return true;
    const state = buildState();
    return (state.decision?.actions || []).some((action) =>
      stableStringify(action.action_ref) === stableStringify(command.action_ref)
    );
  };

  const zifflePublicOpenCommitment = () => String(
    matchConfig?.hiddenDeckManifests?.[0]?.slotCommitments?.find((entry) =>
      Number(entry?.slot) === ZIFFLE_PUBLIC_OPEN_POSITION
    )?.commitment || ""
  );
  const ziffleCommitmentForPosition = (position) => String(
    matchConfig?.hiddenDeckManifests?.[0]?.slotCommitments?.find((entry) =>
      Number(entry?.slot) === Number(position)
    )?.commitment || ""
  );
  const privateManifestForOwner = (owner) => {
    try {
      return Object.keys(window.localStorage || {})
        .filter((key) => key.startsWith("ironsmith.auditDeckManifest.v1"))
        .map((key) => JSON.parse(window.localStorage.getItem(key)))
        .find((manifest) => Number(manifest?.owner) === Number(owner)) || null;
    } catch {
      return null;
    }
  };
  const privateCommitmentForSlot = (owner, slot) => String(
    privateManifestForOwner(owner)?.slotSecrets?.find((entry) =>
      Number(entry?.slot) === Number(slot)
    )?.commitment || ""
  );

  const ownerSharePrefix = (position) => `5151${Number(position).toString(16).padStart(6, "0")}`;
  // Slots are assigned at random per match, so an owner finds a card's slot in
  // its private manifest rather than in the decklist.
  const originalSlotForCard = (card) => {
    const secret = privateManifestForOwner(0)?.slotSecrets?.find((entry) => entry?.card === card);
    return secret ? Number(secret.slot) : null;
  };
  // Only the owner's engine can name an object's committed slot in advance.
  const committedSlotFields = (card) => {
    const slot = Number(perspective) === 0 ? originalSlotForCard(card) : null;
    return slot == null ? {} : { slot, commitment: privateCommitmentForSlot(0, slot) };
  };
  const openedLandSlotCommitment = () =>
    privateCommitmentForSlot(0, originalSlotForPosition(ZIFFLE_OPENED_LAND_POSITION)) || openedLandCommitment;
  // The other seats learn the slot from the verified opening itself.
  const opensCard = (slot, commitment, card) => originalSlotForCard(card) == null
    ? Boolean(commitment) : Number(slot) === originalSlotForCard(card);
  const originalSlotForPosition = (position) => {
    const card = Number(position) === ZIFFLE_PUBLIC_OPEN_POSITION ? ZIFFLE_PUBLIC_OPEN_CARD
      : Number(position) === ZIFFLE_OPENED_LAND_POSITION ? ZIFFLE_OPENED_LAND_CARD : null;
    return card == null ? null : originalSlotForCard(card) ?? revealedOriginalSlots.get(Number(position)) ?? null;
  };

  return {
    validateMatchConfig: async () => ({ valid: true, issues: [] }),
    ziffleKeygen: async ({ context = "fixture", deckCount = 60 }) => ({
      // Every seat's key is its own, as with real keys.
      publicKeyHex: fakeHex(`${seatKeySalt}:public:${context}:${deckCount}`),
      secretKeyHex: fakeHex(`${seatKeySalt}:secret:${context}:${deckCount}`),
      ownershipProofHex: fakeHex(`proof:${context}:${deckCount}`),
    }),
    ziffleDealKeyShares: async ({ dealer = 0, publicKeyHex = "", holders = [], threshold = 0 }) => ({
      dealer: Number(dealer),
      threshold: Number(threshold),
      commitmentsHex: Array.from({ length: Number(threshold) }, (_, index) =>
        (index === 0 ? String(publicKeyHex) : fakeHex(`commitment:${dealer}:${index}`))),
      shares: holders.map((holder) => ({
        holder: Number(holder.player),
        ephemeralHex: fakeHex(`ephemeral:${dealer}:${holder.player}`),
        cipherHex: fakeHex(`share:${dealer}:${holder.player}`),
      })),
    }),
    ziffleOpenKeyShare: async ({ share }) => ({
      holder: Number(share.holder),
      shareHex: String(share.cipherHex || ""),
    }),
    ziffleVerifyKeyShare: async ({ shareHex = "" }) => ({ valid: Boolean(shareHex) }),
    ziffleRecoverKey: async ({ publicKeyHex = "" }) => ({
      secretKeyHex: fakeHex(`recovered:${publicKeyHex}`),
    }),
    ziffleBuildShuffleStep: async ({ context = "fixture", deckCount = 60, shuffler = 0, seal = null }) => ({
      shuffler: Number(shuffler || 0),
      deckHex: fakeHex(`deck:${context}:${deckCount}:${shuffler}`),
      proofHex: fakeHex(`shuffle:${context}:${deckCount}:${shuffler}`),
      // A private-decklist match has each owner seal its own library.
      ...(seal ? { seal: { sealer: Number(shuffler || 0) } } : {}),
    }),
    ziffleVerifyShuffle: async ({ context = "fixture", deckCount = 60, steps = [], inputDeck = null }) => {
      const sealedStep = steps.find((step) => step?.seal);
      const root = inputDeck?.epochs?.[0] || { context, deckCount, steps };
      return {
        deckHash: fakeDeckHash({ context, deckCount, steps }),
        deckCount: Number(deckCount),
        rootDeckHash: fakeDeckHash(root),
        rootContext: String(root.context),
        universeCount: Number(root.deckCount),
        ...(sealedStep ? { sealedBy: Number(sealedStep.shuffler) } : {}),
      };
    },
    ziffleBuildRevealToken: async ({ context = "fixture", cardPosition = 0, player = 0 }) => ({
      player: Number(player || 0),
      cardPosition: Number(cardPosition || 0),
      // The owner's share is what lets the other seats decrypt the card.
      tokenHex: Number(player) === 0 && originalSlotForPosition(cardPosition) != null
        ? `${ownerSharePrefix(cardPosition)}${Number(originalSlotForPosition(cardPosition)).toString(16).padStart(54, "0")}`
        : fakeHex(`reveal:${context}:${cardPosition}:${player}`),
      proofHex: fakeHex(`reveal-proof:${context}:${cardPosition}:${player}`),
    }),
    ziffleRevealCard: async ({ cardPosition = 0, tokens = [] }) => {
      const prefix = ownerSharePrefix(cardPosition);
      const share = (tokens || []).find((token) => String(token?.tokenHex || "").startsWith(prefix));
      if (share) revealedOriginalSlots.set(Number(cardPosition), parseInt(share.tokenHex.slice(prefix.length), 16));
      const originalSlot = share ? revealedOriginalSlots.get(Number(cardPosition)) : null;
      if (originalSlot == null) {
        throw new Error(`cannot reveal ziffle position ${cardPosition} without its owner's token`);
      }
      return { originalSlot, cardPosition: Number(cardPosition) };
    },
    // No fixture action pays with a hidden card.
    getPaymentDisclosureForCommand: async () => null,
    previewCryptoRequirements: async (command) => {
      if (command?.action_ref?.kind === "ziffle_public_open_action") {
        return [
          {
            id: "fixture-ziffle-public-open",
            type: "public_open",
            owner: 0,
            zone: "library",
            slot: ZIFFLE_PUBLIC_OPEN_POSITION,
            commitment: zifflePublicOpenCommitment(),
            objectId: ZIFFLE_PUBLIC_OPEN_OBJECT_ID,
            card: ZIFFLE_PUBLIC_OPEN_CARD,
          },
        ];
      }
      if (command?.action_ref?.kind === "post_public_open_action") {
        return [
          {
            id: "fixture-post-public-open",
            type: "public_open",
            owner: 0,
            zone: "hidden_zone",
            ...committedSlotFields(POST_PUBLIC_OPEN_CARD),
            objectId: POST_PUBLIC_OPEN_OBJECT_ID,
            card: POST_PUBLIC_OPEN_CARD,
          },
        ];
      }
      if (
        command?.action_ref?.kind === "play_land"
        && Number(command?.action_ref?.land_id) === ZIFFLE_OPENED_LAND_OBJECT_ID
      ) {
        return [
          {
            id: "fixture-opened-land-public-open",
            type: "public_open",
            owner: 0,
            zone: "battlefield",
            slot: ZIFFLE_OPENED_LAND_POSITION,
            commitment: ziffleCommitmentForPosition(ZIFFLE_OPENED_LAND_POSITION),
            // The engine names the public ciphertext on every seat, even when the
            // owner already knows its committed slot.
            ...(omitOwnerOpenedLandPosition ? committedSlotFields(ZIFFLE_OPENED_LAND_CARD) : {
              publicSlot: ZIFFLE_OPENED_LAND_POSITION,
              publicCommitment: ziffleCommitmentForPosition(ZIFFLE_OPENED_LAND_POSITION),
            }),
            // Playing the land opens it before the action runs.
            timing: "pre",
            objectId: ZIFFLE_OPENED_LAND_OBJECT_ID,
            card: ZIFFLE_OPENED_LAND_CARD,
          },
        ];
      }
      if (command?.action_ref?.kind !== "ziffle_shuffle_action") return [];
      return [
        {
          id: "fixture-live-library-shuffle",
          type: "verifiable_shuffle",
          owner: 0,
          zone: "library",
          count: SHUFFLED_LIBRARY_POSITIONS.length,
          randomCountBefore: 0,
          inputCommitments: SHUFFLED_LIBRARY_POSITIONS.map(ziffleCommitmentForPosition),
        },
      ];
    },
    async previewCryptoRequirementsWithMaterial(command, material = {}) {
      for (const epoch of material.libraryEpochs || []) await this.queueVerifiedHiddenLibraryEpoch(epoch);
      return this.previewCryptoRequirements(command);
    },
    injectTranscriptRandomSeeds: async () => null,
    queueVerifiedHiddenLibraryEpoch: async ({ expectedInputs }) => {
      const inputs = SHUFFLED_LIBRARY_POSITIONS.map(ziffleCommitmentForPosition);
      if (JSON.stringify([...(expectedInputs || [])].sort()) !== JSON.stringify([...inputs].sort())) {
        throw new Error("verified library epoch does not shuffle the live library");
      }
    },
    applyVerifiedHiddenLibraryShuffle: async () => buildState(),
    revealHiddenSlot: async ({ owner, slot, commitment }) => {
      instrumentation.revealHiddenSlot += 1;
      if (
        Number(owner) === 0
        && Number(slot) === ZIFFLE_PUBLIC_OPEN_POSITION
        && String(commitment || "") === zifflePublicOpenCommitment()
      ) {
        return buildState();
      }
      // The owner's engine holds the opened land under its committed slot.
      if (
        Number(owner) === 0
        && originalSlotForCard(ZIFFLE_OPENED_LAND_CARD) != null
        && Number(slot) === originalSlotForCard(ZIFFLE_OPENED_LAND_CARD)
        && String(commitment || "") === openedLandSlotCommitment()
      ) {
        return buildState();
      }
      if (
        Number(owner) === 0
        && opensCard(slot, commitment, POST_PUBLIC_OPEN_CARD)
        && postPublicOpenDispatched
      ) {
        instrumentation.postPublicOpenRevealSlot += 1;
        return buildState();
      }
      if (
        Number(owner) === 0
        && opensCard(slot, commitment, LATE_PUBLIC_OPEN_CARD)
        && latePublicOpenDispatched
      ) {
        instrumentation.latePublicOpenRevealSlot += 1;
        return buildState();
      }
      throw new Error("hidden card commitment does not match reveal");
    },
    revealHiddenPosition: async ({ owner, position, originalSlot, positionCommitment, commitment }) => {
      if (
        Number(owner) === 0
        && Number(position) === ZIFFLE_PUBLIC_OPEN_POSITION
        && Number(originalSlot) === originalSlotForPosition(position)
        && String(positionCommitment || "") === zifflePublicOpenCommitment()
      ) {
        zifflePublicOpenRevealed = true;
        return buildState();
      }
      if (
        Number(owner) === 0
        && Number(position) === ZIFFLE_OPENED_LAND_POSITION
        && Number(originalSlot) === originalSlotForPosition(position)
        && String(positionCommitment || "") === ziffleCommitmentForPosition(ZIFFLE_OPENED_LAND_POSITION)
      ) {
        ziffleOpenedLandRevealed = true;
        openedLandCommitment = String(commitment || "");
        return buildState();
      }
      throw new Error("hidden ziffle position commitment does not match reveal");
    },
    exportHiddenCardOpening: async (objectId) => {
      if (Number(objectId) !== ZIFFLE_PUBLIC_OPEN_OBJECT_ID) {
        if (Number(objectId) === POST_PUBLIC_OPEN_OBJECT_ID) {
          return {
            owner: 0,
            slot: originalSlotForCard(POST_PUBLIC_OPEN_CARD),
            objectId: POST_PUBLIC_OPEN_OBJECT_ID,
            object_id: POST_PUBLIC_OPEN_OBJECT_ID,
            commitment: privateCommitmentForSlot(0, originalSlotForCard(POST_PUBLIC_OPEN_CARD)),
            card: POST_PUBLIC_OPEN_CARD,
          };
        }
        if (Number(objectId) === LATE_PUBLIC_OPEN_OBJECT_ID) {
          return {
            owner: 0,
            slot: originalSlotForCard(LATE_PUBLIC_OPEN_CARD),
            objectId: LATE_PUBLIC_OPEN_OBJECT_ID,
            object_id: LATE_PUBLIC_OPEN_OBJECT_ID,
            commitment: privateCommitmentForSlot(0, originalSlotForCard(LATE_PUBLIC_OPEN_CARD)),
            card: LATE_PUBLIC_OPEN_CARD,
          };
        }
        if (Number(objectId) !== ZIFFLE_OPENED_LAND_OBJECT_ID) {
          throw new Error(`unknown hidden object ${objectId}`);
        }
        if (failOpenedLandExport) {
          throw new Error("object is not tracked as a hidden card");
        }
        return {
          owner: 0,
          slot: originalSlotForPosition(ZIFFLE_OPENED_LAND_POSITION),
          objectId: ZIFFLE_OPENED_LAND_OBJECT_ID,
          object_id: ZIFFLE_OPENED_LAND_OBJECT_ID,
          commitment: openedLandSlotCommitment(),
          card: ZIFFLE_OPENED_LAND_CARD,
        };
      }
      return {
        owner: 0,
        slot: ZIFFLE_PUBLIC_OPEN_POSITION,
        objectId: ZIFFLE_PUBLIC_OPEN_OBJECT_ID,
        object_id: ZIFFLE_PUBLIC_OPEN_OBJECT_ID,
        commitment: zifflePublicOpenCommitment(),
        card: ZIFFLE_PUBLIC_OPEN_CARD,
      };
    },
    startMatch: async (config) => {
      instrumentation.startMatch += 1;
      matchConfig = JSON.parse(JSON.stringify(config || {}));
      actionSequence = 0;
      gameOver = null;
      nextObjectId = 1000;
      battlefield = [];
      addedHands = new Map();
      zifflePublicOpenRevealed = false;
      ziffleOpenedLandRevealed = false;
      openedLandCommitment = "";
      revealedOriginalSlots.clear();
      postPublicOpenDispatched = false;
      latePublicOpenDispatched = false;
      failOpenedLandExport = false;
      return buildState();
    },
    setPerspective: async (index) => {
      perspective = Number(index || 0);
      return buildState();
    },
    uiState: async () => buildState(),
    finishGame: (winner) => { gameOver = { kind: "winner", player: winner, name: `Player ${winner + 1}` }; },
    dispatch: async (command) => {
      if (!actionRefAvailable(command)) {
        throw new Error(`invalid priority action ref: ${JSON.stringify(command?.action_ref || null)}`);
      }
      if (
        command?.type === "priority_action"
        && command?.action_ref?.kind === "play_land"
        && Number(command?.action_ref?.land_id) === ZIFFLE_OPENED_LAND_OBJECT_ID
        && Number(perspective) !== 0
        && !ziffleOpenedLandRevealed
      ) {
        throw new Error("hidden card commitment does not match reveal");
      }
      if (
        command?.type === "priority_action"
        && command?.action_ref?.kind === "post_public_open_action"
      ) {
        postPublicOpenDispatched = true;
      }
      if (
        command?.type === "priority_action"
        && command?.action_ref?.kind === "late_public_open_action"
      ) {
        latePublicOpenDispatched = true;
      }
      actionSequence += 1;
      battlefield = [
        ...battlefield,
        {
          id: actionSequence,
          stable_id: actionSequence,
          name: `Synced Permanent ${actionSequence}`,
          tapped: false,
          count: 1,
          member_ids: [actionSequence],
          member_stable_ids: [actionSequence],
          lane: "creatures",
          oracle_text: "Fixture permanent created by a synced action.",
          counters: [],
        },
      ];
      return buildState();
    },
    addCardToZone: async (playerIndex, cardName, zone = "hand") => {
      if (String(zone || "hand") !== "hand") {
        throw new Error("fixture only supports adding to hand");
      }
      const owner = Number(playerIndex || 0);
      const card = {
        id: nextObjectId,
        stable_id: nextObjectId,
        name: String(cardName || "Fixture Card"),
        tapped: false,
        count: 1,
        member_ids: [nextObjectId],
        member_stable_ids: [nextObjectId],
      };
      nextObjectId += 1;
      addedHands.set(owner, [...(addedHands.get(owner) || []), card]);
      return card.id;
    },
    cancelDecision: async () => buildState(),
    getHiddenCardState: async () => {
      instrumentation.getHiddenCardState += 1;
      const openedLandVisibleToLocal = Number(perspective) === 0 || ziffleOpenedLandRevealed;
      const openedLandHiddenCard = openedLandVisibleToLocal
        ? {
            owner: 0,
            slot: originalSlotForPosition(ZIFFLE_OPENED_LAND_POSITION),
            commitment: openedLandSlotCommitment(),
            ...(!omitOwnerOpenedLandPosition
              ? {
                  publicSlot: ZIFFLE_OPENED_LAND_POSITION,
                  publicCommitment: ziffleCommitmentForPosition(ZIFFLE_OPENED_LAND_POSITION),
                }
              : {}),
          }
        : {
            owner: 0,
            slot: ZIFFLE_OPENED_LAND_POSITION,
            commitment: ziffleCommitmentForPosition(ZIFFLE_OPENED_LAND_POSITION),
          };
      return {
        matchConfig: JSON.parse(JSON.stringify(matchConfig || {})),
        perspective,
        actionSequence,
        players: (matchConfig?.playerNames || ["Host", "Guest"]).map((_, index) => ({
          id: index,
          hand: includeOpenedLandInCheckpointHand && index === 0
            ? [ZIFFLE_OPENED_LAND_OBJECT_ID]
            : [],
          library: index === 0 ? [ZIFFLE_PUBLIC_OPEN_OBJECT_ID, ZIFFLE_OPENED_LAND_OBJECT_ID] : [],
        })),
        objects: [
          {
            id: ZIFFLE_PUBLIC_OPEN_OBJECT_ID,
            owner: 0,
            zone: "library",
            hiddenCard: {
              owner: 0,
              slot: ZIFFLE_PUBLIC_OPEN_POSITION,
              commitment: zifflePublicOpenCommitment(),
            },
          },
          {
            id: ZIFFLE_OPENED_LAND_OBJECT_ID,
            owner: 0,
            zone: "hand",
            hiddenCard: openedLandHiddenCard,
          },
        ],
        battlefield: JSON.parse(JSON.stringify(battlefield)),
      };
    },
    exportPublicAuditCheckpoint: async () => {
      instrumentation.exportPublicAuditCheckpoint += 1;
      return {
        players: JSON.parse(JSON.stringify(matchConfig?.playerNames || [])),
        startingLife: Number(matchConfig?.startingLife || 20),
        format: String(matchConfig?.format || "normal"),
        actionSequence,
        battlefield: JSON.parse(JSON.stringify(battlefield)),
      };
    },
    captureFixtureState: () => structuredClone({ matchConfig, perspective, actionSequence, nextObjectId, battlefield, addedHands, zifflePublicOpenRevealed, ziffleOpenedLandRevealed, openedLandCommitment, postPublicOpenDispatched, latePublicOpenDispatched, omitOwnerOpenedLandPosition, failOpenedLandExport, includeOpenedLandInCheckpointHand }),
    restoreFixtureState: point => {
      ({ matchConfig, perspective, actionSequence, nextObjectId, battlefield, addedHands, zifflePublicOpenRevealed, ziffleOpenedLandRevealed, openedLandCommitment, postPublicOpenDispatched, latePublicOpenDispatched, omitOwnerOpenedLandPosition, failOpenedLandExport, includeOpenedLandInCheckpointHand } = structuredClone(point));
      const state = buildState();
      syncEvents.push({ type: 'runtime_restore', snapshotId: state.snapshot_id });
      return state;
    },
    noteRuntimeSavepoint: () => { instrumentation.createRuntimeSavepoint += 1; },
    syncEvents: () => [...syncEvents],
    instrumentation: () => ({ ...instrumentation }),
    matchConfig: () => JSON.parse(JSON.stringify(matchConfig || {})),
    resetInstrumentation: () => {
      instrumentation.exportPublicAuditCheckpoint = 0;
      instrumentation.getHiddenCardState = 0;
      instrumentation.createRuntimeSavepoint = 0;
      instrumentation.revealHiddenSlot = 0;
      instrumentation.postPublicOpenRevealSlot = 0;
      instrumentation.latePublicOpenRevealSlot = 0;
    },
    setOmitOwnerOpenedLandPosition: (enabled) => {
      omitOwnerOpenedLandPosition = Boolean(enabled);
    },
    setFailCheckpointExport: (enabled) => {
      failCheckpointExport = Boolean(enabled);
    },
    setFailOpenedLandExport: (enabled) => {
      failOpenedLandExport = Boolean(enabled);
    },
    setIncludeOpenedLandInCheckpointHand: (enabled) => {
      includeOpenedLandInCheckpointHand = Boolean(enabled);
    },
  };
}

function enableFakeRuntimeBranches(game, { branches = false } = {}) {
  if (game.supportsRuntimeSavepoints) { game.supportsRuntimeBranches = branches; return; }
  const points = new Map();
  let nextHandle = 0;
  game.supportsRuntimeSavepoints = true;
  game.supportsRuntimeBranches = branches;
  game.createRuntimeSavepoint = async () => {
    const handle = ++nextHandle;
    game.noteRuntimeSavepoint();
    points.set(handle, game.captureFixtureState());
    return handle;
  };
  game.restoreRuntimeSavepoint = async handle => {
    const point = points.get(handle);
    if (!point) throw new Error('Expired fixture savepoint');
    points.delete(handle);
    return game.restoreFixtureState(point);
  };
  game.copyRuntimeSavepoint = async handle => {
    const point = points.get(handle);
    if (!point) throw new Error('Expired fixture savepoint');
    return game.restoreFixtureState(point);
  };
  game.releaseRuntimeSavepoint = async handle => points.delete(handle);
  game.forkRuntimeBranch = async () => {
    const branch = createFakeGame();
    enableFakeRuntimeBranches(branch, { branches: true });
    branch.restoreFixtureState(game.captureFixtureState());
    branch.copyToVisible = async () => game.restoreFixtureState(branch.captureFixtureState());
    branch.release = async () => {};
    return branch;
  };
}

function Harness() {
  const [visibleState, setVisibleState] = useState(null);
  const statusEventsRef = useRef([]);
  const noticeEventsRef = useRef([]);
  const syncEventsRef = useRef([]);
  const autoPassEnabledRef = useRef(false);
  const autoPassAttemptRef = useRef("");
  const applyDelayMsRef = useRef(0);
  const rejectNextVerifiedDispatchRef = useRef(false);
  const game = useMemo(() => {
    const runtime = createFakeGame();
    enableFakeRuntimeBranches(runtime);
    return runtime;
  }, []);

  const setState = useCallback((nextState) => {
    setVisibleState(nextState);
  }, []);

  const setStatus = useCallback((message, isError = false) => {
    statusEventsRef.current.push({
      message: String(message || ""),
      isError: Boolean(isError),
    });
  }, []);

  useEffect(() => {
    const listener = (event) => {
      noticeEventsRef.current.push(event.detail || null);
    };
    window.addEventListener(UI_NOTICE_EVENT, listener);
    return () => window.removeEventListener(UI_NOTICE_EVENT, listener);
  }, []);

  const applySyncedCommand = useCallback(async (command, label = "", syncContext = null) => {
    const runtime = syncContext?.runtimeGame || game;
    const nextState = command?.type === "cancel_decision"
      ? await runtime.cancelDecision()
      : await runtime.dispatch(command);
    syncEventsRef.current.push({
      type: "synced_command",
      command,
      label,
      syncContext,
      snapshotId: nextState?.snapshot_id ?? null,
      perspective: nextState?.perspective ?? null,
    });
    if (!game.supportsRuntimeBranches || syncContext?.publishState !== false) setVisibleState(nextState);
    if (!syncContext?.provisional && applyDelayMsRef.current > 0) {
      await new Promise((resolve) => {
        window.setTimeout(resolve, applyDelayMsRef.current);
      });
    }
    if (!syncContext?.provisional && rejectNextVerifiedDispatchRef.current) {
      rejectNextVerifiedDispatchRef.current = false;
      throw new Error('Injected verification rejection');
    }
    return nextState;
  }, [game]);

  const lobby = usePeerLobby({
    game,
    state: visibleState,
    setState,
    setStatus,
    applySyncedCommand,
  });

  useEffect(() => {
    if (!autoPassEnabledRef.current) return;
    if (!lobby.multiplayer.matchStarted || lobby.multiplayer.submittingAction) return;
    if (!visibleState?.decision || Number(visibleState.decision.player) !== Number(lobby.multiplayer.localPlayerIndex)) return;
    const action = (visibleState.decision.actions || [])[0];
    if (!action?.action_ref) return;
    const key = [
      lobby.multiplayer.lastAppliedSequence,
      visibleState.snapshot_id,
      visibleState.decision.player,
      action.index,
    ].join("|");
    if (autoPassAttemptRef.current === key) return;
    autoPassAttemptRef.current = key;
    void lobby.submitMultiplayerCommand({
      type: "priority_action",
      action_ref: action.action_ref,
    }, "harness auto-pass");
  }, [
    lobby,
    lobby.multiplayer.lastAppliedSequence,
    lobby.multiplayer.localPlayerIndex,
    lobby.multiplayer.matchStarted,
    lobby.multiplayer.submittingAction,
    visibleState,
  ]);

  useEffect(() => {
    window.__peerHarness = {
      ready: true,
      recoveryEvents: () => getDiagnosticsSnapshot().events.filter(event => event.kind.startsWith("recovery:")),
      lobbyState: () => ({ multiplayer: lobby.multiplayer, statusEvents: [...statusEventsRef.current] }),
      createLobby: lobby.createLobby,
      joinLobby: lobby.joinLobby,
      updateLobbyDeck: lobby.updateLobbyDeck,
      leaveLobby: lobby.leaveLobby,
      startHostedMatch: lobby.startHostedMatch,
      startRematchSideboarding: lobby.startRematchSideboarding,
      updateRematchDeck: lobby.updateRematchDeck,
      readyForRematch: lobby.readyForRematch,
      startRematch: lobby.startRematch,
      finishGame: async (winner = 0) => {
        game.finishGame(winner);
        setVisibleState(await game.uiState());
      },
      matchConfig: () => game.matchConfig(),
      submitMultiplayerCommand: lobby.submitMultiplayerCommand,
      submitMultiplayerAddCardCheat: lobby.submitMultiplayerAddCardCheat,
      redeemTournamentInvite: lobby.redeemTournamentInvite,
      openWitnessChallenge: lobby.openWitnessChallenge,
      setAutoPass: (enabled) => {
        autoPassEnabledRef.current = Boolean(enabled);
        autoPassAttemptRef.current = "";
      },
      setApplyDelay: (delayMs = 0) => {
        applyDelayMsRef.current = Math.max(0, Number(delayMs) || 0);
      },
      enableOptimisticRuntime: () => enableFakeRuntimeBranches(game, { branches: true }),
      blockNextOptimisticCalculation: () => {
        const preview = game.previewCryptoRequirements;
        game.previewCryptoRequirements = async (...args) => {
          game.previewCryptoRequirements = preview;
          throw new Error('Calculation material is not available yet');
        };
      },
      rejectNextVerifiedDispatch: () => { rejectNextVerifiedDispatchRef.current = true; },
      setOmitOwnerOpenedLandPosition: (enabled) => {
        game.setOmitOwnerOpenedLandPosition(enabled);
      },
      setFailCheckpointExport: (enabled) => {
        game.setFailCheckpointExport(enabled);
      },
      setFailOpenedLandExport: (enabled) => {
        game.setFailOpenedLandExport(enabled);
      },
      setIncludeOpenedLandInCheckpointHand: (enabled) => {
        game.setIncludeOpenedLandInCheckpointHand(enabled);
      },
      resetInstrumentation: game.resetInstrumentation,
      silentlyAddCard: async ({ playerIndex, cardName, zone = "hand" } = {}) => {
        await game.addCardToZone(
          Number(playerIndex ?? lobby.multiplayer.localPlayerIndex ?? 0),
          String(cardName || "Black Lotus"),
          zone
        );
        const nextState = await game.uiState();
        setVisibleState(nextState);
        return nextState;
      },
      snapshot: async () => {
        const auditTranscript =
          typeof lobby.exportAuditTranscript === "function"
            ? await lobby.exportAuditTranscript({ includeLiveCheckpoint: false })
            : null;

        return {
          multiplayer: {
            ...lobby.multiplayer,
            players: (lobby.multiplayer.players || []).map((player) => ({
              ...player,
              routePeerId: typeof lobby.routePeerIdForPlayer === "function"
                ? lobby.routePeerIdForPlayer(player)
                : (player.currentPeerId || player.peerId || ""),
            })),
          },
          canStartHostedMatch: lobby.canStartHostedMatch,
          visibleState,
          statusEvents: [...statusEventsRef.current],
          noticeEvents: [...noticeEventsRef.current],
          syncEvents: [...syncEventsRef.current, ...game.syncEvents()],
          instrumentation: game.instrumentation(),
          perfEvents: Array.isArray(window.__ironsmithPerfEvents)
            ? window.__ironsmithPerfEvents.slice(-100)
            : [],
          auditTranscript,
        };
      },
    };
  });

  return React.createElement("pre", { id: "state" }, JSON.stringify({
    multiplayer: lobby.multiplayer,
    visibleState,
  }));
}

createRoot(document.getElementById("root")).render(React.createElement(Harness));
