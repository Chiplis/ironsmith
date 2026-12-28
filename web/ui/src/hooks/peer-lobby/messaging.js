import { randomUUID } from "../../lib/random-uuid.js";
import { normalizeCommunityFormat, assertCommunityMatch } from "../../lib/community-format.js";
import { preloadGameArt } from "../../lib/known-card-art.js";
import { describeColorNoteIssues, submissionColorNoteIssues } from "../../lib/deck-color-notes.js";
import { ziffleInputDeckFields } from "../../lib/ziffle-private-epochs.js";
import { recoverVerifiedRuntime } from "../../lib/local-runtime-recovery.js";
import { RUNTIME_VERSION, assertRuntimeVersion } from "../../lib/runtime-version.js";
import { assertResyncTranscriptCarrier } from "../../lib/resync-transcript-carrier.js";
import { withActionPrefixes, EMPTY_ACTION_PREFIX, actionPrefixHash } from '../../lib/accepted-actions.js';
import { needsFullStateResync, matchingActionPrefix } from '../../lib/relay/resync.js';
import { replayTrustedMatch, replayTrustedActions } from '../../lib/relay/replay-trusted-match.js';
import { readRelaySession, readPeerSession, relayCheckpoint, relayMatchId } from '../../lib/relay/session.js';
import { PUBLIC_FORMATS, isLegalityFormat, isRelayId, relayBaseUrl, usesCommanders } from '../../lib/relay/formats.js';
import { loadFormatCatalog, assertFormatDecks, assertFormatMatch } from '../../lib/relay/format-legality.js';
import { buildPeerOptions, describePeerServer, pinnedSessionSecurityMode, relayPeerOptions } from './shared.js';
import { createPeer as defaultCreatePeer } from "../../lib/verified-session/peer-factory.js";
import {
  CURRENT_AUDIT_MAX_PLAYERS,
  CURRENT_AUDIT_MIN_PLAYERS,
  DEFAULT_OPENING_HAND_SIZE,
  DISCONNECT_AUTO_FORFEIT_MS,
  INITIAL_AUDIT_STATE_HASH,
  MATCH_FORMAT_NORMAL,
  MATCH_FORMAT_PLANECHASE,
  MULTIPLAYER_SECURITY_TRUSTED,
  MULTIPLAYER_SECURITY_VERIFIED,
  PEER_CONNECT_TIMEOUT_MS,
  PEER_OPEN_TIMEOUT_MS,
  PROTOCOL_RESPONSE_TIMEOUT_MS,
  PROTOCOL_VERSION,
  actionTimerSnapshotFromMatchClock,
  assertRelayMatchFormat,
  assertResyncActionsExtendLocalTranscript,
  buildRematchStateFromPayload,
  buildSignedMatchGenesis,
  canHostedMatchStart,
  cloneMultiplayerPayload,
  compactZiffleCeremonyForDiagnostics,
  connectionHeartbeatKey,
  createEmptyState,
  createMatchSeed,
  createOfflinePeerId,
  deckSlotOpeningsForManifest,
  deckStateForLobbyBroadcast,
  decklistHashForCards,
  emitSyncFailureNotice,
  enqueueAsync,
  ensurePromotedLocalPlayer,
  findLocalMatchPlayer,
  findNextHostPlayer,
  formatPeerError,
  importAuditPublicKey,
  isCurrentAuditPlayerCount,
  isRecoverablePeerError,
  isSupportedZiffleDeckCount,
  isTrustedMultiplayerSecurityMode,
  isVerifiedMultiplayerSecurityMode,
  markHostPeerDisconnected,
  markPlayerConnectionState,
  matchClockPolicyPayload,
  matchPayloadSecurityMode,
  normalizeMatchFormat,
  normalizeMultiplayerSecurityMode,
  normalizePlayerIndex,
  openDecklistPlayerFields,
  parseDeckSubmission,
  playerCryptoSeatBindingReady,
  privateLobbyDeckError,
  playerMatchesPresentedAuditIdentity,
  publicDeckManifest,
  randomAuditHex,
  recordPeerSyncPerf,
  reindexPlayers,
  rematchPlayersReady,
  rememberDefaultLobbyDeck,
  resolveLocalPlayerIndex,
  resolveReconnectPlayerIndex,
  safeSend,
  sanitizeCardList,
  sanitizeStickerSheetList,
  sanitizeDeckSlotOpenings,
  sanitizePlayerName,
  lobbyDeckLegality,
  formatErrorsForLobby,
  sessionSecurityMode,
  summarizeMatchValidationIssues,
  toErrorMessage,
  toLobbyPlayers,
  toPublicPlayer,
  toPublicPlayers,
  useCallback,
  useEffect,
  useRef,
  validationCommandersForMatchPayload,
  validationDecksForMatchPayload,
  validationPlanarDecksForMatchPayload,
  validationSideboardsForMatchPayload,
  verifyLiveAuditTranscript,
  verifySignedMatchGenesis,
  buildSignedResyncEnvelope,
  verifySignedResyncEnvelope,
  waitForCryptoSeatBindingsFromSession,
  withDeckState,
  withRematchDeckText,
  writeStoredPlayerIndex,
} from "./shared.js";
import { approximateMessageBytes, recordDiagnosticEvent, recordPeerMessage, recordPeerState } from "../../lib/action-diagnostics.js";
import { describeSubstitutions, withSupportedCards } from "../../lib/unsupported-card-substitution.js";
import { formatDeckRequirement } from "../../lib/lobby-deck.js";
import { answerMatchSeedRevealRequest, collectMatchSeedReveals, pinPlayersToGenesisRoster, rememberStartedGenesis, resolveMatchSeedReveal, rotateGenesisSeedNonce } from "./genesis-binding.js";
import { initialAuditStateHashForMatch } from "../../lib/multiplayer-audit.js";

// Relay host migration: how long a lost host may take to return before a seat
// claims the room, and the extra wait per seat further down the order.
const RELAY_HOST_CLAIM_GRACE_MS = 15000;
const RELAY_HOST_CLAIM_STAGGER_MS = 10000;
// A guest that refreshed holds only its saved transcript. It gives every seat
// with a live game time to take over first, then restores and hosts itself.
const RELAY_GUEST_RESTORE_WAIT_MS = RELAY_HOST_CLAIM_GRACE_MS + 3 * RELAY_HOST_CLAIM_STAGGER_MS;
const MAX_LOBBY_CHAT_LENGTH = 120;
const LOBBY_CHAT_EMOJI_PATTERNS = [
  new RegExp("\\p{Extended_Pictographic}", "u"),
  new RegExp("\\p{Emoji_Presentation}", "u"),
  new RegExp("\\p{Emoji_Modifier}", "u"),
  new RegExp("\\p{Regional_Indicator}", "u"),
];


// Every seat's sticker sheets (CR 103.2d), or undefined when nobody brings any
// so payloads without stickers stay byte-identical to older ones.
function matchStickerSheets(players) {
  const sheets = players.map((player) => sanitizeStickerSheetList(player.stickers));
  return sheets.some((list) => list.length > 0) ? sheets : undefined;
}

function normalizeLobbyChatText(value) {
  const text = Array.from(String(value ?? "").normalize("NFKC"))
    .filter((character) => {
      const codePoint = character.codePointAt(0);
      if (codePoint <= 0x1f || codePoint === 0x7f
        || codePoint === 0x200b || codePoint === 0x200c || codePoint === 0x200d
        || codePoint === 0xfe0f || codePoint === 0xfeff
        || character === "<" || character === ">") return false;
      return !LOBBY_CHAT_EMOJI_PATTERNS.some((pattern) => pattern.test(character));
    })
    .join("")
    .replace(/\s+/g, " ")
    .trim();
  return text.length > MAX_LOBBY_CHAT_LENGTH ? "" : text;
}

function normalizeLobbyDeckOptions(value) {
  if (!Array.isArray(value)) return [];
  return value
    .slice(0, 8)
    .map((option, index) => ({
      id: String(option?.id || `deck-${index}`),
      label: String(option?.label || `Deck ${index + 1}`).trim().slice(0, 80),
      deckText: String(option?.deckText || "").slice(0, 100000),
    }))
    .filter((option) => option.deckText.trim());
}

// A seat's readiness as the host sees it: the guest's own deck-size check,
// replaced in a public format by the host's card-legality check of the open
// decklist, whose problems every seat is shown.
function hostCheckedDeckReadiness(session, message) {
  // A committed (Verified) list is private: the host relays the seat's own
  // check, and the end-of-match disclosure proves it.
  if (publicDeckManifest(message.deckAuditManifest)) {
    return {
      ready: Boolean(message.ready),
      formatErrors: Array.isArray(message.formatErrors)
        ? message.formatErrors.map(String).slice(0, 8)
        : [],
    };
  }
  const legality = lobbyDeckLegality(session.format, message.deck, message.commanders,
    message.sideboard, { allowUnreleased: session.allowUnreleased, communityFormat: session.communityFormat });
  return {
    ready: legality ? legality.ready : Boolean(message.ready),
    formatErrors: formatErrorsForLobby(legality),
  };
}

export function usePeerLobbyMessaging(base, servicesRef) {
  // The session host may supply its own transport (see usePeerLobby's `createPeer` input).
  const createPeer = (...args) => (base.createPeer || defaultCreatePeer)(...args);
  const { actionCryptoRequirementsRef, actionHistoryRef, applySyncedCommand, applyingSequencedActionsRef, auditEncryptionPublicKeyRef, auditKeyPairRef, auditPublicKeyRef, auditStateHashRef, awaitingStateResyncRef, resyncInProgressRef, clientConnectionsRef, clientMessageQueueRef, drainingPendingSequencedActionsRef, ensureDirectPeerConnectionsRef, gameRef, hostConnectionRef, hostMessageQueueRef, ignoredActionIntentKeysRef, initialPublicCheckpointHashRef, liveAuditTranscriptRef, localZiffleRevealInFlightRef, matchClockConfigRef, matchClockObservationExemptSequenceRef, matchStartPayloadRef, multiplayerRef, peerConnectionsRef, peerMessageQueueRef, peerOptionsRef, peerRef, peerServerLabelRef, pendingSequencedActionsRef, reconnectChallengesRef, relayedActionIdsRef, resyncingPeerIdsRef, setState, setStatus, stateRef } = base;
  const rematchStartInFlightRef = useRef(false);
  const reportCardSubstitutions = useCallback((substitutions) => {
    setStatus(`Unsupported cards replaced with basic lands: ${describeSubstitutions(substitutions)}`);
  }, [setStatus]);
    const alignMatchClockObservationFromHostSnapshot = useCallback((...args) => servicesRef.current.alignMatchClockObservationFromHostSnapshot(...args), [servicesRef]);
  const answerActionQuorumVoteRequest = useCallback((...args) => servicesRef.current.answerActionQuorumVoteRequest(...args), [servicesRef]);
  const answerCryptoMaterialRequest = useCallback((...args) => servicesRef.current.answerCryptoMaterialRequest(...args), [servicesRef]);
  const answerDisconnectForfeitVoteRequest = useCallback((...args) => servicesRef.current.answerDisconnectForfeitVoteRequest(...args), [servicesRef]);
  const answerProtocolResponseTimeoutVoteRequest = useCallback((...args) => servicesRef.current.answerProtocolResponseTimeoutVoteRequest(...args), [servicesRef]);
  const answerRngCommitRequest = useCallback((...args) => servicesRef.current.answerRngCommitRequest(...args), [servicesRef]);
  const answerRngRevealRequest = useCallback((...args) => servicesRef.current.answerRngRevealRequest(...args), [servicesRef]);
  const answerTimeoutVoteRequest = useCallback((...args) => servicesRef.current.answerTimeoutVoteRequest(...args), [servicesRef]);
  const answerZiffleRevealTokenRequest = useCallback((...args) => servicesRef.current.answerZiffleRevealTokenRequest(...args), [servicesRef]);
  const answerZiffleShuffleStepRequest = useCallback((...args) => servicesRef.current.answerZiffleShuffleStepRequest(...args), [servicesRef]);
  const applyMatchStart = useCallback((...args) => servicesRef.current.applyMatchStart(...args), [servicesRef]);
  const applySequencedActionMessage = useCallback((...args) => servicesRef.current.applySequencedActionMessage(...args), [servicesRef]);
  const assertZiffleShuffleProofBoundToSignedMatch = useCallback((...args) => servicesRef.current.assertZiffleShuffleProofBoundToSignedMatch(...args), [servicesRef]);
  const broadcastMatchPresence = useCallback((...args) => servicesRef.current.broadcastMatchPresence(...args), [servicesRef]);
  const broadcastToClients = useCallback((...args) => servicesRef.current.broadcastToClients(...args), [servicesRef]);
  const buildHostedResyncPayload = useCallback((...args) => servicesRef.current.buildHostedResyncPayload(...args), [servicesRef]);
  const buildLocalDeckAuditManifest = useCallback((...args) => servicesRef.current.buildLocalDeckAuditManifest(...args), [servicesRef]);
  const buildZiffleCeremoniesForPayload = useCallback((...args) => servicesRef.current.buildZiffleCeremoniesForPayload(...args), [servicesRef]);
  const clearAllConnectionHeartbeats = useCallback((...args) => servicesRef.current.clearAllConnectionHeartbeats(...args), [servicesRef]);
  const clearAllPeerResyncs = useCallback((...args) => servicesRef.current.clearAllPeerResyncs(...args), [servicesRef]);
  const clearAllPendingActionIntents = useCallback((...args) => servicesRef.current.clearAllPendingActionIntents(...args), [servicesRef]);
  const clearConnectionHeartbeat = useCallback((...args) => servicesRef.current.clearConnectionHeartbeat(...args), [servicesRef]);
  const clearLocalDisconnectObservation = useCallback((...args) => servicesRef.current.clearLocalDisconnectObservation(...args), [servicesRef]);
  const createSequencedActionValidationSnapshot = useCallback((...args) => servicesRef.current.createSequencedActionValidationSnapshot(...args), [servicesRef]);
  const currentAuditMatchId = useCallback((...args) => servicesRef.current.currentAuditMatchId(...args), [servicesRef]);
  const emitZiffleDiagnosticNotice = useCallback((...args) => servicesRef.current.emitZiffleDiagnosticNotice(...args), [servicesRef]);
  const ensureAuditIdentity = useCallback((...args) => servicesRef.current.ensureAuditIdentity(...args), [servicesRef]);
  const ensureDirectPeerConnections = useCallback((...args) => servicesRef.current.ensureDirectPeerConnections(...args), [servicesRef]);
  const ensureZiffleIdentity = useCallback((...args) => servicesRef.current.ensureZiffleIdentity(...args), [servicesRef]);
  const finishPeerResync = useCallback((...args) => servicesRef.current.finishPeerResync(...args), [servicesRef]);
  const handleActionIntentCancelMessage = useCallback((...args) => servicesRef.current.handleActionIntentCancelMessage(...args), [servicesRef]);
  const handleActionIntentProgressMessage = useCallback((...args) => servicesRef.current.handleActionIntentProgressMessage(...args), [servicesRef]);
  const handleConnectionHeartbeatMessage = useCallback((...args) => servicesRef.current.handleConnectionHeartbeatMessage(...args), [servicesRef]);
  const leaveLobby = useCallback((...args) => servicesRef.current.leaveLobby(...args), [servicesRef]);
  const makeZiffleRequestId = useCallback((...args) => servicesRef.current.makeZiffleRequestId(...args), [servicesRef]);
  const markConnectionAlive = useCallback((...args) => servicesRef.current.markConnectionAlive(...args), [servicesRef]);
  const openZiffleRoute = useCallback((...args) => servicesRef.current.openZiffleRoute(...args), [servicesRef]);
  const privateDeckManifestForOwner = useCallback((...args) => servicesRef.current.privateDeckManifestForOwner(...args), [servicesRef]);
  const publicZiffleKey = useCallback((...args) => servicesRef.current.publicZiffleKey(...args), [servicesRef]);
  const rememberLocalDisconnectObservation = useCallback((...args) => servicesRef.current.rememberLocalDisconnectObservation(...args), [servicesRef]);
  const resolveActionQuorumVote = useCallback((...args) => servicesRef.current.resolveActionQuorumVote(...args), [servicesRef]);
  const resolveCryptoMaterial = useCallback((...args) => servicesRef.current.resolveCryptoMaterial(...args), [servicesRef]);
  const resolveRngCommit = useCallback((...args) => servicesRef.current.resolveRngCommit(...args), [servicesRef]);
  const resolveRngReveal = useCallback((...args) => servicesRef.current.resolveRngReveal(...args), [servicesRef]);
  const resolveTimeoutVote = useCallback((...args) => servicesRef.current.resolveTimeoutVote(...args), [servicesRef]);
  const resolveZiffleRevealToken = useCallback((...args) => servicesRef.current.resolveZiffleRevealToken(...args), [servicesRef]);
  const resolveZiffleShuffleStep = useCallback((...args) => servicesRef.current.resolveZiffleShuffleStep(...args), [servicesRef]);
  const restoreMatchClockRuntimeFromActionTranscript = useCallback((...args) => servicesRef.current.restoreMatchClockRuntimeFromActionTranscript(...args), [servicesRef]);
  const restoreSequencedActionValidationSnapshot = useCallback((...args) => servicesRef.current.restoreSequencedActionValidationSnapshot(...args), [servicesRef]);
  const revealAuditOpenings = useCallback((...args) => servicesRef.current.revealAuditOpenings(...args), [servicesRef]);
  const revealLocalZiffleHand = useCallback((...args) => servicesRef.current.revealLocalZiffleHand(...args), [servicesRef]);
  const routePeerIdForPlayer = useCallback((...args) => servicesRef.current.routePeerIdForPlayer(...args), [servicesRef]);
  const sendHostedStateMessage = useCallback((...args) => servicesRef.current.sendHostedStateMessage(...args), [servicesRef]);
  const sendMatchStartToClients = useCallback((...args) => servicesRef.current.sendMatchStartToClients(...args), [servicesRef]);
  const shouldSuppressProtocolMessageError = useCallback((...args) => servicesRef.current.shouldSuppressProtocolMessageError(...args), [servicesRef]);
  const signPlayerGenesis = useCallback((...args) => servicesRef.current.signPlayerGenesis(...args), [servicesRef]);
  const signReconnectProofForChallenge = useCallback((...args) => servicesRef.current.signReconnectProofForChallenge(...args), [servicesRef]);
  const startConnectionHeartbeat = useCallback((...args) => servicesRef.current.startConnectionHeartbeat(...args), [servicesRef]);
  const teardownPeer = useCallback((...args) => servicesRef.current.teardownPeer(...args), [servicesRef]);
  const updateMultiplayer = useCallback((...args) => servicesRef.current.updateMultiplayer(...args), [servicesRef]);
  const verifyCurrentPublicCheckpointHash = useCallback((...args) => servicesRef.current.verifyCurrentPublicCheckpointHash(...args), [servicesRef]);
  const verifyReconnectProofForChallenge = useCallback((...args) => servicesRef.current.verifyReconnectProofForChallenge(...args), [servicesRef]);
  const verifySequencedActionAudit = useCallback((...args) => servicesRef.current.verifySequencedActionAudit(...args), [servicesRef]);
  const waitForSubmissionIdle = useCallback((...args) => servicesRef.current.waitForSubmissionIdle(...args), [servicesRef]);
  const ziffleRoutePeerCandidates = useCallback((...args) => servicesRef.current.ziffleRoutePeerCandidates(...args), [servicesRef]);
  const ziffleTokensForPosition = useCallback((...args) => servicesRef.current.ziffleTokensForPosition(...args), [servicesRef]);
  const lastForegroundRecoveryRef = useRef(0);
  const hostRecoveryGraceRef = useRef(null);
  const relayHostClaimRef = useRef(null);
  const resyncRetryRef = useRef({ attempts: 0, timer: null });
  const requestResync = useCallback((reason = "Resyncing with host...", { forceCheckpoint = true } = {}) => {
    const session = multiplayerRef.current;
    if (session.role !== "client" || !session.matchStarted) return false;
    const conn = hostConnectionRef.current;
    if (!conn || conn.open === false) return false;

    updateMultiplayer((prev) => ({
      ...prev,
      submittingAction: false,
    }));
    awaitingStateResyncRef.current = true;
    safeSend(conn, {
      type: "resync_request",
      protocolVersion: PROTOCOL_VERSION,
      lastSequence: session.lastAppliedSequence,
      forceCheckpoint,
      matchId: relayMatchId(matchStartPayloadRef.current),
      prefixHash: actionHistoryRef.current.at(-1)?.prefixHash || EMPTY_ACTION_PREFIX,
    });
    setStatus(reason, true);
    return true;
  }, [setStatus, updateMultiplayer]);

  // A failed state recovery pauses play. Retry a bounded number of times on our own
  // so a transient failure (a stale payload, a host mid-action) heals without the
  // player having to reconnect; a persistent failure surfaces after the last attempt.
  const scheduleResyncRetry = useCallback(() => {
    const retry = resyncRetryRef.current;
    if (retry.timer) return true;
    if (retry.attempts >= 3) return false;
    retry.attempts += 1;
    retry.timer = globalThis.setTimeout(() => {
      retry.timer = null;
      const session = multiplayerRef.current;
      if (session.role !== "client" || !session.matchStarted || !awaitingStateResyncRef.current) return;
      if (resyncInProgressRef.current) return;
      requestResync(`Retrying state recovery (${retry.attempts}/3)...`);
    }, 4000 * retry.attempts);
    return true;
  }, [requestResync]);
  useEffect(() => () => {
    if (resyncRetryRef.current.timer) globalThis.clearTimeout(resyncRetryRef.current.timer);
  }, []);

  useEffect(() => {
    if (typeof document === "undefined" || typeof window === "undefined") return undefined;
    const recoverForegroundSession = () => {
      if (document.visibilityState === "hidden") return;
      const session = multiplayerRef.current;
      if (!session.matchStarted) return;
      // Relay rooms always re-check on foreground; a direct-peer guest does so only
      // while play is paused on a failed recovery, when it is the way back in.
      if (!isRelayId(session.lobbyId) && !(session.role === "client" && awaitingStateResyncRef.current)) return;
      if (session.submittingAction || resyncInProgressRef.current) return;
      const now = Date.now();
      if (now - lastForegroundRecoveryRef.current < 1000) return;
      lastForegroundRecoveryRef.current = now;

      const peer = peerRef.current;
      if (peer?.disconnected || !peer?.open) {
        try { peer?.reconnect?.(); } catch { /* normal reconnect loop will retry */ }
        return;
      }
      if (session.role === "client") {
        requestResync("Checking match state after returning to the tab...");
      }
    };

    document.addEventListener("visibilitychange", recoverForegroundSession);
    window.addEventListener("online", recoverForegroundSession);
    window.addEventListener("pageshow", recoverForegroundSession);
    return () => {
      document.removeEventListener("visibilitychange", recoverForegroundSession);
      window.removeEventListener("online", recoverForegroundSession);
      window.removeEventListener("pageshow", recoverForegroundSession);
    };
  }, [requestResync]);

  const reportSyncFailure = useCallback(
    (body, resyncReason = "", fallbackStatus = body) => {
      emitSyncFailureNotice("Sync failed", body);
      if (resyncReason && requestResync(resyncReason)) {
        return true;
      }
      setStatus(fallbackStatus, true);
      return false;
    },
    [requestResync, setStatus]
  );

  const applyStateResync = useCallback(
    async (message) => {
      // Play stays paused until a recovery succeeds, so each failure retries.
      const pauseAndRetryRecovery = () => {
        const retrying = scheduleResyncRetry();
        setStatus(
          retrying
            ? "State recovery failed; retrying shortly."
            : "State recovery failed. Play is paused; return to this tab or reconnect to retry.",
          true
        );
      };
      // Trusted and Verified recovery both require the current outer carrier
      // and nested match before resetting local state or touching the engine.
      if (message?.protocolVersion !== PROTOCOL_VERSION
        || message?.match?.protocolVersion !== PROTOCOL_VERSION) {
        // The answer to our own request was unusable: nothing was touched, but
        // this seat is still waiting for one it can apply.
        if (awaitingStateResyncRef.current) pauseAndRetryRecovery();
        throw new Error(`State resync requires audit protocol ${PROTOCOL_VERSION} on both message and match`);
      }
      awaitingStateResyncRef.current = true;
      resyncInProgressRef.current = true;
      try {
      if (multiplayerRef.current.submittingAction) {
        setStatus("Waiting for local action to settle before resync");
        const idle = await waitForSubmissionIdle(PROTOCOL_RESPONSE_TIMEOUT_MS);
        if (!idle) {
          throw new Error("Timed out waiting for local action to settle before resync");
        }
      }
      await servicesRef.current.resetOptimisticState?.("State recovery");
      servicesRef.current.resetProtocolActionOrder?.("State recovery");
      servicesRef.current.resetSequencedActionRecovery?.();
      const matchPayload = message?.match;
      assertRuntimeVersion(matchPayload);
      if (!matchPayload || typeof matchPayload !== "object") {
        throw new Error("Resync payload is missing match state");
      }
      // The security mode is pinned for the lobby/match the moment this seat
      // first observed it (joined the lobby or accepted match start). A resync can
      // never change it: otherwise a host could downgrade a Verified match to
      // Trusted and replay unsigned host-authored commands.
      const pinnedResyncSecurityMode = pinnedSessionSecurityMode(
        multiplayerRef.current,
        matchStartPayloadRef.current
      );
      if (pinnedResyncSecurityMode) {
        const offeredMode = matchPayloadSecurityMode(matchPayload, pinnedResyncSecurityMode);
        if (offeredMode !== pinnedResyncSecurityMode) {
          const reason = `Host resync tried to change the match security mode from ${pinnedResyncSecurityMode} to ${offeredMode}`;
          if (isVerifiedMultiplayerSecurityMode(pinnedResyncSecurityMode)) {
            emitSyncFailureNotice("Cheat detected", `Cheat detected from the match host: ${reason}`);
          }
          throw new Error(reason);
        }
        matchPayload.securityMode = pinnedResyncSecurityMode;
      }
      // What this seat itself observed of the running clock epoch, captured
      // before the replay below rebuilds the clock runtime; it caps how much
      // elapsed time the host's unsigned clock snapshot may debit.
      const priorClockObservation = multiplayerRef.current.matchStarted
        && matchStartPayloadRef.current
        && relayMatchId(matchPayload) === relayMatchId(matchStartPayloadRef.current)
        ? servicesRef.current.captureMatchClockObservation?.() || null
        : null;
      assertResyncTranscriptCarrier(message, {
        trusted: isTrustedMultiplayerSecurityMode(matchPayloadSecurityMode(matchPayload)),
        verified: isVerifiedMultiplayerSecurityMode(matchPayloadSecurityMode(matchPayload)),
      });

      if (isRelayId(matchPayload.lobbyId)) assertRelayMatchFormat(matchPayload);
      const currentGame = gameRef.current;
      if (!currentGame || typeof currentGame.startMatch !== "function") {
        throw new Error("Game engine cannot replay a resync transcript");
      }
      if (
        !currentGame.supportsRuntimeSavepoints
      ) {
        throw new Error("Game engine cannot sandbox a resync replay");
      }

      const currentSession = multiplayerRef.current;
      const resyncPlayers = Array.isArray(matchPayload.currentPlayers)
        ? matchPayload.currentPlayers
        : matchPayload.players || [];
      const localEntry = findLocalMatchPlayer(
        resyncPlayers,
        currentSession,
        auditPublicKeyRef.current || "",
        auditEncryptionPublicKeyRef.current || ""
      );

      if (!localEntry) {
        throw new Error("Local player is missing from the resync payload");
      }

      if (message.suffix === true) {
        const baseSequence = Number(message.baseSequence);
        if (!isTrustedMultiplayerSecurityMode(sessionSecurityMode(currentSession))
            || !isTrustedMultiplayerSecurityMode(matchPayloadSecurityMode(matchPayload))
            || relayMatchId(matchPayload) !== relayMatchId(matchStartPayloadRef.current)
            || (matchPayload.currentHostPeerId || matchPayload.hostPeerId) !== currentSession.hostPeerId
            || baseSequence !== Number(currentSession.lastAppliedSequence)
            || !matchingActionPrefix(actionHistoryRef.current, baseSequence, message.basePrefix)) {
          throw new Error("Recovery suffix does not extend the current accepted match");
        }
        const entries = message.actions;
        if (!Array.isArray(entries) || Number(message.lastSequence) !== baseSequence + entries.length) throw new Error("Recovery suffix is incomplete");
        let prefix = message.basePrefix;
        for (let i = 0; i < entries.length; i++) {
          const entry = entries[i];
          prefix = actionPrefixHash(prefix, entry);
          if (Number(entry.seq) !== baseSequence + i + 1 || entry.prefixHash !== prefix) throw new Error("Recovery suffix prefix mismatch");
        }
        const savepoint = await servicesRef.current.createSequencedActionValidationSnapshot();
        let nextState;
        try {
          nextState = await replayTrustedActions(currentGame, entries, baseSequence);
        } catch (error) {
          await servicesRef.current.restoreSequencedActionValidationSnapshot(savepoint);
          throw error;
        } finally { await savepoint.release?.(); }
        for (const entry of entries) await servicesRef.current.appendAppliedSequencedAction(entry);
        stateRef.current = nextState;
        setState(nextState);
        restoreMatchClockRuntimeFromActionTranscript(actionHistoryRef.current, nextState, matchPayload);
        const matchClock = alignMatchClockObservationFromHostSnapshot(matchPayload.currentMatchClock, nextState, { priorObservation: priorClockObservation });
        updateMultiplayer(prev => ({ ...prev, players: resyncPlayers, submittingAction: false,
          matchClock, actionTimer: actionTimerSnapshotFromMatchClock(matchClock) }));
        matchClockObservationExemptSequenceRef.current = Number(message.lastSequence) + 1;
        awaitingStateResyncRef.current = false;
        resyncRetryRef.current.attempts = 0;
        // A resync replaces this seat's transcript: refresh its saved copy.
        void Promise.resolve(servicesRef.current.persistGuestJournal?.()).catch(() => {});
        safeSend(hostConnectionRef.current, { type: "resync_ack", protocolVersion: PROTOCOL_VERSION, lastSequence: Number(message.lastSequence) });
        setStatus(`Resynced with trusted host at action ${message.lastSequence}`);
        await servicesRef.current.drainPendingSequencedActions();
        return;
      }

	      const actionEntries = Array.isArray(message?.actions)
	        ? [...message.actions].sort((left, right) => Number(left?.seq || 0) - Number(right?.seq || 0))
	        : [];
	      const remoteFinalSequence = Number(actionEntries.at(-1)?.seq ?? message?.lastSequence ?? 0);
	      const localLastSequence = Number(currentSession.lastAppliedSequence || 0);
      // A resync whose transcript is shorter than ours is normally a stale message
      // and is acknowledged without replaying. The exception is the current trusted
      // host explicitly rolling back actions it did not accept; Verified never rolls back.
      const trustedRollback = currentSession.role === "client"
        && isTrustedMultiplayerSecurityMode(sessionSecurityMode(currentSession))
        && isTrustedMultiplayerSecurityMode(matchPayloadSecurityMode(matchPayload))
        && matchPayload.lobbyId === currentSession.lobbyId
        && (matchPayload.currentHostPeerId || matchPayload.hostPeerId) === currentSession.hostPeerId
        && Number.isSafeInteger(message.rollbackFromSequence)
        && message.rollbackFromSequence === remoteFinalSequence + 1;

	      if (
	        Number.isSafeInteger(remoteFinalSequence)
	        && Number.isSafeInteger(localLastSequence)
	        && remoteFinalSequence < localLastSequence
            && !trustedRollback
	      ) {
	        awaitingStateResyncRef.current = false;
	        safeSend(hostConnectionRef.current, {
	          type: "resync_ack",
	          protocolVersion: PROTOCOL_VERSION,
	          lastSequence: localLastSequence,
	        });
	        return;
	      }
      const securityMode = matchPayloadSecurityMode(
        matchPayload,
        sessionSecurityMode(currentSession, MULTIPLAYER_SECURITY_VERIFIED)
      );
      if (isTrustedMultiplayerSecurityMode(securityMode)) {
        // Trusted mode: the host's accepted transcript is authoritative. The local
        // transcript is not required to be a prefix of it (a guest that diverged
        // must be able to recover), so the payload is validated on its own terms
        // and adopted wholesale. Every check runs before any local state changes,
        // and the engine replay is wrapped in a savepoint, so a rejected or failed
        // resync leaves the seat exactly where it was and a retry stays possible.
        const payloadHostPeerId = String(
          matchPayload.currentHostPeerId
          || matchPayload.hostPeerId
          || ""
        ).trim();
        const expectedHostPeerId = String(currentSession.hostPeerId || "").trim();
        if (payloadHostPeerId && expectedHostPeerId && payloadHostPeerId !== expectedHostPeerId) {
          throw new Error("Resync payload was not sent by the current match host");
        }
        if (
          matchStartPayloadRef.current
          && relayMatchId(matchPayload) !== relayMatchId(matchStartPayloadRef.current)
        ) {
          throw new Error("Resync payload belongs to a different match");
        }
        const acceptedActions = withActionPrefixes(actionEntries.map((entry) => ({
          ...cloneMultiplayerPayload(entry),
          securityMode: normalizeMultiplayerSecurityMode(
            entry.securityMode,
            MULTIPLAYER_SECURITY_TRUSTED
          ),
        })));
        acceptedActions.forEach((entry, index) => {
          if (Number(entry.seq) !== index + 1) {
            throw new Error(`Resync transcript is not contiguous at action ${index + 1}`);
          }
        });
        const finalSequence = Number(acceptedActions.at(-1)?.seq || 0);
        const messageLastSequence = Number(message?.lastSequence ?? finalSequence);
        if (messageLastSequence !== finalSequence) {
          throw new Error("Resync message last sequence does not match action transcript");
        }
        const currentHostPlayer = (resyncPlayers || []).find(
          (player) => String(player?.peerId || "").trim() === (payloadHostPeerId || expectedHostPeerId)
            || String(player?.currentPeerId || "").trim() === (payloadHostPeerId || expectedHostPeerId)
        );
        const expectedHostSeat = normalizePlayerIndex(matchPayload.currentHostPlayerIndex)
          ?? normalizePlayerIndex(currentHostPlayer?.index)
          ?? 0;
        const replaySavepoint = await servicesRef.current.createSequencedActionValidationSnapshot();
        let nextState;
        try {
        const replayConfig = {
          communityFormat: matchPayload.communityFormat,
          playerNames: matchPayload.players.map(player => player.name),
          startingLife: matchPayload.startingLife,
          seed: matchPayload.seed,
          format: PUBLIC_FORMATS[matchPayload.format]?.engineFormat || matchPayload.format,
          decks: validationDecksForMatchPayload(matchPayload),
          sideboards: validationSideboardsForMatchPayload(matchPayload),
          commanders: validationCommandersForMatchPayload(matchPayload),
          planarDecks: validationPlanarDecksForMatchPayload(matchPayload),
          stickerSheets: Array.isArray(matchPayload.stickerSheets) ? matchPayload.stickerSheets : undefined,
          openingHandSize: matchPayload.openingHandSize ?? DEFAULT_OPENING_HAND_SIZE,
        };
        preloadGameArt(replayConfig);
        await replayTrustedMatch(currentGame, replayConfig, acceptedActions, localEntry.index ?? currentSession.localPlayerIndex ?? 0);
        if (typeof currentGame.setPerspective === "function") {
          await currentGame.setPerspective(localEntry.index);
        }
        nextState = typeof currentGame.uiState === "function"
          ? await currentGame.uiState()
          : stateRef.current;
        } catch (error) {
          try {
            await servicesRef.current.restoreSequencedActionValidationSnapshot(replaySavepoint);
          } catch {
            // Keep the replay error as the actionable failure.
          }
          throw error;
        } finally {
          await replaySavepoint.release?.();
        }
        stateRef.current = nextState;
        setState(nextState);
        restoreMatchClockRuntimeFromActionTranscript(acceptedActions, nextState, matchPayload);
        const matchClock = alignMatchClockObservationFromHostSnapshot(
          matchPayload.currentMatchClock,
          nextState,
          { priorObservation: priorClockObservation }
        );
        matchClockObservationExemptSequenceRef.current = messageLastSequence + 1;
        const acceptedMatchPayload = {
          ...cloneMultiplayerPayload(matchPayload),
          securityMode: MULTIPLAYER_SECURITY_TRUSTED,
        };
        const acceptedSessionPlayersBase = Array.isArray(matchPayload.currentPlayers)
          ? cloneMultiplayerPayload(matchPayload.currentPlayers)
          : acceptedMatchPayload.players || [];
        const acceptedSessionPlayers = acceptedSessionPlayersBase.map((player) =>
          expectedHostSeat != null && Number(player?.index) === Number(expectedHostSeat)
            ? {
                ...player,
                currentPeerId: payloadHostPeerId || expectedHostPeerId || player.currentPeerId,
                connected: true,
              }
            : player
        );
        acceptedMatchPayload.currentHostPeerId =
          payloadHostPeerId || expectedHostPeerId || acceptedMatchPayload.currentHostPeerId || "";
        acceptedMatchPayload.currentHostPlayerIndex = expectedHostSeat;
        acceptedMatchPayload.currentPlayers = cloneMultiplayerPayload(acceptedSessionPlayers);
        matchStartPayloadRef.current = cloneMultiplayerPayload(acceptedMatchPayload);
        actionHistoryRef.current = acceptedActions;
        actionCryptoRequirementsRef.current.clear();
        relayedActionIdsRef.current.clear();
        applyingSequencedActionsRef.current.clear();
        pendingSequencedActionsRef.current.clear();
        drainingPendingSequencedActionsRef.current = false;
        localZiffleRevealInFlightRef.current = null;
        auditStateHashRef.current = INITIAL_AUDIT_STATE_HASH;
        initialPublicCheckpointHashRef.current =
          acceptedMatchPayload.initialPublicCheckpointHash
          || initialPublicCheckpointHashRef.current
          || "";
        liveAuditTranscriptRef.current = {
          version: 1,
          kind: "ironsmith-live-browser-trusted-log-v1",
          securityMode: MULTIPLAYER_SECURITY_TRUSTED,
          match: cloneMultiplayerPayload(acceptedMatchPayload),
          matchId: acceptedMatchPayload.auditMatchId || currentAuditMatchId(),
          lobbyId: acceptedMatchPayload.lobbyId || acceptedMatchPayload.hostPeerId || "",
          protocolVersion: PROTOCOL_VERSION,
          signatureAlgorithm: "none",
          genesis: null,
          initialStateHash: INITIAL_AUDIT_STATE_HASH,
          initialPublicCheckpointHash: initialPublicCheckpointHashRef.current,
          actions: actionHistoryRef.current,
        };
        clearAllPendingActionIntents();
        ignoredActionIntentKeysRef.current.clear();
        writeStoredPlayerIndex(
          acceptedMatchPayload.lobbyId || acceptedMatchPayload.hostPeerId,
          localEntry.index
        );
        updateMultiplayer((prev) => ({
          ...prev,
          // The seat hosting now, which after a host migration is not the seat
          // that created the match.
          role: (acceptedMatchPayload.currentHostPeerId || acceptedMatchPayload.hostPeerId) === prev.localPeerId ? "host" : prev.role,
          lobbyId: acceptedMatchPayload.lobbyId || prev.lobbyId,
          hostPeerId:
            acceptedMatchPayload.currentHostPeerId
            || acceptedMatchPayload.hostPeerId
            || prev.hostPeerId,
          desiredPlayers: acceptedMatchPayload.players?.length ?? prev.desiredPlayers,
          startingLife: Number(acceptedMatchPayload.startingLife || prev.startingLife || 20),
          format: normalizeMatchFormat(acceptedMatchPayload.format || prev.format),
          communityFormat: acceptedMatchPayload.communityFormat || null,
          securityMode: MULTIPLAYER_SECURITY_TRUSTED,
          lockedSecurityMode: MULTIPLAYER_SECURITY_TRUSTED,
          localPlayerIndex: localEntry.index ?? prev.localPlayerIndex,
          players: acceptedSessionPlayers.length > 0 ? acceptedSessionPlayers : prev.players,
          lastAppliedSequence: messageLastSequence,
          submittingAction: false,
          matchStarted: true,
          mode: "in_match",
          matchClock,
          actionTimer: actionTimerSnapshotFromMatchClock(matchClock),
        }));
        ensureDirectPeerConnections(acceptedSessionPlayers);
        setStatus(
          actionEntries.length > 0
            ? `Resynced with trusted host at action ${messageLastSequence}`
            : "Resynced with trusted host",
        );
        awaitingStateResyncRef.current = false;
        resyncRetryRef.current.attempts = 0;
        // A resync replaces this seat's transcript: refresh its saved copy.
        void Promise.resolve(servicesRef.current.persistGuestJournal?.()).catch(() => {});
        safeSend(hostConnectionRef.current, {
          type: "resync_ack",
          protocolVersion: PROTOCOL_VERSION,
          lastSequence: messageLastSequence,
        });
        return;
      }
	      const continuity = assertResyncActionsExtendLocalTranscript({
	        actionEntries,
	        localActions: actionHistoryRef.current,
	        localLastSequence: currentSession.lastAppliedSequence,
	      });
      const messageLastSequence = Number(message?.lastSequence ?? continuity.finalSequence);
      if (messageLastSequence !== continuity.finalSequence) {
        throw new Error("Resync message last sequence does not match action transcript");
      }
      // A Verified resync only ever extends the accepted match: it may not
      // swap in a different (e.g. earlier rematch) signed genesis.
      const acceptedVerifiedMatch = matchStartPayloadRef.current;
      if (currentSession.matchStarted && acceptedVerifiedMatch) {
        if (relayMatchId(matchPayload) !== relayMatchId(acceptedVerifiedMatch)
            || String(matchPayload.genesis?.payloadHash || "") !== String(acceptedVerifiedMatch.genesis?.payloadHash || "")) {
          throw new Error("Resync payload belongs to a different match");
        }
      }
      await verifySignedMatchGenesis(matchPayload);
      const verifyTranscriptShuffleProof = async (proof) => {
        if (!currentGame || typeof currentGame.ziffleVerifyShuffle !== "function") {
          throw new Error("Ziffle mental-poker backend is not available");
        }
        assertZiffleShuffleProofBoundToSignedMatch(proof, null, { matchPayload });
        const verified = await currentGame.ziffleVerifyShuffle({
          deckCount: Number(proof.deckCount),
          context: String(proof.context || ""),
          keyContext: String(proof.keyContext || proof.context || ""),
          keys: cloneMultiplayerPayload(proof.keys || []),
          steps: cloneMultiplayerPayload(proof.steps || []),
          ...ziffleInputDeckFields(proof),
        });
        if (String(verified.deckHash || "") !== String(proof.deckHash || "")) {
          throw new Error(`Ziffle shuffle proof mismatch for player ${Number(proof.owner) + 1}`);
        }
        return verified;
      };
      const verifyTranscriptZiffleOpening = async ({ proof, ceremony }) => {
        if (!currentGame || typeof currentGame.ziffleRevealCard !== "function") {
          throw new Error("Ziffle mental-poker backend is not available");
        }
        const reveal = await currentGame.ziffleRevealCard({
          deckCount: Number(ceremony.deckCount),
          context: String(ceremony.context || ""),
          keyContext: String(ceremony.keyContext || ceremony.context || ""),
          keys: cloneMultiplayerPayload(ceremony.keys || []),
          steps: cloneMultiplayerPayload(ceremony.steps || []),
          ...ziffleInputDeckFields(ceremony),
          cardPosition: Number(proof.position),
          tokens: ziffleTokensForPosition(proof.tokens || [], proof.position),
        });
        return { originalSlot: Number(reveal.originalSlot) };
      };
      const transcriptReport = await verifyLiveAuditTranscript({
        version: 1,
        kind: "ironsmith-live-browser-audit-v1",
        match: cloneMultiplayerPayload(matchPayload),
        matchId: matchPayload.auditMatchId || currentAuditMatchId(),
        lobbyId: matchPayload.lobbyId || matchPayload.hostPeerId || "",
        protocolVersion: PROTOCOL_VERSION,
        signatureAlgorithm: "ecdsa-p256-sha256",
        genesis: cloneMultiplayerPayload(matchPayload.genesis),
        initialStateHash: await initialAuditStateHashForMatch(matchPayload),
        initialPublicCheckpointHash: matchPayload.initialPublicCheckpointHash || "",
        actions: actionEntries.map((entry) => cloneMultiplayerPayload(entry)),
      }, globalThis.crypto, {
        verifyShuffleProof: verifyTranscriptShuffleProof,
        verifyZiffleOpening: verifyTranscriptZiffleOpening,
        requireEngineReplay: false,
        requirePrivateViewDisclosures: false,
      });
      const payloadHostPeerId = String(
        matchPayload.currentHostPeerId
        || matchPayload.hostPeerId
        || ""
      ).trim();
      const expectedHostPeerId = String(currentSession.hostPeerId || "").trim();
      if (payloadHostPeerId && expectedHostPeerId && payloadHostPeerId !== expectedHostPeerId) {
        throw new Error("Resync payload was not sent by the current match host");
      }
      const currentHostPlayer = (resyncPlayers || []).find(
        (player) => String(player?.peerId || "").trim() === (payloadHostPeerId || expectedHostPeerId)
          || String(player?.currentPeerId || "").trim() === (payloadHostPeerId || expectedHostPeerId)
      );
      const expectedHostSeat = normalizePlayerIndex(matchPayload.currentHostPlayerIndex)
        ?? normalizePlayerIndex(currentHostPlayer?.index)
        ?? normalizePlayerIndex(matchPayload.genesis?.hostSeat)
        ?? 0;
      const resyncSigner = normalizePlayerIndex(message?.resyncEnvelope?.signer) ?? expectedHostSeat;
      if (resyncSigner !== expectedHostSeat) {
        throw new Error("Resync envelope was not signed by the match host");
      }
      const signerPlayer = (matchPayload.players || []).find(
        (player) => Number(player.index) === resyncSigner
      );
      const signerKey = await importAuditPublicKey(String(signerPlayer?.auditPublicKey || ""));
      if (String(message.resyncEnvelope?.matchId || "") !== String(matchPayload.auditMatchId || currentAuditMatchId())) {
        throw new Error("Resync envelope belongs to a different accepted match");
      }
      await verifySignedResyncEnvelope({
        envelope: message.resyncEnvelope,
        publicKey: signerKey,
        actions: actionEntries,
      });
      if (Number(message.resyncEnvelope?.lastSequence ?? continuity.finalSequence) !== continuity.finalSequence) {
        throw new Error("Resync envelope last sequence does not match action transcript");
      }
      if (
        message.resyncEnvelope
        && String(message.resyncEnvelope.finalStateHash || "") !== String(transcriptReport.finalStateHash || "")
      ) {
        throw new Error("Resync transcript final hash does not match signed envelope");
      }
      const finalAction = actionEntries.at(-1);
      const finalPublicCheckpointHash = finalAction?.audit?.publicCheckpointHash || "";
      if (actionEntries.length > 0 && !finalPublicCheckpointHash) {
        throw new Error("Resync transcript is missing final public checkpoint hash");
      }
      const expectedPublicCheckpointHash = actionEntries.length > 0
        ? finalPublicCheckpointHash
        : (
          matchPayload.initialPublicCheckpointHash
          || initialPublicCheckpointHashRef.current
          || ""
        );

      const validationSnapshot = await createSequencedActionValidationSnapshot();
      const multiplayerSnapshot = cloneMultiplayerPayload(currentSession);
      const replayMatchPayload = cloneMultiplayerPayload(matchPayload);
      const restartFromAcceptedGenesis = (payload = cloneMultiplayerPayload(matchPayload)) => applyMatchStart(payload, {
        deferLocalZiffleReveal: true,
        // Already bound above to the accepted genesis and a transcript
        // that extends the local one; this restart replays, never rewinds.
        verifiedResyncReplay: true,
      });
      const replaySignedActions = async (fromSequence) => {
        for (const action of actionEntries) {
          if (Number(action?.seq) <= fromSequence) continue;
          await applySequencedActionMessage(cloneMultiplayerPayload(action), {
            relay: false,
            allowWhileAwaitingResync: true,
            throwOnOrderMismatch: true,
            throwOnFailure: true,
            failureResyncReason: "",
            enforceMatchClockObservationBounds: false,
          });
        }
      };
      let nextState;
      try {
        const currentSequence = Number(validationSnapshot.lastAppliedSequence || 0);
        const currentAnchor = actionEntries[currentSequence - 1];
        const current = currentSequence > 0
          && currentAnchor?.audit?.nextStateHash === validationSnapshot.auditStateHash
          ? { level: 'current', seq: currentSequence, snapshot: validationSnapshot } : null;
        const recovered = await recoverVerifiedRuntime({
          current,
          saved: [...servicesRef.current.localRuntimeRecoveryCandidates(actionEntries),
            ...await servicesRef.current.exactBuildRecoveryCandidates(actionEntries, matchPayload)],
          restore: async candidate => {
            if (candidate.level === 'exact-build') await servicesRef.current.restoreExactBuildRecovery(candidate);
            else await restoreSequencedActionValidationSnapshot(candidate.snapshot, { keepHandle: true });
            await verifyCurrentPublicCheckpointHash(actionEntries[candidate.seq - 1].audit.publicCheckpointHash,
              'Local recovery savepoint does not match its signed action');
          },
          genesis: () => restartFromAcceptedGenesis(replayMatchPayload),
          replay: replaySignedActions,
          verify: () => expectedPublicCheckpointHash ? verifyCurrentPublicCheckpointHash(expectedPublicCheckpointHash,
            'Resync replay public state does not match the signed action transcript') : Promise.resolve(),
          onFailure: (candidate, error) => recordDiagnosticEvent('recovery:level_failed', {
            level: candidate.level, seq: candidate.seq, error: toErrorMessage(error),
          }),
        });
        recordDiagnosticEvent('recovery:completed', { level: recovered.level, from: recovered.seq,
          head: continuity.finalSequence });
        nextState = typeof currentGame.uiState === "function"
          ? await currentGame.uiState()
          : stateRef.current;
        if (expectedPublicCheckpointHash) {
          await verifyCurrentPublicCheckpointHash(
            expectedPublicCheckpointHash,
            "Resync replay public state does not match the signed action transcript"
          );
        }
      } catch (err) {
        try {
          await restoreSequencedActionValidationSnapshot(validationSnapshot);
          updateMultiplayer(() => ({
            ...multiplayerSnapshot,
            submittingAction: false,
          }));
        } catch {
          // Keep the resync verification error as the actionable failure.
        }
        awaitingStateResyncRef.current = false;
        throw err;
      } finally {
        await validationSnapshot.release();
      }
      setState(nextState);
      const matchClock = alignMatchClockObservationFromHostSnapshot(
        matchPayload.currentMatchClock,
        nextState,
        { priorObservation: priorClockObservation }
      );

      const lastSequence = continuity.finalSequence;
      matchClockObservationExemptSequenceRef.current = lastSequence + 1;
      const acceptedMatchPayload = matchStartPayloadRef.current
        ? cloneMultiplayerPayload(matchStartPayloadRef.current)
        : cloneMultiplayerPayload(replayMatchPayload);
      // Host-supplied currentPlayers may carry presence, never new keys.
      const acceptedSessionPlayersBase = Array.isArray(matchPayload.currentPlayers)
        ? pinPlayersToGenesisRoster(cloneMultiplayerPayload(matchPayload.currentPlayers), acceptedMatchPayload)
        : acceptedMatchPayload.players || [];
      const acceptedSessionPlayers = acceptedSessionPlayersBase.map((player) =>
        expectedHostSeat != null && Number(player?.index) === Number(expectedHostSeat)
          ? {
              ...player,
              currentPeerId: payloadHostPeerId || expectedHostPeerId || player.currentPeerId,
              connected: true,
            }
          : player
      );
      matchStartPayloadRef.current = cloneMultiplayerPayload(acceptedMatchPayload);
      matchStartPayloadRef.current.currentHostPeerId =
        payloadHostPeerId || expectedHostPeerId || acceptedMatchPayload.currentHostPeerId || "";
      matchStartPayloadRef.current.currentHostPlayerIndex = expectedHostSeat;
      matchStartPayloadRef.current.currentPlayers = cloneMultiplayerPayload(acceptedSessionPlayers);
      actionHistoryRef.current = actionEntries.map((entry) => cloneMultiplayerPayload(entry));
      relayedActionIdsRef.current.clear();
      applyingSequencedActionsRef.current.clear();
      pendingSequencedActionsRef.current.clear();
      drainingPendingSequencedActionsRef.current = false;
      localZiffleRevealInFlightRef.current = null;
      auditStateHashRef.current =
        actionEntries.at(-1)?.audit?.nextStateHash || await initialAuditStateHashForMatch(acceptedMatchPayload);
      initialPublicCheckpointHashRef.current =
        acceptedMatchPayload.initialPublicCheckpointHash
        || transcriptReport.initialPublicCheckpointHash
        || initialPublicCheckpointHashRef.current;
      liveAuditTranscriptRef.current = {
        version: 1,
        kind: "ironsmith-live-browser-audit-v1",
        match: cloneMultiplayerPayload(acceptedMatchPayload),
        matchId: acceptedMatchPayload.auditMatchId || currentAuditMatchId(),
        lobbyId: acceptedMatchPayload.lobbyId || acceptedMatchPayload.hostPeerId || "",
        protocolVersion: PROTOCOL_VERSION,
        signatureAlgorithm: "ecdsa-p256-sha256",
        genesis: cloneMultiplayerPayload(acceptedMatchPayload.genesis),
        initialStateHash: await initialAuditStateHashForMatch(acceptedMatchPayload),
        initialPublicCheckpointHash: initialPublicCheckpointHashRef.current,
        actions: actionHistoryRef.current,
      };
      clearAllPendingActionIntents();
      ignoredActionIntentKeysRef.current.clear();
      writeStoredPlayerIndex(
        acceptedMatchPayload.lobbyId || acceptedMatchPayload.hostPeerId,
        localEntry.index
      );
      updateMultiplayer((prev) => ({
        ...prev,
        // The seat hosting now, which after a host migration is not the seat
        // that created the match.
        role: (matchPayload.currentHostPeerId || acceptedMatchPayload.hostPeerId) === prev.localPeerId ? "host" : prev.role,
        lobbyId: acceptedMatchPayload.lobbyId || prev.lobbyId,
        hostPeerId: matchPayload.currentHostPeerId || acceptedMatchPayload.hostPeerId || prev.hostPeerId,
        desiredPlayers: acceptedMatchPayload.players?.length ?? prev.desiredPlayers,
        startingLife: Number(acceptedMatchPayload.startingLife || prev.startingLife || 20),
        format: normalizeMatchFormat(acceptedMatchPayload.format || prev.format),
          communityFormat: acceptedMatchPayload.communityFormat || null,
        securityMode,
        lockedSecurityMode: securityMode,
        localPlayerIndex: localEntry.index ?? prev.localPlayerIndex,
        players: acceptedSessionPlayers.length > 0 ? acceptedSessionPlayers : prev.players,
        lastAppliedSequence: lastSequence,
        submittingAction: false,
        matchStarted: true,
        mode: "in_match",
        matchClock,
        actionTimer: actionTimerSnapshotFromMatchClock(matchClock),
      }));
      ensureDirectPeerConnections(acceptedSessionPlayers);
      setStatus(
        actionEntries.length > 0
          ? `Resynced with host at action ${lastSequence}`
          : "Resynced with host",
      );
      // Replaying the accepted prefix does not erase a signed payment whose
      // public openings were sent before its command could be accepted.
      servicesRef.current.acceptPaymentDisclosure(currentAuditMatchId(), lastSequence);
      await servicesRef.current.restorePaymentDisclosureAtHead({ sequence: lastSequence + 1,
        prevStateHash: auditStateHashRef.current });
      nextState = await currentGame.uiState();
      stateRef.current = nextState;
      setState(nextState);
      awaitingStateResyncRef.current = false;
      await revealLocalZiffleHand(acceptedMatchPayload);

      safeSend(hostConnectionRef.current, {
        type: "resync_ack",
        protocolVersion: PROTOCOL_VERSION,
        lastSequence,
      });
      resyncRetryRef.current.attempts = 0;
        // A resync replaces this seat's transcript: refresh its saved copy.
        void Promise.resolve(servicesRef.current.persistGuestJournal?.()).catch(() => {});
      } catch (error) {
        awaitingStateResyncRef.current = true;
        updateMultiplayer(prev => ({ ...prev, submittingAction: false }));
        resyncInProgressRef.current = false;
        pauseAndRetryRecovery();
        throw error;
      } finally {
        resyncInProgressRef.current = false;
      }
    },
    [
      assertZiffleShuffleProofBoundToSignedMatch,
      alignMatchClockObservationFromHostSnapshot,
      currentAuditMatchId,
      setState,
      setStatus,
      updateMultiplayer,
      waitForSubmissionIdle,
      verifyCurrentPublicCheckpointHash,
      applyMatchStart,
      ensureDirectPeerConnections,
      scheduleResyncRetry,
    ]
  );

  function clientConnectionForPlayer(player) {
    const ids = [player?.peerId, player?.currentPeerId].map((id) => String(id || "")).filter(Boolean);
    for (const id of ids) {
      const conn = clientConnectionsRef.current.get(id);
      if (conn) return conn;
    }
    for (const conn of clientConnectionsRef.current.values()) {
      if (ids.includes(String(conn?.peer || ""))) return conn;
    }
    return null;
  }

  const broadcastLobbyState = useCallback(() => {
    let session = multiplayerRef.current;
    // The format catalog may finish loading after the open lists arrive.
    if (session.role === 'host' && (isLegalityFormat(session.format) || session.communityFormat) && !session.matchStarted) {
      session = updateMultiplayer(prev => ({
        ...prev, players: prev.players.map(player => deckStateForLobbyBroadcast(prev, player)),
      }));
    }
    if (session.role !== "host") return;
    broadcastToClients({
      type: "lobby_state",
      protocolVersion: PROTOCOL_VERSION,
      lobbyId: session.lobbyId,
      hostPeerId: session.localPeerId,
      desiredPlayers: session.desiredPlayers,
      startingLife: session.startingLife,
      format: session.format,
      communityFormat: session.communityFormat || null,
      allowUnreleased: session.allowUnreleased === true,
      securityMode: sessionSecurityMode(session),
      players: toLobbyPlayers(session.players),
      deckOptions: normalizeLobbyDeckOptions(session.deckOptions),
      matchStarted: session.matchStarted,
    });
  }, [broadcastToClients, updateMultiplayer]);

  const startTrustedMatchFromPlayers = useCallback(async (rawPlayers, options = {}) => {
    const session = multiplayerRef.current;
    const currentGame = gameRef.current;
    if (!currentGame || typeof currentGame.startMatch !== "function") {
      setStatus("Game engine is not ready for multiplayer", true);
      return;
    }
    const players = reindexPlayers(rawPlayers || session.players);
    if (!isCurrentAuditPlayerCount(players.length)) {
      setStatus("Trusted multiplayer requires 2, 3, or 4 players", true);
      return;
    }
    const format = normalizeMatchFormat(session.format);
    const sideboards = players.map((player) => sanitizeCardList(player.sideboard));
    const stickerSheets = matchStickerSheets(players);
    const commanders =
      usesCommanders(format)
        ? players.map((player) => sanitizeCardList(player.commanders))
        : undefined;
    const planarDecks =
      format === MATCH_FORMAT_PLANECHASE
        ? players.map((player) =>
            sanitizeCardList(player.commanders).map((name) => ({ name }))
          )
        : undefined;
    const payloadPlayers = players.map((player) => ({
      ...toPublicPlayer({
        ...player,
        auditPublicKey: "",
        auditEncryptionPublicKey: "",
        playerGenesisSignature: null,
        deckAuditManifest: null,
        deckSlotOpenings: [],
        ziffleKey: null,
      }),
      ready: false,
    }));
    const payload = {
      runtimeVersion: RUNTIME_VERSION,
      type: "match_start",
      protocolVersion: PROTOCOL_VERSION,
      securityMode: MULTIPLAYER_SECURITY_TRUSTED,
      lobbyId: session.lobbyId,
      hostPeerId: session.localPeerId,
      players: payloadPlayers,
      format,
      ...(session.communityFormat ? { communityFormat: session.communityFormat } : {}),
      ...(session.allowUnreleased ? { allowUnreleased: true } : {}),
      openDecklists: true,
      decks: players.map((player) => sanitizeCardList(player.deck)),
      sideboards,
      ...(stickerSheets ? { stickerSheets } : {}),
      commanders,
      planarDecks,
      startingLife: session.startingLife,
      openingHandSize: DEFAULT_OPENING_HAND_SIZE,
      timeoutMs: matchClockConfigRef.current.initialMs,
      matchClockPolicy: matchClockPolicyPayload(matchClockConfigRef.current),
      auditMatchId: session.lobbyId || session.localPeerId,
    };
    if (isRelayId(session.lobbyId) || isLegalityFormat(payload.format)) {
      try { (isRelayId(session.lobbyId) ? assertFormatMatch : assertFormatDecks)(payload); }
      catch (error) { setStatus(error.message, true); return; }
    }
    try { assertCommunityMatch(payload); } catch (error) { setStatus(error.message, true); return; }
    payload.seed = createMatchSeed(payload);

    updateMultiplayer((prev) => ({
      ...prev,
      mode: "starting",
      ...(options.rematch
        ? {
            rematch: {
              ...(prev.rematch || {}),
              phase: "starting",
              players,
            },
          }
        : { players }),
    }));

    try {
      if (typeof currentGame.validateMatchConfig === "function") {
        const validation = await currentGame.validateMatchConfig({
          communityFormat: payload.communityFormat,
          playerNames: payload.players.map((player) => player.name),
          startingLife: payload.startingLife,
          seed: payload.seed,
          format: PUBLIC_FORMATS[payload.format]?.engineFormat || payload.format,
          decks: validationDecksForMatchPayload(payload),
          sideboards: validationSideboardsForMatchPayload(payload),
          commanders: validationCommandersForMatchPayload(payload),
          planarDecks: validationPlanarDecksForMatchPayload(payload),
          stickerSheets: Array.isArray(payload.stickerSheets) ? payload.stickerSheets : undefined,
          openingHandSize: payload.openingHandSize ?? DEFAULT_OPENING_HAND_SIZE,
        });
        if (validation?.valid === false) {
          const summary = summarizeMatchValidationIssues(validation.issues);
          emitSyncFailureNotice(options.rematch ? "Trusted rematch blocked" : "Trusted match start blocked", summary.notice);
          updateMultiplayer((prev) => ({
            ...prev,
            mode: options.rematch ? "in_match" : "lobby",
            ...(options.rematch
              ? {
                  rematch: {
                    ...(prev.rematch || {}),
                    phase: "sideboarding",
                    players,
                  },
                }
              : {}),
          }));
          setStatus(summary.status, true);
          return;
        }
      }

      await applyMatchStart(payload, {
        skipGenesisVerification: true,
      });
      matchStartPayloadRef.current = cloneMultiplayerPayload(payload);
      await servicesRef.current.persistRelayCheckpoint();
      sendMatchStartToClients(payload);
    } catch (err) {
      emitSyncFailureNotice(
        options.rematch ? "Trusted rematch start failed" : "Trusted match start failed",
        err instanceof Error ? err.message : String(err)
      );
      updateMultiplayer((prev) => ({
        ...prev,
        mode: options.rematch ? "in_match" : "lobby",
        ...(options.rematch
          ? {
              rematch: {
                ...(prev.rematch || {}),
                phase: "sideboarding",
                players,
              },
            }
          : {}),
      }));
      setStatus(`Trusted match start failed: ${toErrorMessage(err)}`, true);
    }
  }, [
    applyMatchStart,
    sendMatchStartToClients,
    setStatus,
    updateMultiplayer,
  ]);

  const startHostedMatch = useCallback(async () => {
    const session = multiplayerRef.current;
    if (!canHostedMatchStart(session)) return;
    const currentGame = gameRef.current;
    if (!currentGame || typeof currentGame.startMatch !== "function") {
      setStatus("Game engine is not ready for multiplayer", true);
      return;
    }
    if (isTrustedMultiplayerSecurityMode(sessionSecurityMode(session))) {
      await startTrustedMatchFromPlayers(session.players);
      return;
    }

    await ensureAuditIdentity();
    let players = reindexPlayers(session.players).map((player) => ({
      ...player,
      auditPublicKey:
        player.peerId === session.localPeerId
          ? auditPublicKeyRef.current
          : player.auditPublicKey || "",
      auditEncryptionPublicKey:
        player.peerId === session.localPeerId
          ? auditEncryptionPublicKeyRef.current
          : player.auditEncryptionPublicKey || "",
    })
    );
    if (!isCurrentAuditPlayerCount(players.length)) {
      setStatus("Current P2P anticheat protocol requires 2, 3, or 4 players", true);
      return;
    }

    const stickerSheets = matchStickerSheets(players);
    const format = normalizeMatchFormat(session.format);
    const commanders =
      usesCommanders(format)
        ? players.map((player) => sanitizeCardList(player.commanders))
        : null;
    const missingZiffle = players.find((player) => !player.ziffleKey);
    if (missingZiffle) {
      setStatus(`${missingZiffle.name || "A player"} is missing a ziffle mental-poker key`, true);
      return;
    }
    const unsupportedZiffle = players.find(
      (player) => !isSupportedZiffleDeckCount(player.deckCount)
    );
    if (unsupportedZiffle) {
      setStatus(
        `${unsupportedZiffle.name || "A player"} has unsupported ziffle library size ${unsupportedZiffle.deckCount}`,
        true
      );
      return;
    }
    players = await waitForCryptoSeatBindingsFromSession(multiplayerRef);
    const unboundCryptoPlayer = players.find((player) => !playerCryptoSeatBindingReady(player, session.localPeerId));
    if (unboundCryptoPlayer) {
      setStatus(
        `${unboundCryptoPlayer.name || "A player"} is still binding deck commitments to their seat`,
        true
      );
      return;
    }

    const payload = {
      runtimeVersion: RUNTIME_VERSION,
      type: "match_start",
      protocolVersion: PROTOCOL_VERSION,
      securityMode: MULTIPLAYER_SECURITY_VERIFIED,
      lobbyId: session.lobbyId,
      hostPeerId: session.localPeerId,
      players: players.map(toPublicPlayer),
      format,
      ...(session.communityFormat ? { communityFormat: session.communityFormat } : {}),
      ...(session.allowUnreleased ? { allowUnreleased: true } : {}),
      // Verified decklists are private: each seat's library is sealed to its
      // own Ziffle ceremony and its sideboard stays hidden placeholders.
      openDecklists: false,
      decks: players.map(() => []),
      sideboards: players.map(() => []),
      ...(stickerSheets ? { stickerSheets } : {}),
      commanders: commanders || undefined,
      ziffleKeys: players.map((player) => player.ziffleKey),
      startingLife: session.startingLife,
      openingHandSize: DEFAULT_OPENING_HAND_SIZE,
      timeoutMs: matchClockConfigRef.current.initialMs,
      matchClockPolicy: matchClockPolicyPayload(matchClockConfigRef.current),
    };
    payload.seed = createMatchSeed(payload);
    payload.auditMatchId = payload.lobbyId || payload.hostPeerId;
    players = await Promise.all(
      players.map(async (player) => {
        let manifest = publicDeckManifest(player.deckAuditManifest);
        const hasLocalDeck = player.peerId === session.localPeerId;
        if (hasLocalDeck) {
          manifest = await buildLocalDeckAuditManifest({
            matchId: payload.auditMatchId,
            owner: Number(player.index || 0),
            deck: player.deck,
            sideboard: player.sideboard,
            commanders: player.commanders,
          });
        } else if (!manifest || manifest.matchId !== payload.auditMatchId) {
          throw new Error(`Missing committed deck manifest for ${player.name || "remote player"}`);
        }
        return {
          ...player,
          deckAuditManifest: publicDeckManifest(manifest),
          deckSlotOpenings: [],
        };
      })
    );
    payload.players = players.map(toPublicPlayer);
    payload.deckAuditManifests = players.map((player) =>
      publicDeckManifest(player.deckAuditManifest)
    );
    try {
      await buildZiffleCeremoniesForPayload(payload, players);
    } catch (err) {
      emitSyncFailureNotice("Ziffle setup failed", toErrorMessage(err));
      updateMultiplayer((prev) => ({ ...prev, mode: "lobby" }));
      setStatus(`Ziffle setup failed: ${toErrorMessage(err)}`, true);
      return;
    }
    players = await Promise.all(players.map(async (player) => {
      if (player.peerId !== session.localPeerId) return player;
      const publicPlayer = toPublicPlayer(player);
      return {
        ...player,
        playerGenesisSignature: await signPlayerGenesis({
          matchId: payload.auditMatchId,
          player: publicPlayer,
        }),
      };
    }));
    payload.players = players.map(toPublicPlayer);
    try {
      // Replaces the host-chosen seed with H(every seat's committed nonce).
      await collectMatchSeedReveals(payload, {
        connectionForPlayer: clientConnectionForPlayer,
        safeSend,
        protocolVersion: PROTOCOL_VERSION,
      });
    } catch (err) {
      emitSyncFailureNotice("Match seed setup failed", toErrorMessage(err));
      updateMultiplayer((prev) => ({ ...prev, mode: "lobby" }));
      setStatus(`Match seed setup failed: ${toErrorMessage(err)}`, true);
      return;
    }
    payload.genesis = await buildSignedMatchGenesis({
      keyPair: auditKeyPairRef.current,
      match: payload,
      hostSeat: 0,
    });

    updateMultiplayer((prev) => ({ ...prev, mode: "starting", players }));

    try {
      if (typeof currentGame.validateMatchConfig === "function") {
        const validation = await currentGame.validateMatchConfig({
          communityFormat: payload.communityFormat,
          playerNames: payload.players.map((player) => player.name),
          startingLife: payload.startingLife,
          seed: payload.seed,
          format: PUBLIC_FORMATS[payload.format]?.engineFormat || payload.format,
          decks: validationDecksForMatchPayload(payload),
          sideboards: validationSideboardsForMatchPayload(payload),
          commanders: validationCommandersForMatchPayload(payload),
          openingHandSize: payload.openingHandSize ?? DEFAULT_OPENING_HAND_SIZE,
          hiddenDeckManifests: payload.runtimeHiddenDeckManifests,
        });
        if (validation?.valid === false) {
          const summary = summarizeMatchValidationIssues(validation.issues);
          emitSyncFailureNotice("Match start blocked", summary.notice);
          updateMultiplayer((prev) => ({ ...prev, mode: "lobby" }));
          setStatus(summary.status, true);
          return;
        }
      }

      await applyMatchStart(payload, {
        deferLocalZiffleReveal: true,
        skipGenesisVerification: true,
      });
      payload.genesis = await buildSignedMatchGenesis({
        keyPair: auditKeyPairRef.current,
        match: payload,
        hostSeat: 0,
      });
      await verifySignedMatchGenesis(payload);
      await servicesRef.current.attachWitnessGenesis(payload);
      matchStartPayloadRef.current = cloneMultiplayerPayload(payload);
      // The action chain roots in the final signed genesis (as on clients).
      auditStateHashRef.current = await initialAuditStateHashForMatch(payload);
      rememberStartedGenesis(payload);
      rotateGenesisSeedNonce(
        payload.auditMatchId,
        payload.players.find((player) => player.peerId === session.localPeerId)?.index ?? 0
      );
      if (liveAuditTranscriptRef.current) {
        liveAuditTranscriptRef.current = {
          ...liveAuditTranscriptRef.current,
          match: cloneMultiplayerPayload(payload),
          genesis: cloneMultiplayerPayload(payload.genesis),
          initialStateHash: auditStateHashRef.current,
          initialPublicCheckpointHash: payload.initialPublicCheckpointHash || "",
        };
      }
      await servicesRef.current.persistRelayCheckpoint();
      sendMatchStartToClients(payload);
      await revealLocalZiffleHand(payload);
    } catch (err) {
      if (/ziffle/i.test(toErrorMessage(err, ""))) {
        emitZiffleDiagnosticNotice("Match start failed", err, {
          phase: "host_start_match",
          payload: {
            auditMatchId: String(payload.auditMatchId || ""),
            lobbyId: String(payload.lobbyId || ""),
            hostPeerId: String(payload.hostPeerId || ""),
            ziffleCeremonies: (payload.ziffleCeremonies || [])
              .map(compactZiffleCeremonyForDiagnostics)
              .filter(Boolean),
          },
        });
      } else {
        emitSyncFailureNotice(
          "Match start failed",
          err instanceof Error ? err.message : String(err)
        );
      }
      updateMultiplayer((prev) => ({ ...prev, mode: "lobby" }));
      setStatus(`Match start failed: ${err}`, true);
    }
  }, [
    applyMatchStart,
    broadcastToClients,
    buildLocalDeckAuditManifest,
    ensureAuditIdentity,
    emitZiffleDiagnosticNotice,
    sendMatchStartToClients,
    setStatus,
    signPlayerGenesis,
    startTrustedMatchFromPlayers,
    updateMultiplayer,
  ]);

  const broadcastRematchState = useCallback((rematch) => {
    broadcastToClients({
      type: "rematch_state",
      protocolVersion: PROTOCOL_VERSION,
      rematch: {
        phase: rematch?.phase || "sideboarding",
        players: (rematch?.players || []).map((player) => ({
          ...toPublicPlayer(player),
          ready: Boolean(player.ready),
        })),
      },
    });
  }, [broadcastToClients]);

  const startRematchFromState = useCallback(async (rematch) => {
    const session = multiplayerRef.current;
    const currentGame = gameRef.current;
    if (!currentGame || typeof currentGame.startMatch !== "function") {
      setStatus("Game engine is not ready for multiplayer", true);
      return;
    }
    if (isTrustedMultiplayerSecurityMode(sessionSecurityMode(session))) {
      await startTrustedMatchFromPlayers(rematch?.players || [], { rematch: true });
      return;
    }

    await ensureAuditIdentity();
    let players = reindexPlayers(rematch?.players || []).map((player) => ({
      ...player,
      auditPublicKey:
        player.peerId === session.localPeerId
          ? auditPublicKeyRef.current
          : player.auditPublicKey || "",
      auditEncryptionPublicKey:
        player.peerId === session.localPeerId
          ? auditEncryptionPublicKeyRef.current
          : player.auditEncryptionPublicKey || "",
    })
    );
    if (!isCurrentAuditPlayerCount(players.length)) {
      setStatus("Current P2P anticheat protocol requires 2, 3, or 4 players", true);
      return;
    }
    const format = normalizeMatchFormat(session.format);
    const stickerSheets = matchStickerSheets(players);
    const commanders =
      usesCommanders(format)
        ? players.map((player) => sanitizeCardList(player.commanders))
        : null;
    const missingZiffle = players.find((player) => !player.ziffleKey);
    if (missingZiffle) {
      setStatus(`${missingZiffle.name || "A player"} is missing a ziffle mental-poker key`, true);
      return;
    }
    const unsupportedZiffle = players.find(
      (player) => !isSupportedZiffleDeckCount(player.deckCount)
    );
    if (unsupportedZiffle) {
      setStatus(
        `${unsupportedZiffle.name || "A player"} has unsupported ziffle library size ${unsupportedZiffle.deckCount}`,
        true
      );
      return;
    }
    players = await waitForCryptoSeatBindingsFromSession({ current: { players, localPeerId: session.localPeerId } });
    const unboundCryptoPlayer = players.find((player) => !playerCryptoSeatBindingReady(player, session.localPeerId));
    if (unboundCryptoPlayer) {
      setStatus(
        `${unboundCryptoPlayer.name || "A player"} is still binding deck commitments to their seat`,
        true
      );
      return;
    }
    const payload = {
      runtimeVersion: RUNTIME_VERSION,
      type: "match_start",
      protocolVersion: PROTOCOL_VERSION,
      securityMode: MULTIPLAYER_SECURITY_VERIFIED,
      lobbyId: session.lobbyId,
      hostPeerId: session.localPeerId,
      players: players.map((player) => ({
        ...toPublicPlayer(player),
        ready: false,
      })),
      format,
      ...(session.communityFormat ? { communityFormat: session.communityFormat } : {}),
      ...(session.allowUnreleased ? { allowUnreleased: true } : {}),
      // Verified decklists are private: each seat's library is sealed to its
      // own Ziffle ceremony and its sideboard stays hidden placeholders.
      openDecklists: false,
      decks: players.map(() => []),
      sideboards: players.map(() => []),
      ...(stickerSheets ? { stickerSheets } : {}),
      commanders: commanders || undefined,
      ziffleKeys: players.map((player) => player.ziffleKey),
      startingLife: session.startingLife,
      openingHandSize: DEFAULT_OPENING_HAND_SIZE,
      timeoutMs: matchClockConfigRef.current.initialMs,
      matchClockPolicy: matchClockPolicyPayload(matchClockConfigRef.current),
    };
    payload.seed = createMatchSeed(payload);
    payload.auditMatchId = payload.lobbyId || payload.hostPeerId;
    players = await Promise.all(
      players.map(async (player) => {
        let manifest = publicDeckManifest(player.deckAuditManifest);
        const hasLocalDeck = player.peerId === session.localPeerId;
        if (hasLocalDeck) {
          manifest = await buildLocalDeckAuditManifest({
            matchId: payload.auditMatchId,
            owner: Number(player.index || 0),
            deck: player.deck,
            sideboard: player.sideboard,
            commanders: player.commanders,
          });
        } else if (!manifest || manifest.matchId !== payload.auditMatchId) {
          throw new Error(`Missing committed rematch deck manifest for ${player.name || "remote player"}`);
        }
        return {
          ...player,
          deckAuditManifest: publicDeckManifest(manifest),
          // The local manifest can be rebuilt here with fresh salts; the seal
          // finds it by this payload's commitment root (sealManifestRoot).
          deckSlotOpenings: [],
        };
      })
    );
    payload.players = players.map((player) => ({
      ...toPublicPlayer(player),
      ready: false,
    }));
    payload.deckAuditManifests = players.map((player) =>
      publicDeckManifest(player.deckAuditManifest)
    );
    try {
      await buildZiffleCeremoniesForPayload(payload, players);
    } catch (err) {
      emitSyncFailureNotice("Rematch ziffle setup failed", toErrorMessage(err));
      updateMultiplayer((prev) => ({
        ...prev,
        mode: "in_match",
        rematch: {
          ...(prev.rematch || {}),
          phase: "sideboarding",
          players,
        },
      }));
      setStatus(`Rematch ziffle setup failed: ${toErrorMessage(err)}`, true);
      return;
    }
    players = await Promise.all(players.map(async (player) => {
      if (player.peerId !== session.localPeerId) return player;
      const publicPlayer = toPublicPlayer(player);
      return {
        ...player,
        playerGenesisSignature: await signPlayerGenesis({
          matchId: payload.auditMatchId,
          player: publicPlayer,
        }),
      };
    }));
    payload.players = players.map((player) => ({
      ...toPublicPlayer(player),
      ready: false,
    }));
    try {
      // Replaces the host-chosen seed with H(every seat's committed nonce).
      await collectMatchSeedReveals(payload, {
        connectionForPlayer: clientConnectionForPlayer,
        safeSend,
        protocolVersion: PROTOCOL_VERSION,
      });
    } catch (err) {
      emitSyncFailureNotice("Rematch seed setup failed", toErrorMessage(err));
      updateMultiplayer((prev) => ({
        ...prev,
        mode: "in_match",
        rematch: {
          ...(prev.rematch || {}),
          phase: "sideboarding",
          players,
        },
      }));
      setStatus(`Rematch seed setup failed: ${toErrorMessage(err)}`, true);
      return;
    }
    payload.genesis = await buildSignedMatchGenesis({
      keyPair: auditKeyPairRef.current,
      match: payload,
      hostSeat: 0,
    });

    updateMultiplayer((prev) => ({
      ...prev,
      mode: "starting",
      rematch: {
        ...(prev.rematch || {}),
        phase: "starting",
        players,
      },
    }));

    try {
      if (typeof currentGame.validateMatchConfig === "function") {
        const validation = await currentGame.validateMatchConfig({
          communityFormat: payload.communityFormat,
          playerNames: payload.players.map((player) => player.name),
          startingLife: payload.startingLife,
          seed: payload.seed,
          format: PUBLIC_FORMATS[payload.format]?.engineFormat || payload.format,
          decks: validationDecksForMatchPayload(payload),
          sideboards: validationSideboardsForMatchPayload(payload),
          commanders: validationCommandersForMatchPayload(payload),
          openingHandSize: payload.openingHandSize ?? DEFAULT_OPENING_HAND_SIZE,
          hiddenDeckManifests: payload.runtimeHiddenDeckManifests,
        });
        if (validation?.valid === false) {
          const summary = summarizeMatchValidationIssues(validation.issues);
          emitSyncFailureNotice("Rematch blocked", summary.notice);
          updateMultiplayer((prev) => ({
            ...prev,
            mode: "in_match",
            rematch: {
              ...(prev.rematch || {}),
              phase: "sideboarding",
              players,
            },
          }));
          setStatus(summary.status, true);
          return;
        }
      }

      await applyMatchStart(payload, {
        deferLocalZiffleReveal: true,
        skipGenesisVerification: true,
      });
      payload.genesis = await buildSignedMatchGenesis({
        keyPair: auditKeyPairRef.current,
        match: payload,
        hostSeat: 0,
      });
      await verifySignedMatchGenesis(payload);
      await servicesRef.current.attachWitnessGenesis(payload);
      matchStartPayloadRef.current = cloneMultiplayerPayload(payload);
      // The action chain roots in the final signed genesis (as on clients).
      auditStateHashRef.current = await initialAuditStateHashForMatch(payload);
      rememberStartedGenesis(payload);
      rotateGenesisSeedNonce(
        payload.auditMatchId,
        payload.players.find((player) => player.peerId === session.localPeerId)?.index ?? 0
      );
      if (liveAuditTranscriptRef.current) {
        liveAuditTranscriptRef.current = {
          ...liveAuditTranscriptRef.current,
          match: cloneMultiplayerPayload(payload),
          genesis: cloneMultiplayerPayload(payload.genesis),
          initialStateHash: auditStateHashRef.current,
          initialPublicCheckpointHash: payload.initialPublicCheckpointHash || "",
        };
      }
      await servicesRef.current.persistRelayCheckpoint();
      sendMatchStartToClients(payload);
      await revealLocalZiffleHand(payload);
    } catch (err) {
      if (/ziffle/i.test(toErrorMessage(err, ""))) {
        emitZiffleDiagnosticNotice("Rematch start failed", err, {
          phase: "host_start_rematch",
          payload: {
            auditMatchId: String(payload.auditMatchId || ""),
            lobbyId: String(payload.lobbyId || ""),
            hostPeerId: String(payload.hostPeerId || ""),
            ziffleCeremonies: (payload.ziffleCeremonies || [])
              .map(compactZiffleCeremonyForDiagnostics)
              .filter(Boolean),
          },
        });
      } else {
        emitSyncFailureNotice(
          "Rematch start failed",
          err instanceof Error ? err.message : String(err)
        );
      }
      updateMultiplayer((prev) => ({
        ...prev,
        mode: "in_match",
        rematch: {
          ...(prev.rematch || {}),
          phase: "sideboarding",
          players,
        },
      }));
      setStatus(`Rematch start failed: ${err}`, true);
    }
  }, [
    applyMatchStart,
    broadcastToClients,
    buildLocalDeckAuditManifest,
    ensureAuditIdentity,
    emitZiffleDiagnosticNotice,
    sendMatchStartToClients,
    setStatus,
    signPlayerGenesis,
    startTrustedMatchFromPlayers,
    updateMultiplayer,
  ]);

  const startRematchSideboarding = useCallback((source = "local") => {
    const session = multiplayerRef.current;
    const payload = matchStartPayloadRef.current;
    if (!session.matchStarted || !payload) {
      setStatus("No completed multiplayer match is available to replay", true);
      return;
    }

    if (session.role !== "host") {
      const conn = hostConnectionRef.current;
      if (!conn || conn.open === false) {
        setStatus("Host connection is not available", true);
        return;
      }
      safeSend(conn, {
        type: "rematch_request",
        protocolVersion: PROTOCOL_VERSION,
      });
      setStatus("Waiting for host to open deck selection");
      return;
    }

    // A second request (another player pressing Play again) must not wipe
    // the decks and ready marks already chosen for the next game.
    if (session.rematch?.phase === "sideboarding") {
      broadcastRematchState(session.rematch);
      return;
    }
    const rematch = withRematchDeckText(buildRematchStateFromPayload(payload, session.localPeerId), session);
    updateMultiplayer((prev) => ({
      ...prev,
      mode: "in_match",
      rematch,
    }));
    broadcastToClients({
      type: "rematch_start",
      protocolVersion: PROTOCOL_VERSION,
      match: payload,
    });
    setStatus(source === "remote" ? "Deck selection opened for the next game" : "Choose a deck for the next game");
  }, [broadcastRematchState, broadcastToClients, setStatus, updateMultiplayer]);

  // Editing the deck after marking ready withdraws the ready mark, on the host
  // too: the host starts the game from the decks players last submitted.
  const updateRematchDeck = useCallback((updates) => {
    const session = multiplayerRef.current;
    if (session.rematch?.phase !== "sideboarding") return;
    const wasReady = Boolean(session.rematch.localReady);
    const has = (key) => Object.prototype.hasOwnProperty.call(updates || {}, key);
    const nextSession = updateMultiplayer((prev) => {
      if (!prev.rematch || prev.rematch.phase !== "sideboarding") return prev;
      return {
        ...prev,
        rematch: {
          ...prev.rematch,
          players: wasReady && prev.role === "host"
            ? (prev.rematch.players || []).map((player) => (
              player.peerId === prev.localPeerId ? { ...player, ready: false } : player
            ))
            : prev.rematch.players,
          localDeckText: has("deckText") ? String(updates.deckText || "") : prev.rematch.localDeckText,
          localCommanderText: has("commanderText") ? String(updates.commanderText || "") : prev.rematch.localCommanderText,
          localReady: false,
        },
      };
    });
    if (!wasReady) return;
    if (nextSession.role === "host") {
      broadcastRematchState(nextSession.rematch);
      return;
    }
    const conn = hostConnectionRef.current;
    if (conn && conn.open !== false) {
      safeSend(conn, { type: "rematch_unready", protocolVersion: PROTOCOL_VERSION });
    }
  }, [broadcastRematchState, updateMultiplayer]);

  // The host alone starts the next game, once every seat has a ready deck.
  const startRematch = useCallback(async () => {
    const session = multiplayerRef.current;
    if (session.role !== "host") {
      setStatus("Only the host can start the next game", true);
      return;
    }
    const rematch = session.rematch;
    if (!rematch || rematch.phase !== "sideboarding") {
      setStatus("Deck selection is not active", true);
      return;
    }
    if (!rematchPlayersReady(rematch.players)) {
      setStatus("Every player must be ready before the next game starts", true);
      return;
    }
    if (rematchStartInFlightRef.current) return;
    rematchStartInFlightRef.current = true;
    try {
      await startRematchFromState(rematch);
    } finally {
      rematchStartInFlightRef.current = false;
    }
  }, [setStatus, startRematchFromState]);

  const readyForRematch = useCallback(async () => {
    const session = multiplayerRef.current;
    const rematch = session.rematch;
    if (!rematch || rematch.phase !== "sideboarding") {
      setStatus("Deck selection is not active", true);
      return;
    }
    const localIndex = resolveLocalPlayerIndex(session);
    if (localIndex == null) {
      setStatus("Local player seat is not assigned", true);
      return;
    }

    // The same submission rules the lobby applies to a joining player, and the
    // same swap of unloadable cards for basic lands.
    const deckText = String(rematch.localDeckText ?? "");
    const commanderText = String(rematch.localCommanderText ?? "");
    const submission = await withSupportedCards(
      parseDeckSubmission(session.format, deckText, commanderText),
      { communityFormat: session.communityFormat, game: gameRef.current, onSubstitute: reportCardSubstitutions },
    );
    const deckError = await privateLobbyDeckError(gameRef.current, session.format, sessionSecurityMode(session), submission);
    if (deckError) {
      setStatus(deckError, true);
      return;
    }
    const formatStatus = lobbyDeckLegality(session.format, submission.deck, submission.commanders,
      submission.sideboard, { allowUnreleased: session.allowUnreleased, communityFormat: session.communityFormat });
    const noteIssues = await submissionColorNoteIssues(gameRef.current, submission);
    if (noteIssues.length) {
      setStatus(describeColorNoteIssues(noteIssues), true);
      return;
    }
    if (!submission.ready || (formatStatus && !formatStatus.ready)) {
      setStatus(
        formatStatus && !formatStatus.ready
          ? formatStatus.errors.slice(0, 5).join(" ")
          : formatDeckRequirement(session.format),
        true
      );
      return;
    }
    if (multiplayerRef.current.rematch?.localDeckText !== rematch.localDeckText
      || multiplayerRef.current.rematch?.localCommanderText !== rematch.localCommanderText) {
      // Edited while the substitution check ran; the player readies again.
      return;
    }
    rememberDefaultLobbyDeck(deckText, commanderText);
    // A reconnect re-derives the committed deck from this text.
    updateMultiplayer((prev) => ({
      ...prev,
      localDeckText: deckText,
      localCommanderText: commanderText,
      localDeckCount: submission.deckCount,
      localCommanderCount: submission.commanderCount,
    }));
    const localDeck = submission.deck;
    const localSideboard = submission.sideboard;
    const localPlayer = reindexPlayers(rematch.players || []).find(
      (player) => Number(player.index) === Number(localIndex)
    );
    const localCommanders = submission.commanders;
    if (isTrustedMultiplayerSecurityMode(sessionSecurityMode(session))) {
      if (session.role !== "host") {
        const conn = hostConnectionRef.current;
        if (!conn || conn.open === false) {
          setStatus("Host connection is not available", true);
          return;
        }
        updateMultiplayer((prev) => ({
          ...prev,
          rematch: prev.rematch
            ? { ...prev.rematch, localReady: true }
            : prev.rematch,
        }));
        safeSend(conn, {
          type: "rematch_ready",
          protocolVersion: PROTOCOL_VERSION,
          securityMode: MULTIPLAYER_SECURITY_TRUSTED,
          deck: localDeck,
          sideboard: localSideboard,
          commanders: localCommanders,
          deckAuditManifest: null,
          deckSlotOpenings: [],
          ziffleKey: null,
          playerGenesisSignature: null,
          deckCount: localDeck.length,
          sideboardCount: localSideboard.length,
          commanderCount: localCommanders.length,
        });
        setStatus("Ready; waiting for the host to start");
        return;
      }

      const nextSession = updateMultiplayer((prev) => {
        if (!prev.rematch) return prev;
        const players = reindexPlayers(prev.rematch.players || []).map((player) => (
          Number(player.index) === localIndex
            ? {
                ...player,
                deck: localDeck,
                sideboard: localSideboard,
                commanders: localCommanders,
                deckAuditManifest: null,
                deckSlotOpenings: [],
                ziffleKey: null,
                playerGenesisSignature: null,
                deckCount: localDeck.length,
                sideboardCount: localSideboard.length,
                commanderCount: localCommanders.length,
                ready: true,
              }
            : player
        ));
        return {
          ...prev,
          rematch: {
            ...prev.rematch,
            players,
            localDeck,
            localSideboard,
            localReady: true,
          },
        };
      });

      broadcastRematchState(nextSession.rematch);
      setStatus(rematchPlayersReady(nextSession.rematch?.players)
        ? "Every player is ready; start the next game"
        : "Ready; waiting for other players");
      return;
    }
    const deckAuditManifest = await buildLocalDeckAuditManifest({
      matchId: session.lobbyId || session.hostPeerId || "pending",
      owner: localIndex,
      deck: localDeck,
      sideboard: localSideboard,
      commanders: localCommanders,
    });
    const deckSlotOpenings = deckSlotOpeningsForManifest(deckAuditManifest);
    const {
      publicKey: auditPublicKey,
      encryptionPublicKey: auditEncryptionPublicKey,
    } = await ensureAuditIdentity();
    const localGenesisPlayer = {
      peerId: localPlayer?.peerId || session.localPeerId,
      name: localPlayer?.name || session.localName,
      index: localIndex,
      auditPublicKey,
      auditEncryptionPublicKey,
      deckAuditManifest: publicDeckManifest(deckAuditManifest),
      ziffleKey: localPlayer?.ziffleKey || null,
      ...openDecklistPlayerFields({
        deck: localDeck,
        sideboard: localSideboard,
        commanders: localCommanders,
        deckSlotOpenings,
        committed: true,
      }),
      deckCount: localDeck.length,
      sideboardCount: localSideboard.length,
      commanderCount: localCommanders.length,
    };
    const playerGenesisSignature = await signPlayerGenesis({
      matchId: session.lobbyId || session.hostPeerId || "pending",
      player: localGenesisPlayer,
    });

    if (session.role !== "host") {
      const conn = hostConnectionRef.current;
      if (!conn || conn.open === false) {
        setStatus("Host connection is not available", true);
        return;
      }
      updateMultiplayer((prev) => ({
        ...prev,
        rematch: prev.rematch
          ? { ...prev.rematch, localReady: true }
          : prev.rematch,
      }));
      safeSend(conn, {
        type: "rematch_ready",
        protocolVersion: PROTOCOL_VERSION,
        auditPublicKey,
        auditEncryptionPublicKey,
        playerGenesisSignature,
        deckAuditManifest: publicDeckManifest(deckAuditManifest),
        // Committed lists stay private (see openDecklistPlayerFields).
        deck: [],
        sideboard: [],
        commanders: localCommanders,
        deckSlotOpenings: [],
        deckCount: localDeck.length,
        sideboardCount: localSideboard.length,
        commanderCount: localCommanders.length,
      });
      setStatus("Ready; waiting for the host to start");
      return;
    }

    const nextSession = updateMultiplayer((prev) => {
      if (!prev.rematch) return prev;
      const players = reindexPlayers(prev.rematch.players || []).map((player) => (
        Number(player.index) === localIndex
	          ? {
	              ...player,
              auditPublicKey,
              auditEncryptionPublicKey,
              playerGenesisSignature,
	              deck: localDeck,
	              sideboard: localSideboard,
              commanders: localCommanders,
	              deckAuditManifest: publicDeckManifest(deckAuditManifest),
              deckSlotOpenings,
	              deckCount: localDeck.length,
	              sideboardCount: localSideboard.length,
              commanderCount: localCommanders.length,
	              ready: true,
	            }
          : player
      ));
      return {
        ...prev,
        rematch: {
          ...prev.rematch,
          players,
          localDeck,
          localSideboard,
          localReady: true,
        },
      };
    });

    broadcastRematchState(nextSession.rematch);
    setStatus(rematchPlayersReady(nextSession.rematch?.players)
      ? "Every player is ready; start the next game"
      : "Ready; waiting for other players");
	  }, [
	    broadcastRematchState,
	    buildLocalDeckAuditManifest,
	    ensureAuditIdentity,
	    reportCardSubstitutions,
	    setStatus,
	    signPlayerGenesis,
	    updateMultiplayer,
	  ]);

	  async function publishLocalDeckUpdateForAssignedSeat(sessionSnapshot = multiplayerRef.current) {
	    const session = sessionSnapshot || multiplayerRef.current;
	    if (session.role !== "client" || session.matchStarted || session.mode === "starting") return;
	    const localPlayerIndex = resolveLocalPlayerIndex(session);
	    if (localPlayerIndex == null) return;
	    const deckSubmission = await withSupportedCards(parseDeckSubmission(
	      session.format,
	      session.localDeckText,
	      session.localCommanderText
	    ), { communityFormat: session.communityFormat, game: gameRef.current, onSubstitute: reportCardSubstitutions });
    // The host cannot recheck a private list, so this verdict stands until the
    // deck changes: never send one made before the card list has loaded.
    if (isLegalityFormat(session.format)) await loadFormatCatalog().catch(() => {});
    const deckError = await privateLobbyDeckError(gameRef.current, session.format, sessionSecurityMode(session), deckSubmission);
        const latest = multiplayerRef.current;
        if (latest.hostPeerId !== session.hostPeerId || latest.matchStarted || latest.mode === 'starting'
          || latest.localDeckText !== session.localDeckText || latest.localCommanderText !== session.localCommanderText) return;
	    if (isTrustedMultiplayerSecurityMode(sessionSecurityMode(session))) {
          // A lobby_state acknowledges these open decklists. Re-sending the same
          // submission would make the host broadcast another lobby_state forever.
          const accepted = session.players.find(p => p.peerId === session.localPeerId);
          if (accepted && accepted.name === session.localName
            && JSON.stringify([accepted.deck, accepted.commanders, accepted.sideboard, accepted.stickers || []])
              === JSON.stringify([deckSubmission.deck, deckSubmission.commanders, deckSubmission.sideboard, deckSubmission.stickers])) return;
	      updateMultiplayer((prev) => ({
	        ...prev,
	        localDeckCount: deckSubmission.deckCount,
	        localCommanderCount: deckSubmission.commanderCount,
	        players: reindexPlayers(
	          prev.players.map((player) =>
	            player.peerId === prev.localPeerId
	              ? withDeckState(
	                  {
	                    ...player,
	                    stickers: deckSubmission.stickers,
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
	        ),
	      }));
	      const conn = hostConnectionRef.current;
	      if (!conn || conn.open === false) return;
	      safeSend(conn, {
	        type: "deck_update",
	        protocolVersion: PROTOCOL_VERSION,
	        name: session.localName,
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
	      return;
	    }
	    if (deckError) {
      deckSubmission.ready = false;
      setStatus(deckError, true);
    }
    const matchId = session.lobbyId || session.hostPeerId || "pending";
    const expectedDecklistHash = await decklistHashForCards({
      matchId,
      owner: localPlayerIndex,
      deck: deckSubmission.deck,
      sideboard: deckSubmission.sideboard,
      stickers: deckSubmission.stickers,
      commanders: deckSubmission.commanders,
    });
    const localEntry = (session.players || []).find(
      (player) => player.peerId === session.localPeerId
    );
    const currentManifest = publicDeckManifest(localEntry?.deckAuditManifest);
    const currentPrivateManifest = privateDeckManifestForOwner(localPlayerIndex, matchId);
    const currentZifflePlayer = normalizePlayerIndex(localEntry?.ziffleKey?.player);
    const currentSigner = normalizePlayerIndex(localEntry?.playerGenesisSignature?.signer);
    if (
      currentManifest?.owner === localPlayerIndex
      && currentManifest?.matchId === matchId
      && currentPrivateManifest?.decklistHash === expectedDecklistHash
      && currentManifest?.decklistCommitment === currentPrivateManifest?.decklistCommitment
      && currentManifest?.commitmentRoot === currentPrivateManifest?.commitmentRoot
      && currentZifflePlayer === localPlayerIndex
      && currentSigner === localPlayerIndex
      && localEntry?.name === session.localName
    ) {
      return;
    }

    const {
      publicKey: auditPublicKey,
      encryptionPublicKey: auditEncryptionPublicKey,
    } = await ensureAuditIdentity();
    const deckAuditManifest = await buildLocalDeckAuditManifest({
      matchId,
      owner: localPlayerIndex,
      deck: deckSubmission.deck,
      sideboard: deckSubmission.sideboard,
      stickers: deckSubmission.stickers,
      commanders: deckSubmission.commanders,
    });
    const deckSlotOpenings = deckSlotOpeningsForManifest(deckAuditManifest);
    const ziffleKeyPair = await ensureZiffleIdentity({
      context: matchId,
      deckCount: deckSubmission.deckCount || 60,
    });
    const localZiffleKey = publicZiffleKey(ziffleKeyPair, localPlayerIndex);
    const playerGenesisSignature = await signPlayerGenesis({
      matchId,
      player: {
        peerId: session.localPeerId,
        name: session.localName,
	        index: localPlayerIndex,
	        auditPublicKey,
	        auditEncryptionPublicKey,
	        deckAuditManifest: publicDeckManifest(deckAuditManifest),
        ...openDecklistPlayerFields({
          deck: deckSubmission.deck,
          sideboard: deckSubmission.sideboard,
          stickers: deckSubmission.stickers,
          commanders: deckSubmission.commanders,
          deckSlotOpenings,
          committed: true,
        }),
        ziffleKey: localZiffleKey,
        deckCount: deckSubmission.deckCount,
        sideboardCount: deckSubmission.sideboard.length,
        commanderCount: deckSubmission.commanderCount,
      },
    });

    updateMultiplayer((prev) => ({
      ...prev,
      localDeckCount: deckSubmission.deckCount,
      localCommanderCount: deckSubmission.commanderCount,
      players: reindexPlayers(
        prev.players.map((player) =>
          player.peerId === prev.localPeerId
            ? {
	                ...player,
	                auditPublicKey,
	                auditEncryptionPublicKey,
                playerGenesisSignature,
                deckAuditManifest: publicDeckManifest(deckAuditManifest),
                deck: deckSubmission.deck,
                sideboard: deckSubmission.sideboard,
                stickers: deckSubmission.stickers,
                commanders: deckSubmission.commanders,
                deckSlotOpenings,
                ziffleKey: localZiffleKey,
                deckCount: deckSubmission.deckCount,
                sideboardCount: deckSubmission.sideboard.length,
                commanderCount: deckSubmission.commanderCount,
                ready: deckSubmission.ready,
              }
            : player
        )
      ),
    }));

    const conn = hostConnectionRef.current;
    if (!conn || conn.open === false) return;
    const ownLegality = lobbyDeckLegality(session.format, deckSubmission.deck,
      deckSubmission.commanders, deckSubmission.sideboard,
      { allowUnreleased: session.allowUnreleased, communityFormat: session.communityFormat });
    safeSend(conn, {
      type: "deck_update",
      protocolVersion: PROTOCOL_VERSION,
      name: session.localName,
	      auditPublicKey,
	      auditEncryptionPublicKey,
	      playerGenesisSignature,
      deckAuditManifest: publicDeckManifest(deckAuditManifest),
      // Committed lists stay private: the host relays this seat's own check.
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

  const receiveLobbyChat = useCallback((entry) => {
    if (!entry || typeof entry.id !== "string" || typeof entry.text !== "string"
      || !normalizeLobbyChatText(entry.text) || typeof entry.name !== "string") return;
    const text = normalizeLobbyChatText(entry.text);
    updateMultiplayer((prev) => ({
      ...prev,
      chatMessages: (prev.chatMessages || []).some((item) => item.id === entry.id)
        ? prev.chatMessages
      : [...(prev.chatMessages || []), { ...entry, text }].slice(-100),
    }));
  }, [updateMultiplayer]);

  const broadcastLobbyChat = useCallback((entry) => {
    const payload = { type: "lobby_chat", protocolVersion: PROTOCOL_VERSION, entry };
    const sentConnections = new Set();
    const sendOnce = (conn) => {
      if (!conn || sentConnections.has(conn)) return;
      sentConnections.add(conn);
      safeSend(conn, payload);
    };
    // Before a match starts, clients are on their lobby connections. During a
    // match, the host can also have direct peer connections; sending through
    // both keeps chat alive across the same transport transition used by game
    // actions without duplicating messages on shared connections.
    for (const conn of clientConnectionsRef.current.values()) sendOnce(conn);
    for (const conn of peerConnectionsRef.current.values()) sendOnce(conn);
  }, [clientConnectionsRef, peerConnectionsRef]);

  const publishLobbyChat = useCallback((peerId, text) => {
    const session = multiplayerRef.current;
    const player = session.players.find((item) =>
      item.peerId === peerId || item.currentPeerId === peerId
    );
    const normalizedText = normalizeLobbyChatText(text);
    if (!player || player.connected === false || !normalizedText) return false;
    const entry = { id: randomUUID(), peerId: player.peerId || peerId, name: player.name,
      text: normalizedText, sentAt: Date.now() };
    receiveLobbyChat(entry);
    broadcastLobbyChat(entry);
    return true;
  }, [multiplayerRef, receiveLobbyChat, broadcastLobbyChat]);

  const sendLobbyChat = useCallback((text) => {
    const session = multiplayerRef.current;
    const normalizedText = normalizeLobbyChatText(text);
    if (!session.role || !normalizedText) return false;
    if (session.role === "host") return publishLobbyChat(session.localPeerId, normalizedText);
    const payload = {
      type: "lobby_chat_send", protocolVersion: PROTOCOL_VERSION, text: normalizedText,
    };
    if (safeSend(hostConnectionRef.current, payload)) return true;
    const host = session.players.find((player) =>
      player.peerId === session.hostPeerId || player.currentPeerId === session.hostPeerId
    );
    const hostPeerId = String(host?.currentPeerId || host?.peerId || session.hostPeerId || "").trim();
    return safeSend(hostPeerId ? peerConnectionsRef.current.get(hostPeerId) : null, payload);
  }, [multiplayerRef, hostConnectionRef, peerConnectionsRef, publishLobbyChat]);

  const handleHostMessage = useCallback(
    async (message) => {
      if (!message || typeof message !== "object") return;
      if (message.protocolVersion !== PROTOCOL_VERSION) {
        setStatus("Lobby protocol version mismatch", true);
        return;
      }

      switch (message.type) {
        case "lobby_chat":
          receiveLobbyChat(message.entry);
          return;
        case "lobby_state": {
          let rejectedLobbySecurityMode = "";
          const nextSession = updateMultiplayer((prev) => {
            const localEntry = (message.players || []).find(
              (player) => player.peerId === prev.localPeerId
            );
            if (localEntry) {
              writeStoredPlayerIndex(
                message.lobbyId || message.hostPeerId || prev.lobbyId,
                localEntry.index
              );
            }
            const nextFormat = normalizeMatchFormat(message.format || prev.format);
            // The guest consents to the mode it first saw for this lobby. A host
            // cannot switch it afterwards (never mid-match, and not in the lobby
            // without the guest leaving and rejoining under the new mode).
            const offeredSecurityMode = normalizeMultiplayerSecurityMode(
              message.securityMode,
              prev.securityMode
            );
            const pinnedLobbySecurityMode = pinnedSessionSecurityMode(prev, matchStartPayloadRef.current);
            if (pinnedLobbySecurityMode && offeredSecurityMode !== pinnedLobbySecurityMode) {
              rejectedLobbySecurityMode = offeredSecurityMode;
            }
            const nextSecurityMode = pinnedLobbySecurityMode || offeredSecurityMode;
            const localDeckSubmission = parseDeckSubmission(
              nextFormat,
              prev.localDeckText,
              prev.localCommanderText
            );
            return {
              ...prev,
              mode: message.matchStarted ? "starting" : "lobby",
              lobbyId: message.lobbyId || prev.lobbyId,
              hostPeerId: message.hostPeerId || prev.hostPeerId,
              desiredPlayers: Number(message.desiredPlayers || prev.desiredPlayers || 0),
              startingLife: Number(message.startingLife || prev.startingLife || 20),
              format: nextFormat,
              communityFormat: normalizeCommunityFormat(message.communityFormat),
              allowUnreleased: message.allowUnreleased === true,
              securityMode: nextSecurityMode,
              lockedSecurityMode: nextSecurityMode,
              localDeckCount: localDeckSubmission.deckCount,
              localCommanderCount: localDeckSubmission.commanderCount,
              deckOptions: normalizeLobbyDeckOptions(message.deckOptions),
              // Mid-match lobby_state may update presence, never signed keys.
              players: prev.matchStarted
                ? pinPlayersToGenesisRoster(message.players || [], matchStartPayloadRef.current)
                : message.players || [],
              localPlayerIndex: localEntry ? localEntry.index : prev.localPlayerIndex,
              matchStarted: Boolean(message.matchStarted),
              submittingAction: false,
            };
          });
          if (rejectedLobbySecurityMode) {
            const reason = `Host tried to change this lobby's security mode from ${nextSession.lockedSecurityMode} to ${rejectedLobbySecurityMode}; leave and rejoin to accept a different mode`;
            emitSyncFailureNotice(
              isVerifiedMultiplayerSecurityMode(nextSession.lockedSecurityMode) ? "Cheat detected" : "Lobby mode change rejected",
              reason
            );
            setStatus(reason, true);
          }
          rememberDefaultLobbyDeck(
            nextSession.localDeckText,
            nextSession.localCommanderText
          );
          ensureDirectPeerConnections(message.players || []);
          // Guests check their own list against the host's format as they edit.
          if (isLegalityFormat(nextSession.format)) void loadFormatCatalog().catch(() => {});
          void publishLocalDeckUpdateForAssignedSeat(nextSession).catch((err) => {
            emitSyncFailureNotice(
              "Deck commitment update failed",
              err instanceof Error ? err.message : String(err)
            );
            setStatus(`Deck commitment update failed: ${toErrorMessage(err)}`, true);
          });
          return;
        }
        case "reject":
          leaveLobby(message.reason || "Lobby join rejected", {
            clearStoredPlayer: message.reason !== "Player slot already filled",
            isError: true,
          });
          return;
        case "reconnect_challenge": {
          const conn = hostConnectionRef.current;
          if (!conn || conn.open === false) {
            setStatus("Reconnect challenge arrived without an open host connection", true);
            return;
          }
          const {
            publicKey: auditPublicKey,
            encryptionPublicKey: auditEncryptionPublicKey,
          } = await ensureAuditIdentity();
          const proof = await signReconnectProofForChallenge(message);
          safeSend(conn, {
            type: "join_request",
            runtimeVersion: RUNTIME_VERSION,
            trustedProtocol: 2,
            protocolVersion: PROTOCOL_VERSION,
            name: multiplayerRef.current.localName || "Player",
            requestedPlayerIndex: Number(message.playerIndex),
            auditPublicKey,
            auditEncryptionPublicKey,
            reconnectChallengeId: message.requestId,
            reconnectProof: proof,
          });
          setStatus("Proving reconnect identity to host");
          return;
        }
        case "action_error":
          updateMultiplayer((prev) => ({ ...prev, submittingAction: false }));
          if (message.rollbackSynced) {
            const reason = message.reason || "Host rejected the local action";
            const rollbackSequence = Number(message.rollbackSequence || 0);
            emitSyncFailureNotice("Action reverted", reason);
            if (
              !requestResync(
                rollbackSequence > 0
                  ? `Host reverted invalid action at ${rollbackSequence}. Resyncing with host...`
                  : "Host reverted invalid action. Resyncing with host..."
              )
            ) {
              setStatus(reason, true);
            }
            return;
          }
          reportSyncFailure(
            message.reason || "Action rejected by multiplayer host",
            "Host rejected the local action. Resyncing with host...",
            message.reason || "Action rejected"
          );
          return;
        case "match_start":
          awaitingStateResyncRef.current = false;
          await applyMatchStart(message);
          return;
        case "match_seed_reveal_request":
          await answerMatchSeedRevealRequest(hostConnectionRef.current, message, {
            session: multiplayerRef.current,
            safeSend,
            protocolVersion: PROTOCOL_VERSION,
          });
          return;
        case "ziffle_shuffle_step_request":
          await answerZiffleShuffleStepRequest(hostConnectionRef.current, message);
          return;
        case "ziffle_shuffle_step_response":
          resolveZiffleShuffleStep(message);
          return;
        case "rng_commit_request":
          await answerRngCommitRequest(hostConnectionRef.current, message);
          return;
        case "rng_reveal_request":
          await answerRngRevealRequest(hostConnectionRef.current, message);
          return;
        case "rng_commit_response":
          resolveRngCommit(message);
          return;
        case "rng_reveal_response":
          resolveRngReveal(message);
          return;
        case "timeout_vote_request":
          await answerTimeoutVoteRequest(hostConnectionRef.current, message);
          return;
        case "timeout_vote_response":
          resolveTimeoutVote(message);
          return;
        case "disconnect_forfeit_vote_request":
          await answerDisconnectForfeitVoteRequest(hostConnectionRef.current, message);
          return;
        case "disconnect_forfeit_vote_response":
          resolveTimeoutVote(message);
          return;
        case "protocol_timeout_vote_request":
          await answerProtocolResponseTimeoutVoteRequest(hostConnectionRef.current, message);
          return;
        case "protocol_timeout_vote_response":
          resolveTimeoutVote(message);
          return;
        case "action_quorum_vote_request":
          await answerActionQuorumVoteRequest(hostConnectionRef.current, message);
          return;
        case "action_quorum_vote_response":
          resolveActionQuorumVote(message);
          return;
        case "end_of_match_disclosure":
          await servicesRef.current.handleEndOfMatchDisclosureMessage?.(message);
          return;
        case "crypto_material_request":
          await answerCryptoMaterialRequest(hostConnectionRef.current, message);
          return;
        case "crypto_material_response":
          resolveCryptoMaterial(message);
          return;
        case "action_intent_progress":
          await handleActionIntentProgressMessage(message);
          return;
        case "action_intent_cancel":
          await handleActionIntentCancelMessage(message);
          return;
        case "protocol_wait_notice":
          await servicesRef.current.handleProtocolWaitNoticeMessage?.(message);
          return;
        case "protocol_wait_answer":
          await servicesRef.current.handleProtocolWaitAnswerMessage?.(message);
          return;
        case "ziffle_reveal_token_request":
          await answerZiffleRevealTokenRequest(hostConnectionRef.current, message);
          return;
        case "ziffle_reveal_token_response":
          resolveZiffleRevealToken(message);
          return;
        case "resync_ack":
          awaitingStateResyncRef.current = false;
          setStatus(`Already synced with host at action ${Number(message.lastSequence ?? 0)}`);
          return;
        case "rematch_start": {
          const rematch = withRematchDeckText(buildRematchStateFromPayload(
            message.match,
            multiplayerRef.current.localPeerId
          ), multiplayerRef.current);
          updateMultiplayer((prev) => ({
            ...prev,
            mode: "in_match",
            rematch,
          }));
          setStatus("Choose a deck for the next game");
          return;
        }
        case "rematch_state": {
          const publicPlayersByPeer = new Map(
            (message.rematch?.players || []).map((player) => [player.peerId, player])
          );
          updateMultiplayer((prev) => {
            if (!prev.rematch) return prev;
            const players = (prev.rematch.players || []).map((player) => {
              const update = publicPlayersByPeer.get(player.peerId);
              if (!update) return player;
              return {
                ...player,
                ...update,
                deck: sanitizeCardList(update.deck),
                sideboard: sanitizeCardList(update.sideboard),
                commanders: sanitizeCardList(update.commanders),
                deckSlotOpenings: sanitizeDeckSlotOpenings(update.deckSlotOpenings),
                ready: Boolean(update.ready),
              };
            });
            const localPlayer = players.find((player) => player.peerId === prev.localPeerId);
            return {
              ...prev,
              rematch: {
                ...prev.rematch,
                phase: message.rematch?.phase || prev.rematch.phase,
                players,
                localReady: Boolean(localPlayer?.ready),
              },
            };
          });
          return;
        }
        case "state_resync":
          await applyStateResync(message);
          return;
        case "player_presence":
          updateMultiplayer((prev) => {
            const peerId = String(message.peerId || "").trim();
            const playerIndex = normalizePlayerIndex(message.playerIndex);
            const players = (prev.players || []).some((player) => player.peerId === peerId)
              ? prev.players
              : (prev.players || []).map((player) =>
                  playerIndex != null && Number(player.index) === playerIndex
                    ? { ...player, peerId }
                    : player
                );
            return {
              ...prev,
              players: markPlayerConnectionState(
                players,
                peerId,
                message.connected !== false,
                message.disconnectedAtMs == null ? Date.now() : Number(message.disconnectedAtMs)
              ),
            };
          });
          return;
        case "trusted_recovery_needed":
          if (message.matchId === relayMatchId(matchStartPayloadRef.current)) requestResync("Recovering host acceptance", { forceCheckpoint: false });
          return;
        case "trusted_command_error":
          servicesRef.current.rejectTrustedIntent(message);
          return;
        case "signed_action_recovery_request":
          servicesRef.current.answerSignedActionRecoveryRequest(hostConnectionRef.current, message);
          return;
        case "signed_action_recovery_response":
          await servicesRef.current.receiveSignedActionRecoveryResponse(hostConnectionRef.current, message);
          return;
        case "apply_action": {
          if (isTrustedMultiplayerSecurityMode(sessionSecurityMode(multiplayerRef.current))
              && message.matchId !== relayMatchId(matchStartPayloadRef.current)) return;
          const result = await applySequencedActionMessage(message);
          if (isTrustedMultiplayerSecurityMode(sessionSecurityMode(multiplayerRef.current))) {
            servicesRef.current.acknowledgeTrustedAction(hostConnectionRef.current, message, result);
          }
          return;
        }
        default:
          return;
      }
    },
    [
      receiveLobbyChat,
      answerCryptoMaterialRequest,
      answerActionQuorumVoteRequest,
      answerTimeoutVoteRequest,
      answerDisconnectForfeitVoteRequest,
      answerProtocolResponseTimeoutVoteRequest,
      applyMatchStart,
      applyStateResync,
      applySyncedCommand,
      ensureDirectPeerConnections,
      leaveLobby,
      reportSyncFailure,
      requestResync,
      revealAuditOpenings,
      publishLocalDeckUpdateForAssignedSeat,
      resolveCryptoMaterial,
      resolveActionQuorumVote,
      resolveRngCommit,
      resolveRngReveal,
      resolveTimeoutVote,
      resolveZiffleRevealToken,
      resolveZiffleShuffleStep,
      setStatus,
      updateMultiplayer,
      verifySequencedActionAudit,
    ]
  );

  const handleClientDisconnect = useCallback(
    (peerId) => {
      clearConnectionHeartbeat(connectionHeartbeatKey("client", peerId));
      for (const [key, conn] of clientConnectionsRef.current.entries()) {
        if (String(key || "") === String(peerId || "") || String(conn?.peer || "") === String(peerId || "")) {
          clientConnectionsRef.current.delete(key);
        }
      }
      finishPeerResync(peerId);
      const departed = multiplayerRef.current.players.find(
        (player) => player.peerId === peerId
      );
      const disconnectedAtMs = Date.now();
      rememberLocalDisconnectObservation(peerId, {
        playerIndex: departed?.index,
        disconnectedAtMs,
        source: "host_client_connection",
      });
      updateMultiplayer((prev) => ({
        ...prev,
        players: markPlayerConnectionState(prev.players, peerId, false, disconnectedAtMs),
      }));
      if (departed) {
        setStatus(`${departed.name} disconnected; waiting 60s for timeout policy`);
      }
      if (multiplayerRef.current.matchStarted) {
        broadcastMatchPresence(peerId, false, {
          disconnectedAtMs,
          autoForfeitAtMs: disconnectedAtMs + DISCONNECT_AUTO_FORFEIT_MS,
        });
      } else {
        broadcastLobbyState();
      }
    },
    [
      broadcastLobbyState,
      broadcastMatchPresence,
      clearConnectionHeartbeat,
      finishPeerResync,
      setStatus,
      updateMultiplayer,
    ]
  );

  const handlePeerMessage = useCallback(async (conn, message) => {
    if (!message || typeof message !== "object") return;
    if (message.protocolVersion !== PROTOCOL_VERSION) {
      conn.close();
      return;
    }
    switch (message.type) {
      case "peer_ready":
        return;
      case "lobby_chat":
        receiveLobbyChat(message.entry);
        return;
      case "lobby_chat_send":
        publishLobbyChat(conn.peer, message.text);
        return;
      case "signed_action_recovery_request":
        servicesRef.current.answerSignedActionRecoveryRequest(conn, message);
        return;
      case "signed_action_recovery_response":
        await servicesRef.current.receiveSignedActionRecoveryResponse(conn, message);
        return;
      case "apply_action":
        if (isTrustedMultiplayerSecurityMode(sessionSecurityMode(multiplayerRef.current))) return;
        await applySequencedActionMessage(message);
        return;
      case "ziffle_shuffle_step_request":
        await answerZiffleShuffleStepRequest(conn, message);
        return;
      case "ziffle_shuffle_step_response":
        resolveZiffleShuffleStep(message);
        return;
      case "ziffle_reveal_token_request":
        await answerZiffleRevealTokenRequest(conn, message);
        return;
      case "ziffle_reveal_token_response":
        resolveZiffleRevealToken(message);
        return;
      case "rng_commit_request":
        await answerRngCommitRequest(conn, message);
        return;
      case "rng_reveal_request":
        await answerRngRevealRequest(conn, message);
        return;
      case "rng_commit_response":
        resolveRngCommit(message);
        return;
      case "rng_reveal_response":
        resolveRngReveal(message);
        return;
      case "timeout_vote_request":
        await answerTimeoutVoteRequest(conn, message);
        return;
      case "timeout_vote_response":
        resolveTimeoutVote(message);
        return;
      case "disconnect_forfeit_vote_request":
        await answerDisconnectForfeitVoteRequest(conn, message);
        return;
      case "disconnect_forfeit_vote_response":
        resolveTimeoutVote(message);
        return;
      case "protocol_timeout_vote_request":
        await answerProtocolResponseTimeoutVoteRequest(conn, message);
        return;
      case "protocol_timeout_vote_response":
        resolveTimeoutVote(message);
        return;
      case "action_quorum_vote_request":
        await answerActionQuorumVoteRequest(conn, message);
        return;
      case "action_quorum_vote_response":
        resolveActionQuorumVote(message);
        return;
      case "end_of_match_disclosure":
        await servicesRef.current.handleEndOfMatchDisclosureMessage?.(message);
        return;
      case "crypto_material_request":
        await answerCryptoMaterialRequest(conn, message);
        return;
      case "crypto_material_response":
        resolveCryptoMaterial(message);
        return;
      case "action_intent_progress":
        await handleActionIntentProgressMessage(message);
        return;
      case "action_intent_cancel":
        await handleActionIntentCancelMessage(message);
        return;
      case "protocol_wait_notice":
        await servicesRef.current.handleProtocolWaitNoticeMessage?.(message);
        return;
      case "protocol_wait_answer":
        await servicesRef.current.handleProtocolWaitAnswerMessage?.(message);
        return;
      default:
        return;
    }
  }, [
    answerCryptoMaterialRequest,
    answerActionQuorumVoteRequest,
    answerTimeoutVoteRequest,
    answerDisconnectForfeitVoteRequest,
    answerProtocolResponseTimeoutVoteRequest,
    resolveActionQuorumVote,
    resolveCryptoMaterial,
    resolveRngCommit,
    resolveRngReveal,
    resolveTimeoutVote,
    resolveZiffleRevealToken,
    resolveZiffleShuffleStep,
    publishLobbyChat,
    receiveLobbyChat,
  ]);

  const handlePeerDisconnect = useCallback(
    (peerId) => {
      clearConnectionHeartbeat(connectionHeartbeatKey("peer", peerId));
      if (peerConnectionsRef.current.get(peerId)?.peer === peerId) {
        peerConnectionsRef.current.delete(peerId);
      }
      if (multiplayerRef.current.matchStarted) {
        const departed = multiplayerRef.current.players.find(
          (player) => player.peerId === peerId
        );
        rememberLocalDisconnectObservation(peerId, {
          playerIndex: departed?.index,
          disconnectedAtMs: Date.now(),
          source: "direct_peer_connection",
        });
        if (departed) {
          setStatus(`${departed.name} disconnected from direct peer sync`, true);
        }
      }
    },
    [clearConnectionHeartbeat, setStatus, updateMultiplayer]
  );

  const configurePeerConnection = useCallback(
    (conn) => {
      const heartbeatKey = connectionHeartbeatKey("peer", conn.peer);
      const beginHeartbeat = () => {
        peerConnectionsRef.current.set(conn.peer, conn);
        const connectedPlayer = multiplayerRef.current.players.find(
          (player) => player.peerId === conn.peer
        );
        clearLocalDisconnectObservation(conn.peer, connectedPlayer?.index);
        if (multiplayerRef.current.matchStarted) {
          updateMultiplayer((prev) => ({
            ...prev,
            players: markPlayerConnectionState(prev.players, conn.peer, true),
          }));
        }
        startConnectionHeartbeat(heartbeatKey, conn, () => {
          if (peerConnectionsRef.current.get(conn.peer) !== conn) return;
          handlePeerDisconnect(conn.peer);
        });
        safeSend(conn, {
          type: "peer_ready",
          protocolVersion: PROTOCOL_VERSION,
          peerId: multiplayerRef.current.localPeerId || "",
        });
      };
      if (conn.open) {
        recordPeerState(conn.peer, "open");
        beginHeartbeat();
      } else {
        conn.on("open", () => { recordPeerState(conn.peer, "open"); beginHeartbeat(); });
      }
      conn.on("data", (message, transport) => {
        markConnectionAlive(heartbeatKey);
        recordPeerMessage(conn.peer, "in", message?.type, transport?.bytes ?? approximateMessageBytes(message));
        if (handleConnectionHeartbeatMessage(conn, message)) return;
          if (message?.type === "provisional_cancel" && message.protocolVersion === PROTOCOL_VERSION) {
            void Promise.resolve(servicesRef.current.cancelProvisionalAction(conn, message)).catch(error =>
              recordPeerSyncPerf("optimistic:peer_cancel_failed", { error: toErrorMessage(error) }));
            return;
          }
          if (message?.type === "provisional_action" && message.protocolVersion === PROTOCOL_VERSION) {
            void servicesRef.current.receiveProvisionalAction(conn, message).catch(error =>
              recordPeerSyncPerf("optimistic:peer_calculation_blocked", { error: toErrorMessage(error) }));
            return;
          }
          if (message?.type === "apply_action" && message.protocolVersion === PROTOCOL_VERSION) {
            void servicesRef.current.receiveOptimisticCanonicalAction(message).catch(error =>
              recordPeerSyncPerf("optimistic:peer_calculation_blocked", { error: toErrorMessage(error) }));
          }
        if (message?.type === "apply_action" || message?.type === "trusted_command") {
          const queuedAtMs = Date.now();
          void enqueueAsync(peerMessageQueueRef, () => {
            const queueWaitMs = Date.now() - queuedAtMs;
            if (queueWaitMs >= 50) recordDiagnosticEvent("apply_action:queue_wait", { peer: conn.peer, seq: message.seq, queue_wait_ms: queueWaitMs });
            return handlePeerMessage(conn, message);
          }).catch((err) => {
            setStatus(`Peer message failed: ${toErrorMessage(err)}`, true);
          });
          return;
        }
        if (
          message?.type === "ziffle_shuffle_step_request"
          || message?.type === "ziffle_shuffle_step_response"
          || message?.type === "ziffle_reveal_token_request"
          || message?.type === "ziffle_reveal_token_response"
          || message?.type === "rng_commit_request"
          || message?.type === "rng_commit_response"
          || message?.type === "rng_reveal_request"
          || message?.type === "rng_reveal_response"
          || message?.type === "timeout_vote_request"
          || message?.type === "timeout_vote_response"
          || message?.type === "disconnect_forfeit_vote_request"
          || message?.type === "disconnect_forfeit_vote_response"
          || message?.type === "protocol_timeout_vote_request"
          || message?.type === "protocol_timeout_vote_response"
          || message?.type === "action_quorum_vote_request"
          || message?.type === "action_quorum_vote_response"
          || message?.type === "signed_action_recovery_request"
          || message?.type === "signed_action_recovery_response"
          || message?.type === "crypto_material_request"
          || message?.type === "crypto_material_response"
          || message?.type === "action_intent_progress"
          || message?.type === "action_intent_cancel"
          || message?.type === "protocol_wait_notice"
          || message?.type === "protocol_wait_answer"
        ) {
          void handlePeerMessage(conn, message).catch((err) => {
            if (shouldSuppressProtocolMessageError(err, message)) return;
            setStatus(`Peer message failed: ${toErrorMessage(err)}`, true);
          });
          return;
        }
        const queuedAtMs = Date.now();
        void enqueueAsync(peerMessageQueueRef, () => {
          const queueWaitMs = Date.now() - queuedAtMs;
          if (queueWaitMs >= 50) recordDiagnosticEvent("apply_action:queue_wait", { peer: conn.peer, seq: message.seq, queue_wait_ms: queueWaitMs });
          return handlePeerMessage(conn, message);
        }).catch((err) => {
          setStatus(`Peer message failed: ${toErrorMessage(err)}`, true);
        });
      });
      conn.on("close", () => {
        recordPeerState(conn.peer, "closed");
        clearConnectionHeartbeat(heartbeatKey);
        if (peerConnectionsRef.current.get(conn.peer) === conn) {
          handlePeerDisconnect(conn.peer);
        }
      });
      conn.on("error", () => {
        recordPeerState(conn.peer, "error");
        clearConnectionHeartbeat(heartbeatKey);
        if (peerConnectionsRef.current.get(conn.peer) === conn) {
          handlePeerDisconnect(conn.peer);
        }
      });
    },
    [
      clearConnectionHeartbeat,
      handleConnectionHeartbeatMessage,
      handlePeerDisconnect,
      handlePeerMessage,
      markConnectionAlive,
      setStatus,
      startConnectionHeartbeat,
      updateMultiplayer,
    ]
  );

  const connectDirectPeer = useCallback(
    (peerId) => {
      const target = String(peerId || "").trim();
      const peer = peerRef.current;
      const session = multiplayerRef.current;
      if (!target || target === session.localPeerId || !peer || peer.destroyed) return null;
      const existing = peerConnectionsRef.current.get(target);
      if (existing?.open) return existing;
      if (existing) {
        try {
          existing.close();
        } catch (err) {
          void err;
        }
      }
	      const conn = peer.connect(target, {
	        reliable: true,
	        serialization: "binary",
	        metadata: {
          channel: "peer-direct",
          lobbyId: session.lobbyId || session.hostPeerId || "",
          from: session.localPeerId || "",
        },
      });
      peerConnectionsRef.current.set(target, conn);
      configurePeerConnection(conn);
      return conn;
    },
    [configurePeerConnection]
  );

  ensureDirectPeerConnectionsRef.current = (players = multiplayerRef.current.players) => {
    const session = multiplayerRef.current;
    const localPeerId = String(session.localPeerId || "").trim();
	    const hostPeerId = String(session.hostPeerId || "").trim();
	    if (!localPeerId || !peerRef.current || peerRef.current.destroyed) return;
	    for (const player of players || []) {
	      const peerId = routePeerIdForPlayer(player);
	      if (!peerId || peerId === localPeerId || peerId === hostPeerId) continue;
	      // Deterministic initiator prevents duplicate client-client channels.
	      if (localPeerId < peerId) {
	        connectDirectPeer(peerId);
      }
    }
  };

  const sendDirectPeerMessage = useCallback(
    (peerId, payload) => {
      const target = String(peerId || "").trim();
      if (!target) return false;
      const session = multiplayerRef.current;
      if (target === session.localPeerId) return true;
      const existingRoute = openZiffleRoute(target);
      if (existingRoute) {
        return safeSend(existingRoute, payload);
      }
      if (session.role === "host") {
        let conn = null;
        for (const candidate of ziffleRoutePeerCandidates(target)) {
          if (!candidate || candidate === session.localPeerId) continue;
          conn = connectDirectPeer(candidate);
          if (conn && conn.open !== false) break;
        }
        if (!conn || conn.open === false) return false;
        return safeSend(conn, payload);
      }
      if (target === session.hostPeerId) {
        let conn = hostConnectionRef.current;
        if (!conn || conn.open === false) {
          conn = peerConnectionsRef.current.get(target);
        }
        if (!conn || conn.open === false) {
          conn = connectDirectPeer(target);
        }
        if (!conn || conn.open === false) return false;
        return safeSend(conn, payload);
      }
      let conn = peerConnectionsRef.current.get(target);
      if (!conn || conn.open === false) {
        conn = connectDirectPeer(target);
      }
      if (!conn || conn.open === false) return false;
      return safeSend(conn, payload);
    },
    [connectDirectPeer]
  );

  function reconnectChallengeMapKey(peerId, requestId) {
    return [String(peerId || ""), String(requestId || "")].join(":");
  }

  function clearReconnectChallenge(peerId, requestId) {
    const key = reconnectChallengeMapKey(peerId, requestId);
    const challenge = reconnectChallengesRef.current.get(key);
    if (challenge?.timeoutId) {
      globalThis.clearTimeout(challenge.timeoutId);
    }
    reconnectChallengesRef.current.delete(key);
  }

  function issueReconnectChallenge(conn, playerIndex) {
    const session = multiplayerRef.current;
    const requestId = makeZiffleRequestId("reconnect-proof");
    const challenge = {
      type: "reconnect_challenge",
      protocolVersion: PROTOCOL_VERSION,
      requestId,
      matchId: currentAuditMatchId(),
      playerIndex: Number(playerIndex),
      peerId: String(conn?.peer || ""),
      hostPeerId: String(session.localPeerId || session.hostPeerId || ""),
      transcriptHash: String(auditStateHashRef.current || INITIAL_AUDIT_STATE_HASH),
      nonce: randomAuditHex(32),
    };
    const key = reconnectChallengeMapKey(conn?.peer, requestId);
    const timeoutId = globalThis.setTimeout(() => {
      reconnectChallengesRef.current.delete(key);
    }, PEER_CONNECT_TIMEOUT_MS);
    reconnectChallengesRef.current.set(key, {
      ...challenge,
      timeoutId,
    });
    safeSend(conn, challenge);
  }

  const handleClientMessage = useCallback(
    async (conn, message) => {
      if (!message || typeof message !== "object") return;
      if (message.protocolVersion !== PROTOCOL_VERSION) {
        safeSend(conn, {
          type: "reject",
          protocolVersion: PROTOCOL_VERSION,
          reason: "Protocol version mismatch",
        });
        conn.close();
        return;
      }

      switch (message.type) {
      case "lobby_chat_send":
        publishLobbyChat(conn.peer, message.text);
        return;
      case "match_seed_reveal_response":
        resolveMatchSeedReveal(message, conn.peer);
        return;
      case "ziffle_shuffle_step_request":
        await answerZiffleShuffleStepRequest(conn, message);
        return;
      case "ziffle_shuffle_step_response":
        resolveZiffleShuffleStep(message);
        return;
      case "rng_commit_response":
        resolveRngCommit(message);
        return;
      case "rng_reveal_response":
        resolveRngReveal(message);
        return;
      case "timeout_vote_response":
        resolveTimeoutVote(message);
        return;
      case "disconnect_forfeit_vote_response":
        resolveTimeoutVote(message);
        return;
      case "action_quorum_vote_response":
        resolveActionQuorumVote(message);
        return;
      case "crypto_material_response":
        resolveCryptoMaterial(message);
        return;
      case "trusted_action_ack":
        servicesRef.current.receiveTrustedAck(conn, message);
        return;
      case "trusted_command":
        try { await servicesRef.current.acceptTrustedCommand(conn, message); }
        catch (error) {
          setStatus(toErrorMessage(error), true);
          safeSend(conn, { type: "trusted_command_error", protocolVersion: PROTOCOL_VERSION,
            commandId: message.commandId, reason: toErrorMessage(error) });
        }
        return;
      case "signed_action_recovery_request":
        servicesRef.current.answerSignedActionRecoveryRequest(conn, message);
        return;
      case "signed_action_recovery_response":
        await servicesRef.current.receiveSignedActionRecoveryResponse(conn, message);
        return;
      case "apply_action": {
        if (isTrustedMultiplayerSecurityMode(sessionSecurityMode(multiplayerRef.current))) return;
        await applySequencedActionMessage(message);
        return;
      }
      case "rng_commit_request":
        await answerRngCommitRequest(conn, message);
        return;
      case "rng_reveal_request":
        await answerRngRevealRequest(conn, message);
        return;
      case "timeout_vote_request":
        await answerTimeoutVoteRequest(conn, message);
        return;
      case "disconnect_forfeit_vote_request":
        await answerDisconnectForfeitVoteRequest(conn, message);
        return;
      case "protocol_timeout_vote_request":
        await answerProtocolResponseTimeoutVoteRequest(conn, message);
        return;
      case "protocol_timeout_vote_response":
        resolveTimeoutVote(message);
        return;
      case "action_quorum_vote_request":
        await answerActionQuorumVoteRequest(conn, message);
        return;
      case "end_of_match_disclosure":
        await servicesRef.current.handleEndOfMatchDisclosureMessage?.(message);
        return;
      case "crypto_material_request":
        await answerCryptoMaterialRequest(conn, message);
        return;
      case "action_intent_progress":
        await handleActionIntentProgressMessage(message);
        return;
      case "action_intent_cancel":
        await handleActionIntentCancelMessage(message);
        return;
      case "protocol_wait_notice":
        await servicesRef.current.handleProtocolWaitNoticeMessage?.(message);
        return;
      case "protocol_wait_answer":
        await servicesRef.current.handleProtocolWaitAnswerMessage?.(message);
        return;
      case "ziffle_reveal_token_request":
        await answerZiffleRevealTokenRequest(conn, message);
          return;
        case "ziffle_reveal_token_response":
          resolveZiffleRevealToken(message);
          return;
        case "join_request": {
          const session = multiplayerRef.current;
          if (isTrustedMultiplayerSecurityMode(sessionSecurityMode(session))
              && (message.trustedProtocol !== 2 || message.runtimeVersion !== RUNTIME_VERSION)) {
            safeSend(conn, { type: "reject", protocolVersion: PROTOCOL_VERSION,
              reason: "Trusted multiplayer requires the same application and engine version on every seat" });
            conn.close(); return;
          }
          const relayRoom = isRelayId(session.lobbyId);
          const authenticatedSeat = session.players.find(player => player.peerId === conn.peer);
          const requestedPlayerIndex = relayRoom
            ? normalizePlayerIndex(authenticatedSeat?.index)
            : normalizePlayerIndex(message.requestedPlayerIndex);
          const indexedPlayers = reindexPlayers(session.players);
          let targetPlayerIndex = null;

          if (requestedPlayerIndex != null) {
            const requestedSlot = indexedPlayers.find(
              (player) => Number(player.index) === requestedPlayerIndex
            );
            if (!requestedSlot || requestedPlayerIndex >= session.desiredPlayers) {
              safeSend(conn, {
                type: "reject",
                protocolVersion: PROTOCOL_VERSION,
                reason: "Player slot does not exist",
              });
              conn.close();
              return;
            }
            if (requestedSlot.connected !== false && requestedSlot.peerId !== conn.peer) {
              safeSend(conn, {
                type: "reject",
                protocolVersion: PROTOCOL_VERSION,
                reason: "Player slot already filled",
              });
              conn.close();
              return;
            }
            targetPlayerIndex = requestedPlayerIndex;
          } else {
            const disconnectedSlots = [...indexedPlayers]
              .sort((left, right) => Number(left.index || 0) - Number(right.index || 0))
              .filter((player) => player.connected === false);
            const matchingDisconnectedSlot = session.matchStarted
              ? disconnectedSlots.find((player) =>
                  playerMatchesPresentedAuditIdentity(
                    player,
                    message.auditPublicKey,
                    message.auditEncryptionPublicKey
                  )
                )
              : null;
            const disconnectedSlot = relayRoom ? null : matchingDisconnectedSlot || disconnectedSlots[0] || null;
            if (disconnectedSlot) {
              targetPlayerIndex = Number(disconnectedSlot.index);
            } else if (!session.matchStarted && indexedPlayers.length < session.desiredPlayers) {
              targetPlayerIndex = indexedPlayers.length;
            }
          }

	          if (targetPlayerIndex == null) {
	            safeSend(conn, {
              type: "reject",
              protocolVersion: PROTOCOL_VERSION,
              reason: session.matchStarted
                ? "No disconnected player slots are available"
                : "Lobby is full",
            });
            conn.close();
	            return;
	          }

	          if (session.matchStarted) {
	            const existingSlot = indexedPlayers.find(
	              (player) => Number(player.index) === targetPlayerIndex
	            );
	            if (isVerifiedMultiplayerSecurityMode(sessionSecurityMode(session))) {
	              const expectedAuditKey = String(existingSlot?.auditPublicKey || "").trim();
	              const presentedAuditKey = String(message.auditPublicKey || "").trim();
	              const expectedEncryptionKey = String(existingSlot?.auditEncryptionPublicKey || "").trim();
	              const presentedEncryptionKey = String(message.auditEncryptionPublicKey || "").trim();
	              const proof = message.reconnectProof || null;
	              if (!expectedAuditKey || !expectedEncryptionKey) {
	                safeSend(conn, {
	                  type: "reject",
	                  protocolVersion: PROTOCOL_VERSION,
	                  reason: "Reconnect audit identity is missing from the player slot",
	                });
	                conn.close();
	                return;
	              }
	              const presentedIdentityMatches = Boolean(
	                presentedAuditKey
	                && presentedAuditKey === expectedAuditKey
	                && presentedEncryptionKey
	                && presentedEncryptionKey === expectedEncryptionKey
	              );
	              if (!presentedIdentityMatches && !proof) {
	                issueReconnectChallenge(conn, targetPlayerIndex);
	                return;
	              }
	              if (!presentedIdentityMatches) {
	                safeSend(conn, {
	                  type: "reject",
	                  protocolVersion: PROTOCOL_VERSION,
	                  reason: "Reconnect audit identity does not match the player slot",
	                });
	                conn.close();
	                return;
	              }
	              const challengeId = String(
	                proof?.challengeId
	                || proof?.requestId
                || message.reconnectChallengeId
                || ""
              );
              if (!challengeId) {
                issueReconnectChallenge(conn, targetPlayerIndex);
                return;
              }
              const challengeKey = reconnectChallengeMapKey(conn.peer, challengeId);
              const challenge = reconnectChallengesRef.current.get(challengeKey);
              if (!challenge) {
                safeSend(conn, {
                  type: "reject",
                  protocolVersion: PROTOCOL_VERSION,
                  reason: "Reconnect challenge expired; retry reconnect",
                });
                conn.close();
                return;
              }
              try {
                await verifyReconnectProofForChallenge(proof, challenge, expectedAuditKey);
              } catch (err) {
                clearReconnectChallenge(conn.peer, challengeId);
                safeSend(conn, {
                  type: "reject",
                  protocolVersion: PROTOCOL_VERSION,
                  reason: toErrorMessage(err, "Reconnect audit proof is invalid"),
                });
                conn.close();
                return;
              }
              clearReconnectChallenge(conn.peer, challengeId);
            }
		          }

	          if (session.tournament?.tournamentId && !session.matchStarted) {
	            try {
	              await servicesRef.current.acceptGuestCertificate(conn.peer, message.witnessCertificate, sanitizePlayerName(message.name, ""));
	            } catch (err) {
	              safeSend(conn, { type: "reject", protocolVersion: PROTOCOL_VERSION,
	                reason: `Tournament seat refused: ${toErrorMessage(err)}` });
	              conn.close();
	              return;
	            }
	          }
	          clientConnectionsRef.current.set(conn.peer, conn);
          const name = sanitizePlayerName(
            message.name,
            `Player ${targetPlayerIndex + 1}`
          );
          const nextSession = updateMultiplayer((prev) => {
            const nextPlayers = [...reindexPlayers(prev.players)];
            const existingSlot = nextPlayers.find(
              (player) => Number(player.index) === targetPlayerIndex
            );
            const basePlayer = existingSlot || {
              name,
              index: targetPlayerIndex,
              ready: false,
              deck: [],
              commanders: [],
            };
	            const nextPlayer = prev.matchStarted
	              ? {
	                  ...basePlayer,
	                  peerId: basePlayer.peerId || conn.peer,
	                  currentPeerId: conn.peer,
	                  connected: true,
	                }
              : {
                  ...basePlayer,
	                  peerId: conn.peer,
	                  name,
	                  auditPublicKey: String(message.auditPublicKey || basePlayer.auditPublicKey || ""),
	                  auditEncryptionPublicKey: String(
	                    message.auditEncryptionPublicKey || basePlayer.auditEncryptionPublicKey || ""
	                  ),
	                  playerGenesisSignature:
                    message.playerGenesisSignature || basePlayer.playerGenesisSignature || null,
	                  deckAuditManifest:
	                    publicDeckManifest(message.deckAuditManifest)
	                    || publicDeckManifest(basePlayer.deckAuditManifest),
                  deck: sanitizeCardList(message.deck),
                  sideboard: sanitizeCardList(message.sideboard),
	                  ziffleKey: message.ziffleKey || basePlayer.ziffleKey || null,
	                  commanders: sanitizeCardList(message.commanders),
                  deckSlotOpenings: sanitizeDeckSlotOpenings(message.deckSlotOpenings),
	                  ...hostCheckedDeckReadiness(prev, message),
                  deckCount: Number(message.deckCount || 0),
                  sideboardCount: Number(message.sideboardCount || 0),
                  commanderCount: Number(message.commanderCount || 0),
                  connected: true,
                };
            const replaced = existingSlot
              ? nextPlayers.map((player) =>
                  Number(player.index) === targetPlayerIndex ? nextPlayer : player
                )
              : [...nextPlayers, nextPlayer];
            return {
              ...prev,
              mode: prev.matchStarted ? "in_match" : "lobby",
              players: reindexPlayers(replaced),
            };
          });
          const stablePeerId = nextSession.players.find(
            (player) => Number(player.index) === targetPlayerIndex
          )?.peerId;
          if (stablePeerId && stablePeerId !== conn.peer) {
            clientConnectionsRef.current.set(stablePeerId, conn);
          }

          clearLocalDisconnectObservation(conn.peer, targetPlayerIndex);

          if (nextSession.matchStarted) {
            const matchPayload = buildHostedResyncPayload();
            if (!matchPayload) {
              safeSend(conn, {
                type: "action_error",
                protocolVersion: PROTOCOL_VERSION,
                reason: "Host cannot rebuild the current match state",
              });
              return;
            }
            resyncingPeerIdsRef.current.add(conn.peer);
            try {
              await sendHostedStateMessage(conn, {
                type: "state_resync",
                protocolVersion: PROTOCOL_VERSION,
                match: matchPayload,
                lastSequence: nextSession.lastAppliedSequence,
              });
            } catch (err) {
              finishPeerResync(conn.peer);
              safeSend(conn, {
                type: "action_error",
                protocolVersion: PROTOCOL_VERSION,
                reason: toErrorMessage(err, "Host could not serialize current match state"),
              });
              return;
            }
            broadcastMatchPresence(conn.peer, true);
            setStatus(`${name} took over player ${targetPlayerIndex + 1}`);
            return;
          }

          setStatus(`${name} joined as player ${targetPlayerIndex + 1}`);
          broadcastLobbyState();
          return;
        }
        case "resync_ack": {
          const ackSequence = Number(message.lastSequence ?? 0);
          const wasPending = resyncingPeerIdsRef.current.has(conn.peer);
          finishPeerResync(conn.peer);
          if (!wasPending) return;
          const remaining = resyncingPeerIdsRef.current.size;
          setStatus(
            remaining > 0
              ? `Peer resynced; waiting for ${remaining} more`
              : `Peers resynced at action ${ackSequence}`
          );
          return;
        }
        case "resync_request": {
          const session = multiplayerRef.current;
          if (!session.matchStarted) {
            safeSend(conn, {
              type: "action_error",
              protocolVersion: PROTOCOL_VERSION,
              reason: "Match has not started",
            });
            return;
          }

          const existingPlayer = session.players.find((player) =>
            String(player.peerId || "") === String(conn.peer || "")
            || String(player.currentPeerId || "") === String(conn.peer || "")
          );
          if (!existingPlayer) {
            safeSend(conn, {
              type: "reject",
              protocolVersion: PROTOCOL_VERSION,
              reason: "This peer is not part of the active match",
            });
            conn.close();
            return;
          }

          const requesterSequence = Number(message.lastSequence ?? 0);
          if (!needsFullStateResync({
            forceCheckpoint: message.forceCheckpoint === true || message.force === true
              || (isTrustedMultiplayerSecurityMode(sessionSecurityMode(session))
                && (message.matchId !== relayMatchId(matchStartPayloadRef.current)
                  || !matchingActionPrefix(actionHistoryRef.current, requesterSequence, message.prefixHash))),
            connected: existingPlayer.connected,
            requesterSequence,
            hostSequence: session.lastAppliedSequence,
          })) {
            clientConnectionsRef.current.set(conn.peer, conn);
            clearLocalDisconnectObservation(conn.peer, existingPlayer?.index);
            updateMultiplayer((prev) => ({
              ...prev,
              players: markPlayerConnectionState(prev.players, conn.peer, true),
            }));
            safeSend(conn, {
              type: "resync_ack",
              protocolVersion: PROTOCOL_VERSION,
              lastSequence: session.lastAppliedSequence,
            });
            return;
          }

          if (isVerifiedMultiplayerSecurityMode(sessionSecurityMode(session))) {
            if (!message.reconnectProof) {
              issueReconnectChallenge(conn, existingPlayer.index);
              return;
            }
            const challengeId = String(
              message.reconnectProof?.challengeId
              || message.reconnectProof?.requestId
              || message.reconnectChallengeId
              || ""
            );
            const challenge = reconnectChallengesRef.current.get(
              reconnectChallengeMapKey(conn.peer, challengeId)
            );
            if (!challenge) {
              safeSend(conn, {
                type: "reject",
                protocolVersion: PROTOCOL_VERSION,
                reason: "Reconnect challenge expired; retry reconnect",
              });
              conn.close();
              return;
            }
            try {
              await verifyReconnectProofForChallenge(
                message.reconnectProof,
                challenge,
                String(existingPlayer.auditPublicKey || "")
              );
            } catch (err) {
              clearReconnectChallenge(conn.peer, challengeId);
              safeSend(conn, {
                type: "reject",
                protocolVersion: PROTOCOL_VERSION,
                reason: toErrorMessage(err, "Reconnect audit proof is invalid"),
              });
              conn.close();
              return;
            }
            clearReconnectChallenge(conn.peer, challengeId);
          }

          clientConnectionsRef.current.set(conn.peer, conn);
          clearLocalDisconnectObservation(conn.peer, existingPlayer?.index);
          const nextSession = updateMultiplayer((prev) => ({
            ...prev,
            players: markPlayerConnectionState(prev.players, conn.peer, true),
          }));
          const matchPayload = buildHostedResyncPayload();
          if (!matchPayload) {
            safeSend(conn, {
              type: "action_error",
              protocolVersion: PROTOCOL_VERSION,
              reason: "Host cannot rebuild the current match state",
            });
            return;
          }

          resyncingPeerIdsRef.current.add(conn.peer);
          try {
            await sendHostedStateMessage(conn, {
              type: "state_resync",
              protocolVersion: PROTOCOL_VERSION,
              match: matchPayload,
              lastSequence: nextSession.lastAppliedSequence,
              requesterSequence,
              requestPrefixHash: message.prefixHash,
              requestMatchId: message.matchId,
              forceCheckpoint: message.forceCheckpoint === true || message.force === true
              || (isTrustedMultiplayerSecurityMode(sessionSecurityMode(session))
                && (message.matchId !== relayMatchId(matchStartPayloadRef.current)
                  || !matchingActionPrefix(actionHistoryRef.current, requesterSequence, message.prefixHash))),
              ...(isTrustedMultiplayerSecurityMode(sessionSecurityMode(nextSession))
                && requesterSequence > nextSession.lastAppliedSequence
                ? { rollbackFromSequence: Number(nextSession.lastAppliedSequence) + 1 } : {}),
            });
          } catch (err) {
            finishPeerResync(conn.peer);
            safeSend(conn, {
              type: "action_error",
              protocolVersion: PROTOCOL_VERSION,
              reason: toErrorMessage(err, "Host could not serialize current match state"),
            });
            return;
          }
          broadcastMatchPresence(conn.peer, true);
          setStatus(`${existingPlayer.name} is resyncing; host actions paused`);
          return;
        }
        case "deck_update": {
          const session = multiplayerRef.current;
          if (session.matchStarted) return;
          updateMultiplayer((prev) => ({
            ...prev,
            players: reindexPlayers(
              prev.players.map((player) =>
                player.peerId === conn.peer
                  ? {
	                      ...player,
	                      auditPublicKey: String(message.auditPublicKey || player.auditPublicKey || ""),
	                      auditEncryptionPublicKey: String(
	                        message.auditEncryptionPublicKey || player.auditEncryptionPublicKey || ""
	                      ),
	                      playerGenesisSignature:
                        message.playerGenesisSignature || player.playerGenesisSignature || null,
	                      deckAuditManifest:
	                        publicDeckManifest(message.deckAuditManifest)
	                        || publicDeckManifest(player.deckAuditManifest),
                      deck: sanitizeCardList(message.deck),
                      sideboard: sanitizeCardList(message.sideboard),
                      stickers: sanitizeStickerSheetList(message.stickers),
	                      ziffleKey: message.ziffleKey || player.ziffleKey || null,
	                      commanders: sanitizeCardList(message.commanders),
                      deckSlotOpenings: sanitizeDeckSlotOpenings(message.deckSlotOpenings),
	                      ...hostCheckedDeckReadiness(prev, message),
                      // Lobby renames ride the deck update, which re-signs the
                      // seat genesis; tournament seats keep the certified name.
                      ...(typeof message.name === "string" && !prev.tournament?.tournamentId
                        ? { name: sanitizePlayerName(message.name, player.name) } : {}),
                      deckCount: Number(message.deckCount || 0),
                      sideboardCount: Number(message.sideboardCount || 0),
                      commanderCount: Number(message.commanderCount || 0),
                    }
                  : player
              )
            ),
          }));
          broadcastLobbyState();
          return;
        }
        case "rematch_request": {
          const session = multiplayerRef.current;
          if (!session.matchStarted) {
            safeSend(conn, {
              type: "action_error",
              protocolVersion: PROTOCOL_VERSION,
              reason: "Match has not started",
            });
            return;
          }
          const actor = session.players.find((player) => player.peerId === conn.peer);
          if (!actor) {
            safeSend(conn, {
              type: "action_error",
              protocolVersion: PROTOCOL_VERSION,
              reason: "This peer is not assigned to an active seat",
            });
            return;
          }
          startRematchSideboarding("remote");
          return;
        }
        case "rematch_ready": {
          const session = multiplayerRef.current;
          const rematch = session.rematch;
          if (!session.matchStarted || !rematch || rematch.phase !== "sideboarding") {
            safeSend(conn, {
              type: "action_error",
              protocolVersion: PROTOCOL_VERSION,
              reason: "Deck selection is not active",
            });
            return;
          }
          const actor = rematch.players.find((player) => player.peerId === conn.peer);
          if (!actor) {
            safeSend(conn, {
              type: "action_error",
              protocolVersion: PROTOCOL_VERSION,
              reason: "This peer is not assigned to an active seat",
            });
            return;
          }

          const trustedRematch = isTrustedMultiplayerSecurityMode(sessionSecurityMode(session));
          const nextSession = updateMultiplayer((prev) => {
            if (!prev.rematch) return prev;
            const players = reindexPlayers(prev.rematch.players || []).map((player) => (
	              player.peerId === conn.peer
	                ? {
	                    ...player,
                    auditPublicKey: trustedRematch
                      ? ""
                      : String(message.auditPublicKey || player.auditPublicKey || ""),
                    auditEncryptionPublicKey: trustedRematch
                      ? ""
                      : String(message.auditEncryptionPublicKey || player.auditEncryptionPublicKey || ""),
                    playerGenesisSignature:
                      trustedRematch
                        ? null
                        : message.playerGenesisSignature || player.playerGenesisSignature || null,
                    deck: sanitizeCardList(message.deck),
                    sideboard: sanitizeCardList(message.sideboard),
                    commanders: sanitizeCardList(message.commanders || player.commanders),
	                    deckAuditManifest:
                      trustedRematch
                        ? null
                        : publicDeckManifest(message.deckAuditManifest)
                          || publicDeckManifest(player.deckAuditManifest),
                    deckSlotOpenings: trustedRematch
                      ? []
                      : sanitizeDeckSlotOpenings(message.deckSlotOpenings),
                    ziffleKey: trustedRematch ? null : message.ziffleKey || player.ziffleKey || null,
	                    deckCount: Number(message.deckCount || 0),
	                    sideboardCount: Number(message.sideboardCount || 0),
                    commanderCount: Number(message.commanderCount || player.commanderCount || 0),
	                    ready: true,
	                  }
                : player
            ));
            return {
              ...prev,
              rematch: {
                ...prev.rematch,
                players,
              },
            };
          });
          broadcastRematchState(nextSession.rematch);
          setStatus(rematchPlayersReady(nextSession.rematch?.players)
            ? "Every player is ready; start the next game"
            : `${actor.name} is ready for the next game`);
          return;
        }
        case "rematch_unready": {
          const session = multiplayerRef.current;
          if (session.rematch?.phase !== "sideboarding") return;
          if (!session.rematch.players.some((player) => player.peerId === conn.peer)) return;
          const nextSession = updateMultiplayer((prev) => (prev.rematch ? {
            ...prev,
            rematch: {
              ...prev.rematch,
              players: prev.rematch.players.map((player) => (
                player.peerId === conn.peer ? { ...player, ready: false } : player
              )),
            },
          } : prev));
          broadcastRematchState(nextSession.rematch);
          return;
        }
        default:
          return;
      }
    },
    [
      publishLobbyChat,
      answerCryptoMaterialRequest,
      answerActionQuorumVoteRequest,
      answerTimeoutVoteRequest,
      answerDisconnectForfeitVoteRequest,
      answerProtocolResponseTimeoutVoteRequest,
      buildHostedResyncPayload,
      broadcastMatchPresence,
      broadcastLobbyState,
      broadcastRematchState,
      finishPeerResync,
      sendHostedStateMessage,
      setStatus,
      startRematchFromState,
      startRematchSideboarding,
      updateMultiplayer,
      resolveCryptoMaterial,
      resolveActionQuorumVote,
      resolveRngCommit,
      resolveRngReveal,
      resolveTimeoutVote,
      resolveZiffleRevealToken,
      resolveZiffleShuffleStep,
    ]
  );

  const configureHostConnection = useCallback(
    (conn) => {
      const heartbeatKey = connectionHeartbeatKey("client", conn.peer);
      const beginHeartbeat = () => startConnectionHeartbeat(heartbeatKey, conn, () => {
        if (clientConnectionsRef.current.get(conn.peer) !== conn) return;
        handleClientDisconnect(conn.peer);
      });
      if (conn.open) {
        recordPeerState(conn.peer, "open");
        beginHeartbeat();
      } else {
        conn.on("open", () => { recordPeerState(conn.peer, "open"); beginHeartbeat(); });
      }
      conn.on("data", (message, transport) => {
        markConnectionAlive(heartbeatKey);
        recordPeerMessage(conn.peer, "in", message?.type, transport?.bytes ?? approximateMessageBytes(message));
        if (handleConnectionHeartbeatMessage(conn, message)) return;
          if (message?.type === "provisional_cancel" && message.protocolVersion === PROTOCOL_VERSION) {
            void Promise.resolve(servicesRef.current.cancelProvisionalAction(conn, message)).catch(error =>
              recordPeerSyncPerf("optimistic:peer_cancel_failed", { error: toErrorMessage(error) }));
            return;
          }
          if (message?.type === "provisional_action" && message.protocolVersion === PROTOCOL_VERSION) {
            void servicesRef.current.receiveProvisionalAction(conn, message).catch(error =>
              recordPeerSyncPerf("optimistic:peer_calculation_blocked", { error: toErrorMessage(error) }));
            return;
          }
          if (message?.type === "apply_action" && message.protocolVersion === PROTOCOL_VERSION) {
            void servicesRef.current.receiveOptimisticCanonicalAction(message).catch(error =>
              recordPeerSyncPerf("optimistic:peer_calculation_blocked", { error: toErrorMessage(error) }));
          }
        const handleError = (err) => {
          if (shouldSuppressProtocolMessageError(err, message)) return;
          safeSend(conn, {
            type: "action_error",
            protocolVersion: PROTOCOL_VERSION,
            reason: toErrorMessage(err),
            rollbackSynced: Boolean(err?.syncedRollbackBroadcast),
            rollbackSequence:
              err?.syncedRollbackSequence == null ? null : Number(err.syncedRollbackSequence),
          });
        };
        if (message?.type === "apply_action" || message?.type === "trusted_command") {
          void enqueueAsync(clientMessageQueueRef, () =>
            handleClientMessage(conn, message)
          ).catch(handleError);
          return;
        }
        // Verification dependencies must not wait behind an action (including
        // a relayed duplicate) whose verifier is waiting for those dependencies.
        if (
          message?.type === "resync_ack"
          || message?.type === "trusted_action_ack"
          || message?.type === "match_seed_reveal_response"
          || message?.type === "ziffle_shuffle_step_request"
          || message?.type === "ziffle_shuffle_step_response"
          || message?.type === "ziffle_reveal_token_request"
          || message?.type === "ziffle_reveal_token_response"
          || message?.type === "rng_commit_request"
          || message?.type === "rng_commit_response"
          || message?.type === "rng_reveal_request"
          || message?.type === "rng_reveal_response"
          || message?.type === "timeout_vote_request"
          || message?.type === "timeout_vote_response"
          || message?.type === "disconnect_forfeit_vote_request"
          || message?.type === "disconnect_forfeit_vote_response"
          || message?.type === "protocol_timeout_vote_request"
          || message?.type === "protocol_timeout_vote_response"
          || message?.type === "action_quorum_vote_request"
          || message?.type === "action_quorum_vote_response"
          || message?.type === "signed_action_recovery_request"
          || message?.type === "signed_action_recovery_response"
          || message?.type === "crypto_material_request"
          || message?.type === "crypto_material_response"
          || message?.type === "action_intent_progress"
          || message?.type === "action_intent_cancel"
          || message?.type === "protocol_wait_notice"
          || message?.type === "protocol_wait_answer"
        ) {
          void handleClientMessage(conn, message).catch(handleError);
          return;
        }
        void enqueueAsync(clientMessageQueueRef, () =>
          handleClientMessage(conn, message)
        ).catch(handleError);
      });
      conn.on("close", () => {
        recordPeerState(conn.peer, "closed");
        clearConnectionHeartbeat(heartbeatKey);
        if (clientConnectionsRef.current.get(conn.peer) !== conn) return;
        handleClientDisconnect(conn.peer);
      });
      conn.on("error", () => {
        recordPeerState(conn.peer, "error");
        clearConnectionHeartbeat(heartbeatKey);
        if (clientConnectionsRef.current.get(conn.peer) !== conn) return;
        handleClientDisconnect(conn.peer);
      });
    },
    [
      clearConnectionHeartbeat,
      handleClientDisconnect,
      handleClientMessage,
      handleConnectionHeartbeatMessage,
      markConnectionAlive,
      startConnectionHeartbeat,
    ]
  );

  const configureIncomingConnection = useCallback(
    (conn) => {
      if (conn?.metadata?.channel === "peer-direct") {
        configurePeerConnection(conn);
        return;
      }
      configureHostConnection(conn);
    },
    [configureHostConnection, configurePeerConnection]
  );

  // Relay rooms cannot reuse the departed host's peer id (the room reserves it
  // for that browser), so the room itself names the host. A seat that wins the
  // room's claim keeps its own peer and starts accepting the other seats.
  const becomeRelayHost = useCallback(
    async (lobbyId, localPlayerIndex) => {
      const peer = peerRef.current;
      const peerId = String(peer?.id || "");
      if (!peerId) return;
      const previousHostConnection = hostConnectionRef.current;
      hostConnectionRef.current = null;
      if (previousHostConnection) {
        clearConnectionHeartbeat(connectionHeartbeatKey("host", previousHostConnection.peer));
        try {
          previousHostConnection.close();
        } catch (err) {
          void err;
        }
      }
      clearAllPeerResyncs();
      awaitingStateResyncRef.current = false;
      hostRecoveryGraceRef.current = null;
      const now = Date.now();
      const nextSession = updateMultiplayer((prev) => ({
        ...prev,
        role: "host",
        mode: prev.matchStarted ? "in_match" : "lobby",
        lobbyId,
        hostPeerId: peerId,
        localPeerId: peerId,
        localPlayerIndex,
        // Every other seat reconnects to this peer; until it does it is
        // offline under the normal disconnect policy.
        players: reindexPlayers(prev.players.map((player) => (
          Number(player.index) === localPlayerIndex
            ? { ...player, peerId, currentPeerId: peerId, connected: true }
            : {
                ...player,
                connected: false,
                disconnectedAtMs: player.disconnectedAtMs || now,
                autoForfeitAtMs: player.autoForfeitAtMs || (now + DISCONNECT_AUTO_FORFEIT_MS),
              }
        ))),
        submittingAction: false,
      }));
      writeStoredPlayerIndex(lobbyId, localPlayerIndex);
      if (matchStartPayloadRef.current) {
        matchStartPayloadRef.current = {
          ...cloneMultiplayerPayload(matchStartPayloadRef.current),
          currentLobbyId: lobbyId,
          currentHostPeerId: peerId,
          currentHostPlayerIndex: localPlayerIndex,
          currentPlayers: toPublicPlayers(nextSession.players),
        };
      }
      try {
        await servicesRef.current.persistRelayCheckpoint({ force: true });
      } catch (error) {
        setStatus(`Could not save recovered host match: ${toErrorMessage(error)}`, true);
        return;
      }
      setStatus("The host left. You are now hosting this match.");
    },
    [clearAllPeerResyncs, clearConnectionHeartbeat, setStatus, updateMultiplayer]
  );

  // A guest that refreshed while the host is away has no live game, only the
  // transcript it saved. Once no live seat has taken over, it rebuilds the
  // match from that copy and asks the room for the host role.
  const restoreRelayGuestAsHost = useCallback(
    (lobbyId) => {
      const session = multiplayerRef.current;
      const peer = peerRef.current;
      if (session.role !== "client" || session.matchStarted || !peer?.open || !peer.hostClaims) {
        return false;
      }
      const lostHostPeerId = String(session.hostPeerId || lobbyId);
      const now = Date.now();
      if (hostRecoveryGraceRef.current?.hostPeerId !== lostHostPeerId) {
        hostRecoveryGraceRef.current = { lobbyId, hostPeerId: lostHostPeerId, startedAt: now };
      }
      if (now - hostRecoveryGraceRef.current.startedAt < RELAY_GUEST_RESTORE_WAIT_MS) return false;
      if (relayHostClaimRef.current) return false;
      const stillWaiting = () => peerRef.current === peer && multiplayerRef.current.role === "client";
      relayHostClaimRef.current = (async () => {
        const checkpoint = await relayCheckpoint(lobbyId);
        const localPlayerIndex = normalizePlayerIndex(checkpoint?.session?.localPlayerIndex);
        if (!checkpoint?.match || checkpoint.session?.localPeerId !== peer.id || localPlayerIndex == null) return;
        if (!stillWaiting() || multiplayerRef.current.matchStarted) return;
        setStatus("The host has not returned. Restoring the match from this browser...");
        actionHistoryRef.current = [];
        updateMultiplayer((prev) => ({
          ...prev,
          ...checkpoint.session,
          role: "client",
          mode: "joining",
          localPeerId: peer.id,
          lastAppliedSequence: 0,
          matchStarted: false,
          submittingAction: false,
        }));
        await applyStateResync(checkpoint);
        if (!stillWaiting()) return;
        const hostPeerId = await peer.claimHost();
        if (!stillWaiting()) return;
        if (hostPeerId === peer.id) {
          await becomeRelayHost(lobbyId, localPlayerIndex);
          return;
        }
        // Another seat hosts after all: join its match instead of this copy.
        const current = multiplayerRef.current;
        void servicesRef.current.joinLobby({ name: current.localName, lobbyId,
          deckText: current.localDeckText, commanderText: current.localCommanderText, resumeAsGuest: true });
      })()
        .catch((error) => {
          setStatus(`Could not restore saved game: ${toErrorMessage(error)}`, true);
        })
        .finally(() => {
          relayHostClaimRef.current = null;
        });
      return false;
    },
    [applyStateResync, becomeRelayHost, setStatus, updateMultiplayer]
  );

  const claimRelayHost = useCallback(
    (lobbyId) => {
      const session = multiplayerRef.current;
      const peer = peerRef.current;
      if (session.role === "client" && !session.matchStarted) return restoreRelayGuestAsHost(lobbyId);
      if (session.role !== "client" || !peer?.open || !peer.hostClaims) {
        return false;
      }
      const localPlayerIndex = resolveReconnectPlayerIndex(session, lobbyId);
      if (localPlayerIndex == null) return false;
      const lostHostPeerId = String(session.hostPeerId || lobbyId);
      const now = Date.now();
      // A refreshed host replays its journal and returns under the same peer
      // id; give it time before any seat replaces it.
      if (hostRecoveryGraceRef.current?.hostPeerId !== lostHostPeerId) {
        hostRecoveryGraceRef.current = { lobbyId, hostPeerId: lostHostPeerId, startedAt: now };
      }
      // The lowest connected seat claims first. Later seats follow at
      // intervals in case that seat left at the same moment; the room accepts
      // only the first claim, and only while the host is offline.
      const candidates = session.players
        .filter((player) => player.peerId !== lostHostPeerId && player.connected !== false)
        .sort((left, right) => Number(left.index || 0) - Number(right.index || 0));
      let rank = candidates.findIndex((player) => Number(player.index) === localPlayerIndex);
      if (rank < 0) rank = candidates.length;
      const waitMs = RELAY_HOST_CLAIM_GRACE_MS + rank * RELAY_HOST_CLAIM_STAGGER_MS;
      if (now - hostRecoveryGraceRef.current.startedAt < waitMs) return false;
      if (relayHostClaimRef.current) return false;
      relayHostClaimRef.current = peer.claimHost()
        .then(async (hostPeerId) => {
          if (peerRef.current !== peer || multiplayerRef.current.role !== "client") return;
          // Losing the claim needs nothing here: the peer's "host" event has
          // already pointed this seat at the room's host.
          if (hostPeerId === peer.id) await becomeRelayHost(lobbyId, localPlayerIndex);
        })
        .catch((error) => {
          recordPeerSyncPerf("relay:host_claim_failed", { error: toErrorMessage(error) });
        })
        .finally(() => {
          relayHostClaimRef.current = null;
        });
      return false;
    },
    [becomeRelayHost, restoreRelayGuestAsHost]
  );

  const promoteLocalPlayerToHost = useCallback(
    (reason = "Lobby host disconnected.") => {
      const session = multiplayerRef.current;
      const lobbyId = String(session.lobbyId || session.hostPeerId || "").trim();
      if (isRelayId(lobbyId)) return claimRelayHost(lobbyId);
      // A refreshed host restores its journal before reclaiming the signaling
      // ID. Do not elect a competing host during that recovery window.
      if (session.matchStarted && isTrustedMultiplayerSecurityMode(session.securityMode)) {
        const now = Date.now();
        if (hostRecoveryGraceRef.current?.lobbyId !== lobbyId) {
          hostRecoveryGraceRef.current = { lobbyId, startedAt: now };
        }
        if (now - hostRecoveryGraceRef.current.startedAt < 15000) return false;
      }
      const localPlayerIndex = resolveReconnectPlayerIndex(session, lobbyId);
      if (session.role !== "client" || !lobbyId || localPlayerIndex == null) {
        return false;
      }

	      // Older clients did not preserve a stable hostPeerId in every payload.
	      // If the host id no longer matches any slot, treat player 1 as the
	      // disconnected original host so the remaining clients can still elect.
	      const reclaimingOriginalHost = localPlayerIndex === 0;
	      if (reclaimingOriginalHost) {
	        updateMultiplayer((prev) => ({
	          ...prev,
	          mode: prev.matchStarted ? "in_match" : "joining",
	          hostPeerId: lobbyId,
	          submittingAction: false,
	        }));
	        return false;
	      }
	      const fallbackHostIndex = 0;
	      const playersWithHostOffline = markHostPeerDisconnected(
	        session.players,
	        session.hostPeerId || lobbyId,
	        lobbyId,
	        fallbackHostIndex
	      );
      const nextHost = findNextHostPlayer(playersWithHostOffline);
      if (!nextHost || Number(nextHost.index) !== localPlayerIndex) {
        updateMultiplayer((prev) => ({
          ...prev,
          mode: prev.matchStarted ? "in_match" : "joining",
          hostPeerId: lobbyId,
          players: playersWithHostOffline,
          submittingAction: false,
        }));
        return false;
      }

      const previousPeer = peerRef.current;
      const previousHostConnection = hostConnectionRef.current;
      hostConnectionRef.current = null;
      if (previousHostConnection) {
        try {
          previousHostConnection.close();
        } catch (err) {
          void err;
        }
      }

      for (const conn of clientConnectionsRef.current.values()) {
        try {
          conn.close();
        } catch (err) {
          void err;
        }
      }
      clientConnectionsRef.current.clear();
      clearAllConnectionHeartbeats();
      clearAllPeerResyncs();
      awaitingStateResyncRef.current = false;

      if (previousPeer) {
        try {
          previousPeer.destroy();
        } catch (err) {
          void err;
        }
      }
      peerRef.current = null;

      updateMultiplayer((prev) => ({
        ...prev,
        role: "host",
        mode: "hosting",
        lobbyId,
        hostPeerId: lobbyId,
        localPlayerIndex,
        desiredPlayers: Math.max(
          Number(prev.desiredPlayers || 0),
          playersWithHostOffline.length,
          2
        ),
        players: reclaimingOriginalHost
          ? ensurePromotedLocalPlayer(prev.players, prev, lobbyId, localPlayerIndex)
          : markHostPeerDisconnected(
              prev.players,
              prev.hostPeerId || lobbyId,
              lobbyId,
              fallbackHostIndex
            ),
        submittingAction: false,
      }));

      let takeoverAttempts = 0;
      const startTakeoverPeer = () => {
        const latestSession = multiplayerRef.current;
        if (
          latestSession.role !== "host" ||
          latestSession.lobbyId !== lobbyId ||
          normalizePlayerIndex(latestSession.localPlayerIndex) !== localPlayerIndex
        ) {
          return;
        }

        takeoverAttempts += 1;
        const takeoverPeer = createPeer(lobbyId, peerOptionsRef.current);
        peerRef.current = takeoverPeer;
        let reconnectTimer = null;
        let reconnectAttempts = 0;
        const clearReconnect = () => {
          if (reconnectTimer) {
            clearTimeout(reconnectTimer);
            reconnectTimer = null;
          }
          reconnectAttempts = 0;
        };
        const scheduleReconnect = (statusReason) => {
          if (peerRef.current !== takeoverPeer || takeoverPeer.destroyed || reconnectTimer) return;
          reconnectAttempts += 1;
          const delay = Math.min(8000, 1000 * reconnectAttempts);
          setStatus(
            `${statusReason} Retrying signaling in ${Math.ceil(delay / 1000)}s...`,
            true
          );
          reconnectTimer = globalThis.setTimeout(() => {
            reconnectTimer = null;
            if (peerRef.current !== takeoverPeer || takeoverPeer.destroyed) return;
            try {
              takeoverPeer.reconnect();
            } catch (err) {
              setStatus(formatPeerError(err, "Could not reconnect lobby signaling"), true);
              leaveLobby("");
            }
          }, delay);
        };
        const scheduleTakeoverRetry = (err) => {
          if (peerRef.current !== takeoverPeer) return;
          try {
            takeoverPeer.destroy();
          } catch (destroyErr) {
            void destroyErr;
          }
          peerRef.current = null;
          const delay = Math.min(8000, 1000 * takeoverAttempts);
          setStatus(
            `${formatPeerError(err, "Could not take over lobby host")} Retrying host takeover in ${Math.ceil(delay / 1000)}s...`,
            true
          );
          globalThis.setTimeout(startTakeoverPeer, delay);
        };
        const openTimeout = globalThis.setTimeout(() => {
          if (peerRef.current !== takeoverPeer || takeoverPeer.open) return;
          scheduleTakeoverRetry("Timed out while claiming the lobby host id");
        }, PEER_OPEN_TIMEOUT_MS);

        setStatus(
          takeoverAttempts === 1
            ? `${reason} Taking over lobby host...`
            : "Retrying lobby host takeover..."
        );

        takeoverPeer.on("open", async (peerId) => {
          if (peerRef.current !== takeoverPeer) return;
          clearTimeout(openTimeout);
          clearReconnect();
          const current = multiplayerRef.current;
          const currentDeck = parseDeckSubmission(
            current.format,
            current.localDeckText,
            current.localCommanderText
          );
          const nextPlayers = reindexPlayers(
            current.players.map((player) => {
              if (Number(player.index) === localPlayerIndex) {
                const nextPlayer = {
                  ...player,
                  peerId,
                  currentPeerId: peerId,
                  auditPublicKey: current.matchStarted
                    ? player.auditPublicKey
                    : auditPublicKeyRef.current || player.auditPublicKey || "",
                  auditEncryptionPublicKey: current.matchStarted
                    ? player.auditEncryptionPublicKey
                    : auditEncryptionPublicKeyRef.current || player.auditEncryptionPublicKey || "",
                  connected: true,
                };
                return current.matchStarted
                  ? nextPlayer
                  : withDeckState(
                      { ...nextPlayer, stickers: currentDeck.stickers },
                      current.format,
                      currentDeck.deck,
                      currentDeck.commanders,
                      currentDeck.sideboard,
                      { allowUnreleased: current.allowUnreleased, communityFormat: current.communityFormat }
                    );
              }
              return {
                ...player,
                peerId:
                  player.peerId === peerId
                    ? createOfflinePeerId(lobbyId, player.index)
                    : player.peerId,
                connected: false,
                disconnectedAtMs: player.disconnectedAtMs || Date.now(),
                autoForfeitAtMs:
                  player.autoForfeitAtMs
                  || (Date.now() + DISCONNECT_AUTO_FORFEIT_MS),
              };
            })
          );
          writeStoredPlayerIndex(lobbyId, localPlayerIndex);
          const nextSession = updateMultiplayer((prev) => ({
            ...prev,
            role: "host",
            mode: prev.matchStarted ? "in_match" : "lobby",
            lobbyId,
            hostPeerId: peerId,
            localPeerId: peerId,
            localPlayerIndex,
            localDeckCount: currentDeck.deckCount,
            localCommanderCount: currentDeck.commanderCount,
            players: nextPlayers,
            submittingAction: false,
          }));

	          if (matchStartPayloadRef.current) {
	            matchStartPayloadRef.current = {
	              ...cloneMultiplayerPayload(matchStartPayloadRef.current),
	              currentLobbyId: lobbyId,
	              currentHostPeerId: peerId,
	              currentHostPlayerIndex: localPlayerIndex,
	              currentPlayers: toPublicPlayers(nextSession.players),
	            };
	          }

          try {
            await servicesRef.current.persistRelayCheckpoint();
          } catch (error) {
            setStatus(`Could not save recovered host match: ${toErrorMessage(error)}`, true);
            return;
          }
          rememberDefaultLobbyDeck(current.localDeckText, current.localCommanderText);
          setStatus(`You are now the lobby host: ${lobbyId}`);
        });
        takeoverPeer.on("connection", configureIncomingConnection);
        takeoverPeer.on("error", (err) => {
          if (peerRef.current !== takeoverPeer) return;
          clearTimeout(openTimeout);
          const type = String(err?.type || "").trim();
          if (type === "unavailable-id" || isRecoverablePeerError(err)) {
            scheduleTakeoverRetry(err);
            return;
          }
          setStatus(formatPeerError(err, "Lobby host takeover failed"), true);
          leaveLobby("");
        });
        takeoverPeer.on("disconnected", () => {
          if (peerRef.current !== takeoverPeer) return;
          clearTimeout(openTimeout);
          scheduleReconnect(
            `Disconnected from the lobby signaling service (${peerServerLabelRef.current}).`
          );
        });
        takeoverPeer.on("close", () => {
          clearTimeout(openTimeout);
          clearReconnect();
        });
      };

      startTakeoverPeer();
      return true;
    },
    [
      claimRelayHost,
      clearAllPeerResyncs,
      clearAllConnectionHeartbeats,
      configureIncomingConnection,
      leaveLobby,
      peerOptionsRef,
      setStatus,
      updateMultiplayer,
    ]
  );

  const createLobby = useCallback(
    async ({
      name,
      desiredPlayers,
      startingLife,
      format = MATCH_FORMAT_NORMAL,
      securityMode = MULTIPLAYER_SECURITY_TRUSTED,
      deckText = "",
      commanderText = "",
      transport = "peerjs",
      advertise = true,
      resume = null,
      deckOptions = [],
      allowUnreleased = resume?.session?.allowUnreleased === true,
      communityFormat = resume?.session?.communityFormat || null,
      tournamentId = resume?.session?.tournament?.tournamentId || "",
    }) => {
      try { communityFormat = normalizeCommunityFormat(communityFormat); }
      catch (error) { setStatus(error.message, true); return; }
      if (communityFormat) {
        if (transport !== 'peerjs' || tournamentId) { setStatus('Community rooms use peer-to-peer connections', true); return; }
        format = MATCH_FORMAT_NORMAL;
        securityMode = MULTIPLAYER_SECURITY_TRUSTED;
      }
      let tournament = null;
      if (tournamentId) {
        // Tournament matches are Verified relay rooms kept out of the public
        // directory; the seat name is the one the organizer certified.
        transport = 'websocket';
        advertise = false;
        try {
          const entry = await servicesRef.current.localTournamentCertificate(tournamentId);
          tournament = { tournamentId, tournamentName: entry.tournamentName, playerName: entry.playerName, witnessPublicKey: entry.witnessPublicKey };
          name = entry.playerName;
        } catch (error) { setStatus(error.message, true); return; }
      }
      if (transport === 'websocket') {
        if (!relayBaseUrl()) { setStatus('WebSocket lobby service is not configured', true); return; }
        if (!PUBLIC_FORMATS[format]) { setStatus('Choose a format for the public lobby', true); return; }
        try { await loadFormatCatalog(); } catch (error) { setStatus(error.message, true); return; }
        securityMode = tournament ? MULTIPLAYER_SECURITY_VERIFIED : MULTIPLAYER_SECURITY_TRUSTED;
        startingLife = PUBLIC_FORMATS[format].startingLife;
        if (PUBLIC_FORMATS[format].maxPlayers === 2) desiredPlayers = 2;
      } else if (isLegalityFormat(format)) {
        // The host checks every seat's deck against the format before starting.
        try { await loadFormatCatalog(); } catch (error) { setStatus(error.message, true); return; }
      }
      teardownPeer();
      peerOptionsRef.current = transport === 'websocket'
        ? relayPeerOptions({ format, desiredPlayers, advertise, ...(tournament ? { tournamentId } : {}), ...(resume ? { room: resume.session.lobbyId.split('-')[1] } : {}) }) : buildPeerOptions();
      peerServerLabelRef.current = describePeerServer(peerOptionsRef.current);
      const normalizedFormat = normalizeMatchFormat(format);
      const normalizedSecurityMode =
        normalizedFormat === MATCH_FORMAT_PLANECHASE
          ? MULTIPLAYER_SECURITY_TRUSTED
          : normalizeMultiplayerSecurityMode(securityMode);
      const auditIdentity = isVerifiedMultiplayerSecurityMode(normalizedSecurityMode)
        ? await ensureAuditIdentity()
        : { publicKey: "", encryptionPublicKey: "" };
      const {
        publicKey: auditPublicKey,
        encryptionPublicKey: auditEncryptionPublicKey,
      } = auditIdentity;
      const localName = sanitizePlayerName(name, "Host");
      const targetPlayers = Math.max(
        CURRENT_AUDIT_MIN_PLAYERS,
        Math.min(
          CURRENT_AUDIT_MAX_PLAYERS,
          Number(desiredPlayers) || CURRENT_AUDIT_MIN_PLAYERS
        )
      );
      const lifeTotal = Math.max(1, Number(startingLife) || 20);
      const deckSubmission = await withSupportedCards(
        parseDeckSubmission(normalizedFormat, deckText, commanderText),
        { communityFormat, game: gameRef.current, onSubstitute: reportCardSubstitutions },
      );
      if (!resume) {
        const deckError = await privateLobbyDeckError(gameRef.current, normalizedFormat, normalizedSecurityMode, deckSubmission);
        if (deckError) {
          setStatus(deckError, true);
          return;
        }
      }
      if (resume) {
        updateMultiplayer({ ...resume.session, submittingAction: false, mode: "hosting",
          players: resume.session.players.map(player => ({ ...player, connected: player.peerId === resume.session.localPeerId })) });
        if (resume.match) {
          try {
            if (isRelayId(resume.session.lobbyId)) assertRelayMatchFormat(resume.match);
            // Start continuity from the persisted transcript rather than an old in-memory game.
            actionHistoryRef.current = [];
            updateMultiplayer(prev => ({ ...prev, lastAppliedSequence: 0, matchStarted: false }));
            // A Verified resync must be signed by the match host. For this
            // browser's own journal that is this seat, so it signs its copy.
            await applyStateResync(isVerifiedMultiplayerSecurityMode(normalizedSecurityMode) ? {
              ...resume,
              resyncEnvelope: await buildSignedResyncEnvelope({
                keyPair: auditKeyPairRef.current,
                matchId: resume.match.auditMatchId,
                signer: normalizePlayerIndex(resume.session.localPlayerIndex) ?? 0,
                lastSequence: resume.lastSequence,
                finalStateHash: resume.actions?.at(-1)?.audit?.nextStateHash
                  || await initialAuditStateHashForMatch(resume.match),
                actions: resume.actions || [],
              }),
            } : resume);
            await servicesRef.current.persistRelayCheckpoint();
            updateMultiplayer(prev => ({ ...prev, players: prev.players.map(player => ({
              ...player, connected: player.peerId === prev.localPeerId,
            })) }));
          } catch (error) {
            setStatus(`Could not restore saved game: ${error.message}`, true);
            // The saved journal is not the only copy in a relay room: another
            // seat may be hosting by now, so rejoin the match as this seat.
            if (isRelayId(resume.session.lobbyId)) {
              void servicesRef.current.joinLobby({ name, lobbyId: resume.session.lobbyId,
                deckText, commanderText, resumeAsGuest: true });
            }
            return;
          }
        }
      }
      const peer = createPeer(resume && transport !== "websocket" ? resume.session.localPeerId : "", peerOptionsRef.current);
      peerRef.current = peer;
      peer.on?.("witness", (message) => { void servicesRef.current.handleWitnessEvent(message); });
      let reconnectTimer = null;
      let reconnectAttempts = 0;
      const clearReconnect = () => {
        if (reconnectTimer) {
          clearTimeout(reconnectTimer);
          reconnectTimer = null;
        }
        reconnectAttempts = 0;
      };
      const scheduleReconnect = (reason) => {
        if (peerRef.current !== peer || peer.destroyed || reconnectTimer) return;
        reconnectAttempts += 1;
        const delay = Math.min(8000, 1000 * reconnectAttempts);
        setStatus(
          `${reason} Retrying signaling in ${Math.ceil(delay / 1000)}s...`,
          true
        );
        reconnectTimer = globalThis.setTimeout(() => {
          reconnectTimer = null;
          if (peerRef.current !== peer || peer.destroyed) return;
          try {
            peer.reconnect();
          } catch (err) {
            setStatus(formatPeerError(err, "Could not reconnect lobby signaling"), true);
            leaveLobby("");
          }
        }, delay);
      };
      const openTimeout = globalThis.setTimeout(() => {
        if (peerRef.current !== peer || peer.open) return;
        setStatus(
          `Could not register the lobby with the lobby signaling service (${peerServerLabelRef.current}).`,
          true
        );
        leaveLobby("");
      }, PEER_OPEN_TIMEOUT_MS);

      if (!resume) updateMultiplayer({
        ...createEmptyState(),
        role: "host",
        mode: "hosting",
        localName,
        desiredPlayers: targetPlayers,
        startingLife: lifeTotal,
        format: normalizedFormat,
        communityFormat,
        allowUnreleased: isLegalityFormat(normalizedFormat) && allowUnreleased === true,
        securityMode: normalizedSecurityMode,
        lockedSecurityMode: normalizedSecurityMode,
        tournament,
        signalingServer: peerServerLabelRef.current,
        localDeckText: String(deckText || ""),
        localCommanderText: String(commanderText || ""),
        deckOptions: normalizeLobbyDeckOptions(deckOptions),
        localDeckCount: deckSubmission.deckCount,
        localCommanderCount: deckSubmission.commanderCount,
      });
      setStatus(`Registering lobby with signaling service (${peerServerLabelRef.current})...`);

      // Another seat took over this relay room while this browser was away:
      // rejoin its match as the original seat instead of hosting a fork.
      const rejoinSupersededHost = () => {
        if (peerRef.current !== peer) return;
        const session = multiplayerRef.current;
        void servicesRef.current.joinLobby({ name: session.localName || name,
          lobbyId: session.lobbyId || resume?.session?.lobbyId || peer.id,
          deckText: session.localDeckText ?? deckText, commanderText: session.localCommanderText ?? commanderText,
          resumeAsGuest: true });
      };
      peer.on?.("host", (hostPeerId) => {
        if (hostPeerId && hostPeerId !== peer.id) rejoinSupersededHost();
      });
      peer.on("open", async (peerId) => {
        clearTimeout(openTimeout);
        clearReconnect();
        if (isRelayId(peerId) && peer.config?.host && peer.config.host !== peerId) {
          rejoinSupersededHost();
          return;
        }
        const session = multiplayerRef.current;
        const isReconnect =
          session.role === "host" && session.localPeerId && session.localPeerId === peerId;
        if (isReconnect) {
          updateMultiplayer((prev) => ({
            ...prev,
            mode: prev.matchStarted ? "in_match" : "lobby",
            lobbyId: prev.lobbyId || peerId,
            hostPeerId: peerId,
            localPeerId: peerId,
            players: prev.players.map((player) =>
              player.peerId === peerId
                ? { ...player, auditPublicKey, auditEncryptionPublicKey }
                : player
            ),
          }));
          if (!session.matchStarted) {
            broadcastLobbyState();
          }
          void servicesRef.current.syncWitnessStatus();
          setStatus(`Lobby signaling reconnected: ${peerId}`);
          return;
        }
        const currentDeck = parseDeckSubmission(
          session.format,
          session.localDeckText,
          session.localCommanderText
        );
        let deckAuditManifest = null;
        let deckSlotOpenings = [];
        let ziffleKey = null;
        let playerGenesisSignature = null;
        if (isVerifiedMultiplayerSecurityMode(normalizedSecurityMode)) {
          deckAuditManifest = await buildLocalDeckAuditManifest({
            matchId: peerId,
            owner: 0,
            deck: currentDeck.deck,
            sideboard: currentDeck.sideboard,
            stickers: currentDeck.stickers,
            commanders: currentDeck.commanders,
          });
          deckSlotOpenings = deckSlotOpeningsForManifest(deckAuditManifest);
          const ziffleKeyPair = await ensureZiffleIdentity({
            context: peerId,
            deckCount: currentDeck.deckCount || 60,
          });
          ziffleKey = publicZiffleKey(ziffleKeyPair, 0);
          playerGenesisSignature = await signPlayerGenesis({
            matchId: peerId,
            player: {
              peerId,
              name: localName,
              index: 0,
              auditPublicKey,
              auditEncryptionPublicKey,
              deckAuditManifest: publicDeckManifest(deckAuditManifest),
              ziffleKey,
              ...openDecklistPlayerFields({
                deck: currentDeck.deck,
                sideboard: currentDeck.sideboard,
                stickers: currentDeck.stickers,
                commanders: currentDeck.commanders,
                deckSlotOpenings,
                committed: true,
              }),
              deckCount: currentDeck.deckCount,
              sideboardCount: currentDeck.sideboard.length,
              commanderCount: currentDeck.commanderCount,
            },
          });
        }
        writeStoredPlayerIndex(peerId, 0);
        updateMultiplayer((prev) => ({
          ...prev,
          mode: "lobby",
          lobbyId: peerId,
          hostPeerId: peerId,
          localPeerId: peerId,
          localPlayerIndex: 0,
          localDeckCount: currentDeck.deckCount,
          localCommanderCount: currentDeck.commanderCount,
          players: [
            withDeckState(
              {
                peerId,
                name: localName,
                index: 0,
                auditPublicKey,
                auditEncryptionPublicKey,
                deckAuditManifest: publicDeckManifest(deckAuditManifest),
                deckSlotOpenings,
                ziffleKey,
                playerGenesisSignature,
                connected: true,
                stickers: currentDeck.stickers,
              },
              prev.format,
              currentDeck.deck,
              currentDeck.commanders,
              currentDeck.sideboard,
              { allowUnreleased: prev.allowUnreleased, communityFormat: prev.communityFormat }
            ),
          ],
        }));
        rememberDefaultLobbyDeck(session.localDeckText, session.localCommanderText);
        setStatus(`Lobby created: ${peerId}`);
      });
      peer.on("connection", configureIncomingConnection);
      peer.on("error", (err) => {
        clearTimeout(openTimeout);
        if (resume && err?.type === 'unavailable-id' && (resume.reconnectAttempts || 0) < 15) {
          if ((resume.reconnectAttempts || 0) >= 3) {
            // Another player may have taken over while this browser was away.
            // Rejoin that live host as the original seat instead of competing
            // indefinitely for its signaling ID or replacing its newer history.
            void servicesRef.current.joinLobby({ name, lobbyId: resume.session.lobbyId,
              deckText, commanderText, resumeAsGuest: true });
            return;
          }
          setStatus('Waiting for the previous host connection to close...');
          globalThis.setTimeout(() => {
            if (peerRef.current !== peer) return;
            void createLobby({ name, desiredPlayers, startingLife, format, securityMode, communityFormat,
              deckText, commanderText, transport, advertise,
              resume: { ...resume, reconnectAttempts: (resume.reconnectAttempts || 0) + 1 } });
          }, 1000);
          return;
        }
        if (isRecoverablePeerError(err)) {
          scheduleReconnect(formatPeerError(err, "Lost lobby signaling"));
          return;
        }
        setStatus(formatPeerError(err, "Lobby error"), true);
        leaveLobby("");
      });
      peer.on("disconnected", () => {
        clearTimeout(openTimeout);
        scheduleReconnect(
          `Disconnected from the lobby signaling service (${peerServerLabelRef.current}).`
        );
      });
      peer.on("close", () => {
        clearTimeout(openTimeout);
        clearReconnect();
      });
    },
    [
      applyStateResync,
      broadcastLobbyState,
      buildLocalDeckAuditManifest,
      configureIncomingConnection,
      ensureAuditIdentity,
      ensureZiffleIdentity,
      leaveLobby,
      peerOptionsRef,
      publicZiffleKey,
      setStatus,
      signPlayerGenesis,
      teardownPeer,
      updateMultiplayer,
    ]
  );

  const joinLobby = useCallback(
    async ({ name, lobbyId, deckText = "", commanderText = "", resumeAttempt = 0, resumeAsGuest = false }) => {
      if (isRelayId(lobbyId)) {
        if (!relayBaseUrl()) { setStatus('WebSocket lobby service is not configured', true); return; }
        try { await loadFormatCatalog(); } catch (error) { setStatus(error.message, true); return; }
      }
      const saved = isRelayId(lobbyId) ? readRelaySession(lobbyId.split('-')[1]) : readPeerSession(lobbyId);
      // A relay seat that took over hosting keeps its own peer id, so the
      // saved role (not the lobby id) says whether this browser was the host.
      const savedAsHost = isRelayId(lobbyId) && saved?.session
        ? saved.session.role === "host"
        : saved?.peerId === lobbyId;
      if (savedAsHost && !resumeAsGuest) {
        try {
          const checkpoint = await relayCheckpoint(lobbyId);
          const session = checkpoint?.session || saved.session;
          if (!session) throw new Error('Host session is missing from this browser');
          if (session.matchStarted && !checkpoint) throw new Error('Saved game checkpoint is missing');
          return await createLobby({ name: session.localName, desiredPlayers: session.desiredPlayers,
            startingLife: session.startingLife, format: session.format, securityMode: session.securityMode, communityFormat: session.communityFormat,
            transport: isRelayId(lobbyId) ? 'websocket' : 'peerjs', advertise: saved.advertise,
            deckText: session.localDeckText, commanderText: session.localCommanderText,
            resume: checkpoint || { session } });
        } catch (error) { setStatus(`Could not resume lobby: ${error.message}`, true); return; }
      }
      // Guests keep their original deck and authenticated peer identity on rejoin.
      if (saved?.session) {
        name = saved.session.localName;
        deckText = saved.session.localDeckText;
        commanderText = saved.session.localCommanderText;
      }
      teardownPeer();
      actionHistoryRef.current = [];
      peerOptionsRef.current = isRelayId(lobbyId)
        ? relayPeerOptions({ room: lobbyId.split('-')[1] }) : buildPeerOptions();
      peerServerLabelRef.current = describePeerServer(peerOptionsRef.current);
      const localName = sanitizePlayerName(name, "Guest");
      const targetLobby = String(lobbyId || "").trim();
      if (!targetLobby) {
        setStatus("Lobby code is required", true);
        return;
      }

      const deckSubmission = parseDeckSubmission(MATCH_FORMAT_NORMAL, deckText, commanderText);
      const peer = createPeer(!isRelayId(lobbyId) && saved && !resumeAsGuest ? saved.peerId : "", peerOptionsRef.current);
      peerRef.current = peer;
      peer.on?.("witness", (message) => { void servicesRef.current.handleWitnessEvent(message); });
      let reconnectTimer = null;
      let reconnectAttempts = 0;
      let hostReconnectTimer = null;
      let hostReconnectAttempts = 0;
      const clearReconnect = () => {
        if (reconnectTimer) {
          clearTimeout(reconnectTimer);
          reconnectTimer = null;
        }
        reconnectAttempts = 0;
      };
      const clearHostReconnect = () => {
        hostRecoveryGraceRef.current = null;
        if (hostReconnectTimer) {
          clearTimeout(hostReconnectTimer);
          hostReconnectTimer = null;
        }
        hostReconnectAttempts = 0;
      };
      const peerOpenTimeout = globalThis.setTimeout(() => {
        if (peerRef.current !== peer || peer.open) return;
        setStatus(
          `Could not connect to the lobby signaling service (${peerServerLabelRef.current}).`,
          true
        );
        leaveLobby("");
      }, PEER_OPEN_TIMEOUT_MS);

      updateMultiplayer({
        ...createEmptyState(),
        role: "client",
        mode: "joining",
        lobbyId: targetLobby,
        hostPeerId: targetLobby,
        localName,
        signalingServer: peerServerLabelRef.current,
        localDeckText: String(deckText || ""),
        localCommanderText: String(commanderText || ""),
        localDeckCount: deckSubmission.deckCount,
        localCommanderCount: deckSubmission.commanderCount,
      });
      setStatus(`Connecting to the lobby signaling service (${peerServerLabelRef.current})...`);

      const scheduleHostReconnect = (reason) => {
        if (peerRef.current !== peer || peer.destroyed || multiplayerRef.current.role === "host") {
          return;
        }
        const inMatch = multiplayerRef.current.matchStarted;

        updateMultiplayer((prev) => ({
          ...prev,
          mode: inMatch ? "in_match" : "joining",
          submittingAction: false,
        }));

        if (peer.disconnected || !peer.open) {
          setStatus(`${reason} Waiting for the signaling server to reconnect...`, true);
          return;
        }
        if (hostReconnectTimer) return;

        hostReconnectAttempts += 1;
        const delay = Math.min(8000, 1000 * hostReconnectAttempts);
        setStatus(
          `${reason} Retrying ${inMatch ? "match host" : "lobby host"} in ${Math.ceil(delay / 1000)}s...`,
          true
        );
        hostReconnectTimer = globalThis.setTimeout(() => {
          hostReconnectTimer = null;
          if (peerRef.current !== peer || peer.destroyed || multiplayerRef.current.role === "host") {
            return;
          }
          setStatus(inMatch ? "Reconnecting to match host..." : "Reconnecting to lobby host...");
          connectToHost();
        }, delay);
      };

      const connectToHost = () => {
        if (peerRef.current !== peer || peer.destroyed) return;
        // This seat took over hosting; the other seats connect to it.
        if (multiplayerRef.current.role === "host") return;

        const currentConn = hostConnectionRef.current;
        if (currentConn?.open) return;
        if (currentConn) {
          hostConnectionRef.current = null;
          clearConnectionHeartbeat(connectionHeartbeatKey("host", currentConn.peer));
          try {
            currentConn.close();
          } catch (err) {
            void err;
          }
        }

        const hostTarget =
          String(multiplayerRef.current.hostPeerId || targetLobby).trim() || targetLobby;
	        const conn = peer.connect(hostTarget, {
	          reliable: true,
	          serialization: "binary",
	        });
        hostConnectionRef.current = conn;
        const heartbeatKey = connectionHeartbeatKey("host", hostTarget);
        const connOpenTimeout = globalThis.setTimeout(() => {
          if (hostConnectionRef.current !== conn || conn.open) return;
          hostConnectionRef.current = null;
          clearConnectionHeartbeat(heartbeatKey);
          try {
            conn.close();
          } catch (err) {
            void err;
          }
          scheduleHostReconnect(
            "Could not reach the lobby host. If the code is correct, this is usually a WebRTC connectivity issue between the two machines."
          );
        }, PEER_CONNECT_TIMEOUT_MS);
        const clearJoinTimeouts = () => {
          clearTimeout(peerOpenTimeout);
          clearTimeout(connOpenTimeout);
        };
        const handleHostConnectionLost = (reason) => {
          if (hostConnectionRef.current !== conn) return;
          clearJoinTimeouts();
          clearConnectionHeartbeat(heartbeatKey);
          hostConnectionRef.current = null;
          const hostPlayer = multiplayerRef.current.players.find(
            (player) => String(player?.peerId || "") === hostTarget
          );
          rememberLocalDisconnectObservation(hostTarget, {
            playerIndex: hostPlayer?.index,
            disconnectedAtMs: Date.now(),
            source: "host_connection",
          });
          updateMultiplayer((prev) => ({
            ...prev,
            players: markPlayerConnectionState(prev.players, hostTarget, false),
          }));
          if (promoteLocalPlayerToHost(reason)) return;
          scheduleHostReconnect(reason);
        };
        conn.on("open", async () => {
          if (hostConnectionRef.current !== conn) return;
          recordPeerState(conn.peer, "open");
          clearJoinTimeouts();
          clearHostReconnect();
          const hostPlayer = multiplayerRef.current.players.find(
            (player) => String(player?.peerId || "") === hostTarget
          );
          clearLocalDisconnectObservation(hostTarget, hostPlayer?.index);
          startConnectionHeartbeat(heartbeatKey, conn, () => {
            handleHostConnectionLost("Lost heartbeat from lobby host.");
          });
          updateMultiplayer((prev) => ({
            ...prev,
            players: markPlayerConnectionState(prev.players, hostTarget, true),
          }));
	          const session = multiplayerRef.current;
	          if (session.matchStarted) {
	            safeSend(conn, {
              type: "resync_request",
              protocolVersion: PROTOCOL_VERSION,
              lastSequence: session.lastAppliedSequence,
              forceCheckpoint: false,
              matchId: relayMatchId(matchStartPayloadRef.current),
              prefixHash: actionHistoryRef.current.at(-1)?.prefixHash || EMPTY_ACTION_PREFIX,
            });
            setStatus(`Reconnected to match host ${hostTarget}`);
            return;
          }

          const requestedPlayerIndex = resolveReconnectPlayerIndex(session, targetLobby);
          const tournament = session.tournament;
          const joinRequest = {
            type: "join_request",
            runtimeVersion: RUNTIME_VERSION,
            trustedProtocol: 2,
            protocolVersion: PROTOCOL_VERSION,
            name: tournament?.playerName || localName,
            ...(tournament ? {
              witnessCertificate: (await servicesRef.current.localTournamentCertificate(tournament.tournamentId)).certificate,
            } : {}),
            securityMode: sessionSecurityMode(session),
            // The host has not advertised the format or deck visibility yet.
            // The assigned seat submits its cards or commitments after lobby_state.
            deck: [], sideboard: [], commanders: [], stickers: [], deckSlotOpenings: [],
            deckAuditManifest: null, ziffleKey: null,
            deckCount: 0, sideboardCount: 0, commanderCount: 0, ready: false,
          };
          if (requestedPlayerIndex != null) {
            joinRequest.requestedPlayerIndex = requestedPlayerIndex;
          }
          safeSend(conn, joinRequest);
          setStatus(`Joined lobby ${targetLobby}`);
        });
        conn.on("iceStateChanged", (state) => {
          if (hostConnectionRef.current !== conn) return;
          if (state === "checking") {
            setStatus("Negotiating direct peer connection...");
            return;
          }
          if (state === "failed") {
            handleHostConnectionLost(
              "Could not establish a direct peer connection to the lobby host. The two machines likely need TURN relay support."
            );
            return;
          }
          if (state === "disconnected") {
            setStatus(
              multiplayerRef.current.matchStarted
                ? "Peer connection interrupted. Attempting to reconnect to the host..."
                : "Peer connection interrupted while joining.",
              true
            );
          }
        });
        conn.on("data", (message, transport) => {
          if (hostConnectionRef.current !== conn) return;
          markConnectionAlive(heartbeatKey);
          recordPeerMessage(conn.peer, "in", message?.type, transport?.bytes ?? approximateMessageBytes(message));
          if (handleConnectionHeartbeatMessage(conn, message)) return;
          if (message?.type === "provisional_cancel" && message.protocolVersion === PROTOCOL_VERSION) {
            void Promise.resolve(servicesRef.current.cancelProvisionalAction(conn, message)).catch(error =>
              recordPeerSyncPerf("optimistic:peer_cancel_failed", { error: toErrorMessage(error) }));
            return;
          }
          if (message?.type === "provisional_action" && message.protocolVersion === PROTOCOL_VERSION) {
            void servicesRef.current.receiveProvisionalAction(conn, message).catch(error =>
              recordPeerSyncPerf("optimistic:peer_calculation_blocked", { error: toErrorMessage(error) }));
            return;
          }
          if (message?.type === "apply_action" && message.protocolVersion === PROTOCOL_VERSION) {
            void servicesRef.current.receiveOptimisticCanonicalAction(message).catch(error =>
              recordPeerSyncPerf("optimistic:peer_calculation_blocked", { error: toErrorMessage(error) }));
          }
          if (message?.type === "apply_action" || message?.type === "trusted_command") {
            const queuedAtMs = Date.now();
            void enqueueAsync(hostMessageQueueRef, () => {
              const queueWaitMs = Date.now() - queuedAtMs;
              if (queueWaitMs >= 50) recordDiagnosticEvent("apply_action:queue_wait", { peer: conn.peer, seq: message.seq, queue_wait_ms: queueWaitMs });
              return handleHostMessage(message);
            }).catch((err) => {
              emitSyncFailureNotice(
                "Sync failed",
                err instanceof Error ? err.message : String(err)
              );
              setStatus(`Lobby message failed: ${err}`, true);
            });
            return;
          }
          if (
            message?.type === "match_seed_reveal_request"
            || message?.type === "ziffle_shuffle_step_request"
            || message?.type === "ziffle_shuffle_step_response"
            || message?.type === "ziffle_reveal_token_request"
            || message?.type === "ziffle_reveal_token_response"
            || message?.type === "rng_commit_request"
            || message?.type === "rng_commit_response"
            || message?.type === "rng_reveal_request"
            || message?.type === "rng_reveal_response"
            || message?.type === "timeout_vote_request"
            || message?.type === "timeout_vote_response"
            || message?.type === "disconnect_forfeit_vote_request"
            || message?.type === "disconnect_forfeit_vote_response"
            || message?.type === "protocol_timeout_vote_request"
            || message?.type === "protocol_timeout_vote_response"
            || message?.type === "action_quorum_vote_request"
            || message?.type === "action_quorum_vote_response"
            || message?.type === "signed_action_recovery_request"
            || message?.type === "signed_action_recovery_response"
            || message?.type === "crypto_material_request"
            || message?.type === "crypto_material_response"
            || message?.type === "action_intent_progress"
            || message?.type === "action_intent_cancel"
            || message?.type === "protocol_wait_notice"
            || message?.type === "protocol_wait_answer"
          ) {
            void handleHostMessage(message).catch((err) => {
              if (shouldSuppressProtocolMessageError(err, message)) return;
              emitZiffleDiagnosticNotice("Ziffle message failed", err, {
                phase: "host_ziffle_message",
                messageType: String(message?.type || ""),
                requestId: String(message?.requestId || ""),
              });
              setStatus(`Ziffle message failed: ${err}`, true);
            });
            return;
          }
          const queuedAtMs = Date.now();
            void enqueueAsync(hostMessageQueueRef, () => {
              const queueWaitMs = Date.now() - queuedAtMs;
              if (queueWaitMs >= 50) recordDiagnosticEvent("apply_action:queue_wait", { peer: conn.peer, seq: message.seq, queue_wait_ms: queueWaitMs });
              return handleHostMessage(message);
            }).catch((err) => {
            emitSyncFailureNotice(
              "Sync failed",
              err instanceof Error ? err.message : String(err)
            );
            setStatus(`Lobby message failed: ${err}`, true);
          });
        });
        conn.on("close", () => {
          recordPeerState(conn.peer, "closed");
          if (hostConnectionRef.current !== conn) return;
          handleHostConnectionLost("Disconnected from lobby host.");
        });
        conn.on("error", (err) => {
          if (hostConnectionRef.current !== conn) return;
          const reason = formatPeerError(err, "Lobby connection failed");
          handleHostConnectionLost(reason);
        });
      };
      const scheduleReconnect = (reason) => {
        if (peerRef.current !== peer || peer.destroyed || reconnectTimer) return;
        reconnectAttempts += 1;
        const delay = Math.min(8000, 1000 * reconnectAttempts);
        setStatus(
          `${reason} Retrying signaling in ${Math.ceil(delay / 1000)}s...`,
          true
        );
        reconnectTimer = globalThis.setTimeout(() => {
          reconnectTimer = null;
          if (peerRef.current !== peer || peer.destroyed) return;
          try {
            peer.reconnect();
          } catch (err) {
            setStatus(formatPeerError(err, "Could not reconnect lobby signaling"), true);
            leaveLobby("");
          }
        }, delay);
      };

      peer.on("open", async (peerId) => {
        clearTimeout(peerOpenTimeout);
        clearReconnect();
        clearHostReconnect();
        const previousPeerId = multiplayerRef.current.localPeerId;
        const roomHostPeerId = isRelayId(peerId) ? String(peer.config?.host || "") : "";
        if (multiplayerRef.current.role === "host") {
          // Signaling returned for a seat that took over hosting.
          if (roomHostPeerId && roomHostPeerId !== peerId) { rejoinAsGuest(); return; }
          void servicesRef.current.syncWitnessStatus();
          setStatus(`Lobby signaling reconnected: ${peerId}`);
          return;
        }
        // The relay room, not the host, says whether this is a tournament.
        const roomTournamentId = String(peer.config?.tournamentId || "");
        let tournament = null;
        if (roomTournamentId) {
          try {
            const entry = await servicesRef.current.localTournamentCertificate(roomTournamentId);
            tournament = { tournamentId: roomTournamentId, tournamentName: entry.tournamentName, playerName: entry.playerName, witnessPublicKey: entry.witnessPublicKey };
          } catch (error) { setStatus(error.message, true); leaveLobby(""); return; }
        }
        updateMultiplayer((prev) => ({
          ...prev,
          localPeerId: peerId,
          // The room names its current host, which changes on host migration.
          ...(roomHostPeerId ? { hostPeerId: roomHostPeerId } : {}),
          ...(peer.config ? {
            format: peer.config.format,
            securityMode: tournament ? MULTIPLAYER_SECURITY_VERIFIED : MULTIPLAYER_SECURITY_TRUSTED,
            // The relay room, not the host, fixes the lobby's mode.
            lockedSecurityMode: tournament ? MULTIPLAYER_SECURITY_VERIFIED : MULTIPLAYER_SECURITY_TRUSTED,
            tournament,
            ...(tournament ? { localName: tournament.playerName } : {}),
          } : {}),
        }));
        if (previousPeerId === peerId && hostConnectionRef.current?.open
            && (!roomHostPeerId || hostConnectionRef.current.peer === roomHostPeerId)) {
          void servicesRef.current.syncWitnessStatus();
          setStatus(`Lobby signaling reconnected: ${peerId}`);
          return;
        }
        setStatus("Connecting to lobby host...");
        connectToHost();
      });
      const rejoinAsGuest = () => {
        if (peerRef.current !== peer) return;
        void joinLobby({ name, lobbyId, deckText, commanderText, resumeAsGuest: true });
      };
      peer.on?.("host", (hostPeerId) => {
        if (peerRef.current !== peer || !hostPeerId || hostPeerId === peer.id) return;
        const session = multiplayerRef.current;
        // Another seat hosts now. A seat that was hosting rejoins as a guest;
        // a guest moves its host connection.
        if (session.role === "host") { rejoinAsGuest(); return; }
        if (String(session.hostPeerId || "") === hostPeerId && hostConnectionRef.current?.peer === hostPeerId) return;
        updateMultiplayer((prev) => ({ ...prev, hostPeerId }));
        const staleConn = hostConnectionRef.current;
        if (staleConn) {
          hostConnectionRef.current = null;
          clearConnectionHeartbeat(connectionHeartbeatKey("host", staleConn.peer));
          try {
            staleConn.close();
          } catch (err) {
            void err;
          }
        }
        clearHostReconnect();
        setStatus("The match has a new host. Reconnecting...");
        connectToHost();
      });
      peer.on("connection", (conn) => {
        if (conn?.metadata?.channel === "peer-direct") {
          configurePeerConnection(conn);
          return;
        }
        if (multiplayerRef.current.role === "host") {
          configureHostConnection(conn);
          return;
        }
        try {
          conn.close();
        } catch (err) {
          void err;
        }
      });
      peer.on("error", (err) => {
        clearTimeout(peerOpenTimeout);
        if (saved && !isRelayId(lobbyId) && err?.type === 'unavailable-id' && resumeAttempt < 15) {
          setStatus('Waiting for the previous player connection to close...');
          globalThis.setTimeout(() => {
            if (peerRef.current !== peer) return;
            void joinLobby({ name, lobbyId, deckText, commanderText, resumeAttempt: resumeAttempt + 1 });
          }, 1000);
          return;
        }
        if (isRecoverablePeerError(err)) {
          scheduleReconnect(formatPeerError(err, "Lost lobby signaling"));
          return;
        }
        const errorMessage = formatPeerError(err, "Lobby error");
        if (String(err?.type || "").trim() === "peer-unavailable") {
          const reason = "Lobby host is not registered on the signaling server yet.";
          if (promoteLocalPlayerToHost(reason)) return;
          scheduleHostReconnect(reason);
          return;
        }
        setStatus(errorMessage, true);
        leaveLobby("");
      });
      peer.on("disconnected", () => {
        clearTimeout(peerOpenTimeout);
        scheduleReconnect(
          `Disconnected from the lobby signaling service (${peerServerLabelRef.current}).`
        );
      });
      peer.on("close", () => {
        clearTimeout(peerOpenTimeout);
        clearReconnect();
        clearHostReconnect();
      });
    },
    [
      createLobby,
      clearConnectionHeartbeat,
      configureHostConnection,
      configurePeerConnection,
      emitZiffleDiagnosticNotice,
      handleHostMessage,
      handleConnectionHeartbeatMessage,
      leaveLobby,
      markConnectionAlive,
      peerOptionsRef,
      promoteLocalPlayerToHost,
      setStatus,
      startConnectionHeartbeat,
      teardownPeer,
      updateMultiplayer,
    ]
  );


  return { sendLobbyChat, applyStateResync, broadcastLobbyState, broadcastRematchState, clearReconnectChallenge, configureHostConnection, configureIncomingConnection, configurePeerConnection, connectDirectPeer, createLobby, handleClientDisconnect, handleClientMessage, handleHostMessage, handlePeerDisconnect, handlePeerMessage, issueReconnectChallenge, joinLobby, promoteLocalPlayerToHost, publishLocalDeckUpdateForAssignedSeat, readyForRematch, reconnectChallengeMapKey, reportSyncFailure, requestResync, sendDirectPeerMessage, startHostedMatch, startRematch, startRematchFromState, startRematchSideboarding, startTrustedMatchFromPlayers, updateRematchDeck };
}
