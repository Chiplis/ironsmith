import FloatingCardPreview from "../src/components/right-rail/FloatingCardPreview";
import { ObjectSelectionProvider } from "../src/context/ObjectSelectionContext";
import GameEffectAnimations from "../src/components/overlays/GameEffectAnimations";
import React, { useEffect, useState } from "react";
import { installMainDecisionShortcut } from '../src/lib/main-decision-shortcut';
import { createRoot } from "react-dom/client";
import { GameContext } from "../src/context/GameContext.shared";
import { HoverProvider } from "../src/context/HoverContext";
import { DragProvider } from "../src/context/DragContext";
import { CombatArrowProvider } from "../src/context/CombatArrowContext";
import { I18nProvider } from "../src/i18n/I18nContext";
import { TooltipProvider } from "../src/components/ui/tooltip";
import TableCore from "../src/components/board/TableCore";
import { useCombatArrows } from "../src/context/useCombatArrows";
import "../src/index.css";

const cards = [10, 20].map((id) => ({id, name: "Myr Moonvessel", controller: id === 10 ? 0 : 1, owner: id === 10 ? 0 : 1, type_line: "Artifact Creature — Myr", power: 1, toughness: 1, oracle_text: "", semantic_score: 1}));
const decision = {kind: "select_objects", player: 0, min: 1, max: 1, description: "Choose a creature to sacrifice", candidates: [{id: 10, name: "Myr Moonvessel", legal: true}]};
const context = {
  state: {players: cards.map((card, id) => ({id, index:id, name:id ? "Bob" : "Alice", battlefield:[card]})), perspective:0, priority_player:0, active_player:0, decision, stack:[]},
  matchClockStore: {subscribe: () => () => {}, getSnapshot: () => null},
  multiplayer: {mode:"idle"}, playerAccentOverrides: {}, game:null,
  dispatch:async()=>{}, dispatchInBackground:async()=>{},
};
export function DefenderTarget() {
  const { combatMode, arrows } = useCombatArrows();
  return <button data-combat-arrows={JSON.stringify(arrows)} data-selected-attacker={combatMode?.selectedAttacker ?? ""} onClick={()=>combatMode?.onTargetAreaClick?.(1, null)}>Defend Bob</button>;
}
export function CombatDecisionFixture() {
  useEffect(() => installMainDecisionShortcut(document), []);
  const [opponent, setOpponent] = useState(false);
  const [started, setStarted] = useState(false);
  const [result, setResult] = useState("");
  const battlefield = [{...cards[0], id:10, stable_id:10, lane:"creatures", controller:0}];
  const params = new URLSearchParams(location.search);
  const targets = params.get("targets");
  const validTargets = {
    "0": [],
    "2": [{Player: 1}, {Planeswalker: 20}],
    battle: [{kind: "battle", object: 20, name: "Invasion of Zendikar"}],
    siege: [{kind: "player", player: 1}, {kind: "battle", object: 20, name: "Invasion of Zendikar"}],
  }[targets] ?? [{Player: 1}];
  if (targets === "siege") {
    battlefield.push({...cards[0], id: 20, stable_id: 20, name: "Invasion of Zendikar", type_line: "Battle — Siege", lane: "other"});
  }
  const combatDecision = {kind: "attackers", player: 0, attacker_options: [{
    creature: 10, creature_name: "Myr Moonvessel", valid_targets: validTargets,
    must_attack: params.has("requirement"),
  }]};
  if (params.has("attackPile")) {
    const ids = [10, 11, 12, 13];
    Object.assign(battlefield[0], { member_ids: ids, member_stable_ids: ids, count: ids.length, card_types: ["Creature"] });
    combatDecision.attacker_options = ids.map(creature => ({
      ...combatDecision.attacker_options[0], creature,
      valid_targets: creature === 13 ? [{ Player: 1 }] : validTargets,
    }));
  }
  const gameState = {...context.state, decision:started ? combatDecision : {kind:"priority",player:0,actions:[]}, players:context.state.players.map((player,index)=>({...player,life:20,battlefield:index===0?battlefield:[], hand_cards:[],graveyard_cards:[],exile_cards:[],command_cards:[],mana_pool:{}})), snapshot_id:1, perspective:opponent ? 1 : 0, phase:"Combat", step:"DeclareAttackers", cancelable:true};
  if (params.has("blocking")) {
    const blockers = [10, 11, 12, 13];
    const attackers = [20, 21, 22];
    gameState.step = "DeclareBlockers";
    gameState.active_player = 1;
    gameState.players.forEach((player, i) => {
      const ids = i ? attackers : blockers;
      player.battlefield = [{
        ...cards[i], stable_id: ids[0], lane: "creatures", card_types: ["Creature"],
        member_ids: ids, member_stable_ids: ids, count: ids.length,
      }];
    });
    gameState.decision = { kind: "blockers", player: 0, blocker_options: attackers.map(attacker => ({
      attacker, attacker_name: cards[1].name, valid_blockers: blockers.map(id => ({ id, name: cards[0].name })),
    })) };
  }
  const pileIds = params.has("targetPile") || params.has("objectPile") ? [10, 11, 12, 13] : [];
  if (pileIds.length) {
    Object.assign(battlefield[0], { member_ids: pileIds, member_stable_ids: pileIds, count: 4, card_types: ["Creature"] });
    gameState.phase = "Main";
    gameState.step = "Main1";
    gameState.decision = params.has("objectPile") ? {
      kind: "select_objects", player: 0, min: 0, max: 2, description: "Choose up to two creatures",
      candidates: pileIds.map(id => ({ id, legal: true, name: cards[0].name })),
    } : { kind: "targets", player: 0, description: "Choose up to two creatures",
      requirements: [{ description: "target creature", min_targets: 0, max_targets: 2,
        legal_targets: pileIds.map(object => ({ kind: "object", object, name: cards[0].name })) }] };
  }
  if (params.has("effects")) {
    gameState.combat = { attackers: [{ creature: 10, target: { kind: "player", player: 1 } }], blockers: [] };
  }
  return <I18nProvider><GameContext.Provider value={{...context, state:gameState, holdRule:"never", setHoldRule:()=>{}, cancelDecision:()=>setResult("cancelled"), dispatch:async action=>setResult(JSON.stringify(action))}}><ObjectSelectionProvider><HoverProvider><DragProvider><CombatArrowProvider><TooltipProvider>
    <main style={{height:"90vh"}}>
      <button onClick={()=>setStarted(true)}>Go to Attackers</button>
      {params.has("effects") && <GameEffectAnimations />}
      <TableCore legalTargetObjectIds={new Set(params.has("targetPile") ? pileIds : [])} zoneViews={[]} onInspect={()=>{}} middleTopbar={<div style={{height:60}}><div className="topbar-main-decision-host" data-topbar-main-decision-host="true" /></div>} />
      <DefenderTarget /><button onClick={()=>setOpponent(value=>!value)}>Switch perspective</button>
      <output>{result}</output>
    </main>
    {params.has("preview") && <FloatingCardPreview />}
  </TooltipProvider></CombatArrowProvider></DragProvider></HoverProvider></ObjectSelectionProvider></GameContext.Provider></I18nProvider>;
}
createRoot(document.getElementById("root")).render(<CombatDecisionFixture />);
