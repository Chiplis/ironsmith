//! Ordinary Compose uses exact successful-resolution arrivals; Function timing is excluded.
#[path="custom_final_next_wave_support.rs"] mod source_support;
use ironsmith::{CardDefinition,GameState,ObjectId,PlayerId,Zone};
use ironsmith::decision::{DecisionMaker,SelectFirstDecisionMaker,compute_legal_actions,LegalAction};
use ironsmith::game_loop::{PriorityLoopState,PriorityResponse,apply_priority_response_with_dm,apply_decision_context_with_dm,resolve_stack_entry_with};
use ironsmith::triggers::TriggerQueue;
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
fn fixture()->serde_json::Value{serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-compose-source-complete.json")).unwrap()}
fn definitions(name:&str)->[CardDefinition;2]{let f=fixture();let card=f["mechanics"].as_array().unwrap().iter().flat_map(|row|row["representative_cards"].as_array().unwrap()).find(|card|card["name"]==name).unwrap();source_support::definitions(card).unwrap_or_else(|error|panic!("{name}: {error}"))}
fn game()->GameState{let mut g=GameState::new(vec!["A".into(),"B".into()],20);g.turn.active_player=A;g.turn.priority_player=Some(A);g.turn.phase=ironsmith::game_state::Phase::FirstMain;g.turn.step=None;for symbol in [ironsmith::mana::ManaSymbol::White,ironsmith::mana::ManaSymbol::Blue,ironsmith::mana::ManaSymbol::Black,ironsmith::mana::ManaSymbol::Red,ironsmith::mana::ManaSymbol::Green,ironsmith::mana::ManaSymbol::Colorless]{g.player_mut(A).unwrap().mana_pool.add(symbol,30);}g}
fn ordinary(name:&str,text:&str)->CardDefinition{ironsmith_compiler_runtime::compile_to_runtime_definition(name,text,false).unwrap()}
fn draw_cards(g:&mut GameState){let card=ordinary("Draw witness","Type: Land — Island");for _ in 0..5{g.create_object_from_definition(&card,A,Zone::Library);}}
fn cast(g:&mut GameState,id:ObjectId)->TriggerQueue{let action=compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id)).expect("actual source has a cast action");let mut state=PriorityLoopState::new(2);let mut q=TriggerQueue::new();let mut dm=SelectFirstDecisionMaker;let mut progress=apply_priority_response_with_dm(g,&mut q,&mut state,&PriorityResponse::PriorityAction(action),&mut dm).unwrap();for _ in 0..64{if !state.has_pending_action(){return q}let ironsmith::GameProgress::NeedsDecisionCtx(ctx)=progress else{panic!("cast stopped outside a typed decision")};progress=apply_decision_context_with_dm(g,&mut q,&mut state,&ctx,&mut dm).unwrap();}panic!("cast did not finish")}
fn sagas(g:&GameState)->Vec<ObjectId>{g.battlefield.iter().copied().filter(|id|g.current_subtypes(*id).unwrap().contains(&ironsmith::Subtype::Saga)).collect()}
fn chapter_three(g:&mut GameState,saga:ObjectId){let effect=ironsmith::Effect::put_counters(ironsmith::CounterType::Lore,2,ironsmith::target::ChooseSpec::SpecificObject(saga));ironsmith::effects::execute_effect(g,&effect,&mut ironsmith::effects::EffectContext::new_default(saga,A)).unwrap();let mut q=TriggerQueue::new();ironsmith::game_loop::drain_pending_trigger_events_with_dm(g,&mut q,&mut SelectFirstDecisionMaker).unwrap();ironsmith::game_loop::put_triggers_on_stack_with_dm(g,&mut q,&mut SelectFirstDecisionMaker).unwrap();while !g.stack.is_empty(){resolve_stack_entry_with(g,&mut SelectFirstDecisionMaker).unwrap().expect_complete();}}
struct PauseFollowup{pending:bool}
impl DecisionMaker for PauseFollowup{fn decide_boolean(&mut self,_:&GameState,_:&ironsmith::decisions::context::BooleanContext)->bool{self.pending=true;false}fn awaiting_choice(&self)->bool{self.pending}}

/// Choices are selected by their visible meaning, never by replacement IDs or
/// provider ordering. Buyback is announced and paid through the actual cast.
struct TerminalChoice { phrase: &'static str, saw_competition: bool }
impl DecisionMaker for TerminalChoice {
    fn decide_options(&mut self, g: &GameState, ctx: &ironsmith::decisions::context::SelectOptionsContext) -> Vec<usize> {
        if ctx.description == "Choose optional costs to pay" {
            return ctx.options.iter().filter(|o|o.legal && o.description.contains("Buyback")).map(|o|o.index).collect();
        }
        if ctx.description == "Choose which replacement effect to apply" {
            if let Some(choice) = ctx.options.iter().find(|o|o.legal && o.description.contains(self.phrase)) {
                self.saw_competition = true;
                return vec![choice.index];
            }
            // Freeze an outer Additionally application before selecting the
            // original draw/exile replacement in the phase-order regression.
            if let Some(choice)=ctx.options.iter().find(|o|o.legal && o.description.starts_with("Apply ")) {
                return vec![choice.index];
            }
        }
        SelectFirstDecisionMaker.decide_options(g,ctx)
    }
}
fn cast_with_terminal_choice<D: DecisionMaker>(g:&mut GameState,id:ObjectId,dm:&mut D){
    let action=compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id)).unwrap();
    let mut state=PriorityLoopState::new(2);let mut q=TriggerQueue::new();
    let mut progress=apply_priority_response_with_dm(g,&mut q,&mut state,&PriorityResponse::PriorityAction(action),dm).unwrap();
    for _ in 0..64 {if !state.has_pending_action(){return}let ironsmith::GameProgress::NeedsDecisionCtx(ctx)=progress else{panic!("untyped cast pause")};progress=apply_decision_context_with_dm(g,&mut q,&mut state,&ctx,dm).unwrap();}
    panic!("cast did not complete");
}
fn shuffle_count(g:&GameState)->usize{
    g.turn_store.turn_history.event_records.iter().chain(g.turn_store.turn_history.staged_event_records.iter())
        .filter(|r|r.event.downcast::<ironsmith::events::ShuffleLibraryEvent>().is_some()).count()
}

#[derive(Clone,Debug)]
struct OriginalCallbackBeforeAdded;
ironsmith::effect_defaults!(OriginalCallbackBeforeAdded => Native;
    EffectStructure, TargetingCapability, CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

impl ironsmith::effects::EffectExecutor for OriginalCallbackBeforeAdded {
    fn execute(&self,g:&mut GameState,_:&mut ironsmith::effects::EffectContext<'_>)->Result<ironsmith::effect::EffectOutcome,ironsmith::effects::ExecutionError>{
        assert_eq!(sagas(g).len(),1,"the exact terminal original and Compose callback finish before added programs");
        assert_eq!(g.player(A).unwrap().hand.len(),2,"the replacement's original draw prefix also finishes before the callback");
        Ok(ironsmith::effect::EffectOutcome::count(0))
    }
}
