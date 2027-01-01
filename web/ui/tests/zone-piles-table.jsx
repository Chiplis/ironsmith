import GameEffectAnimations from "../src/components/overlays/GameEffectAnimations";
import ShortcutHints from "../src/components/overlays/ShortcutHints";
import KeyboardShortcutsOverlay from "../src/components/overlays/KeyboardShortcutsOverlay";
import { createPriorityPolicy } from "../src/lib/priority-policy";
import {createPriorityStops} from "../src/lib/priority-stops";
import useCardStackMode from "@/hooks/useCardStackMode";
import TopbarUtilityControls from "../src/components/layout/TopbarUtilityControls";
import React, { useState, useSyncExternalStore } from "react";
import { createRoot } from "react-dom/client";
import { ObjectSelectionProvider } from "../src/context/ObjectSelectionContext";
import { GameContext } from "../src/context/GameContext.shared";
import { HoverProvider } from "../src/context/HoverContext";
import { DragProvider } from "../src/context/DragContext";
import { CombatArrowProvider } from "../src/context/CombatArrowContext";
import { I18nProvider } from "../src/i18n/I18nContext";
import { TooltipProvider } from "../src/components/ui/tooltip";
import HandZone from "../src/components/board/HandZone";
import TableCore from "../src/components/board/TableCore";
import Topbar from "../src/components/layout/TopBar";
import DragOverlay from "../src/components/overlays/DragOverlay";
import FloatingCardPreview from "../src/components/right-rail/FloatingCardPreview";
import CardStackPile from "../src/components/right-rail/CardStackPile";
import "../src/index.css";
import useBattlefieldAppearance from "../src/hooks/useBattlefieldAppearance";
const names = ["Ornithopter", "Myr Moonvessel", "Omniscience", "Mountain", "Forest", "Island", "Plains", "Swamp"];
const players = ["Alice", "Bob", "Charlie", "Diana"].map((name,id)=>({id,index:id,name,life:20,mana_pool:new URLSearchParams(location.search).has("activeMana") && id === 0 ? {white:2,blue:3,black:1,red:4,green:2,colorless:12} : {},
  battlefield:names.map((name,i)=>({id:100*id+i+1,stable_id:100*id+i+1,name,controller:id,owner:id,lane:i<3?"creatures":"lands",type_line:i<3?"Artifact Creature":"Land",power:1,toughness:1,oracle_text:"",semantic_score:1})),
  can_view_hand: true, hand_cards: new URLSearchParams(location.search).has("decisionDock") && id === 0 ? Array.from({length:Number(new URLSearchParams(location.search).get("hand") || 4)},(_,i)=>({id:8000+i,name:names[i % names.length]})) : [],graveyard_size:3,graveyard_cards:[{id:1000+id,name:"Plains"},{id:1100+id,name:"Mountain"},{id:1200+id,name:"Island"}],exile_cards:[{id:2000+id,name:"Swamp"}],command_cards: new URLSearchParams(location.search).has("commander") ? [{id:3000+id,name:"Commander"}] : [],library_size:40,
}));
function FixtureStack({ onInspectObject }) {
 const enabled = useCardStackMode();
 return enabled ? <CardStackPile onInspectObject={onInspectObject} /> : null;
}
function Fixture(){
 const targetLook = new URLSearchParams(location.search).has("targetLook");
 const [appearance,setAppearance]=useBattlefieldAppearance();
 const [result,setResult]=useState('none');
 const [holdRule,setHoldRule]=useState('never');
 const [priorityController]=useState(()=>createPriorityStops());
 const [priorityPolicy]=useState(()=>createPriorityPolicy({stops:priorityController}));
 const prioritySnapshot=useSyncExternalStore(priorityController.subscribe,priorityController.getSnapshot);
 const [perspective,setPerspective]=useState(Number(new URLSearchParams(location.search).get("perspective") || 0));
 const multiplayer = new URLSearchParams(location.search).has('multiplayer') ? {mode:'in_match',role:'client'} : {mode:'idle'};
 const [motionStep,setMotionStep]=useState(0);
 const [targeting,setTargeting]=useState(false);
 const state={viewed_cards: new URLSearchParams(location.search).has("look") ? {subject:0,zone:"library",cards:[{id:7001,name:"Island",zone:"library",position:0},{id:7002,name:"Forest",zone:"library",position:1}]} : undefined,players,perspective,priority_player:new URLSearchParams(location.search).has("otherPriority")?1:0,active_player:Number(new URLSearchParams(location.search).get("activePlayer") || 0),decision:targeting?{kind:"targets",player:0,requirements:[{description:"Target card in a graveyard",min_targets:1,max_targets:1,legal_targets:[{kind:"object",object:1000},{kind:"object",object:1001}]}]}:{kind:"priority",player:0,actions:[{kind:"pass_priority",label:"Pass priority",index:0}]},stack:[9000],stack_objects:[{id:9000,name:"Lightning Bolt",controller:0,owner:0,type_line:"Instant",mana_cost:"{R}",targets:[]}],snapshot_id:1,phase:"Main",step:"Main1"};
 const libraryVisible = Number(new URLSearchParams(location.search).get("libraryVisible") || 0);
 if (libraryVisible) state.players = players.map((player) => player.id !== 0 ? player : {
   ...player, can_view_library_top: true, library_top: "Island",
   persistent_look_cards: [{id:7101,name:"Island",type_line:"Basic Land — Island",zone:"library",position:0},
     {id:7102,name:"Forest",type_line:"Basic Land — Forest",zone:"library",position:1}].slice(0, libraryVisible),
 });
 // A remembered deck: a known Island on top, three more whose slots are
 // unknown, and a random-bottom trio (one more Island) that knows its span.
 if (new URLSearchParams(location.search).has("memory")) state.players = players.map((player) => player.id !== 0 ? {
   // An opponent's deck: backs, except a Bears we put 3rd from the top.
   ...player, library_size: 6, library_memory: [
     {name:"Grizzly Bears",count:1,position:2,range_start:2,range_end:2,id:7301},
   ],
 } : {
   ...player, library_size: 8, library_memory: [
     {name:"Island",count:3,position:null,range_start:null,range_end:null,id:null},
     {name:"Brainstorm",count:1,position:null,range_start:5,range_end:7,id:null},
     {name:"Endurance",count:1,position:null,range_start:5,range_end:7,id:null},
     {name:"Island",count:1,position:null,range_start:5,range_end:7,id:null},
     {name:"Island",count:1,position:0,range_start:0,range_end:0,id:7201},
     {name:"Forest",count:1,position:null,range_start:null,range_end:null,id:null},
   ],
 });
 if (new URLSearchParams(location.search).has("playerCount")) state.players = players.slice(0,Number(new URLSearchParams(location.search).get("playerCount")));
 if (new URLSearchParams(location.search).has("singleOpponent")) state.players = players.slice(0,2);
 if (new URLSearchParams(location.search).has("decisionDock")) {
   state.decision = {kind:"targets",player:0,description:"Target player creates X 0/1 colorless Eldrazi Spawn creature tokens.",requirements:Array.from({length:2},(_,i)=>({description:i ? "Target player scries X, then draws a card." : "Target player creates X tokens.",min_targets:1,max_targets:1,legal_targets:Array.from({length:Number(new URLSearchParams(location.search).get("options") || 2)},(_,j)=>({kind:"player",player:j,name:players[j]?.name || `Player ${j}`}))}))};
 }
 if (new URLSearchParams(location.search).has("choiceSteps")) {
   state.players = players.slice(0, 2);
   const steps = ["You may reveal a Dwarf card or Equipment card from among them and put it into your hand.",
     "Put into your hand", "Put on top of your library"];
   const cards = [{id: 7101, name: "Thorin Oakenshield", legal: true}, {id: 7102, name: "Chainsaw", legal: true},
     {id: 7103, name: "Island", legal: true}];
   state.decision = {
     kind: "select_objects", player: 0, min: motionStep ? 1 : 0, max: 1, source_id: 9000,
     description: motionStep ? "Choose 1 card" : "Choose up to 1 card",
     context_text: motionStep ? "Put one of those cards into your hand, one on top of your library, and one on the bottom of your library." : steps[0],
     choice_step: { current: motionStep || 1, total: motionStep ? 2 : 1, text: steps[motionStep] },
     candidates: motionStep === 0 ? cards.slice(0, 2) : cards.slice(motionStep - 1),
   };
 }
 if (new URLSearchParams(location.search).has("objects")) {
   state.players = players.slice(0,2);
   state.decision = {kind:"select_objects",player:0,min:1,max:1,description:"Choose a permanent",candidates:Array.from({length:30},(_,i)=>({id:10000+i,name:`Permanent ${i+1}`,legal:true}))};
 }
 if (new URLSearchParams(location.search).has("motion") && motionStep < 3) {
   state.decision = {kind:"priority",player:0,actions:[{kind:"pass_priority",label:"Pass priority",index:0}]};
   state.decision.actions[0].label=["Next phase", "Declare attackers", "Go to next turn"][motionStep];
   state.stack=[]; state.stack_objects=[];
   Object.assign(state, [{phase:"Main",step:"Main1"},{phase:"Combat",step:"BeginCombat"},{phase:"Ending",step:"End"}][motionStep]);
 }
 if (new URLSearchParams(location.search).has("stableDecisions")) {
   state.players = players;
   state.stack=[]; state.stack_objects=[];
   state.decision = [
     {kind:"priority",player:0,actions:[{kind:"pass_priority",label:"Pass priority",index:0}]},
     {kind:"select_objects",player:0,min:1,max:1,description:"Choose a card from your hand",candidates:players[0].hand_cards.map(card=>({...card,legal:true}))},
     {kind:"mana_payment",player:0,source_id:8000,subject:"Ornithopter"},
     {kind:"targets",player:0,description:"Choose a target",requirements:[{description:"Target player",min_targets:1,max_targets:1,legal_targets:[{kind:"player",player:0},{kind:"player",player:1}]}]},
   ][motionStep];
   if (motionStep === 2) state.mana_payment = {plan_id:"1",request_hash:"2",planning_complete:!new URLSearchParams(location.search).has("paymentBusy"),can_confirm:true,source_name:"Ornithopter",pips:[["1"],["G"]],planned_sources:[],available_sources:[],pool_before:{},pool_after_payment:{},cost_context:["Additional cost"]};
 }
 if (new URLSearchParams(location.search).has("combatCycle")) {
   state.phase = motionStep === 3 ? "Main" : "Combat";
   state.step = ["DeclareAttackers", "DeclareBlockers", "EndCombat", "Main2"][motionStep];
   state.decision = motionStep === 0
     ? {kind:"attackers",player:0,attacker_options:[{creature:1,creature_name:"Ornithopter",valid_targets:[{Player:1}]}]}
     : motionStep === 1
       ? {kind:"blockers",player:0,blocker_options:[],attackers:[]}
       : {kind:"priority",player:0,actions:[{kind:"pass_priority",label:"Pass priority",index:0}]};
 }
 if (new URLSearchParams(location.search).has("effectOrder")) {
   const replacement = new URLSearchParams(location.search).get("effectOrder") === "replacement";
   state.decision = {kind:"select_options",player:0,reason:replacement ? "replacement effect" : "ordering",description:replacement ? "Choose which replacement effect to apply" : "Order triggered abilities. Put them on the stack in any order.",min:replacement ? 1 : 2,max:replacement ? 1 : 2,options:[{index:0,description:"Ornithopter",object_id:1},{index:1,description:"Myr Moonvessel",object_id:2}]};
 }
 if (new URLSearchParams(location.search).has("keepHand")) {
   state.stack=[];
   state.stack_objects=[];
   state.decision={kind:"priority",player:0,actions:[{kind:"pass_priority",label:"Keep hand",index:0}]};
 }
 if (new URLSearchParams(location.search).has("pregame")) {
   state.decision={kind:"priority",player:0,actions:[{kind:"pass_priority",label:"Keep hand",index:0},{kind:"use_pregame_action",label:"Use Serum Powder",index:1}]};
 }
 if (new URLSearchParams(location.search).has("mulligan")) {
   state.decision={kind:"priority",player:0,actions:[
     {kind:"pass_priority",label:"Keep hand",index:0,action_ref:{kind:"keep_opening_hand"}},
     {kind:"take_mulligan",label:"Mulligan",index:1,action_ref:{kind:"take_mulligan"}},
   ]};
 }
 if (new URLSearchParams(location.search).has("playableHand")) {
   state.stack=[]; state.stack_objects=[];
   state.decision={kind:"priority",player:0,actions:[{kind:"pass_priority",label:"Pass priority",index:0},
     ...players[0].hand_cards.map((card,index)=>({kind:"cast_spell",index:index+1,label:`Cast ${card.name}`,object_id:card.id,action_ref:{kind:"cast_spell",spell_id:card.id,casting_method:{kind:"normal"}}}))]};
 }
 if (new URLSearchParams(location.search).has("chosenValues")) {
   state.players=state.players.map(player=>({...player,battlefield:player.battlefield.map((card,index)=>({...card,
     ...(index===3 ? {name:"Cavern of Souls"} : {}),
     chosen_values:index===2?["Type: Phyrexian Dreadnought"]:index===3?["Type: Human"]:index===4?["Choice: odd"]:index===5?["Color: blue","Number: 3"]:index===6?["Exiled: Orim's Chant"]:index===7?["Exiled: Consult the Star Charts"]:[]}))}));
 }
 if (new URLSearchParams(location.search).has("threePlayers")) state.players = players.slice(0,3);
 const presentation = new URLSearchParams(location.search).has("presentation");
 if (presentation) {
   state.players = state.players.map(player => player.id !== 0 ? player : {...player,
     battlefield:player.battlefield.map(card => card.id !== 1 ? card : {...card,
       oracle_text:"Flying\nSacrifice a creature: Shuffle your library. It gains haste.",
       abilities:["Flying","Vigilance","Sacrifice a creature: Shuffle your library. It gains haste."],summoning_sick:true,tapped:true})});
 }
 return <I18nProvider><GameContext.Provider value={{state,priorityPolicy,startPriorityYield:mode=>priorityPolicy.start(mode,state),loopShortcut:new URLSearchParams(location.search).has("loopControls") ? {startRecording:()=>{}} : null,matchClockStore:{subscribe:()=>()=>{},getSnapshot:()=>null},multiplayer,playerAccentOverrides:{},game:null,holdRule,setHoldRule,priorityStops:prioritySnapshot.stops,cyclePriorityStop:(key,player)=>priorityController.cycleStop(key,state,player),effectOrderingState:{order:[1,0]},dispatch:async(command)=>setResult(JSON.stringify(command)),dispatchInBackground:async()=>{}}}><ObjectSelectionProvider><HoverProvider><DragProvider><CombatArrowProvider><TooltipProvider>
 <main style={{height:"96vh"}}><ShortcutHints /><KeyboardShortcutsOverlay />{(new URLSearchParams(location.search).has("choiceSteps") || new URLSearchParams(location.search).has("motion") || new URLSearchParams(location.search).has("stableDecisions") || new URLSearchParams(location.search).has("combatCycle")) && <button onClick={()=>setMotionStep(s=>(s+1)%4)}>Next decision</button>}<button onClick={()=>setAppearance("compactCards",!appearance.compactCards)}>Toggle battlefield style</button><button onClick={()=>setTargeting(true)}>Target graveyard cards</button><TableCore middleUtilityControls={new URLSearchParams(location.search).has("utilities") ? <TopbarUtilityControls playerNames={["Alice", "Bob"]} startingLife={20} /> : null} onChangePerspective={setPerspective} legalTargetObjectIds={targetLook ? new Set([7001,7002]) : targeting?new Set([1000,1001]):new Set()} onInspect={(id)=>setResult(String(id))} zoneViews={["battlefield"]} middleTopbar={<Topbar middleDocked />} zoneActionControls={<div className="table-zone-action-controls">{["Verify Match","Add Card","Compile Card","Load Decks","Puzzle Setup","Share Table","Create Lobby"].map(label=><button key={label} className="table-zone-action-button">{label}</button>)}</div>} /><output>{result}</output></main>
 {new URLSearchParams(location.search).has("decisionDock") && <div data-bottom-dock style={{position:'fixed',left:0,right:0,bottom:8,height:96,pointerEvents:'none'}}><div className="hand-reveal-shell" data-open="false" style={{position:'absolute',left:'50%',bottom:0,height:96}}><div className="hand-reveal-body" style={{height:'100%'}}><HandZone player={players[0]} isExpanded={false} layout="mobile-fan" /></div></div></div>}
 <DragOverlay />
 {presentation && <GameEffectAnimations />}
 <FloatingCardPreview />
 <FixtureStack onInspectObject={(id)=>setResult(String(id))} />
 </TooltipProvider></CombatArrowProvider></DragProvider></HoverProvider></ObjectSelectionProvider></GameContext.Provider></I18nProvider>;
}
createRoot(document.getElementById('root')).render(<Fixture/>);
