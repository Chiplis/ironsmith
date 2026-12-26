//! Self player actions retain the same existing unless-payment semantics.
use ironsmith::{CardDefinition, Effect, GameState, ObjectId, PlayerId, Zone};
use ironsmith::decision::SelectFirstDecisionMaker;
use ironsmith::effects::{EffectContext, execute_effect};
use ironsmith_compiled_artifact::CompiledCardArtifact;
const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);
fn definitions(text: &str) -> [CardDefinition; 2] {
    let (result, loss) = ironsmith_compiler::parse_loss::capture(|| ironsmith_compiler::word_claims::with_enforcement_options(true, true, || ironsmith_compiler_runtime::compile_to_artifact("Self action", text, false)));
    assert!(!loss.is_lossy(), "{}", loss.reasons_text());
    let (artifact, direct) = result.unwrap();
    let restored = CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();
    assert_eq!(restored, artifact);
    [direct, ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&restored).unwrap()]
}
#[test]
fn self_player_payment_does_not_use_opponents_resources_or_sacrifice_lands() {
    for definition in definitions("Type: Sorcery\nYou lose 3 life unless you discard a card or sacrifice a nonland permanent.") {
        for resource in ["none", "card", "permanent", "land"] {
            let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
            let body = ironsmith_compiler_runtime::compile_to_runtime_definition("Reserve", "Type: Creature\nPower/Toughness: 1/1", false).unwrap();
            let opponent_card = game.create_object_from_definition(&body, B, Zone::Hand);
            let opponent_body = game.create_object_from_definition(&body, B, Zone::Battlefield);
            let payment = match resource {
                "card" => Some(game.create_object_from_definition(&body, A, Zone::Hand)),
                "permanent" => Some(game.create_object_from_definition(&body, A, Zone::Battlefield)),
                "land" => {
                    let land = ironsmith_compiler_runtime::compile_to_runtime_definition("Field", "Type: Land", false).unwrap();
                    Some(game.create_object_from_definition(&land, A, Zone::Battlefield))
                },
                _ => None,
            };
            let source = game.create_object_from_definition(&definition, A, Zone::Stack);
            let effects = definition.spell_effect.as_ref().unwrap().all_effects_owned();
            execute_effect(&mut game, &Effect::new(ironsmith::effects::SequenceEffect::new(effects)), &mut EffectContext::new_default(source, A).with_decision_maker(&mut SelectFirstDecisionMaker)).unwrap();
            assert_eq!(game.player(A).unwrap().life, if matches!(resource, "card"|"permanent") {20} else {17}, "resource={resource}");
            assert_eq!(game.player(B).unwrap().life, 20);
            assert!(game.player(B).unwrap().hand.contains(&opponent_card));
            assert!(game.battlefield.contains(&opponent_body));
            if resource == "land" {assert!(game.battlefield.contains(&payment.unwrap()));}
        }
    }
}

#[test]
fn bounty_granted_death_trigger_is_owned_by_the_marked_permanent_and_counter_gated() {
    use ironsmith::effects::ResolvedTarget;
    use ironsmith::triggers::TriggerQueue;
    use ironsmith::game_loop::{drain_pending_trigger_events_with_dm, put_triggers_on_stack_with_dm, resolve_stack_entry_with};
    const TEXT: &str = "Type: Sorcery\nChoose target permanent. Put a bounty counter on that permanent. For as long as that permanent has a bounty counter on it, that permanent has \"When this permanent is put into a graveyard from the battlefield, each opponent draws a card.\"";
    for definition in definitions(TEXT) {for keep_counter in [false,true] {
        let mut game = GameState::new(vec!["A".into(),"B".into(),"C".into()],20);
        let body = ironsmith_compiler_runtime::compile_to_runtime_definition("Marked Body", "Type: Creature\nPower/Toughness: 2/2", false).unwrap();
        let marked = game.create_object_from_definition(&body, B, Zone::Battlefield);
        for player in [A,B,PlayerId(2)] {game.create_object_from_definition(&body,player,Zone::Library);}
        let source = game.create_object_from_definition(&definition,A,Zone::Stack);
        let mut ctx = EffectContext::new_default(source,A).with_targets(vec![ResolvedTarget::Object(marked)]);
        let effects=definition.spell_effect.as_ref().unwrap().all_effects_owned();
        execute_effect(&mut game,&Effect::new(ironsmith::effects::SequenceEffect::new(effects)),&mut ctx).unwrap();
        if !keep_counter {game.object_mut(marked).unwrap().counters.clear();}
        game.move_object(marked,Zone::Graveyard,ironsmith::events::EventCause::effect()).unwrap();
        let mut queue=TriggerQueue::new();
        drain_pending_trigger_events_with_dm(&mut game,&mut queue,&mut SelectFirstDecisionMaker).unwrap();
        put_triggers_on_stack_with_dm(&mut game,&mut queue,&mut SelectFirstDecisionMaker).unwrap();
        while !game.stack.is_empty() {resolve_stack_entry_with(&mut game,&mut SelectFirstDecisionMaker).unwrap().expect_complete();}
        assert_eq!(game.player(A).unwrap().hand.len(),usize::from(keep_counter));
        assert_eq!(game.player(B).unwrap().hand.len(),0,"opponents are relative to the marked permanent's controller");
        assert_eq!(game.player(PlayerId(2)).unwrap().hand.len(),usize::from(keep_counter));
    }}
}

#[derive(Default)]
struct CounterChoices { sizes: Vec<usize> }
impl ironsmith::decision::DecisionMaker for CounterChoices {
    fn decide_options(&mut self, _: &GameState, ctx: &ironsmith::decisions::context::SelectOptionsContext) -> Vec<usize> {
        self.sizes.push(ctx.options.len());
        ctx.options.iter().find(|o|o.legal).map(|o| vec![o.index]).unwrap_or_default()
    }
}
#[test]
fn prowess_counter_grants_keyword_and_loses_it_when_the_last_counter_is_removed() {
    use ironsmith::object::CounterType;
    use ironsmith::static_abilities::StaticAbilityId;
    let mut game=GameState::new(vec!["A".into(),"B".into()],20);
    let body=ironsmith_compiler_runtime::compile_to_runtime_definition("Prowess recipient","Type: Creature\nPower/Toughness: 2/2",false).unwrap();
    let recipient=game.create_object_from_definition(&body,A,Zone::Battlefield);
    let kind=CounterType::Named("prowess".into());
    game.add_counters(recipient,kind,2).unwrap();
    game.refresh_continuous_state().unwrap();
    assert!(game.calculated_characteristics(recipient).unwrap().static_abilities.iter().any(|a|a.id()==StaticAbilityId::Prowess));
    game.object_mut(recipient).unwrap().remove_counters(kind,1);
    game.refresh_continuous_state().unwrap();
    assert!(game.calculated_characteristics(recipient).unwrap().static_abilities.iter().any(|a|a.id()==StaticAbilityId::Prowess));
    game.object_mut(recipient).unwrap().remove_counters(kind,1);
    game.refresh_continuous_state().unwrap();
    assert!(!game.calculated_characteristics(recipient).unwrap().static_abilities.iter().any(|a|a.id()==StaticAbilityId::Prowess));
}


mod custom_final_next_wave_support;
struct UpgradePerformer { recipient: ObjectId, object_choices: usize, kind_choices: usize }
impl ironsmith::decision::DecisionMaker for UpgradePerformer {
 fn decide_objects(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::SelectObjectsContext)->Vec<ObjectId>{
  assert_eq!(ctx.player,B,"enchanted player chooses the source controller's creature");
  assert!(ctx.candidates.iter().filter(|o|o.legal).any(|o|o.id==self.recipient));
  self.object_choices+=1;vec![self.recipient]
 }
 fn decide_options(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::SelectOptionsContext)->Vec<usize>{
  assert_eq!(ctx.player,B,"the same performer chooses the absent counter kind");
  self.kind_choices+=1;ctx.options.iter().find(|o|o.legal).map(|o|vec![o.index]).unwrap_or_default()
 }
}

#[derive(Default)]
struct UpgradeReplacementChoices { accept:bool, offers:Vec<PlayerId>, counter_menus:Vec<PlayerId> }
impl ironsmith::decision::DecisionMaker for UpgradeReplacementChoices {
 fn decide_boolean(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::BooleanContext)->bool {self.offers.push(ctx.player);self.accept}
 fn decide_options(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::SelectOptionsContext)->Vec<usize> {
  self.counter_menus.push(ctx.player);ctx.options.iter().find(|option|option.legal).map(|option|vec![option.index]).unwrap_or_default()
 }
}
fn actual_affluent_definitions()->[CardDefinition;2] {
 let fixture:serde_json::Value=serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-middle-whole-source-input.json")).unwrap();
 let card=fixture["mechanics"].as_array().unwrap().iter().flat_map(|row|row["representative_cards"].as_array().unwrap())
  .find(|card|card["source_card_key"]=="Affluent Cetanthrope_AKD").unwrap();
 assert!(card["original_text"].as_str().unwrap().contains("If you would upgrade a creature you control, you may put a +1/+1 counter on it instead."));
 custom_final_next_wave_support::definitions(card).unwrap()
}
const UPGRADE_ENVELOPE:&str="Type: Sorcery\nPerform the upgrade action on target creature as follows, completing the action only if all choices were available: [Choose a kind of counter that the proposed objects doesn't have on it from among flying and lifelink; Put a counter of that kind on the proposed objects].";
