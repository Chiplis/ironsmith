import { describeColorNoteIssues, submissionColorNoteIssues } from "../lib/deck-color-notes.js";
import { isOwnPassCancellation, isSeatControlCommand } from "../lib/sync-commands.js";
import { addZiffleRevealObserver, createSealedOpeningStore } from "../lib/sealed-openings.js";
import { isOpaqueExilePlayCommand } from "../lib/sync-object-identity.js";
import { assertMatchNotDisputed, isMatchDisputed } from "./peer-lobby/match-lifecycle.js";
import { createValueStore } from "../lib/value-store.js";
import { openingPreparationProgress } from "../lib/opening-preparation-progress.js";
import { canReuseEmptyCryptoPreview } from "../lib/preview-crypto-material.js";
import { createProtocolActionOrder } from "../lib/protocol-action-order.js";
import { describeSubstitutions, withSupportedCards } from "../lib/unsupported-card-substitution.js";
import {
  DISCONNECT_AUTO_FORFEIT_MS,
  DISCONNECT_FORFEIT_REASON,
  INITIAL_AUDIT_STATE_HASH,
  INITIAL_MATCH_CLOCK_HASH,
  MATCH_CLOCK_CLAIM_SKEW_MS,
  MATCH_CLOCK_TICK_MS,
  MULTIPLAYER_SECURITY_TRUSTED,
  MULTIPLAYER_SECURITY_VERIFIED,
  PROTOCOL_RESPONSE_TIMEOUT_MS,
  PROTOCOL_RESPONSE_TIMEOUT_REASON,
  PROTOCOL_VERSION,
  ZIFFLE_REVEAL_TOKEN_TIMEOUT_MS_PER_CARD,
  actionIntentKey,
  actionOpeningPreviewFromOpening,
  actionRefObjectId,
  actionTimerSnapshotFromMatchClock,
  alignShuffleProofsWithRequirements,
  buildExportedMatchOutcome,
  buildMatchClockConfig,
  buildPeerHeartbeatConfig,
  buildPeerOptions,
  canHostedMatchStart,
  cheatOffenderForError,
  cloneMultiplayerPayload,
  commandMayProducePostApplyOpenings,
  createEmptyState,
  createMatchClockSnapshot,
  cryptoRequirementsFromState,
  deckSlotOpeningsForManifest,
  describePeerServer,
  disconnectCertificateFromCommand,
  emitSyncFailureNotice,
  expectedLocalPublicOpeningPreviewCount,
  filterCryptoRequirementsForCommand,
  isActionTimeoutForfeitCommand,
  isDecisionCommandCompatible,
  isDisconnectTimeoutForfeitCommand,
  isForfeitCommand,
  isHiddenIdentityViolationReason,
  isProtocolResponseTimeoutForfeitCommand,
  isWitnessForfeitCommand,
  forfeitClaimRank,
  FORFEIT_CLAIM_TURN_MS,
  sleep,
  isSelfForfeitCommand,
  isTrustedMultiplayerSecurityMode,
  mergeAuditOpenings,
  mergePrivateViewProofs,
  mergeShuffleProofs,
  missingRemotePublicOpenRequirements,
  missingShuffleRequirements,
  normalizePlayerIndex,
  openDecklistPlayerFields,
  lobbyDeckLegality,
  formatErrorsForLobby,
  privateLobbyDeckError,
  parseDeckSubmission,
  payloadSizeBytes,
  playerNameForIndex,
  protocolResponseTimeoutClaimFromError,
  protocolResponseTimeoutVoteThreshold,
  publicCheckpointHash,
  publicDeckManifest,
  recordPeerSyncPerf,
  reindexPlayers,
  rememberDefaultLobbyDeck,
  resolveLocalPlayerIndex,
  safeSend,
  selectObjectSyncMetadataForCommand,
  sessionSecurityMode,
  shouldRequestRemoteCryptoPreview,
  summarizeCryptoMaterialForPerf,
  summarizeCryptoRequirementsForPerf,
  summarizePeerCommand,
  summarizeSequencedActionForPerf,
  timePeerSyncPhase,
  timeoutCertificateFromCommand,
  toErrorMessage,
  useCallback,
  useEffect,
  useRef,
  useState,
  withDeckState,
  sanitizePlayerName,
} from "./peer-lobby/shared.js";

import { usePeerLobbyConnections } from "./peer-lobby/connections.js";
import { useOptimisticPeerState } from "./peer-lobby/optimistic-state.js";
import { usePeerLobbyAuditMaterial } from "./peer-lobby/audit-material.js";
import { usePeerLobbyCryptoResync } from "./peer-lobby/crypto-resync.js";
import { usePeerLobbyValidation } from "./peer-lobby/validation.js";
import { useTrustedSequencer } from "./peer-lobby/trusted-sequencer.js";
import { wireStablePayload } from "../lib/accepted-actions.js";
import { usePeerLobbyMessaging } from "./peer-lobby/messaging.js";
import { usePeerLobbyEndOfMatchDisclosure } from "./peer-lobby/end-of-match-disclosure.js";
import { usePeerLobbyTournamentWitness } from "./peer-lobby/tournament-witness.js";
import { redeemTournamentInvite as redeemInviteWithAuditKey } from "../lib/tournament/credentials.js";

// Shortest gap between two "Opening revealed card" UI updates of one action.
const OPENING_PREVIEW_FLUSH_MS = 200;

export function usePeerLobby({
  game,
  state,
  setState,
  subscribeState,
  setStatus,
  applySyncedCommand,
  createPeer,
}) {
  const initialPeerOptions = buildPeerOptions();
  const initialHeartbeatConfig = buildPeerHeartbeatConfig();
  const initialMatchClockConfig = buildMatchClockConfig();
  const [multiplayer, setMultiplayer] = useState(() => createEmptyState());
  const matchClockStore = useRef(null);
  if (!matchClockStore.current) matchClockStore.current = createValueStore();
  const peerRef = useRef(null);
  const hostConnectionRef = useRef(null);
  const clientConnectionsRef = useRef(new Map());
  const peerConnectionsRef = useRef(new Map());
  const connectionHeartbeatsRef = useRef(new Map());
  const matchStartPayloadRef = useRef(null);
  const actionHistoryRef = useRef([]);
  const gameRef = useRef(game);
  const stateRef = useRef(state);
  const multiplayerRef = useRef(multiplayer);
  const peerOptionsRef = useRef(initialPeerOptions);
  const peerHeartbeatConfigRef = useRef(initialHeartbeatConfig);
  const matchClockConfigRef = useRef(initialMatchClockConfig);
  const matchClockRef = useRef({
    policy: initialMatchClockConfig,
    playerCount: 0,
    baseRemainingMsByPlayer: [],
    activePlayerIndex: null,
    epochStartedAtMs: null,
    clockHash: INITIAL_MATCH_CLOCK_HASH,
    lastSequence: 0,
  });
  const timeoutClaimInFlightRef = useRef("");
  const disconnectForfeitInFlightRef = useRef(new Set());
  const localDisconnectObservationsRef = useRef(new Map());
  const peerServerLabelRef = useRef(describePeerServer(initialPeerOptions));
  const hostMessageQueueRef = useRef(Promise.resolve());
  const clientMessageQueueRef = useRef(Promise.resolve());
  const peerMessageQueueRef = useRef(Promise.resolve());
  const lobbyDeckUpdateVersionRef = useRef(0);
  const resyncingPeerIdsRef = useRef(new Set());
  const resyncWaitersRef = useRef([]);
  const submissionIdleWaitersRef = useRef([]);
  const actionSubmissionStartedAtMsRef = useRef(0);
  const awaitingStateResyncRef = useRef(false);
  const resyncInProgressRef = useRef(false);
  const auditKeyPairRef = useRef(null);
  const auditEncryptionKeyPairRef = useRef(null);
  const auditPublicKeyRef = useRef("");
  const auditEncryptionPublicKeyRef = useRef("");
  const auditStateHashRef = useRef(INITIAL_AUDIT_STATE_HASH);
  const initialPublicCheckpointHashRef = useRef("");
  const auditVerifyKeyCacheRef = useRef(new Map());
  const liveAuditTranscriptRef = useRef(null);
  const privateDeckManifestsRef = useRef(new Map());
  // Openings of other seats' cards this seat was shown (private decklists).
  const sealedOpeningsRef = useRef(createSealedOpeningStore());
  const localRevealedOpeningsRef = useRef(new Map());
  const ziffleKeyPairsRef = useRef(new Map());
  const ziffleShuffleWaitersRef = useRef(new Map());
  const ziffleRevealWaitersRef = useRef(new Map());
  const ziffleRevealTokenCacheRef = useRef(new Map());
  const ziffleActionRevealLocksRef = useRef(new Map());
  const verifiedAuditOpeningsRef = useRef(new Set());
  const rngCommitWaitersRef = useRef(new Map());
  const rngRevealWaitersRef = useRef(new Map());
  const rngCommitNoncesRef = useRef(new Map());
  const signedRngCommitmentsRef = useRef(new Map());
  const rngRevealCommitSetLocksRef = useRef(new Map());
  const timeoutVoteWaitersRef = useRef(new Map());
  const actionQuorumVoteWaitersRef = useRef(new Map());
  const signedActionQuorumVotesRef = useRef(new Map());
  const cryptoMaterialWaitersRef = useRef(new Map());
  const outboundCryptoMaterialRequestsRef = useRef(new Map());
  const pendingActionIntentsRef = useRef(new Map());
  const pendingActionIntentTimeoutsRef = useRef(new Map());
  const ignoredActionIntentKeysRef = useRef(new Map());
  // Locally observed protocol waits (requester awaiting a responder), keyed
  // `${requester}:${requestId}`, plus observed action intents (`intent:${key}`).
  const protocolWaitObservationsRef = useRef(new Map());
  const actionIntentOpeningPreviewKeysRef = useRef(new Map());
  const reconnectChallengesRef = useRef(new Map());
  const privateViewDisclosuresRef = useRef(new Map());
  const liveZiffleCeremoniesRef = useRef(new Map());
  const localZiffleCeremonyLookupRef = useRef(new Map());
  const ziffleOpeningPositionsRef = useRef(new Map());
  const ziffleHandRevealKeyRef = useRef("");
  const ziffleHandRevealQuickKeyRef = useRef("");
  const localZiffleRevealInFlightRef = useRef(null);
  const verifiedShuffleProofsRef = useRef(new Set());
  const ziffleShufflePerfRef = useRef([]);
  const relayedActionIdsRef = useRef(new Set());
  const applyingSequencedActionsRef = useRef(new Map());
  const pendingSequencedActionsRef = useRef(new Map());
  const drainingPendingSequencedActionsRef = useRef(false);
  const actionCryptoRequirementsRef = useRef(new Map());
  const matchClockObservationExemptSequenceRef = useRef(0);
  const ensureDirectPeerConnectionsRef = useRef(() => {});

  useEffect(() => {
    gameRef.current = game;
  }, [game]);

  useEffect(() => {
    if (!subscribeState && !servicesRef.current.hasOptimisticRuntime?.()) stateRef.current = state;
  }, [state, subscribeState]);

  // Command sequencing must see publications immediately, even while React
  // is yielding the corresponding board render to pointer/animation work.
  useEffect(() => {
    if (!subscribeState) return undefined;
    return subscribeState(snapshot => {
      if (!servicesRef.current.hasOptimisticRuntime?.()) stateRef.current = snapshot;
    });
  }, [subscribeState]);

  useEffect(() => {
    peerRef.current?.advertise?.({
      available: multiplayer.role === "host" && multiplayer.mode === "lobby"
        && !multiplayer.matchStarted && multiplayer.players.length < multiplayer.desiredPlayers,
      name: multiplayer.localName,
      format: multiplayer.format,
      securityMode: multiplayer.securityMode,
      playerCount: multiplayer.players.length,
      desiredPlayers: multiplayer.desiredPlayers,
    });
  }, [multiplayer]);

  // updateMultiplayer owns multiplayerRef so async message handlers can observe
  // state changes before React commits the next render. Mirroring rendered state
  // back into the ref here can regress the ref to an older render during fast
  // peer message sequences.

  const servicesRef = useRef({});
  const protocolActionOrderRef = useRef(null);
  if (!protocolActionOrderRef.current) {
    protocolActionOrderRef.current = createProtocolActionOrder({
      head: () => Number(multiplayerRef.current.lastAppliedSequence || 0),
      matchId: () => servicesRef.current.currentAuditMatchId?.() || "",
      timeoutMs: PROTOCOL_RESPONSE_TIMEOUT_MS,
      onWait: metadata => recordPeerSyncPerf("protocol_request:wait_preceding_action", metadata),
    });
  }
  servicesRef.current.waitForProtocolActionHead = (message, label, options) =>
    protocolActionOrderRef.current.wait(message, label, options);
  servicesRef.current.notifyProtocolActionHead = () => protocolActionOrderRef.current.notify();
  servicesRef.current.resetProtocolActionOrder = reason => protocolActionOrderRef.current.reset(reason);
  useEffect(() => () => protocolActionOrderRef.current.reset("Lobby closed"), []);

  // End-of-match disclosure: once the match (or the local player's part of
  // it) is over, open the hidden cards still owed and verify the peers'.
  useEffect(() => {
    const onEnded = (snapshot) => {
      if (!snapshot) return;
      if (servicesRef.current.hasPendingOptimisticActions?.()) return;
      const ended = Boolean(snapshot.game_over)
        || (snapshot.players || []).some((player) =>
          player?.has_lost || player?.hasLost || player?.has_left_game || player?.hasLeftGame
        );
      if (!ended) return;
      void Promise.resolve(servicesRef.current.onEndOfMatchRuntimeState?.(snapshot)).catch(() => {});
    };
    if (subscribeState) return subscribeState(onEnded);
    onEnded(state);
    return undefined;
  }, [state, subscribeState]);

  const peerLobbyBase = {
    game, state, setState, setStatus, applySyncedCommand, createPeer, multiplayer, setMultiplayer, matchClockStore,
    peerRef, hostConnectionRef, clientConnectionsRef, peerConnectionsRef, connectionHeartbeatsRef,
    matchStartPayloadRef, actionHistoryRef, gameRef, stateRef, multiplayerRef, peerOptionsRef,
    peerHeartbeatConfigRef, matchClockConfigRef, matchClockRef, timeoutClaimInFlightRef,
    disconnectForfeitInFlightRef, localDisconnectObservationsRef, peerServerLabelRef,
    hostMessageQueueRef, clientMessageQueueRef, peerMessageQueueRef, resyncingPeerIdsRef,
    resyncWaitersRef, submissionIdleWaitersRef, actionSubmissionStartedAtMsRef, awaitingStateResyncRef, resyncInProgressRef,
    auditKeyPairRef, auditEncryptionKeyPairRef, auditPublicKeyRef, auditEncryptionPublicKeyRef,
    auditStateHashRef, initialPublicCheckpointHashRef, auditVerifyKeyCacheRef, liveAuditTranscriptRef,
    privateDeckManifestsRef, sealedOpeningsRef, localRevealedOpeningsRef, ziffleKeyPairsRef, ziffleShuffleWaitersRef,
    ziffleRevealWaitersRef, ziffleRevealTokenCacheRef, ziffleActionRevealLocksRef, verifiedAuditOpeningsRef, rngCommitWaitersRef,
    rngRevealWaitersRef, rngCommitNoncesRef, signedRngCommitmentsRef, rngRevealCommitSetLocksRef,
    timeoutVoteWaitersRef, actionQuorumVoteWaitersRef, signedActionQuorumVotesRef,
    cryptoMaterialWaitersRef, outboundCryptoMaterialRequestsRef, pendingActionIntentsRef,
    pendingActionIntentTimeoutsRef, ignoredActionIntentKeysRef, protocolWaitObservationsRef, actionIntentOpeningPreviewKeysRef,
    reconnectChallengesRef, privateViewDisclosuresRef, liveZiffleCeremoniesRef,
    localZiffleCeremonyLookupRef, ziffleOpeningPositionsRef, ziffleHandRevealKeyRef,
    ziffleHandRevealQuickKeyRef, localZiffleRevealInFlightRef, verifiedShuffleProofsRef,
    ziffleShufflePerfRef, relayedActionIdsRef, applyingSequencedActionsRef, pendingSequencedActionsRef,
    drainingPendingSequencedActionsRef, actionCryptoRequirementsRef,
    matchClockObservationExemptSequenceRef, ensureDirectPeerConnectionsRef,
  };

  const optimisticState = useOptimisticPeerState({ ...peerLobbyBase }, servicesRef);
  Object.assign(servicesRef.current, optimisticState);
  peerLobbyBase.setState = optimisticState.setVerifiedState;
  peerLobbyBase.applySyncedCommand = (command, label, options) => applySyncedCommand(command, label, {
    ...options, runtimeGame: gameRef.current,
  });

  const connections = usePeerLobbyConnections(peerLobbyBase, servicesRef);
  const { actionBroadcastResponseTimeoutMs, actionIntentKeyFromProtocolClaim, beginPeerWait, broadcastActionIntentCancel, broadcastActionIntentProgress, clearPeerWait, clearPendingActionIntent, currentAuditMatchId, ensureAuditIdentity, ensureZiffleIdentity, publicZiffleKey, rememberIgnoredActionIntentKey, signActionIntentForCommand, signPlayerGenesis, startActionIntentProgressBroadcast, updateMultiplayer, updatePeerWait, waitForPendingActionIntentBeforeLocalSubmit, waitForSubmissionIdle } = connections;
  Object.assign(servicesRef.current, connections);

  const auditMaterial = usePeerLobbyAuditMaterial(peerLobbyBase, servicesRef);
  const { buildLocalDeckAuditManifest, buildLocalOpeningsForCommand, buildLocalRequirementOpeningsForRequirements, buildSequencedActionAudit, currentPublicAuditCheckpointHash, previewAuditOpeningInInspector, previewRequirementsForCommand, revealAuditOpenings, verifyAuditSatisfiesCryptoRequirements, verifySequencedActionAudit } = auditMaterial;
  Object.assign(servicesRef.current, auditMaterial);

  const cryptoResync = usePeerLobbyCryptoResync(peerLobbyBase, servicesRef);
  const { appendAppliedSequencedAction, buildLocalPrivateViewProofsForRequirements, buildMatchClockAuditForCommand, collectActionQuorumCertificate, collectDisconnectForfeitCertificateForCommand, collectProtocolResponseTimeoutCertificateForCommand, collectRemoteCryptoMaterialForRequirements, collectTimeoutCertificateForCommand, commitMatchClockAudit, createSequencedActionValidationSnapshot, currentHiddenRefForObjectId, currentStableIdForObjectId, filterOpeningsForCommandHiddenRefs, forfeitedPlayersForQuorum, freshCryptoRequirementsForSequence, injectCryptoMaterialForRequirements, leaveLobby, markMatchDisputed, protocolResponseTimeoutRoster, publishCurrentRuntimeState, relaySequencedAction, rememberActionCryptoRequirements, restoreMatchClockRuntime, revealPrivateAuditProofsForLocalViewer, stageLocalMatchClockAudit, teardownPeer, updateMatchClockForState, validateDisconnectForfeitCommand, validateProtocolResponseTimeoutCommand, validateTimeoutForfeitCommand, verifyActionQuorumForMessage, verifyMatchClockAuditForAction, waitForPeerResyncs } = cryptoResync;
  Object.assign(servicesRef.current, cryptoResync);

  const validation = usePeerLobbyValidation(peerLobbyBase, servicesRef);
  const { applyVerifiedShuffleProofs, buildLocalRngRevealsForRequirements, buildLocalShuffleProofsForRequirements, drainPendingSequencedActions, restoreSequencedActionValidationSnapshotIfCurrent, revealLocalZiffleHand, routePeerIdForPlayer, verifyShuffleProofsForRequirements, viewedCardsStateHint } = validation;
  Object.assign(servicesRef.current, validation);
  servicesRef.current.applySequencedActionMessage = async (message, options = {}) => {
    await optimisticState.ensureOptimisticRuntime();
    return optimisticState.runVerifiedTask(() => validation.applySequencedActionMessage(message, options));
  };

  const trustedSequencer = useTrustedSequencer(peerLobbyBase, servicesRef);
  Object.assign(servicesRef.current, trustedSequencer);

  const endOfMatchDisclosure = usePeerLobbyEndOfMatchDisclosure(peerLobbyBase, servicesRef);
  Object.assign(servicesRef.current, endOfMatchDisclosure);

  const messaging = usePeerLobbyMessaging(peerLobbyBase, servicesRef);
  const { sendLobbyChat, broadcastLobbyState, createLobby, joinLobby, readyForRematch, startHostedMatch, startRematch, startRematchSideboarding, updateRematchDeck } = messaging;
  Object.assign(servicesRef.current, messaging);

  const tournamentWitness = usePeerLobbyTournamentWitness(peerLobbyBase, servicesRef);
  const { openWitnessChallenge } = tournamentWitness;
  Object.assign(servicesRef.current, tournamentWitness);

  // Sealed reveals of this lobby's match teach it the opened cards.
  useEffect(() => addZiffleRevealObserver(
    (input, reveals) => servicesRef.current.learnSealedRevealOpenings?.(input, reveals)
  ), []);

  const updateLobbyDeck = useCallback(
    async (updates) => {
      const currentSession = multiplayerRef.current;
      if (currentSession.matchStarted || currentSession.mode === "starting") {
        return;
      }

      const updateVersion = ++lobbyDeckUpdateVersionRef.current;

      const nextDeckText =
        typeof updates === "string"
          ? String(updates)
          : Object.prototype.hasOwnProperty.call(updates || {}, "deckText")
            ? String(updates.deckText || "")
            : currentSession.localDeckText;
      const nextCommanderText =
        typeof updates === "string"
          ? currentSession.localCommanderText
          : Object.prototype.hasOwnProperty.call(updates || {}, "commanderText")
            ? String(updates.commanderText || "")
            : currentSession.localCommanderText;
      // A rename travels with the deck submission: Verified seats sign their
      // name into the genesis, so the seat re-signs with it. Tournament seats
      // keep the name their organizer certified.
      const nextName =
        typeof updates === "object"
        && Object.prototype.hasOwnProperty.call(updates || {}, "name")
        && !currentSession.tournament?.tournamentId
          ? sanitizePlayerName(updates.name, currentSession.localName || "Player")
          : currentSession.localName;

      // Keep the editor controlled by the text the player just entered. Card
      // validation below is asynchronous, so waiting for it would replace
      // the value under the caret and let older keystrokes win the race.
      const optimisticSubmission = parseDeckSubmission(
        currentSession.format,
        nextDeckText,
        nextCommanderText,
      );
      updateMultiplayer((prev) => {
        if (prev.matchStarted || prev.mode === "starting") return prev;
        return {
          ...prev,
          localName: nextName,
          localDeckText: nextDeckText,
          localCommanderText: nextCommanderText,
          localDeckCount: optimisticSubmission.deckCount,
          localCommanderCount: optimisticSubmission.commanderCount,
        };
      });

      const isCurrentUpdate = () => {
        const latest = multiplayerRef.current;
        const currentIds = [
          currentSession.lobbyId,
          currentSession.hostPeerId,
          currentSession.localPeerId,
        ].filter(Boolean);
        const latestIds = [latest.lobbyId, latest.hostPeerId, latest.localPeerId].filter(Boolean);
        const sameSession = currentIds.length
          ? currentIds.some((id) => latestIds.includes(id))
          : latest.mode !== "idle";
        return updateVersion === lobbyDeckUpdateVersionRef.current
          && sameSession
          && !latest.matchStarted
          && latest.mode !== "starting";
      };

      // A card the engine cannot load used to block the match at start, after
      // every player had committed. Swapping it for a basic land here keeps
      // the deck the size it was submitted at and keeps the audit manifests,
      // which are built from this list, describing what actually gets played.
      const deckSubmission = await withSupportedCards(
        parseDeckSubmission(currentSession.format, nextDeckText, nextCommanderText),
        {
          communityFormat: currentSession.communityFormat,
          game: gameRef.current,
          onSubstitute: (substitutions) => {
            if (isCurrentUpdate()) {
              setStatus(`Unsupported cards replaced with basic lands: ${describeSubstitutions(substitutions)}`);
            }
          },
        },
      );
      if (!isCurrentUpdate()) return;
      const deckError = await privateLobbyDeckError(gameRef.current, currentSession.format, sessionSecurityMode(currentSession), deckSubmission);
      if (!isCurrentUpdate()) return;
      if (deckError) {
        deckSubmission.ready = false;
        setStatus(deckError, true);
      }
      // Match start rejects a missing or wrong circled-color note; say so now.
      const noteIssues = await submissionColorNoteIssues(gameRef.current, deckSubmission);
      if (!isCurrentUpdate()) return;
      if (noteIssues.length) setStatus(describeColorNoteIssues(noteIssues), true);
      rememberDefaultLobbyDeck(nextDeckText, nextCommanderText);
	      if (isTrustedMultiplayerSecurityMode(sessionSecurityMode(currentSession))) {
	        const nextSession = updateMultiplayer((prev) => ({
	          ...prev,
	          localDeckText: nextDeckText,
	          localCommanderText: nextCommanderText,
	          localDeckCount: deckSubmission.deckCount,
	          localCommanderCount: deckSubmission.commanderCount,
	          players:
	            prev.role === "host" && prev.localPeerId
	              ? reindexPlayers(
	                  prev.players.map((player) =>
	                    player.peerId === prev.localPeerId
	                      ? withDeckState(
	                          {
	                            ...player,
	                            stickers: deckSubmission.stickers,
	                            name: nextName,
	                            deckAuditManifest: null,
	                            deckSlotOpenings: [],
	                            ziffleKey: null,
	                            playerGenesisSignature: null,
	                          },
	                          prev.format,
	                          deckSubmission.deck,
	                          deckSubmission.commanders,
	                          deckSubmission.sideboard,
	                          { allowUnreleased: prev.allowUnreleased, communityFormat: prev.communityFormat }
	                        )
	                      : player
	                  )
	                )
	              : prev.players,
	        }));
	        if (nextSession.role === "host") {
	          broadcastLobbyState();
	          return;
	        }
	        const conn = hostConnectionRef.current;
	        if (nextSession.role === "client" && conn && conn.open !== false) {
	          safeSend(conn, {
	            type: "deck_update",
	            protocolVersion: PROTOCOL_VERSION,
	            name: nextName,
	            securityMode: MULTIPLAYER_SECURITY_TRUSTED,
	            deckAuditManifest: null,
	            deck: deckSubmission.deck,
	            sideboard: deckSubmission.sideboard,
	            stickers: deckSubmission.stickers,
	            deckSlotOpenings: [],
	            ziffleKey: null,
	            deckCount: deckSubmission.deckCount,
	            sideboardCount: deckSubmission.sideboard.length,
	            commanders: deckSubmission.commanders,
	            commanderCount: deckSubmission.commanderCount,
	            ready: deckSubmission.ready,
	          });
	        }
	        return;
	      }
      const {
        publicKey: auditPublicKey,
        encryptionPublicKey: auditEncryptionPublicKey,
      } = await ensureAuditIdentity();
      if (!isCurrentUpdate()) return;
      const resolvedLocalPlayerIndex = resolveLocalPlayerIndex(currentSession);
      const localPlayerIndex = resolvedLocalPlayerIndex ?? 0;
      const deckAuditManifest = await buildLocalDeckAuditManifest({
        matchId: currentSession.lobbyId || currentSession.hostPeerId || "pending",
        owner: localPlayerIndex,
        deck: deckSubmission.deck,
        sideboard: deckSubmission.sideboard,
        stickers: deckSubmission.stickers,
        commanders: deckSubmission.commanders,
        // Without an assigned seat the owner is a guess; persisting it could
        // shadow the real seat-0 deck in private manifest lookups.
        persist: resolvedLocalPlayerIndex != null,
      });
      if (!isCurrentUpdate()) return;
      const deckSlotOpenings = deckSlotOpeningsForManifest(deckAuditManifest);
      const ziffleKeyPair = await ensureZiffleIdentity({
        context: currentSession.lobbyId || currentSession.hostPeerId || "pending",
        deckCount: deckSubmission.deckCount || 60,
      });
      if (!isCurrentUpdate()) return;
      const localZiffleKey = publicZiffleKey(ziffleKeyPair, localPlayerIndex);
      const localGenesisPlayer = {
        peerId: currentSession.localPeerId,
        name: nextName,
        index: localPlayerIndex,
        auditPublicKey,
        auditEncryptionPublicKey,
        deckAuditManifest: publicDeckManifest(deckAuditManifest),
        ziffleKey: localZiffleKey,
        ...openDecklistPlayerFields({
          deck: deckSubmission.deck,
          sideboard: deckSubmission.sideboard,
          stickers: deckSubmission.stickers,
          commanders: deckSubmission.commanders,
          deckSlotOpenings,
          committed: true,
        }),
        deckCount: deckSubmission.deckCount,
        sideboardCount: deckSubmission.sideboard.length,
        commanderCount: deckSubmission.commanderCount,
      };
      const playerGenesisSignature = await signPlayerGenesis({
        matchId: currentSession.lobbyId || currentSession.hostPeerId || "pending",
        player: localGenesisPlayer,
      });
      if (!isCurrentUpdate()) return;
      const nextSession = updateMultiplayer((prev) => ({
        ...prev,
        localDeckText: nextDeckText,
        localCommanderText: nextCommanderText,
        localDeckCount: deckSubmission.deckCount,
        localCommanderCount: deckSubmission.commanderCount,
        players:
          prev.role === "host" && prev.localPeerId
            ? reindexPlayers(
                prev.players.map((player) =>
                  player.peerId === prev.localPeerId
                    ? withDeckState(
                        {
	                          ...player,
	                          stickers: deckSubmission.stickers,
	                          name: nextName,
	                          auditPublicKey,
		                          auditEncryptionPublicKey,
		                          deckAuditManifest: publicDeckManifest(deckAuditManifest),
                          deckSlotOpenings,
	                          ziffleKey: localZiffleKey,
	                          playerGenesisSignature,
                        },
                        prev.format,
                        deckSubmission.deck,
                        deckSubmission.commanders,
                        deckSubmission.sideboard,
                        { allowUnreleased: prev.allowUnreleased, communityFormat: prev.communityFormat, privateDeckError: deckError }
                      )
                     : player
                )
              )
            : prev.players,
      }));

      if (nextSession.role === "host") {
        broadcastLobbyState();
        return;
      }

      const conn = hostConnectionRef.current;
      if (nextSession.role === "client" && conn && conn.open !== false) {
        // The list stays private: the host gets its commitments, its counts and
        // this seat's own format check, which the end-of-match disclosure
        // holds it to.
        const ownLegality = lobbyDeckLegality(nextSession.format, deckSubmission.deck,
          deckSubmission.commanders, deckSubmission.sideboard,
          { allowUnreleased: nextSession.allowUnreleased, communityFormat: nextSession.communityFormat });
        safeSend(conn, {
          type: "deck_update",
	          protocolVersion: PROTOCOL_VERSION,
	          name: nextName,
	          auditPublicKey,
	          auditEncryptionPublicKey,
		          playerGenesisSignature,
          deckAuditManifest: publicDeckManifest(deckAuditManifest),
          deck: [],
          sideboard: [],
          stickers: deckSubmission.stickers,
          deckSlotOpenings: [],
          ziffleKey: localZiffleKey,
          deckCount: deckSubmission.deckCount,
          sideboardCount: deckSubmission.sideboard.length,
          commanders: deckSubmission.commanders,
          commanderCount: deckSubmission.commanderCount,
	          ready: deckSubmission.ready && (!ownLegality || ownLegality.ready),
          formatErrors: formatErrorsForLobby(ownLegality),
        });
      }
    },
    [
      broadcastLobbyState,
      buildLocalDeckAuditManifest,
      ensureZiffleIdentity,
      ensureAuditIdentity,
      publicZiffleKey,
      setStatus,
      signPlayerGenesis,
      updateMultiplayer,
    ]
  );

  function deferProtocolResponseTimeoutClaim(claim) {
    const matchId = currentAuditMatchId();
    void optimisticState.deferUntilVerifiedIdle(async () => {
      if (currentAuditMatchId() !== matchId || !multiplayerRef.current.matchStarted
        || isMatchDisputed(multiplayerRef.current)) return;
      await submitProtocolResponseTimeoutClaim(claim);
    }).catch(error => {
      setStatus(`Protocol timeout recovery failed: ${toErrorMessage(error)}`, true);
    });
  }

  // Every remaining seat sees the same silent player. Claims at one sequence
  // are signed forks of each other, so seats claim in order: the lowest one
  // still connected at once, the rest only if the seat is still in the match.
  async function takeForfeitClaimTurn(targetPlayerIndex) {
    const session = multiplayerRef.current;
    if (isTrustedMultiplayerSecurityMode(sessionSecurityMode(session))) return true;
    const matchId = currentAuditMatchId();
    const sequence = Number(session.lastAppliedSequence || 0);
    const rank = forfeitClaimRank({
      players: session.players, forfeited: forfeitedPlayersForQuorum(),
      target: targetPlayerIndex, claimant: session.localPlayerIndex,
    });
    if (rank > 0) await sleep(rank * FORFEIT_CLAIM_TURN_MS);
    return multiplayerRef.current.matchStarted && !isMatchDisputed(multiplayerRef.current)
      && currentAuditMatchId() === matchId
      && Number(multiplayerRef.current.lastAppliedSequence || 0) === sequence
      && !forfeitedPlayersForQuorum().has(Number(targetPlayerIndex));
  }

  async function submitProtocolResponseTimeoutClaim(claim) {
    if (!claim || typeof claim !== "object") return false;
    const targetPlayerIndex = normalizePlayerIndex(claim.targetPlayerIndex);
    if (targetPlayerIndex == null) return false;
    const timedOutActionIntentKey = actionIntentKeyFromProtocolClaim(claim);
    const players = reindexPlayers(matchStartPayloadRef.current?.players || multiplayerRef.current.players || []);
    const roster = protocolResponseTimeoutRoster(targetPlayerIndex);
    const threshold = protocolResponseTimeoutVoteThreshold(roster.length);
    const target = players.find((player) => Number(player.index) === Number(targetPlayerIndex));
    const targetName = String(claim.targetName || target?.name || `Player ${targetPlayerIndex + 1}`);
    if (timedOutActionIntentKey) {
      rememberIgnoredActionIntentKey(timedOutActionIntentKey, "protocol_response_timeout");
      clearPendingActionIntent(timedOutActionIntentKey);
    }
    // Tournament matches settle every liveness dispute through the witness.
    if (await openWitnessChallenge({
      accusedSeat: targetPlayerIndex,
      reason: "protocol_response_timeout",
      request: claim.requestPayload,
    })) {
      return true;
    }
    // Two active players: like a match-clock timeout, the claimant's own
    // observation decides and the target's validator disputes a false claim.
    if (threshold <= 0 && roster.length === 0) {
      markMatchDisputed(
        `Protocol response timeout from ${targetName}; no independent player can judge the claim.`,
        {
          type: "protocol_response_timeout",
          accusedPlayers: [targetPlayerIndex],
          claim: cloneMultiplayerPayload(claim),
        }
      );
      return true;
    }
    if (!await takeForfeitClaimTurn(targetPlayerIndex)) return true;
    const responseTimeoutMs = Math.max(
      1,
      Math.floor(Number(claim.responseTimeoutMs || PROTOCOL_RESPONSE_TIMEOUT_MS))
    );
    const requestedAtMs = Math.max(1, Math.floor(Number(claim.requestedAtMs || Date.now() - responseTimeoutMs)));
    const command = {
      type: "forfeit_player",
      player: targetPlayerIndex,
      reason: PROTOCOL_RESPONSE_TIMEOUT_REASON,
      timed_out_peer_id: String(claim.targetPeerId || target?.peerId || ""),
      request_type: String(claim.requestType || ""),
      request_id: String(claim.requestId || ""),
      request_payload_hash: String(claim.requestPayloadHash || ""),
      response_timeout_ms: responseTimeoutMs,
      requested_at_ms: requestedAtMs,
      eligible_at_ms: requestedAtMs + responseTimeoutMs,
      claimed_at_ms: Date.now(),
      basis_sequence: Number(claim.basisSequence ?? multiplayerRef.current.lastAppliedSequence ?? 0),
      ...(timedOutActionIntentKey ? { action_intent_key: timedOutActionIntentKey } : {}),
    };
    try {
      await submitMultiplayerCommand(
        command,
        `${targetName} forfeited by protocol response timeout`
      );
    } catch (err) {
      const failureReason = toErrorMessage(err);
      if (
        failureReason.includes("Protocol response timeout certificate")
        || failureReason.includes("Protocol-timeout vote")
        || failureReason.includes("protocol-timeout voter")
      ) {
        markMatchDisputed(
          `Protocol response timeout from ${targetName}; certificate quorum could not be completed.`,
          {
            type: "protocol_response_timeout_certificate_failed",
            accusedPlayers: [targetPlayerIndex],
            claim: cloneMultiplayerPayload(claim),
            command: cloneMultiplayerPayload(command),
            error: failureReason,
          }
        );
        return true;
      }
      throw err;
    }
    return true;
  }

  const submitVerifiedMultiplayerCommand = useCallback(
    async (command, label = "") => {
      const assertSubmissionActive = () => assertMatchNotDisputed(multiplayerRef.current, "Action submission");
      const runSubmissionPhase = async (...args) => {
        assertSubmissionActive();
        const result = await timePeerSyncPhase(...args);
        assertSubmissionActive();
        return result;
      };
      assertSubmissionActive();
      if (servicesRef.current.isRecoveringSequencedActions?.() && !isForfeitCommand(command)) {
        setStatus("Waiting for missing actions to be verified", true);
        return;
      }
      let session = multiplayerRef.current;
      if (!session.matchStarted) {
        setStatus("Match has not started yet", true);
        return;
      }
      if (session.submittingAction) {
        setStatus("Waiting for the previous action to sync");
        await runSubmissionPhase("submit_action:wait_previous_action", {}, () => waitForSubmissionIdle());
        session = multiplayerRef.current;
        if (!session.matchStarted) {
          setStatus("Match has not started yet", true);
          return;
        }
        if (session.submittingAction) {
          setStatus("Waiting for the previous action to sync");
          return;
        }
      }
      if (session.localPlayerIndex == null) {
        setStatus("Local player seat is not assigned", true);
        return;
      }
      if (awaitingStateResyncRef.current) {
        setStatus("Waiting for resync to finish");
        return;
      }
      const trustedMode = isTrustedMultiplayerSecurityMode(sessionSecurityMode(session));

      let stagedMatchClockRuntime = null;
      let stopActionIntentProgress = null;
      let localActionWaitId = null;
      let localSubmissionSnapshot = null;
      let localSubmissionCommitted = false;
      let signedActionIntent = null;
      let paymentDisclosure = null;
      const clearLocalActionWait = () => {
        if (localActionWaitId) {
          clearPeerWait(localActionWaitId);
          localActionWaitId = null;
        }
      };
      const stopLocalActionIntentProgress = () => {
        if (stopActionIntentProgress) {
          stopActionIntentProgress();
          stopActionIntentProgress = null;
        }
      };
      const cancelLocalActionIntent = (reason) => {
        stopLocalActionIntentProgress();
        if (signedActionIntent && !localSubmissionCommitted) {
          if (servicesRef.current.pinnedPaymentDisclosure?.(signedActionIntent)) return;
          rememberIgnoredActionIntentKey(actionIntentKey(signedActionIntent), reason || "local_action_cancelled");
          void Promise.resolve(broadcastActionIntentCancel(signedActionIntent, reason)).catch(() => {});
        }
      };
      updateMultiplayer((prev) => ({ ...prev, submittingAction: true }));
      try {
        if (localZiffleRevealInFlightRef.current) {
          setStatus("Waiting for hidden-card reveal payloads to finish");
          await localZiffleRevealInFlightRef.current;
        }
        if (resyncingPeerIdsRef.current.size > 0) {
          const waitId = beginPeerWait({
            kind: "peer_resync",
            title: "Waiting for peer resync",
            description:
              "One or more peers are recovering the game before another action can be submitted.",
          });
          setStatus("Waiting for peers to finish resyncing");
          try {
            await waitForPeerResyncs();
          } finally {
            clearPeerWait(waitId);
          }
        }
        let preSubmitState = gameRef.current ? await gameRef.current.uiState() : stateRef.current;
        assertSubmissionActive();
        if (!isDecisionCommandCompatible(preSubmitState?.decision, command)) {
          updateMultiplayer((prev) => ({ ...prev, submittingAction: false }));
          setStatus("That action is no longer available");
          return;
        }
        if (command?.type === "priority_action" && command.action_ref) {
          const objectId = Number(command.object_id ?? command.objectId ?? actionRefObjectId(command.action_ref));
          const hasStableId = command.object_stable_id != null || command.objectStableId != null;
          let priorityObjectMetadata = {};
          if (Number.isSafeInteger(objectId) && objectId > 0 && !hasStableId) {
            const stableId = await currentStableIdForObjectId(objectId);
            if (stableId != null) {
              priorityObjectMetadata.object_stable_id = stableId;
            }
          }
          const hasHiddenRef = command.object_hidden_ref != null || command.objectHiddenRef != null;
          if (Number.isSafeInteger(objectId) && objectId > 0 && !hasHiddenRef) {
            const hiddenRef = await currentHiddenRefForObjectId(objectId, { opaqueExile: isOpaqueExilePlayCommand(command) });
            if (hiddenRef) {
              priorityObjectMetadata.object_hidden_ref = hiddenRef;
            }
          }
          if (Number.isSafeInteger(objectId) && objectId > 0) {
            priorityObjectMetadata.object_id = objectId;
          }
          if (Object.keys(priorityObjectMetadata).length > 0) {
            command = {
              ...command,
              ...priorityObjectMetadata,
            };
          }
        }
        if (command?.type === "select_objects" && Array.isArray(command.object_ids)) {
          const objectIds = command.object_ids.map((objectId) => Number(objectId));
          const { stableIds, hiddenRefs } = selectObjectSyncMetadataForCommand(
            { ...command, object_ids: objectIds },
            preSubmitState
          );
          command = {
            ...command,
            object_ids: objectIds,
          };
          if (
            !Array.isArray(command.object_stable_ids)
            && !Array.isArray(command.objectStableIds)
            && stableIds.some((stableId) => stableId != null)
          ) {
            command.object_stable_ids = stableIds;
          }
          if (
            !Array.isArray(command.object_hidden_refs)
            && !Array.isArray(command.objectHiddenRefs)
            && hiddenRefs.some((hiddenRef) => hiddenRef != null)
          ) {
            command.object_hidden_refs = hiddenRefs;
          }
        }
        if (isSeatControlCommand(command) && !isOwnPassCancellation(command, session.localPlayerIndex)) {
          throw new Error("A player can only send seat controls for their own seat");
        }
        const expectedActor = preSubmitState?.decision?.player;
        const isTimeoutForfeit = isActionTimeoutForfeitCommand(command);
        const isDisconnectForfeit = isDisconnectTimeoutForfeitCommand(command);
        const isProtocolTimeoutForfeit = isProtocolResponseTimeoutForfeitCommand(command);
        const isWitnessForfeit = isWitnessForfeitCommand(command);
        const isSelfForfeit = isSelfForfeitCommand(command, session.localPlayerIndex);
        if (
          isForfeitCommand(command)
          && !isTimeoutForfeit
          && !isDisconnectForfeit
          && !isProtocolTimeoutForfeit
          && !isWitnessForfeit
        ) {
          if (Number(command.player) !== Number(session.localPlayerIndex)) {
            throw new Error("A player can only forfeit themselves");
          }
        }
        if (isTimeoutForfeit) {
          const liveState = gameRef.current ? await gameRef.current.uiState() : stateRef.current;
          updateMatchClockForState(liveState);
          if (!trustedMode && !timeoutCertificateFromCommand(command)) {
            const certificate = await collectTimeoutCertificateForCommand(command);
            if (certificate) {
              command = {
                ...command,
                timeout_certificate: certificate,
              };
            }
          }
          await validateTimeoutForfeitCommand(command, liveState, {
            skewMs: MATCH_CLOCK_CLAIM_SKEW_MS,
            skipCertificate: trustedMode,
          });
        } else if (isDisconnectForfeit) {
          if (!trustedMode && !disconnectCertificateFromCommand(command)) {
            const certificate = await collectDisconnectForfeitCertificateForCommand(command);
            if (certificate) {
              command = {
                ...command,
                disconnected_peer_id: command.disconnected_peer_id || certificate.forfeitedPeerId,
                disconnect_timeout_ms: certificate.disconnectTimeoutMs,
                disconnect_certificate: certificate,
              };
            }
          }
          await validateDisconnectForfeitCommand(command, {
            actorIndex: session.localPlayerIndex,
            skipCertificate: trustedMode,
          });
        } else if (isProtocolTimeoutForfeit) {
          if (
            !trustedMode
            && !command.protocol_timeout_certificate
            && !command.protocolTimeoutCertificate
          ) {
            const certificate = await collectProtocolResponseTimeoutCertificateForCommand(command);
            if (certificate) {
              command = {
                ...command,
                timed_out_peer_id: command.timed_out_peer_id || certificate.forfeitedPeerId,
                response_timeout_ms: certificate.responseTimeoutMs,
                requested_at_ms: certificate.requestedAtMs,
                protocol_timeout_certificate: certificate,
              };
            }
          }
          await validateProtocolResponseTimeoutCommand(command, {
            actorIndex: session.localPlayerIndex,
            skipCertificate: trustedMode,
          });
        } else if (isWitnessForfeit) {
          await servicesRef.current.validateWitnessForfeitCommand(command, {
            actorIndex: session.localPlayerIndex,
          });
        } else if (
          !isSelfForfeit
          && !isOwnPassCancellation(command, session.localPlayerIndex)
          && expectedActor !== null
          && expectedActor !== undefined
          && Number(expectedActor) !== Number(session.localPlayerIndex)
        ) {
          updateMultiplayer((prev) => ({ ...prev, submittingAction: false }));
          setStatus("It is not your turn to act");
          return;
        }
        // The command is signed (intent + audit envelope) and hashed locally but
        // crosses PeerJS, where BinaryPack turns `undefined` fields into `null`.
        // Freeze its wire form now so every signed/hashed copy matches what
        // peers receive and compare against `message.command`.
        assertSubmissionActive();
        command = wireStablePayload(command);
        const nextSequence = Number(multiplayerRef.current.lastAppliedSequence || 0) + 1;
        if (trustedMode) {
          await servicesRef.current.submitTrustedIntent(command, label || "");
          localSubmissionCommitted = true;
          assertSubmissionActive();
          setStatus("Action accepted by host");
          return;
        }
	        const showLocalActionWait = (patch = {}) => {
          const requestId = `local-action:${currentAuditMatchId()}:${nextSequence}`;
          const localName = playerNameForIndex(
            multiplayerRef.current.players,
            multiplayerRef.current.localPlayerIndex
          );
          const wait = {
            kind: "local_action",
            requestId,
            local: true,
            peerIndex: multiplayerRef.current.localPlayerIndex,
            peerName: localName || "You",
            title: "Working on your action",
            description:
              "Your browser is applying the action locally, producing hidden-card proofs, "
              + "and assembling the signed payload for peers.",
            operation: "Preparing action",
            ...patch,
          };
          if (localActionWaitId === requestId && multiplayerRef.current.peerWait?.requestId === requestId) {
            updatePeerWait(requestId, wait);
          } else {
            localActionWaitId = beginPeerWait(wait);
	          }
        };
        let localOpeningPreviewCount = 0;
        let localOpeningPreviewTotal = 0;
        const localOpeningPreviewKeys = new Set();
        let pendingOpeningPreview = null;
        let openingPreviewTimer = null;
        let lastOpeningPreviewFlushAt = 0;
        const broadcastLocalActionProgress = (
          phase = "payload_generation",
          responseTimeoutMs = ZIFFLE_REVEAL_TOKEN_TIMEOUT_MS_PER_CARD,
          extraPayload = {}
        ) => {
          if (!signedActionIntent) return;
          if (!localSubmissionCommitted && (paymentDisclosure?.required || paymentDisclosure?.active)) {
            // Labels, detail strings, and cardName can also identify a hand
            // source. Before acceptance all payment progress is count-only.
            extraPayload = openingPreparationProgress(extraPayload || {});
          }
          if (typeof stopActionIntentProgress?.update === "function") {
            stopActionIntentProgress.update(phase, responseTimeoutMs, extraPayload);
            return;
          }
          broadcastActionIntentProgress(
            signedActionIntent,
            phase,
            responseTimeoutMs,
            extraPayload
          );
        };
        const updateLocalActionProgress = (
          waitPatch = {},
          phase = "payload_generation",
          responseTimeoutMs = ZIFFLE_REVEAL_TOKEN_TIMEOUT_MS_PER_CARD,
          extraPayload = null
        ) => {
          assertSubmissionActive();
          showLocalActionWait(waitPatch);
          broadcastLocalActionProgress(
            phase,
            responseTimeoutMs,
            extraPayload || {
              operation: waitPatch.operation,
              detail: waitPatch.detail,
              cardName: waitPatch.cardName,
              zone: waitPatch.zone,
              progressCurrent: waitPatch.progressCurrent,
              progressTotal: waitPatch.progressTotal,
              title: waitPatch.title,
              description: waitPatch.description,
            }
          );
        };
        const previewBuiltLocalOpening = (opening, metadata = {}) => {
          const preview = actionOpeningPreviewFromOpening(opening, {
            zone: metadata.zone || "exile",
          });
          if (!preview) return;
          const previewKey = [
            preview.owner,
            opening?.slot ?? "",
            preview.objectId ?? "",
            preview.stableId ?? "",
            preview.position ?? "",
            preview.zone || "",
            preview.card || "",
          ].join(":");
          if (localOpeningPreviewKeys.has(previewKey)) return;
          localOpeningPreviewKeys.add(previewKey);
          localOpeningPreviewCount += 1;
          const metadataTotal = Number(metadata.total);
          localOpeningPreviewTotal = Math.max(
            localOpeningPreviewTotal,
            Number.isFinite(metadataTotal) && metadataTotal > 0 ? metadataTotal : 0,
            localOpeningPreviewCount
          );
          assertSubmissionActive();
          pendingOpeningPreview = {
            preview,
            progress: {
              progressCurrent: localOpeningPreviewCount,
              progressTotal: localOpeningPreviewTotal,
            },
          };
          // Each flush re-renders the board here and at every peer. A long
          // reveal opens dozens of cards back to back, so show the latest one
          // at most every OPENING_PREVIEW_FLUSH_MS instead of starving the
          // crypto pipeline on the same thread.
          if (openingPreviewTimer) return;
          const wait = OPENING_PREVIEW_FLUSH_MS - (Date.now() - lastOpeningPreviewFlushAt);
          if (wait <= 0) {
            flushOpeningPreview();
          } else {
            openingPreviewTimer = setTimeout(() => {
              openingPreviewTimer = null;
              // The action finished or failed meanwhile: its wait is gone.
              if (multiplayerRef.current.peerWait?.requestId !== localActionWaitId) return;
              try {
                flushOpeningPreview();
              } catch {
                // A cancelled submission reports through its own await chain.
              }
            }, wait);
          }
        };
        const flushOpeningPreview = () => {
          const pending = pendingOpeningPreview;
          pendingOpeningPreview = null;
          if (!pending) return;
          lastOpeningPreviewFlushAt = Date.now();
          const { preview, progress } = pending;
          previewAuditOpeningInInspector(preview, stateRef.current, {
            previewIndex: progress.progressCurrent - 1,
            previewTotal: progress.progressTotal,
            previewZone: preview.zone,
          });
          // Local inspection remains useful, but peer progress precedes the
          // accepted action. Its eventual signed payload carries the openings.
          const progressPayload = openingPreparationProgress(progress);
          updateLocalActionProgress(
            {
              kind: "local_ziffle_reveal",
              title: "Opening revealed card",
              operation: "Opening revealed card",
              cardName: preview.card,
              zone: preview.zone,
              ...progress,
            },
            "opening_preview",
            ZIFFLE_REVEAL_TOKEN_TIMEOUT_MS_PER_CARD,
            progressPayload
          );
        };
        const submitPerf = {
          seq: nextSequence,
          actor: session.localPlayerIndex == null ? null : Number(session.localPlayerIndex),
          command: summarizePeerCommand(command),
          decision_kind: String(preSubmitState?.decision?.kind || ""),
          decision_player: preSubmitState?.decision?.player == null
            ? null
            : Number(preSubmitState.decision.player),
          stack_size: Number(preSubmitState?.stack_size || 0),
        };
        recordPeerSyncPerf("submit_action:start", submitPerf);
        const preActionStateHash = String(auditStateHashRef.current || INITIAL_AUDIT_STATE_HASH);
        let preActionPublicCheckpointHash = "";
        const ensurePreActionPublicCheckpointHash = async () => {
          if (!preActionPublicCheckpointHash) {
            // Always hash the live engine: receivers check the intent against
            // their live pre-action state, and the previous action's recorded
            // post-hash goes stale if anything mutated the engine since then
            // (late async reveals, a resync import, a rollback).
            preActionPublicCheckpointHash = await currentPublicAuditCheckpointHash();
          }
          return preActionPublicCheckpointHash;
        };
        const ensureSignedActionIntent = async () => {
          if (!signedActionIntent) {
            signedActionIntent = await signActionIntentForCommand({
              seq: nextSequence,
              actorIndex: session.localPlayerIndex,
              command,
              prevStateHash: preActionStateHash,
              preActionPublicCheckpointHash: await ensurePreActionPublicCheckpointHash(),
            });
          }
          return signedActionIntent;
        };
        const pendingIntentCleared = await runSubmissionPhase("submit_action:wait_pending_intent", {}, () => waitForPendingActionIntentBeforeLocalSubmit(nextSequence, command));
        if (!pendingIntentCleared) {
          updateMultiplayer((prev) => ({ ...prev, submittingAction: false }));
          setStatus("Another action was signed first");
          return;
        }
        if (!isForfeitCommand(command)) {
          await servicesRef.current.restorePaymentDisclosureAtHead({ sequence: nextSequence, prevStateHash: preActionStateHash });
        }
        preSubmitState = gameRef.current ? await gameRef.current.uiState() : stateRef.current;
        if (Number(multiplayerRef.current.lastAppliedSequence || 0) !== nextSequence - 1) {
          updateMultiplayer((prev) => ({ ...prev, submittingAction: false }));
          setStatus("Another action was signed first");
          return;
        }
        if (!isDecisionCommandCompatible(preSubmitState?.decision, command)) {
          updateMultiplayer((prev) => ({ ...prev, submittingAction: false }));
          setStatus("That action is no longer available");
          return;
        }
        const refreshedExpectedActor = preSubmitState?.decision?.player;
        if (
          !isForfeitCommand(command)
          && !isOwnPassCancellation(command, session.localPlayerIndex)
          && refreshedExpectedActor !== null
          && refreshedExpectedActor !== undefined
          && Number(refreshedExpectedActor) !== Number(session.localPlayerIndex)
        ) {
          updateMultiplayer((prev) => ({ ...prev, submittingAction: false }));
          setStatus("It is not your turn to act");
          return;
        }
        paymentDisclosure = await servicesRef.current.paymentDisclosureForCommand(command);
        servicesRef.current.assertPaymentDisclosureIntent({ matchId: currentAuditMatchId(),
          seq: nextSequence, actorIndex: session.localPlayerIndex, prevStateHash: preActionStateHash, command });
        const clock = await buildMatchClockAuditForCommand({
          command,
          seq: nextSequence,
          actorIndex: session.localPlayerIndex,
          uiState: preSubmitState,
        });
	        await verifyMatchClockAuditForAction({
	          clock,
	          command,
	          seq: nextSequence,
	          actorIndex: session.localPlayerIndex,
	          uiState: preSubmitState,
	          skewMs: 0,
	          enforceObservationBounds: false,
	        });
        localSubmissionSnapshot = await timePeerSyncPhase("submit_action:validation_snapshot", {}, () => createSequencedActionValidationSnapshot());
        assertSubmissionActive();
        stagedMatchClockRuntime = stageLocalMatchClockAudit(clock);
        let cryptoRequirements = await runSubmissionPhase(
          "submit_action:preview_requirements",
          submitPerf,
          async () => filterCryptoRequirementsForCommand(
            command,
            preSubmitState,
            freshCryptoRequirementsForSequence(
              nextSequence,
              await previewRequirementsForCommand(command)
            )
          )
        );
        recordPeerSyncPerf("submit_action:preview_requirements:summary", {
          ...submitPerf,
          requirements: summarizeCryptoRequirementsForPerf(cryptoRequirements),
        });
        rememberActionCryptoRequirements(nextSequence, cryptoRequirements);
        let requestRemoteCryptoPreview = shouldRequestRemoteCryptoPreview(
          command,
          preSubmitState,
          cryptoRequirements
        );
        const actionMayNeedCryptoMaterial =
          cryptoRequirements.length > 0
          || commandMayProducePostApplyOpenings(command, preSubmitState, cryptoRequirements);
        await ensureSignedActionIntent();
        await servicesRef.current.pinBlindExileOpeningIntent(signedActionIntent);
        const initialActionProgress = {
          kind: "local_payload",
          title: "Preparing action payload",
          operation: actionMayNeedCryptoMaterial
            ? "Preparing hidden-card material"
            : "Preparing signed action",
          detail:
            cryptoRequirements.length > 0
              ? `${cryptoRequirements.length} crypto requirement${cryptoRequirements.length === 1 ? "" : "s"}`
              : "No hidden-card material required yet",
          actionIntentKey: actionIntentKey(signedActionIntent),
          progressCurrent: 0,
          progressTotal: Math.max(1, cryptoRequirements.length || 1),
        };
        showLocalActionWait(initialActionProgress);
        stopActionIntentProgress = startActionIntentProgressBroadcast(
          signedActionIntent,
          "payload_generation",
          actionMayNeedCryptoMaterial
            ? ZIFFLE_REVEAL_TOKEN_TIMEOUT_MS_PER_CARD
            : PROTOCOL_RESPONSE_TIMEOUT_MS,
          {
            operation: initialActionProgress.operation,
            detail: initialActionProgress.detail,
            progressCurrent: initialActionProgress.progressCurrent,
            progressTotal: initialActionProgress.progressTotal,
            title: initialActionProgress.title,
          }
        );
        if (cryptoRequirements.length > 0) {
          setStatus("Preparing cryptographic material for action");
        }
        updateLocalActionProgress({
          kind: "local_payload",
          operation: "Building random reveals",
          detail: `${cryptoRequirements.length} requirement${cryptoRequirements.length === 1 ? "" : "s"}`,
        }, "payload_generation");
        const rngReveals = await runSubmissionPhase(
          "submit_action:build_local_rng_reveals",
          {
            ...submitPerf,
            requirements: summarizeCryptoRequirementsForPerf(cryptoRequirements),
          },
          () => buildLocalRngRevealsForRequirements(
            cryptoRequirements,
            nextSequence,
            {
              command,
              actorIndex: session.localPlayerIndex,
              prevStateHash: preActionStateHash,
              publicCheckpointHash: preActionPublicCheckpointHash,
              actionIntent: signedActionIntent,
            }
          )
        );
        recordPeerSyncPerf("submit_action:build_local_rng_reveals:summary", {
          ...submitPerf,
          rng_reveals: Array.isArray(rngReveals) ? rngReveals.length : 0,
          bytes: payloadSizeBytes(rngReveals),
        });
        // Agree on randomness before proving any shuffle reached through a
        // random branch; the provisional preview may take a different branch.
        if (rngReveals.length > 0) {
          await injectCryptoMaterialForRequirements(
            cryptoRequirements.filter(requirement => requirement.type === "fair_random"),
            { rngReveals }, { randomnessOnly: true });
          cryptoRequirements = filterCryptoRequirementsForCommand(command, preSubmitState,
            freshCryptoRequirementsForSequence(nextSequence, await previewRequirementsForCommand(command)));
          rememberActionCryptoRequirements(nextSequence, cryptoRequirements, { replace: true });
          requestRemoteCryptoPreview = shouldRequestRemoteCryptoPreview(command, preSubmitState, cryptoRequirements);
        }
        updateLocalActionProgress({
          kind: "local_payload",
          operation: "Building local shuffle proofs",
          detail: `${cryptoRequirements.length} requirement${cryptoRequirements.length === 1 ? "" : "s"}`,
        }, "payload_generation");
        let shuffleProofs = await runSubmissionPhase(
          "submit_action:build_local_shuffle_proofs",
          {
            ...submitPerf,
            requirements: summarizeCryptoRequirementsForPerf(cryptoRequirements),
          },
          () => buildLocalShuffleProofsForRequirements(
            cryptoRequirements,
            nextSequence,
            { command }
          )
        );
        recordPeerSyncPerf("submit_action:build_local_shuffle_proofs:summary", {
          ...submitPerf,
          shuffle_proofs: Array.isArray(shuffleProofs) ? shuffleProofs.length : 0,
          bytes: payloadSizeBytes(shuffleProofs),
        });
        let actionCryptoOptions = {
          paymentDisclosure,
          command,
          seq: nextSequence,
          actorIndex: session.localPlayerIndex,
          prevStateHash: preActionStateHash,
          publicCheckpointHash: preActionPublicCheckpointHash,
          preActionPublicCheckpointHash,
          actionIntent: signedActionIntent,
          requirements: cryptoRequirements,
          shuffleProofs,
          rngReveals,
          uiState: preSubmitState,
          updateState: false,
        };
        await runSubmissionPhase(
          "submit_action:inject_crypto_material",
          {
            ...submitPerf,
            requirements: summarizeCryptoRequirementsForPerf(cryptoRequirements),
            shuffle_proofs: Array.isArray(shuffleProofs) ? shuffleProofs.length : 0,
            rng_reveals: Array.isArray(rngReveals) ? rngReveals.length : 0,
          },
          () => injectCryptoMaterialForRequirements(cryptoRequirements, {
            shuffleProofs,
          }, { ...actionCryptoOptions, randomnessOnly: shuffleProofs.length > 0 })
        );
        if (shuffleProofs.length > 0) {
          cryptoRequirements = await runSubmissionPhase(
            "submit_action:refresh_requirements_after_shuffle",
            submitPerf,
            async () => filterCryptoRequirementsForCommand(
              command,
              preSubmitState,
              freshCryptoRequirementsForSequence(
                nextSequence,
                await previewRequirementsForCommand(command)
              )
            )
          );
          recordPeerSyncPerf("submit_action:refresh_requirements_after_shuffle:summary", {
            ...submitPerf,
            requirements: summarizeCryptoRequirementsForPerf(cryptoRequirements),
          });
          rememberActionCryptoRequirements(nextSequence, cryptoRequirements, { replace: true });
          shuffleProofs = alignShuffleProofsWithRequirements(shuffleProofs, cryptoRequirements);
          requestRemoteCryptoPreview = shouldRequestRemoteCryptoPreview(
            command,
            preSubmitState,
            cryptoRequirements
          );
          actionCryptoOptions = {
            ...actionCryptoOptions,
            requirements: cryptoRequirements,
            shuffleProofs,
          };
          await injectCryptoMaterialForRequirements(cryptoRequirements, {
            shuffleProofs, rngReveals,
          }, { ...actionCryptoOptions, skipRandomness: true });
        }
        // A peer authorizes its material by previewing this command. When the
        // command itself reveals our hidden cards in public, that preview needs
        // their openings, so they go out with the request.
        const revealsOwnCards = command.type === "select_objects"
          && preSubmitState?.decision?.reveal_policy === "public"
          && cryptoRequirements.some((requirement) => String(requirement?.type || "") === "public_open"
            && Number(requirement.owner) !== Number(session.localPlayerIndex));
        const commandOpenings = revealsOwnCards
          ? await buildLocalOpeningsForCommand(command, cryptoRequirements, actionCryptoOptions)
          : [];
        let remoteCryptoMaterial = await runSubmissionPhase(
          "submit_action:collect_remote_crypto_material_pre",
          {
            ...submitPerf,
            requirements: summarizeCryptoRequirementsForPerf(cryptoRequirements),
            request_preview: requestRemoteCryptoPreview,
          },
          () => collectRemoteCryptoMaterialForRequirements(
            cryptoRequirements,
            {
              command,
              seq: nextSequence,
              actorIndex: session.localPlayerIndex,
              requestPreview: requestRemoteCryptoPreview,
              paymentDisclosure,
              shuffleProofs,
              rngReveals,
              openings: commandOpenings,
              prevStateHash: preActionStateHash,
              publicCheckpointHash: preActionPublicCheckpointHash,
              actionIntent: signedActionIntent,
            }
          )
        );
        updateLocalActionProgress({
          kind: "local_payload",
          operation: "Opening remote hidden-card material",
          detail: `${Array.isArray(remoteCryptoMaterial.openings) ? remoteCryptoMaterial.openings.length : 0} opening${Array.isArray(remoteCryptoMaterial.openings) && remoteCryptoMaterial.openings.length === 1 ? "" : "s"}`,
        }, "crypto_material");
        recordPeerSyncPerf("submit_action:collect_remote_crypto_material_pre:summary", {
          ...submitPerf,
          material: summarizeCryptoMaterialForPerf(remoteCryptoMaterial),
        });
        await runSubmissionPhase(
          "submit_action:reveal_remote_openings_pre",
          {
            ...submitPerf,
            openings: Array.isArray(remoteCryptoMaterial.openings) ? remoteCryptoMaterial.openings.length : 0,
          },
          () => revealAuditOpenings(remoteCryptoMaterial.openings || [], {
            timing: "pre",
            shuffleProofs,
            updateState: false,
          })
        );
        let preOpenings = await runSubmissionPhase(
          "submit_action:build_local_openings_pre",
          {
            ...submitPerf,
            requirements: summarizeCryptoRequirementsForPerf(cryptoRequirements),
          },
          async () => mergeAuditOpenings(
            await buildLocalOpeningsForCommand(command, cryptoRequirements, {
              ...actionCryptoOptions,
              onOpeningBuilt: previewBuiltLocalOpening,
            }),
            await buildLocalRequirementOpeningsForRequirements(
              cryptoRequirements.filter((requirement) => requirement.timing === "pre"),
              {
                ...actionCryptoOptions,
                timing: "pre",
                onOpeningBuilt: previewBuiltLocalOpening,
              }
            )
          )
        );
        recordPeerSyncPerf("submit_action:build_local_openings_pre:summary", {
          ...submitPerf,
          openings: Array.isArray(preOpenings) ? preOpenings.length : 0,
          bytes: payloadSizeBytes(preOpenings),
        });
        // Previewed public moves must open their source identities before
        // execution, so replacement effects and triggers see real cards.
        await revealAuditOpenings(preOpenings, {
          timing: "pre",
          command,
          shuffleProofs,
          updateState: false,
        });
        // Hydrating a future public card can expose another shuffle (for
        // example a shuffle replacement during mill). Finish that protocol
        // work before executing any part of the authoritative command.
        const reuseEmptyPreview = canReuseEmptyCryptoPreview({
          requirements: cryptoRequirements,
          rngReveals,
          shuffleProofs,
          localOpenings: preOpenings,
          remoteOpenings: remoteCryptoMaterial.openings,
          remotePrivateViewProofs: remoteCryptoMaterial.privateViewProofs,
        });
        if (reuseEmptyPreview) {
          recordPeerSyncPerf("submit_action:reuse_empty_preview", submitPerf);
        }
        updateLocalActionProgress({
          kind: "engine_work",
          operation: "Validating action requirements",
          detail: label || summarizePeerCommand(command)?.type || String(command?.type || "action"),
        }, "engine_work", PROTOCOL_RESPONSE_TIMEOUT_MS);
        for (let pass = 0; pass < 256; pass++) {
          assertSubmissionActive();
          const refreshed = pass === 0 && reuseEmptyPreview
            ? cryptoRequirements
            : filterCryptoRequirementsForCommand(command, preSubmitState,
              freshCryptoRequirementsForSequence(nextSequence, await previewRequirementsForCommand(command)));
          const missing = missingShuffleRequirements(refreshed, shuffleProofs);
          if (!missing.length) {
            cryptoRequirements = refreshed;
            break;
          }
          if (pass === 255) throw new Error("Action exceeded the private shuffle epoch limit");
          const nextProofs = await buildLocalShuffleProofsForRequirements([missing[0]], nextSequence,
            { command, precedingProofs: shuffleProofs });
          shuffleProofs = mergeShuffleProofs(shuffleProofs, nextProofs);
          await injectCryptoMaterialForRequirements([missing[0]], { shuffleProofs, rngReveals },
            { ...actionCryptoOptions, randomnessOnly: true });
          cryptoRequirements = filterCryptoRequirementsForCommand(command, preSubmitState,
            freshCryptoRequirementsForSequence(nextSequence, await previewRequirementsForCommand(command)));
          rememberActionCryptoRequirements(nextSequence, cryptoRequirements, { replace: true });
          actionCryptoOptions = { ...actionCryptoOptions, requirements: cryptoRequirements, shuffleProofs,
            openings: mergeAuditOpenings(preOpenings, remoteCryptoMaterial.openings || []) };
          const additionalRemote = await collectRemoteCryptoMaterialForRequirements(cryptoRequirements, {
            ...actionCryptoOptions, requestPreview: true,
            publicCheckpointHash: preActionPublicCheckpointHash,
          });
          remoteCryptoMaterial = { ...remoteCryptoMaterial,
            openings: mergeAuditOpenings(remoteCryptoMaterial.openings || [], additionalRemote.openings || []),
            privateViewProofs: [...(remoteCryptoMaterial.privateViewProofs || []), ...(additionalRemote.privateViewProofs || [])] };
          const additionalLocal = await buildLocalRequirementOpeningsForRequirements(
            cryptoRequirements.filter(requirement => requirement.timing === "pre"),
            { ...actionCryptoOptions, timing: "pre", onOpeningBuilt: previewBuiltLocalOpening });
          preOpenings = mergeAuditOpenings(preOpenings, additionalLocal);
          await revealAuditOpenings(mergeAuditOpenings(preOpenings, remoteCryptoMaterial.openings || []), {
            ...actionCryptoOptions, timing: "pre", updateState: false,
          });
        }
        const publishAppliedStateImmediately = false;
        const expectedPreviousSequence = nextSequence - 1;
        const latestAppliedSequenceBeforeApply = Number(multiplayerRef.current.lastAppliedSequence || 0);
        const latestHistorySequenceBeforeApply = Number(
          actionHistoryRef.current.at(-1)?.seq ?? latestAppliedSequenceBeforeApply
        );
        if (
          awaitingStateResyncRef.current
          || latestAppliedSequenceBeforeApply !== expectedPreviousSequence
          || latestHistorySequenceBeforeApply !== expectedPreviousSequence
        ) {
          cancelLocalActionIntent("Local action was superseded before local apply");
          if (localSubmissionSnapshot) {
            await restoreSequencedActionValidationSnapshotIfCurrent(localSubmissionSnapshot);
          } else if (stagedMatchClockRuntime) {
            restoreMatchClockRuntime(stagedMatchClockRuntime, stateRef.current);
            stagedMatchClockRuntime = null;
          }
          updateMultiplayer((prev) => ({ ...prev, submittingAction: false }));
          clearLocalActionWait();
          setStatus("Another action was signed first");
          return;
        }
        const liveStateBeforeApply = gameRef.current ? await gameRef.current.uiState() : stateRef.current;
        if (!isDecisionCommandCompatible(liveStateBeforeApply?.decision, command)) {
          cancelLocalActionIntent("Action is no longer available before local apply");
          if (localSubmissionSnapshot) {
            await restoreSequencedActionValidationSnapshotIfCurrent(localSubmissionSnapshot);
          } else if (stagedMatchClockRuntime) {
            restoreMatchClockRuntime(stagedMatchClockRuntime, stateRef.current);
            stagedMatchClockRuntime = null;
          }
          updateMultiplayer((prev) => ({ ...prev, submittingAction: false }));
          clearLocalActionWait();
          setStatus("That action is no longer available");
          return;
        }
        const expectedActorBeforeApply = liveStateBeforeApply?.decision?.player;
        if (
          !isForfeitCommand(command)
          && !isOwnPassCancellation(command, session.localPlayerIndex)
          && expectedActorBeforeApply !== null
          && expectedActorBeforeApply !== undefined
          && Number(expectedActorBeforeApply) !== Number(session.localPlayerIndex)
        ) {
          cancelLocalActionIntent("Action actor no longer has priority before local apply");
          if (localSubmissionSnapshot) {
            await restoreSequencedActionValidationSnapshotIfCurrent(localSubmissionSnapshot);
          } else if (stagedMatchClockRuntime) {
            restoreMatchClockRuntime(stagedMatchClockRuntime, stateRef.current);
            stagedMatchClockRuntime = null;
          }
          updateMultiplayer((prev) => ({ ...prev, submittingAction: false }));
          clearLocalActionWait();
          setStatus("It is not your turn to act");
          return;
        }
        updateLocalActionProgress({
          kind: "engine_work",
          title: "Resolving action locally",
          operation: "Engine applying command",
          detail: label || summarizePeerCommand(command)?.type || String(command?.type || "action"),
        }, "engine_work", PROTOCOL_RESPONSE_TIMEOUT_MS);
        setStatus("Engine is applying the action locally");
        let appliedState = await runSubmissionPhase(
          "submit_action:apply_synced_command",
          {
            ...submitPerf,
            publish_state: publishAppliedStateImmediately,
          },
          () => applySyncedCommand(command, label || "", {
            runtimeGame: gameRef.current,
            actorIndex: session.localPlayerIndex,
            sequence: nextSequence,
            publishState: publishAppliedStateImmediately,
          })
        );
        const appliedRequirements = await runSubmissionPhase(
          "submit_action:applied_requirements_from_state",
          submitPerf,
          async () => filterCryptoRequirementsForCommand(
            command,
            preSubmitState,
            freshCryptoRequirementsForSequence(
              nextSequence,
              cryptoRequirementsFromState(appliedState)
            )
          )
        );
        recordPeerSyncPerf("submit_action:applied_requirements_from_state:summary", {
          ...submitPerf,
          requirements: summarizeCryptoRequirementsForPerf(appliedRequirements),
        });
        rememberActionCryptoRequirements(nextSequence, appliedRequirements);
        if (shuffleProofs.length > 0) {
          shuffleProofs = alignShuffleProofsWithRequirements(
            shuffleProofs,
            appliedRequirements.length > 0 ? appliedRequirements : cryptoRequirements
          );
        }
        const postShuffleRequirements = missingShuffleRequirements(
          appliedRequirements,
          shuffleProofs
        );
        if (postShuffleRequirements.length > 0 && Number(matchStartPayloadRef.current?.protocolVersion) >= 15) {
          throw new Error("A private shuffle was not prepared before command execution");
        }
        if (postShuffleRequirements.length > 0) {
          const postShuffleProofs = await runSubmissionPhase(
            "submit_action:build_local_post_shuffle_proofs",
            {
              ...submitPerf,
              requirements: summarizeCryptoRequirementsForPerf(postShuffleRequirements),
            },
            () => buildLocalShuffleProofsForRequirements(
              postShuffleRequirements,
              nextSequence
            )
          );
          shuffleProofs = mergeShuffleProofs(shuffleProofs, postShuffleProofs);
        }
        await runSubmissionPhase(
          "submit_action:verify_shuffle_proofs",
          {
            ...submitPerf,
            requirements: summarizeCryptoRequirementsForPerf([...cryptoRequirements, ...appliedRequirements]),
            shuffle_proofs: Array.isArray(shuffleProofs) ? shuffleProofs.length : 0,
          },
          () => verifyShuffleProofsForRequirements(
            [...cryptoRequirements, ...appliedRequirements],
            shuffleProofs,
            { seq: nextSequence }
          )
        );
        const shuffleApplicationRequirements = [
          ...appliedRequirements,
          ...cryptoRequirements,
        ];
        const localizedShuffleProofs = alignShuffleProofsWithRequirements(
          shuffleProofs,
          shuffleApplicationRequirements
        );
        await runSubmissionPhase(
          "submit_action:apply_verified_shuffle_proofs",
          {
            ...submitPerf,
            shuffle_proofs: Array.isArray(localizedShuffleProofs) ? localizedShuffleProofs.length : 0,
          },
          () => applyVerifiedShuffleProofs(localizedShuffleProofs, {
            requirements: shuffleApplicationRequirements,
          })
        );
        // Remote post openings are revealed after the verified shuffles are
        // applied, the same order peers use when they apply this action, so a
        // card still in a shuffled library is opened against the post-shuffle
        // ceremony on every seat and is not re-redacted by the reseal.
        const remotePostOpeningState = await runSubmissionPhase(
          "submit_action:reveal_remote_openings_post",
          {
            ...submitPerf,
            openings: Array.isArray(remoteCryptoMaterial.openings) ? remoteCryptoMaterial.openings.length : 0,
          },
          () => revealAuditOpenings(
            remoteCryptoMaterial.openings || [],
            {
              timing: "post",
              shuffleProofs,
              updateState: false,
            }
          )
        );
        if (remotePostOpeningState) {
          appliedState = remotePostOpeningState;
        }
        await runSubmissionPhase(
          "submit_action:reveal_local_ziffle_hand",
          {
            ...submitPerf,
            requirements: summarizeCryptoRequirementsForPerf([...cryptoRequirements, ...appliedRequirements]),
          },
          () => revealLocalZiffleHand(matchStartPayloadRef.current, {
            skipIfHandUnchanged: true,
            stateHint: appliedState,
            command,
            seq: nextSequence,
            actorIndex: session.localPlayerIndex,
            actionIntent: signedActionIntent,
            requirements: [...cryptoRequirements, ...appliedRequirements],
            shuffleProofs,
            rngReveals,
            updateState: false,
          })
        );
        const openingRequirements = appliedRequirements.length > 0
          ? [...cryptoRequirements, ...appliedRequirements]
          : cryptoRequirements;
        const missingRemotePostOpenRequirements = missingRemotePublicOpenRequirements(
          openingRequirements,
          remoteCryptoMaterial,
          session.localPlayerIndex
        );
        recordPeerSyncPerf("submit_action:missing_remote_post_open_requirements", {
          ...submitPerf,
          requirements: summarizeCryptoRequirementsForPerf(missingRemotePostOpenRequirements),
        });
        if (missingRemotePostOpenRequirements.length > 0) {
          updateLocalActionProgress({
            kind: "crypto_material",
            title: "Requesting post-action openings",
            operation: "Waiting for peer opening material",
            detail:
              `${missingRemotePostOpenRequirements.length} requirement`
              + `${missingRemotePostOpenRequirements.length === 1 ? "" : "s"}`,
          }, "crypto_material");
          const postRemoteCryptoMaterial = await runSubmissionPhase(
            "submit_action:collect_remote_crypto_material_post",
            {
              ...submitPerf,
              requirements: summarizeCryptoRequirementsForPerf(missingRemotePostOpenRequirements),
            },
            async () => collectRemoteCryptoMaterialForRequirements(
              missingRemotePostOpenRequirements,
              {
                command,
                seq: nextSequence,
                actorIndex: session.localPlayerIndex,
                shuffleProofs,
                rngReveals,
                openings: mergeAuditOpenings(preOpenings, remoteCryptoMaterial.openings || []),
                prevStateHash: preActionStateHash,
                publicCheckpointHash: await ensurePreActionPublicCheckpointHash(),
                actionIntent: await ensureSignedActionIntent(),
                paymentDisclosure,
              }
            )
          );
          remoteCryptoMaterial = {
            openings: mergeAuditOpenings(
              remoteCryptoMaterial.openings,
              postRemoteCryptoMaterial.openings
            ),
            privateViewProofs: mergePrivateViewProofs(
              remoteCryptoMaterial.privateViewProofs,
              postRemoteCryptoMaterial.privateViewProofs
            ),
          };
          const postRemoteOpeningState = await runSubmissionPhase(
            "submit_action:reveal_remote_openings_post_missing",
            {
              ...submitPerf,
              openings: Array.isArray(postRemoteCryptoMaterial.openings)
                ? postRemoteCryptoMaterial.openings.length
                : 0,
            },
            () => revealAuditOpenings(postRemoteCryptoMaterial.openings || [], {
              timing: "post",
              shuffleProofs,
              updateState: false,
            })
          );
          if (postRemoteOpeningState) {
            appliedState = postRemoteOpeningState;
          }
        }
        const expectedOpeningPreviewTotal = expectedLocalPublicOpeningPreviewCount(
          openingRequirements,
          session.localPlayerIndex
        );
        localOpeningPreviewTotal = Math.max(
          localOpeningPreviewTotal,
          expectedOpeningPreviewTotal
        );
        updateLocalActionProgress({
          kind: "local_ziffle_reveal",
          title: "Generating reveal openings",
          operation: "Building local public openings",
          detail:
            `${openingRequirements.length} requirement`
            + `${openingRequirements.length === 1 ? "" : "s"}`,
          progressCurrent: 0,
          progressTotal: expectedOpeningPreviewTotal || null,
        }, "opening_generation");
        const postOpenings = await runSubmissionPhase(
          "submit_action:build_local_openings_post",
          {
            ...submitPerf,
            requirements: summarizeCryptoRequirementsForPerf(openingRequirements),
          },
	          () => buildLocalOpeningsForCommand(command, openingRequirements, {
	            ...actionCryptoOptions,
	            requirements: openingRequirements,
	            timing: "post",
	            forceZiffleOpeningProof: true,
	            onOpeningBuilt: previewBuiltLocalOpening,
	          })
	        );
        recordPeerSyncPerf("submit_action:build_local_openings_post:summary", {
          ...submitPerf,
          openings: Array.isArray(postOpenings) ? postOpenings.length : 0,
          bytes: payloadSizeBytes(postOpenings),
        });
        const localRequirementOpenings = await runSubmissionPhase(
          "submit_action:build_local_requirement_openings",
          {
            ...submitPerf,
            requirements: summarizeCryptoRequirementsForPerf(openingRequirements),
          },
	          () => buildLocalRequirementOpeningsForRequirements(
	            openingRequirements,
	            {
	              ...actionCryptoOptions,
	              requirements: openingRequirements,
	              timing: "post",
              forceZiffleOpeningProof: true,
	              onOpeningBuilt: previewBuiltLocalOpening,
	            }
	          )
        );
        recordPeerSyncPerf("submit_action:build_local_requirement_openings:summary", {
          ...submitPerf,
          openings: Array.isArray(localRequirementOpenings) ? localRequirementOpenings.length : 0,
          bytes: payloadSizeBytes(localRequirementOpenings),
        });
        const selectedPostOpenings = filterOpeningsForCommandHiddenRefs(postOpenings, command, openingRequirements);
        const selectedLocalRequirementOpenings = filterOpeningsForCommandHiddenRefs(
          localRequirementOpenings,
          command,
          openingRequirements,
        );
        const localPostOpeningState = await runSubmissionPhase(
          "submit_action:reveal_local_openings_post",
          {
            ...submitPerf,
            openings: Array.isArray(selectedPostOpenings) ? selectedPostOpenings.length : 0,
            requirement_openings: Array.isArray(selectedLocalRequirementOpenings)
              ? selectedLocalRequirementOpenings.length
              : 0,
          },
          () => revealAuditOpenings(
            mergeAuditOpenings(selectedPostOpenings, selectedLocalRequirementOpenings),
            {
              timing: "post",
              shuffleProofs,
              updateState: false,
            }
          )
        );
        if (localPostOpeningState) {
          appliedState = localPostOpeningState;
        }
        const openings = mergeAuditOpenings(
          preOpenings,
          selectedPostOpenings,
          selectedLocalRequirementOpenings,
          remoteCryptoMaterial.openings
        );
        const localPrivateViewProofs = await runSubmissionPhase(
          "submit_action:build_local_private_view_proofs",
          {
            ...submitPerf,
            requirements: summarizeCryptoRequirementsForPerf(
              appliedRequirements.length > 0 ? appliedRequirements : cryptoRequirements
            ),
          },
	          () => buildLocalPrivateViewProofsForRequirements(
	            appliedRequirements.length > 0 ? appliedRequirements : cryptoRequirements,
	            {
	              ...actionCryptoOptions,
	              liveState: appliedState,
	              uiState: appliedState,
	            }
	          )
	        );
        const privateViewProofs = mergePrivateViewProofs(
          localPrivateViewProofs,
          remoteCryptoMaterial.privateViewProofs
        );
        await runSubmissionPhase(
          "submit_action:reveal_private_audit_proofs",
          {
            ...submitPerf,
            private_view_proofs: Array.isArray(privateViewProofs) ? privateViewProofs.length : 0,
          },
          () => revealPrivateAuditProofsForLocalViewer({ seq: nextSequence, privateViewProofs }, {
            seq: nextSequence,
            updateState: false,
          })
        );
        const localPublicCheckpointHash = await runSubmissionPhase(
          "submit_action:current_public_checkpoint_hash",
          submitPerf,
          () => currentPublicAuditCheckpointHash()
        );
        await servicesRef.current.stagePreparedLocalAction?.({ seq: nextSequence,
          actorIndex: session.localPlayerIndex, command, label,
          publicCheckpointHash: localPublicCheckpointHash, openings, rngReveals, shuffleProofs,
          paymentDisclosure: Boolean(paymentDisclosure?.required || paymentDisclosure?.active) });
        updateLocalActionProgress({
          kind: "local_payload",
          title: "Signing action payload",
          operation: "Building audit payload",
          detail:
            `${Array.isArray(openings) ? openings.length : 0} opening`
            + `${Array.isArray(openings) && openings.length === 1 ? "" : "s"}`,
          progressCurrent: 1,
          progressTotal: 1,
        }, "payload_signing", PROTOCOL_RESPONSE_TIMEOUT_MS);
        setStatus("Generating action verification payload");
        const audit = await runSubmissionPhase(
          "submit_action:build_sequenced_action_audit",
          {
            ...submitPerf,
            openings: Array.isArray(openings) ? openings.length : 0,
            private_view_proofs: Array.isArray(privateViewProofs) ? privateViewProofs.length : 0,
            shuffle_proofs: Array.isArray(shuffleProofs) ? shuffleProofs.length : 0,
            rng_reveals: Array.isArray(rngReveals) ? rngReveals.length : 0,
            openings_bytes: payloadSizeBytes(openings),
          },
          () => buildSequencedActionAudit({
            seq: nextSequence,
            actorIndex: session.localPlayerIndex,
            command,
            clock,
            openings,
            rngReveals,
            shuffleProofs,
            privateViewProofs,
            publicCheckpointHash: localPublicCheckpointHash,
          })
        );
        const message = {
          type: "apply_action",
          protocolVersion: PROTOCOL_VERSION,
          securityMode: MULTIPLAYER_SECURITY_VERIFIED,
          seq: nextSequence,
          actorIndex: session.localPlayerIndex,
          command,
          label: label || "",
          audit,
        };
        recordPeerSyncPerf("submit_action:message_summary", summarizeSequencedActionForPerf(message));
        await runSubmissionPhase(
          "submit_action:verify_sequenced_action_audit",
          summarizeSequencedActionForPerf(message),
          () => verifySequencedActionAudit({
            audit,
            seq: nextSequence,
            actorIndex: session.localPlayerIndex,
            command,
          })
        );
        await runSubmissionPhase(
          "submit_action:verify_audit_satisfies_crypto_requirements",
          {
            ...summarizeSequencedActionForPerf(message),
            requirements: summarizeCryptoRequirementsForPerf(
              appliedRequirements.length > 0 ? appliedRequirements : cryptoRequirements
            ),
          },
          () => verifyAuditSatisfiesCryptoRequirements({
            // Keep preview-only public moves in the outbound coverage check.
            // Other requirements use the finalized state (e.g. shuffle orders).
            requirements: [
              ...cryptoRequirements.filter(requirement => String(requirement?.type || "") === "public_open"),
              ...(appliedRequirements.length > 0 ? appliedRequirements : cryptoRequirements),
            ],
            audit,
            allowCachedPublicOpenings: false,
          })
        );
        if (String(audit.publicCheckpointHash || "") !== localPublicCheckpointHash) {
          throw new Error("Local public checkpoint hash does not match signed action");
        }
        clearLocalActionWait();
        setStatus("Waiting for peers to verify action payload");
        if (paymentDisclosure?.required || paymentDisclosure?.active) {
          servicesRef.current.pinPaymentDisclosureIntent(signedActionIntent, { openings,
            evidence: { actionIntent: signedActionIntent, audit } });
        }
        const quorumCertificate = await runSubmissionPhase(
          "submit_action:collect_action_quorum_certificate",
          summarizeSequencedActionForPerf(message),
          () => collectActionQuorumCertificate(message)
        );
        if (quorumCertificate) {
          message.audit = {
            ...message.audit,
            quorumCertificate,
          };
          await verifyActionQuorumForMessage(message);
        }
        assertSubmissionActive();
        commitMatchClockAudit(clock, appliedState);
        await appendAppliedSequencedAction(message);
        localSubmissionCommitted = true;
        // The action is committed; free the engine savepoint now rather than
        // holding it across relay/publish/drain (drained actions take their own).
        await localSubmissionSnapshot?.release?.();
        assertSubmissionActive();
        if (signedActionIntent) {
          broadcastActionIntentProgress(
            signedActionIntent,
            "action_broadcast",
            actionBroadcastResponseTimeoutMs(message),
            { action: message }
          );
        }
        relaySequencedAction(message);
        recordPeerSyncPerf("submit_action:done", summarizeSequencedActionForPerf(message));
        stopLocalActionIntentProgress();
        await publishCurrentRuntimeState(
          viewedCardsStateHint(localPostOpeningState, remotePostOpeningState, appliedState)
        );
        await drainPendingSequencedActions();
        clearLocalActionWait();
        setStatus("Action signed and broadcast to peers");
      } catch (err) {
        stopLocalActionIntentProgress();
        clearLocalActionWait();
        let restoredLocalSubmissionSnapshot = false;
        if (localSubmissionSnapshot && !localSubmissionCommitted) {
          try {
            restoredLocalSubmissionSnapshot =
              await restoreSequencedActionValidationSnapshotIfCurrent(localSubmissionSnapshot);
          } catch {
            // Preserve the original submit failure below.
          }
        }
        if (
          stagedMatchClockRuntime
          && !localSubmissionSnapshot
          && !restoredLocalSubmissionSnapshot
          && !localSubmissionCommitted
        ) {
          restoreMatchClockRuntime(stagedMatchClockRuntime, stateRef.current);
        }
        if (!restoredLocalSubmissionSnapshot) {
          updateMultiplayer((prev) => ({ ...prev, submittingAction: false }));
        }
        const failureReason = toErrorMessage(err);
        recordPeerSyncPerf("submit_action:error", {
          command: summarizePeerCommand(command),
          error: failureReason,
        });
        if (signedActionIntent && !localSubmissionCommitted
          && !servicesRef.current.pinnedPaymentDisclosure?.(signedActionIntent)) {
          void Promise.resolve(broadcastActionIntentCancel(signedActionIntent, failureReason)).catch(() => {});
        }
        if (isMatchDisputed(multiplayerRef.current)) {
          setStatus(multiplayerRef.current.matchDisputed?.reason || failureReason, true);
          return;
        }
        const protocolTimeoutClaim = protocolResponseTimeoutClaimFromError(err);
        if (protocolTimeoutClaim) {
          deferProtocolResponseTimeoutClaim(protocolTimeoutClaim);
          return;
        }
        // Applying another player's post opening can expose a hidden-identity
        // obligation violation (its card contradicts a claim made while it
        // was hidden). That is that player's cheat, reported exactly as peers
        // replaying the action report it, not a failure of this submission.
        const cheatOffender = isHiddenIdentityViolationReason(failureReason)
          ? cheatOffenderForError(err, failureReason, null)
          : null;
        if (cheatOffender != null && cheatOffender !== Number(session.localPlayerIndex)) {
          const offenderName = playerNameForIndex(multiplayerRef.current.players, cheatOffender);
          const status = `Cheat detected from ${offenderName}: ${failureReason}`;
          recordPeerSyncPerf("submit_action:cheat_detected", {
            command: summarizePeerCommand(command),
            offender: cheatOffender,
            error: failureReason,
          });
          emitSyncFailureNotice("Cheat detected", status);
          setStatus(status, true);
          return;
        }
        if (
          failureReason.includes("Action quorum certificate")
          || failureReason.includes("action quorum vote")
        ) {
          setStatus(`Action rejected by quorum: ${failureReason}`, true);
          return;
        }
        throw err;
      } finally {
        await localSubmissionSnapshot?.release?.();
      }
    },
    [
      buildLocalOpeningsForCommand,
      buildLocalPrivateViewProofsForRequirements,
      buildLocalRequirementOpeningsForRequirements,
      buildLocalRngRevealsForRequirements,
      collectRemoteCryptoMaterialForRequirements,
      buildSequencedActionAudit,
      currentPublicAuditCheckpointHash,
      revealAuditOpenings,
      verifySequencedActionAudit,
      verifyAuditSatisfiesCryptoRequirements,
      setStatus,
      updateMultiplayer,
      beginPeerWait,
      clearPeerWait,
      waitForPeerResyncs,
      waitForSubmissionIdle,
    ]
  );

  const submitMultiplayerAddCardCheat = useCallback(
    async ({ playerIndex, cardName, zone = "hand", skipTriggers = false } = {}) => {
      const session = multiplayerRef.current;
      if (!session.matchStarted) {
        setStatus("Match has not started yet", true);
        return;
      }
      if (session.localPlayerIndex == null) {
        setStatus("Local player seat is not assigned", true);
        return;
      }
      if (isTrustedMultiplayerSecurityMode(sessionSecurityMode(session))) {
        setStatus("Add-card audit cheat is only available in verified matches", true);
        return;
      }
      const name = String(cardName || "").trim();
      if (!name) {
        setStatus("Enter a card name to add", true);
        return;
      }
      const actorIndex = Number(session.localPlayerIndex);
      const nextSequence = Number(session.lastAppliedSequence || 0) + 1;
      const command = {
        type: "add_card_to_zone",
        player: Number(playerIndex ?? actorIndex),
        cardName: name,
        zone: String(zone || "hand"),
        skipTriggers: Boolean(skipTriggers),
        unauthorized: true,
      };
      const audit = await buildSequencedActionAudit({
        seq: nextSequence,
        actorIndex,
        command,
      });
      const message = {
        type: "apply_action",
        protocolVersion: PROTOCOL_VERSION,
        seq: nextSequence,
        actorIndex,
        command,
        label: `Unauthorized add ${name}`,
        audit,
      };
      await verifySequencedActionAudit({
        audit,
        seq: nextSequence,
        actorIndex,
        command,
      });
      relaySequencedAction(message);
      setStatus(`Local add-card cheat broadcast for audit: ${name}`);
    },
    [
      buildSequencedActionAudit,
      setStatus,
      verifySequencedActionAudit,
    ]
  );

  // Timer lifetimes must not depend on the action callback, whose dependencies
  // can change on each render. Restarting a timer runs its immediate tick again,
  // which publishes state and can starve socket reconnect events in a render loop.
  const submitMultiplayerCommand = useCallback((command, label = "") => {
    if (servicesRef.current.isRecoveringSequencedActions?.() && !isForfeitCommand(command)) {
      setStatus("Waiting for missing actions to be verified", true);
      return Promise.resolve(false);
    }
    return optimisticState.stageOptimisticLocalCommand(command, label, submitVerifiedMultiplayerCommand);
  },
  [optimisticState, submitVerifiedMultiplayerCommand, setStatus]);

  // Sub-hooks reach these through servicesRef (timeout claims, witness forfeits).
  servicesRef.current.submitMultiplayerCommand = submitMultiplayerCommand;
  servicesRef.current.submitProtocolResponseTimeoutClaim = submitProtocolResponseTimeoutClaim;
  servicesRef.current.takeForfeitClaimTurn = takeForfeitClaimTurn;

  const timerCommandRef = useRef(submitMultiplayerCommand);
  useEffect(() => {
    timerCommandRef.current = submitMultiplayerCommand;
  }, [submitMultiplayerCommand]);

  useEffect(() => {
    // A dispute stops the match, but its locally accepted clock is evidence.
    // Only a genuine lobby/reset transition may replace that history with zero.
    if (isMatchDisputed(multiplayerRef.current)) return undefined;
    if (!multiplayer.matchStarted || !matchClockConfigRef.current.initialMs) {
      const idleSnapshot = createMatchClockSnapshot({
        policy: matchClockConfigRef.current,
      });
      matchClockRef.current = {
        policy: matchClockConfigRef.current,
        playerCount: 0,
        baseRemainingMsByPlayer: [],
        activePlayerIndex: null,
        epochStartedAtMs: null,
        clockHash: INITIAL_MATCH_CLOCK_HASH,
        lastSequence: 0,
      };
      timeoutClaimInFlightRef.current = "";
      updateMultiplayer((prev) => {
        const current = prev.matchClock || {};
        if (
          Boolean(current.enabled) === Boolean(idleSnapshot.enabled)
          && Number(current.initialMs || 0) === Number(idleSnapshot.initialMs || 0)
          && current.activePlayerIndex == null
          && current.startedAtMs == null
        ) {
          return prev;
        }
        return {
          ...prev,
          matchClock: idleSnapshot,
          actionTimer: actionTimerSnapshotFromMatchClock(idleSnapshot),
        };
      });
      return undefined;
    }

    let disposed = false;
    const tick = async () => {
      if (disposed) return;
      const session = multiplayerRef.current;
      if (!session.matchStarted || awaitingStateResyncRef.current) return;

      // Game transitions update this view. Cosmetic clock ticks need only the
      // accepted epoch; timeout submission revalidates against the engine.
      const liveState = stateRef.current;

      const timer = updateMatchClockForState(liveState);
      if (
        !timer.enabled
        || !timer.expired
        || timer.activePlayerIndex == null
        || session.submittingAction
        || session.localPlayerIndex == null
        || resyncingPeerIdsRef.current.size > 0
      ) {
        return;
      }

      const claimKey = [
        session.lastAppliedSequence,
        timer.activePlayerIndex,
        timer.clockHash,
      ].join(":");
      if (timeoutClaimInFlightRef.current === claimKey) return;
      if (Number(timer.remainingMs ?? 0) > Number(timer.graceMs || 0) + MATCH_CLOCK_CLAIM_SKEW_MS) return;

      timeoutClaimInFlightRef.current = claimKey;
      if (matchStartPayloadRef.current?.tournament) {
        // The opponent challenges us when our own clock runs out.
        if (Number(timer.activePlayerIndex) !== Number(session.localPlayerIndex)) {
          await openWitnessChallenge({ accusedSeat: Number(timer.activePlayerIndex), reason: "match_clock_timeout" });
        }
        return;
      }
      if (!await takeForfeitClaimTurn(Number(timer.activePlayerIndex))) {
        timeoutClaimInFlightRef.current = "";
        return;
      }
      const playerName = playerNameForIndex(session.players, timer.activePlayerIndex);
      const command = {
        type: "forfeit_player",
        player: Number(timer.activePlayerIndex),
        reason: "peer_claimed_match_clock_timeout",
        timeout_ms: Number(timer.initialMs),
        match_clock_hash: String(timer.clockHash || ""),
        remaining_ms: Number(timer.remainingMs || 0),
        claimed_at_ms: Date.now(),
        basis_sequence: Number(session.lastAppliedSequence || 0),
      };
      try {
        await timerCommandRef.current(
          command,
          `${playerName} was peer-claimed inactive after their match clock expired`
        );
      } catch (err) {
        timeoutClaimInFlightRef.current = "";
        const message = err instanceof Error ? err.message : String(err);
        if (!message.includes("Match clock has not expired")) {
          setStatus(`Timeout forfeit failed: ${message}`, true);
          console.error(err);
        }
      }
    };

    let tickInFlight = false;
    const runTick = () => {
      if (disposed || tickInFlight) return;
      tickInFlight = true;
      void tick().finally(() => { tickInFlight = false; });
    };
    runTick();
    const timerId = globalThis.setInterval(runTick, MATCH_CLOCK_TICK_MS);
    return () => {
      disposed = true;
      globalThis.clearInterval(timerId);
    };
  }, [
    multiplayer.matchStarted,
    multiplayer.mode,
    setStatus,
    updateMultiplayer,
  ]);

  useEffect(() => {
    if (!multiplayer.matchStarted) {
      disconnectForfeitInFlightRef.current.clear();
      return undefined;
    }

    let disposed = false;
    const tick = async () => {
      if (disposed) return;
      updateMultiplayer((prev) => {
        const hasDisconnectedPlayers = (prev.players || []).some((player) =>
          player.connected === false && player.disconnectedAtMs
        );
        if (!hasDisconnectedPlayers) return prev;
        const nowMs = Date.now();
        let changed = false;
        const players = (prev.players || []).map((player) => {
          if (player.connected !== false || !player.disconnectedAtMs) return player;
          const autoForfeitAtMs = Number(player.autoForfeitAtMs || 0)
            || Number(player.disconnectedAtMs) + DISCONNECT_AUTO_FORFEIT_MS;
          const disconnectRemainingMs = Math.max(0, autoForfeitAtMs - nowMs);
          if (
            Number(player.autoForfeitAtMs || 0) === autoForfeitAtMs
            && Math.abs(Number(player.disconnectRemainingMs ?? disconnectRemainingMs) - disconnectRemainingMs) < 250
          ) {
            return player;
          }
          changed = true;
          return {
            ...player,
            autoForfeitAtMs,
            disconnectRemainingMs,
          };
        });
        if (!changed) return prev;
        return {
          ...prev,
          players,
        };
      });

      const session = multiplayerRef.current;
      if (
        !session.matchStarted
        || session.submittingAction
        || session.localPlayerIndex == null
        || awaitingStateResyncRef.current
        || resyncingPeerIdsRef.current.size > 0
      ) {
        return;
      }

      const alreadyForfeited = forfeitedPlayersForQuorum();
      const expired = (session.connectionWarnings || [])
        .filter((warning) =>
          !warning.local
          && warning.expired
          && !alreadyForfeited.has(Number(warning.playerIndex))
        )
        .sort((left, right) => Number(left.playerIndex) - Number(right.playerIndex));
      if (expired.length === 0) return;

      const warning = expired[0];
      const claimKey = [
        session.lastAppliedSequence,
        warning.playerIndex,
        warning.disconnectedAtMs,
      ].join(":");
      if (disconnectForfeitInFlightRef.current.has(claimKey)) return;
      disconnectForfeitInFlightRef.current.add(claimKey);
      if (await openWitnessChallenge({ accusedSeat: Number(warning.playerIndex), reason: "disconnect" })) return;
      if (!await takeForfeitClaimTurn(Number(warning.playerIndex))) {
        disconnectForfeitInFlightRef.current.delete(claimKey);
        return;
      }
      const playerName = playerNameForIndex(session.players, warning.playerIndex);
      const command = {
        type: "forfeit_player",
        player: Number(warning.playerIndex),
        reason: DISCONNECT_FORFEIT_REASON,
        disconnected_peer_id: String(warning.peerId || ""),
        disconnect_timeout_ms: DISCONNECT_AUTO_FORFEIT_MS,
        disconnected_at_ms: Number(warning.disconnectedAtMs || 0),
        auto_forfeit_at_ms: Number(warning.autoForfeitAtMs || 0),
        claimed_at_ms: Date.now(),
        basis_sequence: Number(session.lastAppliedSequence || 0),
      };
      try {
        await timerCommandRef.current(
          command,
          `${playerName} forfeited by unanimous disconnect timeout policy`
        );
      } catch (err) {
        disconnectForfeitInFlightRef.current.delete(claimKey);
        const message = toErrorMessage(err);
        if (!message.includes("Disconnect timeout has not elapsed")) {
          setStatus(`Disconnect timeout policy failed: ${message}`, true);
          console.error(err);
        }
      }
    };

    void tick();
    const timerId = globalThis.setInterval(() => {
      void tick();
    }, 1000);
    return () => {
      disposed = true;
      globalThis.clearInterval(timerId);
    };
  }, [
    multiplayer.matchStarted,
    setStatus,
    updateMultiplayer,
  ]);

  const exportAuditTranscript = useCallback(async ({ includeLiveCheckpoint = true } = {}) => {
    if (!liveAuditTranscriptRef.current) return null;
    const transcript = cloneMultiplayerPayload(liveAuditTranscriptRef.current);
    const currentGame = gameRef.current;
    const finalPublicCheckpoint = includeLiveCheckpoint && currentGame
      && typeof currentGame.exportPublicAuditCheckpoint === "function"
      ? await currentGame.exportPublicAuditCheckpoint()
      : null;
    const actions = Array.isArray(transcript.actions) ? transcript.actions : [];
    const finalPublicCheckpointHash = finalPublicCheckpoint
      ? await publicCheckpointHash(finalPublicCheckpoint)
      : String(actions.at(-1)?.audit?.publicCheckpointHash || transcript.initialPublicCheckpointHash || "");
    const finalStateHash = auditStateHashRef.current || INITIAL_AUDIT_STATE_HASH;
    const disputes = Array.isArray(transcript.disputes) ? transcript.disputes : [];
    const matchId = String(transcript.matchId || transcript.match?.auditMatchId || currentAuditMatchId());
	    const privateViewDisclosures = [...privateViewDisclosuresRef.current.values()]
	      .filter((disclosure) =>
	        String(disclosure?.matchId || disclosure?.payload?.matchId || "") === matchId
	      )
	      .map((disclosure) => cloneMultiplayerPayload(disclosure));
	    // End-of-match disclosures: every signed disclosure this peer sent or
	    // received for the match, with its verdict (verified by audit replay).
	    const endOfMatchDisclosures =
	      servicesRef.current.endOfMatchDisclosuresForExport?.(matchId) || [];
	    return {
      ...transcript,
      exportedAt: new Date().toISOString(),
      privateViewDisclosures,
      endOfMatchDisclosures,
      finalStateHash,
      finalPublicCheckpoint,
      finalPublicCheckpointHash,
      disputes,
      outcome: buildExportedMatchOutcome({
        uiState: stateRef.current,
        finalPublicCheckpoint,
        finalStateHash,
        finalPublicCheckpointHash,
        matchDisputed: multiplayerRef.current.matchDisputed || null,
        disputes,
        withheldDisclosurePlayers: endOfMatchDisclosures
          .filter((entry) => !entry?.disclosure && entry?.verdict?.status === "withheld")
          .map((entry) => Number(entry.player)),
      }),
    };
  }, [currentAuditMatchId]);

  useEffect(
    () => () => {
      teardownPeer();
    },
    [teardownPeer]
  );

  // Redeeming binds the organizer's invite to this browser's audit key.
  const redeemTournamentInvite = useCallback(async (code) => {
    const { keyPair, publicKey } = await ensureAuditIdentity();
    return redeemInviteWithAuditKey(code, { keyPair, auditPublicKey: publicKey });
  }, [ensureAuditIdentity]);

  return {
    matchClockStore: matchClockStore.current,
    multiplayer: optimisticState.verifiesOptimistically() ? {
      ...multiplayer,
      verifyingAction: multiplayer.submittingAction,
      submittingAction: optimisticState.optimistic.calculating || optimisticState.waitingForMaterial,
      peerWait: optimisticState.optimistic.pending > 0 ? null : multiplayer.peerWait,
      provisionalSequence: optimisticState.optimistic.provisionalSequence,
      pendingVerification: optimisticState.optimistic.pending,
    } : multiplayer,
    sendLobbyChat,
    canStartHostedMatch: canHostedMatchStart(multiplayer),
    createLobby,
    joinLobby,
    leaveLobby,
    startHostedMatch,
    updateLobbyDeck,
    startRematchSideboarding,
    updateRematchDeck,
    readyForRematch,
    startRematch,
    submitMultiplayerCommand,
    submitMultiplayerAddCardCheat,
    exportAuditTranscript,
    routePeerIdForPlayer,
    redeemTournamentInvite,
    openWitnessChallenge,
  };
}
