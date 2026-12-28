import { acceptsSharedPolicy, validSharedPolicy } from "./shared-priority.js";
import { canonicalWireJson } from "./wire-json.js";

export function sameActionRef(left, right) {
  if (!left || !right) return false;
  return canonicalWireJson(left) === canonicalWireJson(right);
}

// Inspect the public origin without removing any selectors from the actual
// command. The engine still validates the complete reference and route shape.
export function castingMethodOrigin(method) {
  while (["exact_permission", "alternative_price"].includes(String(method?.kind || ""))) {
    method = method.origin;
  }
  return method;
}

export function findPriorityActionForCommand(decision, command) {
  if (!decision || decision.kind !== "priority" || command?.type !== "priority_action") {
    return null;
  }

  const actions = Array.isArray(decision.actions) ? decision.actions : [];
  if (command.action_ref) {
    const matched = actions.find((action) => sameActionRef(action?.action_ref, command.action_ref));
    if (matched) return matched;
    // A face-down cast (morph, megamorph, disguise) of a hidden card is
    // replayed on peers that hold only a placeholder: the card is never
    // opened, so their priority menu cannot list it. The command's public
    // cast kind lets the engine re-derive and validate the action itself.
    const ref = command.action_ref;
    const method = castingMethodOrigin(ref?.casting_method);
    if (
      String(ref?.kind || "") === "cast_spell"
      && ["face_down", "face_down_play_from"].includes(String(method?.kind || ""))
      && method?.face_down_kind
    ) {
      return {
        action_ref: ref,
        object_id: Number(ref.spell_id),
        kind: "cast_spell",
        synthetic_face_down_cast: true,
      };
    }
    return null;
  }

  if (command.action_index !== null && command.action_index !== undefined) {
    const actionIndex = Number(command.action_index);
    return actions.find((action) => Number(action?.index) === actionIndex) || null;
  }

  return null;
}

// A background-confirmed reference may be absent from the authoritative
// worker's deliberately incomplete menu. Submission still revalidates it there.
export function serializePriorityCommand(command, decision, stableIds = new Map()) {
  const action = findPriorityActionForCommand(decision, command);
  const deferred = decision?.kind === "priority" && decision.analysis_complete === false
    && isDecisionCommandCompatible(decision, command);
  const ref = action?.action_ref || (deferred ? command.action_ref : null);
  if (!ref) throw new Error("Priority action is no longer available");
  const source = ref.kind === "special_action" ? ref.action : ref;
  const rawId = action?.object_id ?? source?.land_id ?? source?.spell_id
    ?? source?.source ?? source?.creature_id ?? source?.card_id ?? source?.source_id;
  const objectId = rawId == null ? null : Number(rawId);
  const result = { type: "priority_action", action_ref: ref };
  if (Number.isSafeInteger(objectId) && objectId > 0) {
    result.object_id = objectId;
    const stableId = stableIds.get(objectId);
    if (stableId != null) result.object_stable_id = stableId;
  }
  return result;
}

export function priorityCommandForAction(action) {
  const command = {
    type: "priority_action",
    action_index: Number(action?.index),
  };
  if (action?.action_ref) {
    command.action_ref = action.action_ref;
  }
  return command;
}

// Seat controls permitted out of turn: cancelling one's own passing intention,
// and answering or ending a loop shortcut (CR 732.2b). The command names its
// seat; the signed actor must match it, which every receiver checks again.
const SEAT_CONTROL_COMMANDS = new Set(["set_priority_policy", "cancel_priority_yield", "respond_loop_shortcut", "step_loop_shortcut", "cancel_loop_shortcut"]);

export function isSeatControlCommand(command) {
  return SEAT_CONTROL_COMMANDS.has(command?.type);
}

export function isOwnPassCancellation(command, actor) {
  return isSeatControlCommand(command) && Number.isInteger(command.player)
    && command.player >= 0 && command.player <= 255 && actor != null
    && command.player === Number(actor)
    && command.priority_policy === undefined
    && (command.type !== "set_priority_policy" || validSharedPolicy(command.policy))
    && (command.type !== "respond_loop_shortcut"
      || (Number.isInteger(command.iterations) && command.iterations >= 0
        && (command.interrupt_at == null || (Number.isInteger(command.interrupt_at)
          && command.interrupt_at >= 1 && command.interrupt_at <= command.iterations))));
}

const PREGAME_MENU_KINDS = new Set(["keep_opening_hand", "take_mulligan", "continue_pregame", "begin_game"]);

// Opponents are not shown "begin the game with ..." actions, because even their
// number describes a hidden hand. Using one is still legal: the engine checks
// the pregame step, the source card and the ability itself.
function isHiddenPregameAction(decision, command) {
  return command.action_ref?.kind === "use_pregame_action"
    && (decision.actions || []).some(action =>
      PREGAME_MENU_KINDS.has(action?.action_ref?.kind || action?.kind));
}

export function isDecisionCommandCompatible(decision, command) {
  if (!command) return false;
  if (command.priority_policy !== undefined
    && (!acceptsSharedPolicy(command) || !validSharedPolicy(command.priority_policy))) return false;
  if (isSeatControlCommand(command)) return isOwnPassCancellation(command, command.player);
  if (command.type === "cancel_decision") return true;
  if (command.type === "forfeit_player") {
    // Forfeiting a seat is independent of the current engine decision.
    // The multiplayer receive gates validate the signer and target player.
    return command.player !== null && command.player !== undefined;
  }
  if (!decision) return false;

  switch (decision.kind) {
    case "priority":
      // CR 732.2a: the priority holder proposes a loop shortcut.
      if (command.type === "propose_loop_shortcut") return Array.isArray(command.steps)
        && command.steps.length > 0 && Number.isInteger(command.iterations) && command.iterations > 0;
      if (command.type === "priority_yield") return ["stack", "phases"].includes(command.mode)
        && Array.isArray(command.stops)
        && (decision.actions || []).some(action => action.kind === "pass_priority"
          && (!action.label || action.label === "Pass priority"));
      if (!command.action_ref && ["open_exiled_card_for_play", "cast_exiled_card_face_down"].includes(
        findPriorityActionForCommand(decision, command)?.action_ref?.kind)) return false;
      // A deferred menu is incomplete, not a list of every legal action.
      // Structured refs are re-derived and checked against the live game by
      // the engine's priority resolver. Index-only commands cannot use this
      // path because their meaning depends on the completed menu.
      return command.type === "priority_action" && (
        Boolean(findPriorityActionForCommand(decision, command))
        || isHiddenPregameAction(decision, command)
        || (decision.analysis_complete === false && [
          "play_land", "cast_spell", "open_exiled_card_for_play", "cast_exiled_card_face_down", "activate_ability", "activate_mana_ability",
          "turn_face_up", "special_action", "untap_land",
        ].includes(command.action_ref?.kind))
      );
    case "targets":
      return command.type === "select_targets";
    case "select_options":
    case "modes":
    case "hybrid_choice":
    case "colors":
      return command.type === "select_options";
    case "select_counters":
      return command.type === "select_counters" || command.type === "select_options";
    case "select_objects":
      return command.type === "select_objects";
    case "number":
      return command.type === "number_choice";
    case "text_input":
      return command.type === "text_choice";
    case "mana_payment":
      return command.type === "mana_payment";
    case "attackers":
      return command.type === "declare_attackers";
    case "blockers":
      return command.type === "declare_blockers";
    default:
      return false;
  }
}

export function describeDecisionCommandMismatch(decision, command) {
  const commandType = command?.type ? String(command.type) : "unknown";
  const decisionKind = decision?.kind ? String(decision.kind) : "none";
  return `Synced command ${commandType} does not match pending ${decisionKind} decision`;
}

function normalizeMultiplayerTarget(target) {
  if (!target || typeof target !== "object") return target;
  if (target.kind === "player") {
    return {
      kind: "player",
      player: Number(target.player),
    };
  }
  if (target.kind === "object") {
    return {
      kind: "object",
      object: Number(target.object),
    };
  }
  return target;
}

function normalizeAttackTargetInput(target, declaration = null) {
  if (target && typeof target === "object") {
    if (target.kind === "player") {
      return {
        kind: "player",
        player: Number(target.player),
      };
    }
    if (target.kind === "planeswalker") {
      return {
        kind: "planeswalker",
        object: Number(target.object),
      };
    }
  }

  if (declaration && typeof declaration === "object") {
    if (declaration.target_player != null) {
      return {
        kind: "player",
        player: Number(declaration.target_player),
      };
    }
    if (declaration.target_battlefield != null) {
      return {
        kind: "planeswalker",
        object: Number(declaration.target_battlefield),
      };
    }
  }

  return null;
}

function normalizeAttackerDeclaration(declaration) {
  if (!declaration || typeof declaration !== "object") return declaration;

  const target = normalizeAttackTargetInput(declaration.target, declaration);
  return {
    creature: Number(declaration.creature ?? declaration.attacker),
    target,
  };
}

function normalizeBlockerDeclaration(declaration) {
  if (!declaration || typeof declaration !== "object") return declaration;

  return {
    blocker: Number(declaration.blocker),
    blocking: Number(declaration.blocking ?? declaration.attacker),
  };
}

export function normalizeSelectObjectHiddenRef(hiddenRef) {
  if (!hiddenRef || typeof hiddenRef !== "object") return null;
  const normalized = {};
  const owner = Number(hiddenRef.owner);
  if (Number.isSafeInteger(owner) && owner >= 0) normalized.owner = owner;
  const zone = String(hiddenRef.zone || "").trim();
  if (zone) normalized.zone = zone;
  const publicSlot = Number(hiddenRef.public_slot ?? hiddenRef.publicSlot);
  const publicCommitment = String(
    hiddenRef.public_commitment ?? hiddenRef.publicCommitment ?? ""
  ).trim();
  const hasPublicIdentity =
    Number.isSafeInteger(publicSlot) && publicSlot >= 0
    || Boolean(publicCommitment);
  const slot = Number(hiddenRef.slot);
  const commitment = String(hiddenRef.commitment || "").trim();
  const hasPrivateIdentity =
    Number.isSafeInteger(slot) && slot >= 0
    || Boolean(commitment);
  const usePublicLibraryIdentity = zone === "library" && hasPublicIdentity;
  if (usePublicLibraryIdentity) {
    if (Number.isSafeInteger(publicSlot) && publicSlot >= 0) normalized.public_slot = publicSlot;
    if (publicCommitment) normalized.public_commitment = publicCommitment;
  } else {
    if (Number.isSafeInteger(slot) && slot >= 0) {
      normalized.slot = slot;
    } else if (publicCommitment.startsWith("ziffle:") && Number.isSafeInteger(publicSlot) && publicSlot >= 0) {
      normalized.slot = publicSlot;
    }
    if (commitment) {
      normalized.commitment = commitment;
    } else if (publicCommitment.startsWith("ziffle:")) {
      normalized.commitment = publicCommitment;
    }
    if (!hasPrivateIdentity && !publicCommitment.startsWith("ziffle:")) {
      if (Number.isSafeInteger(publicSlot) && publicSlot >= 0) normalized.public_slot = publicSlot;
      if (publicCommitment) normalized.public_commitment = publicCommitment;
    }
  }
  return Object.keys(normalized).length > 0 ? normalized : null;
}

export function selectObjectCandidateForId(decision, objectId) {
  if (!decision || String(decision.kind || "") !== "select_objects") return null;
  const selected = String(objectId);
  return (decision.candidates || []).find((candidate) =>
    String(candidate?.id) === selected
  ) || null;
}

export function selectObjectCandidateIdentity(decision, candidate) {
  return String(
    candidate?.selection_identity
    ?? candidate?.selectionIdentity
    ?? decision?.selection_identity
    ?? decision?.selectionIdentity
    ?? "object_id"
  );
}

export function selectObjectCandidateRevealPolicy(decision, candidate) {
  return String(
    candidate?.reveal_policy
    ?? candidate?.revealPolicy
    ?? decision?.reveal_policy
    ?? decision?.revealPolicy
    ?? "none"
  );
}

export function selectObjectSyncMetadataForCommand(command, stateOrDecision) {
  const decision = stateOrDecision?.kind === "select_objects"
    ? stateOrDecision
    : stateOrDecision?.decision;
  const objectIds = Array.isArray(command?.object_ids) ? command.object_ids : [];
  if (!decision || String(decision.kind || "") !== "select_objects" || objectIds.length === 0) {
    return { stableIds: [], hiddenRefs: [] };
  }
  const stableIds = [];
  const hiddenRefs = [];
  for (const objectId of objectIds) {
    const candidate = selectObjectCandidateForId(decision, objectId);
    const identity = selectObjectCandidateIdentity(decision, candidate);
    const stableId = Number(candidate?.stable_id ?? candidate?.stableId);
    stableIds.push(
      identity === "stable_id" && Number.isSafeInteger(stableId) && stableId > 0
        ? stableId
        : null
    );
    hiddenRefs.push(
      identity === "hidden_reference"
        ? normalizeSelectObjectHiddenRef(candidate?.hidden_ref ?? candidate?.hiddenRef)
        : null
    );
  }
  return { stableIds, hiddenRefs };
}

export function resolveSyncedCommand(command) {
  const resolved = resolveCommandBody(command);
  return command?.priority_policy === undefined ? resolved
    : { ...resolved, priority_policy: command.priority_policy };
}

function resolveCommandBody(command) {
  if (!command || typeof command !== "object") return command;

  if (command.type === "priority_action" && command.action_ref) {
    const syncedCommand = {
      type: "priority_action",
      action_ref: command.action_ref,
    };
    if (command.object_id != null || command.objectId != null) {
      syncedCommand.object_id = Number(command.object_id ?? command.objectId);
    }
    if (command.object_stable_id != null || command.objectStableId != null) {
      const stableId = Number(command.object_stable_id ?? command.objectStableId);
      if (Number.isSafeInteger(stableId) && stableId > 0) {
        syncedCommand.object_stable_id = stableId;
      }
    }
    const rawHiddenRef = command.object_hidden_ref ?? command.objectHiddenRef;
    // Opaque commands must reach the paired-identity checker unchanged. The
    // legacy normalizer may complete partial fields or discard a supplied pair.
    const hiddenRef = ["open_exiled_card_for_play", "cast_exiled_card_face_down"].includes(command.action_ref?.kind)
      ? rawHiddenRef : normalizeSelectObjectHiddenRef(rawHiddenRef);
    if (hiddenRef) {
      syncedCommand.object_hidden_ref = hiddenRef;
    }
    return syncedCommand;
  }

  if (command.type === "priority_action" && command.action_index != null) {
    return {
      type: "priority_action",
      action_index: Number(command.action_index),
    };
  }

  if (command.type === "select_counters" && Array.isArray(command.allocations)) {
    return {
      type: "select_counters",
      allocations: command.allocations.map(({ index, count }) => {
        if (!Number.isSafeInteger(index) || index < 0 || !Number.isInteger(count) || count < 0 || count > 4294967295) {
          throw new Error("Invalid counter allocation quantity or index");
        }
        return { index, count };
      }),
    };
  }

  if (command.type === "select_options" && Array.isArray(command.option_indices)) {
    return {
      type: "select_options",
      option_indices: command.option_indices.map((optionIndex) => Number(optionIndex)),
    };
  }

  if (command.type === "mana_payment" && command.response) {
    return {
      type: "mana_payment",
      response: {
        ...command.response,
        plan_id: command.response.plan_id == null ? undefined : String(command.response.plan_id),
        request_hash: command.response.request_hash == null ? undefined : String(command.response.request_hash),
        required_source_ids: (command.response.required_source_ids || []).map(String),
        excluded_source_ids: (command.response.excluded_source_ids || []).map(String),
        preserved_source_ids: (command.response.preserved_source_ids || []).map(String),
      },
    };
  }

  if (command.type === "select_objects" && Array.isArray(command.object_ids)) {
    const syncedCommand = {
      type: "select_objects",
      object_ids: command.object_ids.map((objectId) => Number(objectId)),
    };
    const stableIds = Array.isArray(command.object_stable_ids)
      ? command.object_stable_ids
      : Array.isArray(command.objectStableIds)
        ? command.objectStableIds
        : [];
    if (stableIds.length > 0) {
      syncedCommand.object_stable_ids = stableIds.map((stableId) => {
        const normalized = Number(stableId);
        return Number.isSafeInteger(normalized) && normalized > 0 ? normalized : null;
      });
    }
    const hiddenRefs = Array.isArray(command.object_hidden_refs)
      ? command.object_hidden_refs
      : Array.isArray(command.objectHiddenRefs)
        ? command.objectHiddenRefs
        : [];
    if (hiddenRefs.length > 0) {
      syncedCommand.object_hidden_refs = hiddenRefs.map(normalizeSelectObjectHiddenRef);
    }
    return syncedCommand;
  }

  if (command.type === "select_targets" && Array.isArray(command.targets)) {
    return {
      type: "select_targets",
      targets: command.targets.map(normalizeMultiplayerTarget),
    };
  }

  if (command.type === "number_choice") {
    return {
      type: "number_choice",
      value: Number(command.value),
    };
  }

  if (command.type === "text_choice") {
    return {
      type: "text_choice",
      value: String(command.value ?? ""),
    };
  }

  if (command.type === "declare_attackers" && Array.isArray(command.declarations)) {
    return {
      type: "declare_attackers",
      declarations: command.declarations.map(normalizeAttackerDeclaration),
    };
  }

  if (command.type === "declare_blockers" && Array.isArray(command.declarations)) {
    return {
      type: "declare_blockers",
      declarations: command.declarations.map(normalizeBlockerDeclaration),
    };
  }

  if (command.type === "cancel_decision") {
    return { type: "cancel_decision" };
  }

  if (command.type === "forfeit_player") {
    return {
      type: "forfeit_player",
      player: Number(command.player),
      reason: String(command.reason || "forfeit"),
      timeout_ms: command.timeout_ms == null ? undefined : Number(command.timeout_ms),
      deadline_started_at_ms: command.deadline_started_at_ms == null
        ? undefined
        : Number(command.deadline_started_at_ms),
      deadline_at_ms: command.deadline_at_ms == null ? undefined : Number(command.deadline_at_ms),
      claimed_at_ms: command.claimed_at_ms == null ? undefined : Number(command.claimed_at_ms),
      basis_sequence: command.basis_sequence == null ? undefined : Number(command.basis_sequence),
      match_clock_hash: command.match_clock_hash == null
        ? undefined
        : String(command.match_clock_hash),
      remaining_ms: command.remaining_ms == null ? undefined : Number(command.remaining_ms),
      disconnected_peer_id: command.disconnected_peer_id == null
        ? undefined
        : String(command.disconnected_peer_id),
      disconnect_timeout_ms: command.disconnect_timeout_ms == null
        ? undefined
        : Number(command.disconnect_timeout_ms),
      disconnected_at_ms: command.disconnected_at_ms == null
        ? undefined
        : Number(command.disconnected_at_ms),
      auto_forfeit_at_ms: command.auto_forfeit_at_ms == null
        ? undefined
        : Number(command.auto_forfeit_at_ms),
      disconnect_certificate: command.disconnect_certificate ?? command.disconnectCertificate,
      protocol_timeout_certificate: command.protocol_timeout_certificate
        ?? command.protocolTimeoutCertificate,
      timeout_certificate: command.timeout_certificate ?? command.timeoutCertificate,
    };
  }

  return command;
}
