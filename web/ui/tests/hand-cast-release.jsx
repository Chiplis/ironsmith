import { useCallback, useEffect, useMemo, useState } from "react";
import { createRoot } from "react-dom/client";
import { GameContext } from "../src/context/GameContext.shared";
import { HoverProvider } from "../src/context/HoverContext";
import { DragProvider, useDragState, usePlacementSlots } from "../src/context/DragContext";
import { CombatArrowProvider } from "../src/context/CombatArrowContext";
import { useCombatArrowControls, useCombatArrows } from "../src/context/useCombatArrows";
import { ObjectSelectionProvider } from "../src/context/ObjectSelectionContext";
import { I18nProvider } from "../src/i18n/I18nContext";
import { TooltipProvider } from "../src/components/ui/tooltip";
import Workspace from "../src/components/layout/Workspace";
import { createWasmInteractionGate, runTargetSubmission } from "../src/lib/wasmInteractionGate";
import { useGameSnapshot } from "../src/hooks/useGameSnapshot";
import "../src/index.css";

const params = new URLSearchParams(window.location.search);
const pseudo = params.has("pseudo");
const ability = params.has("ability");
const untargeted = params.has("untargeted");
const keyboardPermanent = new URLSearchParams(window.location.search).has("permanent");
const piles = new URLSearchParams(window.location.search).has("piles");
function forests(tappedCount) {
  const ids = [30, 31, 32, 33];
  return [ids.slice(0, tappedCount), ids.slice(tappedCount)].flatMap((members, index) =>
    members.length ? [{
      id: members[0], stable_id: members[0], member_ids: members, member_stable_ids: members,
      count: members.length, tapped: index === 0, owner: 0, controller: 0,
      name: "Forest", lane: "lands", type_line: "Basic Land — Forest", card_types: ["land"],
      produced_mana: ["G"], oracle_text: "{T}: Add {G}.",
    }] : []);
}
const keyboardTargets = new URLSearchParams(window.location.search).has("keyboardTargets");

const unsummon = {
  id: 5,
  stable_id: 5,
  name: "Unsummon",
  type_line: "Instant",
  card_types: ["instant"],
  mana_cost: "{U}",
  oracle_text: "Return target creature to its owner's hand.",
  semantic_score: 1,
};
const bolt = params.has("bolt");
if (bolt) Object.assign(unsummon, {
  name: "Lightning Bolt", mana_cost: "{R}", oracle_text: "Lightning Bolt deals 3 damage to any target.",
});
const bears = {
  id: 20,
  stable_id: 20,
  name: "Grizzly Bears",
  controller: 1,
  owner: 1,
  lane: "creatures",
  type_line: "Creature — Bear",
  card_types: ["creature"],
  power: 2,
  toughness: 2,
  oracle_text: "",
  semantic_score: 1,
};

const castAction = {
  index: 0,
  object_id: 5,
  kind: ability ? "activate_ability" : "cast_spell",
  from_zone: pseudo ? "exile" : "hand",
  label: `Cast ${unsummon.name}`,
  drag_requires_targets: !keyboardPermanent && !untargeted,
  drag_requires_modes: false,
  action_ref: { kind: "cast_spell", spell_id: 5 },
};

if (keyboardPermanent) Object.assign(unsummon, {
  ...(piles ? { mana_cost: "{1}{G}", oracle_text: "", colors: ["G"] } : {}),
  name: "Grizzly Bears", card_types: ["creature"], type_line: "Creature — Bear", power: 2, toughness: 2,
});

// With something like Omniscience out, the same spell has more than one way
// to be cast, which keeps the gesture provisional until it is released.
const freeCastAction = {
  ...castAction,
  index: 1,
  label: "Cast Unsummon without paying its mana cost",
  action_ref: { kind: "cast_spell", spell_id: 5, casting_method: { kind: "free" } },
};
const castActions = new URLSearchParams(window.location.search).has("two")
  ? [castAction, freeCastAction]
  : [castAction];

const priorityDecision = { kind: "priority", player: 0, actions: castActions };
const lighting = new URLSearchParams(window.location.search).has("lighting");
const hand = lighting ? [unsummon, { ...bears, id: 6, stable_id: 6 }, {
  id: 7, stable_id: 7, name: "Island", card_types: ["land"], type_line: "Basic Land — Island",
}, { ...unsummon, id: 8, stable_id: 8 }] : [unsummon];
if (lighting) {
  priorityDecision.actions = [
    ...castActions,
    { kind: "play_land", object_id: 7, index: 1, label: "Play Island", action_ref: { kind: "play_land", land_id: 7 } },
    { ...castAction, object_id: 8, index: 2, payment_proven: false, action_ref: { kind: "cast_spell", spell_id: 8 } },
    { kind: "pass_priority", index: 3, label: "Pass priority", action_ref: { kind: "pass_priority" } },
  ];
}
const targetsDecision = {
  kind: "targets",
  player: 0,
  source_id: 90,
  description: `Choose targets for ${unsummon.name}`,
  requirements: [{
    description: bolt ? "any target" : "target creature",
    min_targets: params.has("double") ? 2 : 1,
    max_targets: params.has("double") ? 2 : 1,
    legal_targets: [
      { kind: "object", object: 20, name: "Grizzly Bears" },
      ...(bolt ? [{kind:"player", player:0, name:"Alice"}] : []),
      ...(params.has("mixed") ? [{kind:"object", object:77, name:"Graveyard card"}] : []),
      ...(keyboardTargets ? [{ kind: "player", player: 1, name: "Bob" }] : []),
    ],
  }],
};

window.__cancelled = 0;
window.__arrow = null;
window.__combatControlUpdates = 0;
window.__drag = null;
window.__dispatched = [];

/** The targeting arrow lives in context; the DOM only shows it if it can find
 *  the card it comes from, so the probe reads the state itself. */
export function ArrowProbe() {
  const controls = useCombatArrowControls();
  useEffect(() => { window.__combatControlUpdates += 1; }, [controls]);
  const { dragArrow, dragArrowRef, arrows } = useCombatArrows();
  useEffect(() => { window.__arrows = arrows; }, [arrows]);
  useEffect(() => { window.__getArrow = () => dragArrowRef.current; }, [dragArrowRef]);
  useEffect(() => {
    window.__arrow = dragArrow ? { ...dragArrow } : null;
  }, [dragArrow]);
  return null;
}

/** The gesture's own state, which the arrow follows while it is held. */
export function DragProbe() {
  const drag = useDragState();
  const slots = usePlacementSlots();
  useEffect(() => { window.__placementSlots = Object.fromEntries(slots); }, [slots]);
  useEffect(() => {
    window.__drag = drag
      ? { objectId: drag.objectId, held: Boolean(drag.held), castIntent: Boolean(drag.castIntent), x: drag.currentX, y: drag.currentY }
      : null;
  }, [drag]);
  return null;
}

function EngineFixture() {
  const {state, stateRef, setState, isSnapshotRendered} = useGameSnapshot(window.__initialState);
  const [gate] = useState(() => createWasmInteractionGate({now: () => window.__clock ?? 0}));
  const dispatch = useCallback(command => {
    const task = async () => setState(await window.__engineDispatch(command));
    return command.type === "select_targets"
      ? runTargetSubmission(gate, task, stateRef, isSnapshotRendered)
      : gate.run(task);
  }, [gate, isSnapshotRendered, setState, stateRef]);
  return <Fixture engine={{state, dispatch}} />;
}

export function Fixture({engine}) {
  // The engine's part of the exchange: casting Unsummon asks for a target.
  const [decision, setDecision] = useState(priorityDecision);

  const [activePlayer, setActivePlayer] = useState(0);
  const [tappedCount, setTappedCount] = useState(0);
  const [played, setPlayed] = useState(false);
  useEffect(() => {
    if (lighting) {
      window.__setPriority = (player, turnOwner) => {
        setActivePlayer(turnOwner);
        setDecision({ ...priorityDecision, player });
      };
    }
    if (piles) window.__setTappedCount = setTappedCount;
    return () => {
      delete window.__setTappedCount;
      delete window.__setPriority;
    };
  }, []);
  const state = useMemo(() => ({
    perspective: 0,
    priority_player: decision.player,
    active_player: activePlayer,
    snapshot_id: 1 + tappedCount,
    phase: "Main",
    step: "Main",
    cancelable: true,
    mana_payment: decision.kind === "mana_payment" ? {
      source_name: "Lightning Bolt", can_confirm: true, planning_complete: true,
      request_hash: "test", plan_id: "test", pips: [["R"]], pool_before: {red:1},
      pool_after_activations: {red:1}, pool_after_payment:{}, planned_sources:[],
      available_sources:[], allocations:[], warnings:[], life_to_pay:0,
    } : null,
    decision,
    // The cast sits on the stack while it asks for a target, which is what
    // the targeting arrow anchors itself to.
    stack_objects: decision.kind === "targets" || decision.kind === "mana_payment" || ((pseudo || untargeted) && played)
      ? [{
        id: 90,
        stable_id: 5,
        name: unsummon.name,
        controller: 0,
        source_stable_id: 5,
        inspect_object_id: ability ? 5 : 90,
        ability_kind: ability ? "Activated" : null,
        source_ability_text: unsummon.oracle_text,
        targets: [],
      }]
      : [],
    players: [0, 1].map((id) => ({
      id,
      index: id,
      name: id ? "Bob" : "Alice",
      life: 20,
      can_view_hand: id === 0,
      hand_cards: !pseudo && id === 0 && !played && decision.kind === "priority" ? hand : [],
      hand_size: !pseudo && id === 0 && !played && decision.kind === "priority" ? hand.length : 0,
      battlefield: id === 1 ? [bears] : piles ? [
        ...forests(tappedCount),
        ...(played ? [{ ...bears, id: 50, stable_id: 5, owner: 0, controller: 0 }] : []),
      ] : [],
      graveyard_cards: [],
      exile_cards: pseudo && id === 0 && (!played || ability) ? [{...unsummon, show_in_pseudo_hand: true}] : [],
      command_cards: [],
      mana_pool: {},
    })),
  }), [activePlayer, decision, tappedCount, played]);

  const dispatch = useCallback(async (command) => {
    window.__dispatched.push(command);
    if (command.type === "select_targets" && params.has("pay")) {
      setDecision({kind:"mana_payment", player:0, source_id:90, description:"Pay {R}"});
    }
    if (command?.type === "priority_action" && (pseudo || untargeted)) {
      setPlayed(true);
      setDecision(untargeted ? { ...priorityDecision, actions: [] } : targetsDecision);
      return;
    }
    if (command?.type === "priority_action" && piles && keyboardPermanent) setPlayed(true);
    if (command?.type === "priority_action" && !keyboardPermanent) setDecision(targetsDecision);
  }, []);

  const value = useMemo(() => ({
    state,
    // The provisional gesture asks the engine what it could target without
    // casting anything yet.
    game: { previewCastTargets: async () => targetsDecision },
    multiplayer: { mode: "idle" },
    playerAccentOverrides: lighting ? { 0: "#22c55e", 1: "#f28c28" } : {},
    matchClockStore: { subscribe: () => () => {}, getSnapshot: () => null },
    holdRule: "never",
    setHoldRule: () => {},
    dispatch,
    dispatchInBackground: async () => {},
    cancelDecision: () => { window.__cancelled += 1; setDecision(priorityDecision); },
    setStatus: () => {},
    ...engine,
  }), [dispatch, state, engine]);

  return (
    <I18nProvider>
      <GameContext.Provider value={value}>
        <HoverProvider>
          <DragProvider>
            <CombatArrowProvider>
              <ObjectSelectionProvider>
                <TooltipProvider>
                  <ArrowProbe />
                  <DragProbe />
                  <div data-cast-release-case style={{ position: "fixed", inset: 0 }}>
                    <Workspace zoneViews={[]} setZoneViews={() => {}} />
                  </div>
                </TooltipProvider>
              </ObjectSelectionProvider>
            </CombatArrowProvider>
          </DragProvider>
        </HoverProvider>
      </GameContext.Provider>
    </I18nProvider>
  );
}

createRoot(document.getElementById("root")).render(window.__initialState ? <EngineFixture /> : <Fixture />);
