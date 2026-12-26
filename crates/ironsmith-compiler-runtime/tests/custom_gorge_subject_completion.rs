//! Reminder-derived Gorge candidates: optional existing costs and effects.
//! Authored complete source reminders supply authority; numbered heading is empty.
#[path="custom_final_next_wave_support.rs"] mod source_support;
use ironsmith_compiler_runtime::compile_builder_to_runtime_definition;
use ironsmith::decision::{DecisionMaker, SelectFirstDecisionMaker};
use ironsmith::decisions::context::{BooleanContext, SelectOptionsContext};
use ironsmith::{GameState, ObjectId, PlayerId, Zone};
fn definition(name: &str, text: &str) -> ironsmith::cards::CardDefinition {
    let builder = ironsmith_compiler::CardDefinitionBuilder::new(ironsmith_compiler::ids::CardId::new(), name).with_custom_keyword("Gorge");
    ironsmith_compiler::word_claims::with_enforcement_options(true, true, || compile_builder_to_runtime_definition(builder, text, false)).unwrap()
}
struct Payment { accept: bool, mode: usize }
impl DecisionMaker for Payment {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool { self.accept }
    fn decide_options(&mut self, game: &GameState, ctx: &SelectOptionsContext) -> Vec<usize> {
        ctx.options.iter().find(|option| option.index == self.mode && option.legal).map(|option| vec![option.index])
            .unwrap_or_else(|| SelectFirstDecisionMaker.decide_options(game, ctx))
    }
}
fn enter(game: &mut GameState, card: &ironsmith::cards::CardDefinition) -> ObjectId {
    let a = PlayerId::from_index(0); let hand = game.create_object_from_definition(card, a, Zone::Hand);
    let stable = game.object(hand).unwrap().stable_id;
    let effect = ironsmith::Effect::new(ironsmith::effects::MoveToZoneEffect::new(ironsmith::target::ChooseSpec::SpecificObject(hand), Zone::Battlefield, false));
    let mut ctx = ironsmith::effects::EffectContext::new_default(hand, a);
    let result = ironsmith::effects::execute_effect(game, &effect, &mut ctx).unwrap();
    for event in result.events { game.queue_trigger_event(Default::default(), event); }
    game.find_object_by_stable_id(stable).unwrap()
}
#[test]
fn gorge_group_candidate_keeps_optional_payments_and_rewards_inside_each_recipient() {
    use ironsmith::effects::{EffectContext, ResolvedTarget};
    struct Each { answers: Vec<bool>, next: usize }
    impl DecisionMaker for Each {
        fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
            let answer = self.answers.get(self.next).copied().unwrap_or(false); self.next += 1; answer
        }
        fn decide_options(&mut self, game: &GameState, ctx: &SelectOptionsContext) -> Vec<usize> {
            ctx.options.iter().find(|option| option.legal && option.description.to_lowercase().contains("discard"))
                .map(|option| vec![option.index]).unwrap_or_else(|| SelectFirstDecisionMaker.decide_options(game, ctx))
        }
    }
    let program = definition("Group meal", "Type: Sorcery\nMana cost: {0}\nChoose up to two target creatures you control. For each creature chosen this way, you may discard a nonland card or sacrifice a creature other than that creature. If you do, put a +1/+1 counter on that creature and draw a card.");
    for count in [0, 2] {
        let mut game = GameState::new(vec!["A".into(), "B".into()], 20); let a = PlayerId::from_index(0);
        let source = game.create_object_from_definition(&program, a, Zone::Stack);
        let creature = definition("Recipient", "Type: Creature\nPower/Toughness: 2/2");
        let first = game.create_object_from_definition(&creature, a, Zone::Battlefield);
        let second = game.create_object_from_definition(&creature, a, Zone::Battlefield);
        for (name, body) in [("Payment one", "Type: Creature\nPower/Toughness: 2/2"), ("Payment two", "Type: Artifact")] { game.create_object_from_definition(&definition(name, body), a, Zone::Hand); }
        for name in ["Draw one", "Draw two"] { game.create_object_from_definition(&definition(name, "Type: Artifact"), a, Zone::Library); }
        let mut dm = Each { answers: vec![true, false], next: 0 };
        let targets = [first, second].into_iter().take(count).map(ResolvedTarget::Object).collect();
        let mut ctx = EffectContext::new(source, a, &mut dm).with_targets(targets);
        for effect in program.spell_effect.as_ref().unwrap().all_effects() { ironsmith::effects::execute_effect(&mut game, effect, &mut ctx).unwrap(); }
        drop(ctx);
        assert_eq!(game.counter_count(first, ironsmith::object::CounterType::PlusOnePlusOne), u32::from(count == 2));
        assert_eq!(game.counter_count(second, ironsmith::object::CounterType::PlusOnePlusOne), 0, "the declined second recipient cannot inherit the first payment's receipt");
        assert_eq!(game.player(a).unwrap().library.len(), if count == 0 { 2 } else { 1 });
        assert_eq!(game.player(a).unwrap().graveyard.len(), usize::from(count == 2));
        assert_eq!(dm.next, count, "zero recipients must not offer an optional payment");
    }
}

fn fixture()->serde_json::Value {serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/revolution-gorge.json")).unwrap()}
fn super_definition(name:&str,text:&str)->ironsmith::CardDefinition{ironsmith_compiler_runtime::compile_to_runtime_definition(name,text,false).unwrap()}
#[test]
fn quoted_alternative_payment_does_not_hide_an_unknown_action_tail(){
 let input=serde_json::json!({"name":"Unknown price tail","executable_text":"Type: Sorcery\nYou may pay the cost \"Discard a nonland card or invent a creature\". If you do, draw a card."});
 assert!(source_support::definitions(&input).is_err(),"an unread alternative cost cannot become a paid discard-only program");
}
