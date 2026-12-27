import React, { useState, useEffect } from "react";
import { createRoot } from "react-dom/client";
import { GameContext } from "../src/context/GameContext.shared";
import { DragProvider, useDragActions, useDragState } from "../src/context/DragContext";
import { HoverProvider, useHover } from "../src/context/HoverContext";
import { SymbolText } from "../src/lib/mana-symbols";
import FloatingCardPreview from "../src/components/right-rail/FloatingCardPreview";
import { I18nProvider } from "../src/i18n/I18nContext";
import ActionPopover from "../src/components/overlays/ActionPopover";
import PlayerZonePiles from "../src/components/board/PlayerZonePiles";
import "../src/index.css";

const matchClockStore = { subscribe: () => () => {}, getSnapshot: () => null };

function Fixture() {
  const { hoverCard, clearHover } = useHover();
  const optionHover = new URLSearchParams(location.search).has("option-hover");
  const [actionsOpen, setActionsOpen] = useState(false);
  const drag = useDragState();
  const { startDrag, markCastIntent, setCastTargetPreview, updateDrag } = useDragActions();
  useEffect(() => {
    if (drag?.castIntent && !drag.castIntent.targetDecision) setCastTargetPreview(99, drag.castIntent.startedAt, {
      kind:"targets", player:0, requirements:[{legal_targets:[{kind:"object",object:20},{kind:"object",object:31}]}],
    });
  }, [drag, setCastTargetPreview]);
  useEffect(() => {
    const move = event => updateDrag(event.clientX, event.clientY);
    window.addEventListener("pointermove", move);
    return () => window.removeEventListener("pointermove", move);
  }, [updateDrag]);
  const [targeting, setTargeting] = useState(false);
  const [selected, setSelected] = useState(null);
  const cards = Array.from({length:20}, (_, i) => ({ id:20-i, name:i % 2 ? "Island" : "Plains" }));
  const player = {id:0, name:"Alice", graveyard_size:cards.length, graveyard_cards:cards, exile_cards:[{id:30,name:"Hidden card",face_down:true}, {id:31,name:"Swamp"}]};
  const lookSelection = new URLSearchParams(location.search).has("look-selection");
  const state = {players:[player], perspective:0,decision:targeting?{kind:"targets",player:0}:{kind:"priority",player:0}};
  if (lookSelection) {
    state.viewed_cards = { subject:0, zone:"library", cards: [{id:41,name:"Island",zone:"library",position:0}, {id:42,name:"Duress",zone:"library",position:1}] };
    state.decision = {kind:"select_objects",player:0,candidates:[{id:41,legal:false},{id:42,legal:true}]};
  }
  if (optionHover) state.decision = {kind:"select_options",player:0,options:[{index:0,object_id:19},{index:1,object_id:31}]};
  return <GameContext.Provider value={{state, matchClockStore}}>
    {new URLSearchParams(location.search).has("glossary") && selected != null && (
      <aside data-card-hover-preview="true" data-visible="true" data-preview-object-id={selected}
        style={{position:"fixed",left:400,top:200,zIndex:30010,background:"white",padding:30}}>
        <SymbolText text="Flying" />
      </aside>
    )}
    {!new URLSearchParams(location.search).has("glossary") && !actionsOpen && <FloatingCardPreview pinnedObjectId={targeting ? null : selected} />}
    {optionHover && [19,31].map(id => <button key={id} data-decision-option-object={id}
      onPointerEnter={() => hoverCard(id)} onPointerLeave={clearHover}
      onFocus={() => hoverCard(id)} onBlur={clearHover}>Choose {id}</button>)}
    <button onClick={() => setActionsOpen(true)}>Show cast choices</button>
    {actionsOpen && <div style={{position:"relative",zIndex:1,transform:"translateZ(0)"}}>
      <div className="floating-card-preview" style={{position:"fixed",inset:0}} />
      <ActionPopover anchorRect={{left:180,top:300,bottom:300,width:0}} variant="game"
        actions={[{index:0,label:"Cast",kind:"cast_spell"},{index:1,label:"Cast without paying",kind:"cast_spell"}]}
        collapseEquivalentActions={false} onClose={() => setActionsOpen(false)} onAction={() => {setSelected("cast");setActionsOpen(false);}} />
    </div>}
    <button onClick={() => { startDrag(99,"Spell",[],null,900,700); markCastIntent({x:900,y:700}); }}>Start shortcut targeting</button>
    <button onClick={()=>setTargeting(!targeting)}>Toggle targeting</button><output>{selected ?? "none"}</output>
    <div style={{margin:20,width:"calc(100% - 40px)",height:400}}>
      <header style={{height:44}}>20 Alice</header>
      <div className="has-zone-piles" style={{height:350,background:"#141414"}}>
        <PlayerZonePiles player={player} legalTargetObjectIds={new Set([20,31])} onCardClick={(_,card)=>setSelected(card.id)} />
        <div className="battlefield-row" style={{position:"relative",height:330,paddingTop:50}}>
          <div className="battlefield-row-card" style={{marginLeft:160,width:72,height:100,background:"#776644"}}>Creature</div>
        </div>
      </div>
    </div>
  </GameContext.Provider>;
}
createRoot(document.getElementById("root")).render(<I18nProvider><HoverProvider><DragProvider><Fixture /></DragProvider></HoverProvider></I18nProvider>);
