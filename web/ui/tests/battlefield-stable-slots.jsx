import React, { useLayoutEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { GameContext } from "../src/context/GameContext.shared";
import { HoverProvider } from "../src/context/HoverContext";
import { DragProvider, useDragActions, usePlacementActions } from "../src/context/DragContext";
import { CombatArrowProvider } from "../src/context/CombatArrowContext";
import { I18nProvider } from "../src/i18n/I18nContext";
import { TooltipProvider } from "../src/components/ui/tooltip";
import BattlefieldRow from "../src/components/board/BattlefieldRow";
import "../src/index.css";

const cards = [10, 20].map((id) => ({id, name: "Myr Moonvessel", controller: id === 10 ? 0 : 1, owner: id === 10 ? 0 : 1, type_line: "Artifact Creature — Myr", power: 1, toughness: 1, oracle_text: "", semantic_score: 1}));
const decision = {kind: "select_objects", player: 0, min: 1, max: 1, description: "Choose a creature to sacrifice", candidates: [{id: 10, name: "Myr Moonvessel", legal: true}]};
const context = {
  state: {players: cards.map((card, id) => ({id, index:id, name:id ? "Bob" : "Alice", battlefield:[card]})), perspective:0, priority_player:0, active_player:0, decision, stack:[]},
  multiplayer: {mode:"idle"}, playerAccentOverrides: {}, game:null,
  dispatch:async()=>{}, dispatchInBackground:async()=>{},
};
function PlacementControls({ setPlay }) {
  const { reservePlacement } = usePlacementActions();
  const { startDrag, updateDrag, endDrag } = useDragActions();
  useLayoutEffect(() => {
    window.placementFixture = { start(card, kind = "cast_spell", keyboard = false) {
      const rect = document.querySelector('.battlefield-row').getBoundingClientRect();
      startDrag(card.id, card.name, [{ kind }], null, rect.left + 10, rect.top + 10,
        null, card, null, null, { keyboard });
    }, move: updateDrag, end: endDrag,
      release() {
        const slot = document.querySelector('[data-battlefield-drop-slot][data-active=true]').dataset;
        const { card, actions } = endDrag();
        reservePlacement(card, actions[0], {row:Number(slot.row), column:Number(slot.column)}, Promise.resolve());
        setPlay({ card, stage:"payment" });
      },
      advance(stage) { setPlay(prev => ({...prev, stage})); },
    };
    return () => { delete window.placementFixture; };
  }, [startDrag, updateDrag, endDrag, reservePlacement, setPlay]);
  return null;
}
export function StableSlotsFixture() {
  const layoutMode = new URLSearchParams(window.location.search).get("layout") || "default";
  const [play, setPlay] = useState(null);
  const [phase, setPhase] = useState(0);
  const [activating, setActivating] = useState(false);
  const initial = Array.from({ length: 8 }, (_, i) => ({ ...cards[0], id: i + 1, stable_id: i + 1, lane: i < 5 ? "creatures" : "lands" }));
  const current = phase === 0 ? initial : phase === 1 ? initial.filter(c => c.id !== 2)
    : [...initial.filter(c => c.id !== 2), ...Array.from({length: 55}, (_, i) => ({...initial[0], id: i + 20, stable_id: i + 20}))];
  if (play?.stage === "arrived") current.push({...play.card, id:1001, member_stable_ids:[play.card.stable_id],
    intrinsic_mana:play.card.name === "Forest" ? ["G"] : []});
  const state = {...context.state, snapshot_id: phase, decision: activating ? {...decision, source_id: 1} : decision};
  if (play) {
    state.players = [{...state.players[0], battlefield:current}, state.players[1]];
    state.decision = {kind:play.stage === "payment" ? "mana_payment" : "priority", player:0, actions:[]};
    state.stack_objects = play.stage === "stack" ? [{...play.card, id:1000}] : [];
  }
  return <I18nProvider><GameContext.Provider value={{...context, state}}><HoverProvider><DragProvider><CombatArrowProvider><TooltipProvider>
    <PlacementControls setPlay={setPlay} /><main style={{padding:40}}>
      <button onClick={() => setActivating(true)}>Activate source</button>
      <button onClick={() => setActivating(false)}>Cancel activation</button>
      <button onClick={() => setPhase(1)}>Remove object</button>
      <button onClick={() => setPhase(2)}>Add many objects</button>
      <div style={{height:350, marginTop:50}}><BattlefieldRow enablePlacementPreview cards={current} paperLayoutMode={layoutMode} onInspect={()=>{}} activatableMap={new Map()} /></div>
    </main>
  </TooltipProvider></CombatArrowProvider></DragProvider></HoverProvider></GameContext.Provider></I18nProvider>;
}
createRoot(document.getElementById("root")).render(<StableSlotsFixture />);
