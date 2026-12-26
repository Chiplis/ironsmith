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
import "../src/index.css";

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
  kind: "cast_spell",
  label: "Cast Unsummon",
  drag_requires_targets: !keyboardPermanent,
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
  description: "Choose targets for Unsummon",
  requirements: [{
    description: "target creature",
    min_targets: 1,
    max_targets: 1,
    legal_targets: [
      { kind: "object", object: 20, name: "Grizzly Bears" },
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
  const { dragArrow, dragArrowRef } = useCombatArrows();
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

export function Fixture() {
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
    decision,
    // The cast sits on the stack while it asks for a target, which is what
    // the targeting arrow anchors itself to.
    stack_objects: decision.kind === "targets"
      ? [{
        id: 90,
        stable_id: 5,
        name: "Unsummon",
        controller: 0,
        source_stable_id: 5,
        inspect_object_id: 90,
        ability_kind: null,
        source_ability_text: "Return target creature to its owner's hand.",
        targets: [],
      }]
      : [],
    players: [0, 1].map((id) => ({
      id,
      index: id,
      name: id ? "Bob" : "Alice",
      life: 20,
      can_view_hand: id === 0,
      hand_cards: id === 0 && !played && decision.kind === "priority" ? hand : [],
      hand_size: id === 0 && !played && decision.kind === "priority" ? hand.length : 0,
      battlefield: id === 1 ? [bears] : piles ? [
        ...forests(tappedCount),
        ...(played ? [{ ...bears, id: 50, stable_id: 5, owner: 0, controller: 0 }] : []),
      ] : [],
      graveyard_cards: [],
      exile_cards: [],
      command_cards: [],
      mana_pool: {},
    })),
  }), [activePlayer, decision, tappedCount, played]);

  const dispatch = useCallback(async (command) => {
    window.__dispatched.push(command);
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
  }), [dispatch, state]);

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

createRoot(document.getElementById("root")).render(<Fixture />);
