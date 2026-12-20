import PriorityShortcutHint from "@/components/decisions/PriorityShortcutHint";
import useUiText from "@/i18n/useUiText";
import { useState, useEffect, useCallback, useRef, useMemo } from "react";
import { useGame } from "@/context/GameContext";
import { useCombatArrowControls } from "@/context/useCombatArrows";
import { ATTACKER_COLOR } from "@/lib/combat-arrows";
import { getCardRect, centerOf } from "@/hooks/useCardPositions";
import { buildObjectControllerById } from "@/lib/decision-object-meta";
import { useDecisionButtonAccent } from "@/lib/decision-button-style";
import { decisionOptionAccentVars, getPlayerAccent } from "@/lib/player-colors";
import useDeclareAttackersButtonTransition from "@/hooks/useDeclareAttackersButtonTransition";
import { Button } from "@/components/ui/button";
import PeerWaitPopover, { PeerWaitButtonContent } from "@/components/decisions/PeerWaitPopover";
import useDeferredPeerWait from "@/hooks/useDeferredPeerWait";
import { ScrollArea } from "@/components/ui/scroll-area";
import { cn } from "@/lib/utils";


function attackerSubmitLabel(count) {
  if (count === 0) return "Declare no attackers";
  return `Declare ${count} attacker${count === 1 ? "" : "s"}`;
}

function focusTargetPlayer(playerId) {
  if (!Number.isFinite(Number(playerId))) return;
  window.dispatchEvent(
    new CustomEvent("ironsmith:focus-player-target", {
      detail: { player: Number(playerId) },
    })
  );
}

function decodeAttackTargetChoice(choice) {
  if (choice && typeof choice === "object") {
    if ("Player" in choice) return { kind: "player", player: Number(choice.Player) };
    if ("Planeswalker" in choice) return { kind: "planeswalker", object: Number(choice.Planeswalker) };
    if ("Battle" in choice) return { kind: "battle", object: Number(choice.Battle) };
    if (choice.kind === "player") return { kind: "player", player: Number(choice.player) };
    if (choice.kind === "planeswalker" || choice.kind === "battle") return { kind: choice.kind, object: Number(choice.object) };
  }
  return { kind: "player", player: Number(choice) };
}

function battlefieldObjectName(players, objectId) {
  for (const player of players || []) {
    for (const card of player?.battlefield || []) {
      const ids = [card?.id, ...(card?.member_ids || [])].map(Number);
      if (ids.includes(Number(objectId)) && card?.name) return card.name;
    }
  }
  return null;
}

function attackTargetLabel(target, players) {
  if (target.kind === "player") {
    const p = players.find((pl) => Number(pl.id ?? pl.index) === target.player);
    return p ? p.name : `Player ${target.player}`;
  }
  return battlefieldObjectName(players, target.object)
    || (target.kind === "battle" ? `Battle ${target.object}` : `Planeswalker ${target.object}`);
}

function attackTargetKey(target) {
  if (!target) return null;
  return target.kind === "player" ? `player:${Number(target.player)}` : `${target.kind}:${Number(target.object)}`;
}

function attackTargetsEqual(left, right) {
  if (!left || !right) return false;
  if (left.kind !== right.kind) return false;
  if (left.kind === "player") return Number(left.player) === Number(right.player);
  return Number(left.object) === Number(right.object);
}

/**
 * Given a drop point, try to resolve it to a valid attack target.
 * Checks the attacked permanent (exact card hit) first, then opponent zone (anywhere), then player target.
 */
function resolveDropTarget(x, y, validTargets) {
  const el = document.elementFromPoint(x, y);
  if (!el) return null;

  // Check for a planeswalker or battle at the drop point.
  const cardEl = el.closest(".game-card[data-object-id]");
  if (cardEl) {
    const objId = Number(cardEl.dataset.objectId);
    for (const t of validTargets) {
      const decoded = decodeAttackTargetChoice(t);
      if (decoded.object != null && decoded.object === objId) return decoded;
    }
  }

  // Check opponent zone (anywhere on their area)
  const opponentZone = el.closest("[data-opponent-zone]");
  if (opponentZone) {
    const playerIdx = Number(opponentZone.dataset.opponentZone);
    for (const t of validTargets) {
      const decoded = decodeAttackTargetChoice(t);
      if (decoded.kind === "player" && decoded.player === playerIdx) return decoded;
    }
  }

  // Legacy: Check player target (life total / name)
  const playerEl = el.closest("[data-player-target]");
  if (playerEl) {
    const playerCandidates = [
      Number(playerEl.dataset.playerTargetName),
      Number(playerEl.dataset.playerTarget),
    ].filter((value) => Number.isFinite(value));
    for (const t of validTargets) {
      const decoded = decodeAttackTargetChoice(t);
      if (decoded.kind === "player" && playerCandidates.includes(decoded.player)) return decoded;
    }
  }

  return null;
}

export default function AttackersDecision({
  decision,
  canAct,
  compact = false,
  onCompactActionChange = null,
}) {
  const ui = useUiText();
  const { dispatch, state, multiplayer, playerAccentOverrides } = useGame();
  const { updateArrows, clearArrows, startDragArrow, updateDragArrow, endDragArrow, setCombatMode } = useCombatArrowControls();
  const options = useMemo(() => decision.attacker_options || [], [decision.attacker_options]);
  const players = useMemo(() => state?.players || [], [state?.players]);
  const objectControllerById = useMemo(() => buildObjectControllerById(state), [state]);
  const optionsRef = useRef(options);
  const attackButtonTransition = useDeclareAttackersButtonTransition(decision);
  const { style: decisionButtonStyle, isLocal: localDecisionButton } =
    useDecisionButtonAccent(state, decision, playerAccentOverrides);
  const rawPeerWait = multiplayer?.peerWait || null;
  const peerWait = useDeferredPeerWait(rawPeerWait);
  const peerWaiting = Boolean(peerWait);
  const peerWaitLocked = Boolean(rawPeerWait);

  const [declarations, setDeclarations] = useState(() => {
    const initial = [];
    for (const opt of options) {
      if (opt.must_attack) {
        const target = (opt.valid_targets || [])[0];
        if (target) {
          initial.push({
            creature: Number(opt.creature),
            target: decodeAttackTargetChoice(target),
          });
        }
      }
    }
    return initial;
  });

  // Selected attacker awaiting target click (for multi-target creatures)
  const [selectedAttackerId, setSelectedAttackerId] = useState(null);
  const selectedAttackerRef = useRef(null);
  const declarationsRef = useRef(declarations);

  useEffect(() => {
    optionsRef.current = options;
  }, [options]);

  useEffect(() => {
    selectedAttackerRef.current = selectedAttackerId;
  }, [selectedAttackerId]);

  useEffect(() => {
    declarationsRef.current = declarations;
  }, [declarations]);

  const getDeclaration = (creatureId) =>
    declarations.find((d) => d.creature === Number(creatureId));

  const isAttacking = (creatureId) =>
    declarations.some((d) => d.creature === Number(creatureId));

  const toggleAttacker = useCallback((opt) => {
    const creatureId = Number(opt.creature);
    const currentDeclarations = declarationsRef.current || [];

    if (currentDeclarations.some((d) => d.creature === creatureId)) {
      setDeclarations((prev) => prev.filter((d) => d.creature !== creatureId));
      setSelectedAttackerId(null);
    } else if (selectedAttackerRef.current === creatureId) {
      // Already selected for targeting — deselect
      setSelectedAttackerId(null);
    } else if (opt.valid_targets?.length === 1) {
      const target = decodeAttackTargetChoice(opt.valid_targets[0]);
      setDeclarations((prev) => [...prev.filter((d) => d.creature !== creatureId), { creature: creatureId, target }]);
      if (target.kind === "player") focusTargetPlayer(target.player);
      setSelectedAttackerId(null);
    } else if (!opt.valid_targets?.length) {
      return;
    } else {
      // Select this creature — arrow will follow mouse via useEffect below
      setSelectedAttackerId(creatureId);
    }
  }, []);

  const commitTargetSelection = useCallback((creatureId, decodedTarget) => {
    creatureId = Number(creatureId);
    setDeclarations((prev) => [
      ...prev.filter((d) => d.creature !== creatureId),
      { creature: creatureId, target: decodedTarget },
    ]);
    if (decodedTarget?.kind === "player") {
      focusTargetPlayer(decodedTarget.player);
    }
    setSelectedAttackerId(null);
  }, []);

  const selectTarget = useCallback((creatureId, target) => {
    commitTargetSelection(creatureId, decodeAttackTargetChoice(target));
  }, [commitTargetSelection]);

  // When selectedAttackerId is set, start a drag arrow from the creature
  // and track mouse movement so the arrow follows the cursor
  useEffect(() => {
    if (selectedAttackerId == null) {
      endDragArrow();
      return;
    }

    const rect = getCardRect(selectedAttackerId);
    if (rect) {
      const center = centerOf(rect);
      startDragArrow(selectedAttackerId, center.x, center.y, ATTACKER_COLOR);
    }

    const onPointerMove = (e) => {
      updateDragArrow(e.clientX, e.clientY);
    };
    document.addEventListener("pointermove", onPointerMove, { passive: true });
    return () => {
      document.removeEventListener("pointermove", onPointerMove);
    };
  }, [selectedAttackerId, startDragArrow, updateDragArrow, endDragArrow]);

  const handleTargetCardClick = useCallback((targetId) => {
    const attackerId = selectedAttackerRef.current;
    if (attackerId == null) return false;
    const opt = (optionsRef.current || []).find((entry) => Number(entry.creature) === Number(attackerId));
    if (!opt) return false;

    for (const target of opt.valid_targets || []) {
      const decoded = decodeAttackTargetChoice(target);
      if (decoded.object != null && Number(decoded.object) === Number(targetId)) {
        selectTarget(attackerId, target);
        return true;
      }
    }

    return false;
  }, [selectTarget]);

  // Handle target area click from opponent zone
  const handleTargetAreaClick = useCallback((playerIdx, objectId) => {
    const selId = selectedAttackerRef.current;
    if (selId == null) return;
    const opt = (optionsRef.current || []).find((o) => Number(o.creature) === selId);
    if (!opt) return;
    const validTargets = opt.valid_targets || [];

    // A click on an attackable permanent takes precedence over its player area.
    if (objectId != null) {
      for (const t of validTargets) {
        const decoded = decodeAttackTargetChoice(t);
        if (decoded.object != null && decoded.object === objectId) {
          selectTarget(selId, t);
          return;
        }
      }
    }

    // Fall back to player target
    for (const t of validTargets) {
      const decoded = decodeAttackTargetChoice(t);
      if (decoded.kind === "player" && decoded.player === playerIdx) {
        selectTarget(selId, t);
        return;
      }
    }
  }, [selectTarget]);

  // Handle drop from battlefield drag
  const handleDrop = useCallback((fromId, x, y) => {
    const opt = (optionsRef.current || []).find((o) => Number(o.creature) === Number(fromId));
    if (!opt) return;

    const validTargets = opt.valid_targets || [];
    if (validTargets.length === 0) return;

    // If only one target, declare immediately on any drag release
    if (validTargets.length === 1) {
      const creatureId = Number(fromId);
      const decodedTarget = decodeAttackTargetChoice(validTargets[0]);
      setDeclarations((prev) => (
        prev.some((d) => d.creature === creatureId)
          ? prev
          : [...prev, { creature: creatureId, target: decodedTarget }]
      ));
      if (decodedTarget.kind === "player") {
        focusTargetPlayer(decodedTarget.player);
      }
      return;
    }

    // Multiple targets — resolve drop position
    const target = resolveDropTarget(x, y, validTargets);
    if (target) {
      commitTargetSelection(Number(fromId), target);
    }
  }, [commitTargetSelection]);

  // Piles of interchangeable attackers are edited by count, per target.
  const perspective = state?.perspective;
  const stackTargets = useCallback((ids) => {
    const first = options.find((entry) => Number(entry.creature) === Number(ids[0]));
    if (!first) return [];
    const idSet = new Set(ids.map(Number));
    const current = declarations;
    return (first.valid_targets || []).map((choice) => {
      const target = decodeAttackTargetChoice(choice);
      const key = attackTargetKey(target);
      const controllerId = target.kind === "player"
        ? target.player
        : objectControllerById.get(String(target.object));
      return {
        key,
        target,
        kind: target.kind,
        label: attackTargetLabel(target, players),
        accent: getPlayerAccent(players, controllerId ?? perspective, perspective, playerAccentOverrides),
        count: current.filter((d) => idSet.has(d.creature) && attackTargetKey(d.target) === key).length,
        minimum: current.filter((d) => idSet.has(d.creature) && attackTargetKey(d.target) === key
          && options.some((entry) => Number(entry.creature) === d.creature && entry.must_attack)).length,
      };
    });
  }, [declarations, options, objectControllerById, perspective, players, playerAccentOverrides]);

  const adjustStack = useCallback((ids, key, delta) => {
    const stackIds = ids.map(Number);
    const optionById = new Map((optionsRef.current || []).map((entry) => [Number(entry.creature), entry]));
    const targetFor = (id) => (optionById.get(id)?.valid_targets || [])
      .map(decodeAttackTargetChoice)
      .find((target) => attackTargetKey(target) === key);
    const target = targetFor(stackIds[0]);
    if (!target) return;
    setDeclarations((prev) => {
      if (delta > 0) {
        const free = stackIds.filter((id) => !prev.some((d) => d.creature === id) && targetFor(id));
        const added = free.slice(0, delta);
        if (!added.length) return prev;
        return [...prev, ...added.map((id) => ({ creature: id, target: targetFor(id) }))];
      }
      const removable = stackIds.filter((id) => !optionById.get(id)?.must_attack
        && prev.some((d) => d.creature === id && attackTargetKey(d.target) === key));
      const removed = new Set(removable.slice(Math.max(0, removable.length + delta)));
      return removed.size ? prev.filter((d) => !removed.has(d.creature)) : prev;
    });
    if (delta > 0 && target.kind === "player") focusTargetPlayer(target.player);
    setSelectedAttackerId(null);
  }, []);

  // Clicking a pile sends one more copy at its current target; once every
  // copy attacks, a click takes the optional ones back.
  const clickStack = useCallback((ids, key) => {
    const idSet = new Set(ids.map(Number));
    const assigned = (declarationsRef.current || []).filter((d) => idSet.has(d.creature)).length;
    if (assigned < idSet.size) {
      adjustStack(ids, key, 1);
      return;
    }
    const mustAttack = new Set((optionsRef.current || []).filter((entry) => entry.must_attack).map((entry) => Number(entry.creature)));
    setDeclarations((prev) => prev.filter((d) => !idSet.has(d.creature) || mustAttack.has(d.creature)));
    setSelectedAttackerId(null);
  }, [adjustStack]);

  // Dragging from a pile sends one more copy wherever it is released, and
  // returns that target so the pile's stepper follows it.
  const dropStack = useCallback((ids, x, y) => {
    const first = (optionsRef.current || []).find((entry) => Number(entry.creature) === Number(ids[0]));
    const validTargets = first?.valid_targets || [];
    const target = validTargets.length === 1
      ? decodeAttackTargetChoice(validTargets[0])
      : resolveDropTarget(x, y, validTargets);
    if (!target) return null;
    const key = attackTargetKey(target);
    adjustStack(ids, key, 1);
    return key;
  }, [adjustStack]);

  const combatOptionsKey = options
    .map((o) => {
      const targets = (o.valid_targets || [])
        .map((t) => JSON.stringify(t))
        .join(",");
      return `${Number(o.creature)}:${o.must_attack ? 1 : 0}:${targets}`;
    })
    .join("|");

  // Register combat mode for battlefield interaction
  useEffect(() => {
    if (!canAct) {
      setCombatMode(null);
      return;
    }
    const currentOptions = optionsRef.current || [];
    const candidateIds = new Set(currentOptions.map((o) => Number(o.creature)));
    const validTargetObjectsByAttacker = {};
    const validTargetPlayersByAttacker = {};
    for (const opt of currentOptions) {
      const creatureId = Number(opt.creature);
      const objectTargets = new Set();
      const playerTargets = new Set();
      for (const target of opt.valid_targets || []) {
        const decoded = decodeAttackTargetChoice(target);
        if (decoded.object != null && Number.isFinite(decoded.object)) {
          objectTargets.add(Number(decoded.object));
        } else if (decoded.kind === "player" && Number.isFinite(decoded.player)) {
          playerTargets.add(Number(decoded.player));
        }
      }
      validTargetObjectsByAttacker[creatureId] = objectTargets;
      validTargetPlayersByAttacker[creatureId] = playerTargets;
    }
    const activeAttackerId = selectedAttackerId != null ? Number(selectedAttackerId) : null;
    const validTargetObjects = (
      activeAttackerId != null
        ? (validTargetObjectsByAttacker[activeAttackerId] || new Set())
        : new Set()
    );
    const validTargetPlayers = (
      activeAttackerId != null
        ? (validTargetPlayersByAttacker[activeAttackerId] || new Set())
        : new Set()
    );
    setCombatMode({
      mode: "attackers",
      candidates: candidateIds,
      validTargetObjectsByAttacker,
      validTargetPlayersByAttacker,
      validTargetObjects,
      validTargetPlayers,
      color: ATTACKER_COLOR,
      selectedAttacker: selectedAttackerId,
      onDrop: handleDrop,
      onClick: (creatureId) => {
        const opt = (optionsRef.current || []).find((o) => Number(o.creature) === Number(creatureId));
        if (opt) toggleAttacker(opt);
      },
      onTargetCardClick: handleTargetCardClick,
      onTargetAreaClick: handleTargetAreaClick,
      // Declarations ride along so piles re-read their counts.
      declarations,
      stackTargets,
      adjustStack,
      onStackClick: clickStack,
      onStackDrop: dropStack,
    });
    return () => setCombatMode(null);
  }, [canAct, combatOptionsKey, declarations, handleDrop, handleTargetCardClick, selectedAttackerId, handleTargetAreaClick, setCombatMode, toggleAttacker, stackTargets, adjustStack, clickStack, dropStack]);

  // Update combat arrows when declarations change
  useEffect(() => {
    const arrowData = declarations.map((d) => ({
      fromId: d.creature,
      toId: d.target.object ?? null,
      toPlayerId: d.target.kind === "player" ? d.target.player : null,
      toFallbackPlayerId: d.target.object != null
        ? objectControllerById.get(String(d.target.object)) ?? null
        : null,
      color: ATTACKER_COLOR,
      key: `atk-${d.creature}`,
    }));
    updateArrows(arrowData);
  }, [declarations, objectControllerById, updateArrows]);

  useEffect(() => clearArrows, [clearArrows]);

  useEffect(() => {
    if (typeof onCompactActionChange !== "function") return;
    if (!compact) {
      onCompactActionChange(null);
      return;
    }

    onCompactActionChange({
      label: attackerSubmitLabel(declarations.length),
      disabled: !canAct || attackButtonTransition.locked,
      onSubmit: () =>
        dispatch(
          { type: "declare_attackers", declarations },
          `Declared ${declarations.length} attacker(s)`
        ),
    });
  }, [attackButtonTransition.locked, canAct, compact, declarations, dispatch, onCompactActionChange]);

  if (compact) {
    return null;
  }

  return (
    <div className="flex h-full min-h-0 w-full flex-col gap-2 overflow-x-hidden">
      <ScrollArea className="flex-1 min-h-0 w-full overflow-x-hidden">
        <div className="flex flex-col gap-2 pr-1 overflow-x-hidden">
          <div className="px-0.5 text-[13px] font-bold uppercase tracking-wider text-[#d8c18c]">{ui("Declare attackers")}</div>
          {options.map((opt) => {
            const creatureId = Number(opt.creature);
            const attacking = isAttacking(creatureId);
            const name = opt.creature_name || opt.name || `Creature ${creatureId}`;
            const decl = getDeclaration(creatureId);
            const validTargets = opt.valid_targets || [];
            const isSelected = selectedAttackerId === creatureId;
            const creatureAccent = getPlayerAccent(
              players,
              objectControllerById.get(String(creatureId)) ?? state?.perspective,
              state?.perspective,
              playerAccentOverrides,
            );

            return (
              <div
                key={creatureId}
                className={cn(
                  "min-w-0 rounded-none px-2 py-1.5 border-l-[3px] border-[rgba(122,97,67,0.72)] bg-[rgba(31,25,21,0.35)]",
                  attacking && "border-[rgba(176,151,104,0.86)] bg-[rgba(56,42,24,0.48)]",
                  isSelected && "border-[rgba(158,92,74,0.86)] bg-[rgba(60,28,24,0.5)] shadow-[inset_0_0_0_1px_rgba(196,128,108,0.2)]"
                )}
              >
                <Button
                  variant="ghost"
                  size="sm"
                  className={cn(
                    "decision-option-row h-auto min-h-10 w-full min-w-0 overflow-hidden justify-start rounded-none border px-3 py-2 text-left text-[15px] font-semibold leading-snug whitespace-normal",
                    "border-[rgba(128,107,78,0.48)] bg-[linear-gradient(180deg,rgba(58,50,43,0.94),rgba(22,20,18,0.98))] text-[#d7c7a4] hover:border-[rgba(196,165,112,0.7)] hover:bg-[linear-gradient(180deg,rgba(84,68,47,0.98),rgba(34,27,20,0.98))]",
                    attacking && "border-[rgba(201,171,114,0.84)] bg-[linear-gradient(180deg,rgba(86,67,40,0.96),rgba(39,30,20,0.98))] text-[#f0e2bf]",
                    isSelected && "border-[rgba(165,101,82,0.85)] bg-[linear-gradient(180deg,rgba(84,45,34,0.96),rgba(43,25,20,0.98))] text-[#f0d1c4]",
                    opt.must_attack && "italic"
                  )}
                  style={decisionOptionAccentVars(creatureAccent)}
                  disabled={!canAct}
                  aria-pressed={isSelected}
                  onClick={() => toggleAttacker(opt)}
                >
                  <span className="block min-w-0 truncate">
                    {attacking ? ui("[ATK] ") : ""}{name}
                    {opt.must_attack && ui(" (attack requirement)")}
                  </span>
                </Button>

                {attacking && decl && (
                  <div className="mt-1.5 px-1 text-[14px] text-[#d6c8ac] min-w-0 truncate">
                    -&gt; {ui(attackTargetLabel(decl.target, players))}
                  </div>
                )}

                {isSelected && validTargets.length > 1 && (
                  <div className="-mx-2 mt-1.5 border-y border-[rgba(128,107,78,0.36)] bg-[rgba(27,22,19,0.54)]">
                    <div className="w-full divide-y divide-[rgba(128,107,78,0.28)]">
                      {validTargets.map((target, i) => {
                        const decodedTarget = decodeAttackTargetChoice(target);
                        const isDeclaredTarget = attackTargetsEqual(decl?.target, decodedTarget);
                        const targetControllerId = decodedTarget.kind === "player"
                          ? decodedTarget.player
                          : objectControllerById.get(String(decodedTarget.object));
                        const targetAccent = getPlayerAccent(
                          players,
                          targetControllerId ?? state?.perspective,
                          state?.perspective,
                          playerAccentOverrides,
                        );
                        return (
                          <Button
                            key={`${creatureId}-target-${i}`}
                            variant="ghost"
                            size="sm"
                            className={cn(
                              "decision-option-row h-8 w-full justify-start rounded-none border-0 bg-[linear-gradient(180deg,rgba(49,42,36,0.94),rgba(21,18,17,0.98))] px-2.5 text-[13px] text-[#d8cbb0] transition-all hover:bg-[linear-gradient(180deg,rgba(82,66,45,0.98),rgba(33,25,19,0.98))] hover:text-[#fff1cb]",
                              isDeclaredTarget && "bg-[linear-gradient(180deg,rgba(95,75,50,0.98),rgba(42,32,21,0.98))] text-[#fff0cf]"
                            )}
                            style={decisionOptionAccentVars(targetAccent)}
                            disabled={!canAct}
                            aria-pressed={isDeclaredTarget}
                            onClick={() => selectTarget(creatureId, target)}
                          >
                            <span className="min-w-0 truncate">
                              {ui(attackTargetLabel(decodedTarget, players))}
                            </span>
                          </Button>
                        );
                      })}
                    </div>
                  </div>
                )}
              </div>
            );
          })}
        </div>
      </ScrollArea>

      <div className="w-full shrink-0 pt-1">
        <PeerWaitPopover peerWait={peerWait}>
          <Button
            variant="ghost"
            size="sm"
            className="decision-neon-button decision-main-button decision-submit-button h-9 w-full rounded-none px-2 text-[16px] font-bold uppercase"
            style={decisionButtonStyle}
            data-local-action={localDecisionButton ? "true" : "false"}
            data-transitioning={attackButtonTransition.transitioning ? "true" : "false"}
            aria-disabled={peerWaitLocked || !canAct || attackButtonTransition.locked}
            disabled={peerWaiting ? false : (!canAct || attackButtonTransition.locked)}
            onClick={() => {
              if (peerWaitLocked) return;
              dispatch(
                { type: "declare_attackers", declarations },
                `Declared ${declarations.length} attacker(s)`
              );
            }}
          >
            {peerWaiting ? (
              <PeerWaitButtonContent />
            ) : (
              <>{ui(attackerSubmitLabel(declarations.length))}</>
            )}
            <PriorityShortcutHint number="1" />
          </Button>
        </PeerWaitPopover>
      </div>
    </div>
  );
}
