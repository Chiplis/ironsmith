//! Generic activation history: actual payment, exact occurrence and lifetime.
#[path = "custom_final_next_wave_support.rs"]
mod source_support;
use ironsmith::decision::{LegalAction, SelectFirstDecisionMaker, compute_legal_actions};
use ironsmith::mana::ManaSymbol;
use ironsmith::{GameState, ObjectId, PlayerId, Zone};
const A: PlayerId = PlayerId(0);
const RULE: &str =
    "Spend only mana of a color that hasn't been spent this way to activate this ability.";
fn setup() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
    main(&mut g);
    g
}
fn main(g: &mut GameState) {
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.phase = ironsmith::game_state::Phase::FirstMain;
    g.turn.step = None;
}
fn legal(g: &GameState, source: ObjectId, index: usize) -> Option<LegalAction> {
    compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,
        LegalAction::ActivateAbility{source:id,ability_index}
        | LegalAction::ActivateManaAbility{source:id,ability_index}
            if *id==source&&*ability_index==index))
}
fn activate(g: &mut GameState, source: ObjectId, index: usize) {
    activate_with_dm(g, source, index, &mut SelectFirstDecisionMaker);
}
fn activate_with_dm(
    g: &mut GameState,
    source: ObjectId,
    index: usize,
    dm: &mut impl ironsmith::decision::DecisionMaker,
) {
    use ironsmith::game_loop::{
        PriorityLoopState, PriorityResponse, apply_decision_context_with_dm,
        apply_priority_response_with_dm,
    };
    let action = legal(g, source, index).expect("requested occurrence payable");
    let mut q = ironsmith::triggers::TriggerQueue::new();
    let mut state = PriorityLoopState::new(2);
    let mut progress = apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        dm,
    )
    .unwrap();
    for _ in 0..64 {
        if !state.has_pending_action() {
            break;
        }
        let ironsmith::GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("{progress:?}")
        };
        progress = apply_decision_context_with_dm(g, &mut q, &mut state, &ctx, dm).unwrap();
    }
    assert!(!state.has_pending_action());
    ironsmith::game_loop::drain_pending_trigger_events_with_dm(g, &mut q, dm).unwrap();
    ironsmith::game_loop::put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
    while !g.stack.is_empty() {
        ironsmith::game_loop::resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    }
    g.turn.priority_player = Some(A);
}
fn mana(g: &mut GameState, s: ManaSymbol) {
    g.player_mut(A).unwrap().mana_pool.add(s, 1);
}
struct CosmicChoices {
    fragment_prompts: usize,
}
impl ironsmith::decision::DecisionMaker for CosmicChoices {
    fn decide_options(
        &mut self,
        _: &GameState,
        ctx: &ironsmith::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        if ctx.description == "Choose a bracketed text fragment to remove" {
            self.fragment_prompts += 1;
            return vec![
                ctx.options
                    .iter()
                    .find(|option| option.legal)
                    .unwrap()
                    .index,
            ];
        }
        ctx.options
            .iter()
            .filter(|option| option.legal)
            .take(ctx.min)
            .map(|option| option.index)
            .collect()
    }
}
fn retained_identities(
    g: &GameState,
    source: ObjectId,
) -> Vec<(
    usize,
    Option<ironsmith::continuous::AbilityOrigin>,
    Option<ironsmith_core::LinkedExileDefinition>,
)> {
    let chars = g.calculated_characteristics(source).unwrap();
    chars
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(index, ability)| match &ability.kind {
            ironsmith::ability::AbilityKind::Activated(ability) => Some((
                index,
                chars.abilities.origin(index).cloned(),
                ability.effects.activation_definition,
            )),
            _ => None,
        })
        .collect()
}
fn removed_fragments(g: &GameState, source: ObjectId) -> u64 {
    g.calculated_characteristics(source)
        .unwrap()
        .abilities
        .iter()
        .find_map(|ability| match &ability.kind {
            ironsmith::ability::AbilityKind::Static(ability) => {
                ability
                    .canonical_model()
                    .and_then(|model| match model.payload {
                        ironsmith_core::StaticAbilityPayload::OptionalTextFragments(spec) => {
                            Some(spec.current_removed)
                        }
                        _ => None,
                    })
            }
            _ => None,
        })
        .expect("actual Cosmic source has a compiled fragment plan")
}
#[test]
fn optional_joint_player_subject_gives_each_participant_their_own_choice_and_keeps_followup_controller(){
    struct Decisions { asked:Vec<PlayerId> }
    impl ironsmith::decision::DecisionMaker for Decisions {
        fn decide_boolean(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::BooleanContext)->bool{
            self.asked.push(ctx.player);ctx.player==PlayerId(1)
        }
    }
    for definition in source_support::definitions(&serde_json::json!({"name":"Independent joint offer","executable_text":"Type: Sorcery\nYou and each opponent may gain 1 life. Draw a card."})).unwrap(){
        let mut game=GameState::new(vec!["A".into(),"B".into(),"C".into()],20);
        let source=game.create_object_from_definition(&definition,A,Zone::Stack);
        let card=ironsmith_compiler_runtime::compile_to_runtime_definition("Draw witness","Type: Basic Land — Island",false).unwrap();
        let top=game.create_object_from_definition(&card,A,Zone::Library);let stable=game.object(top).unwrap().stable_id;
        let mut decisions=Decisions{asked:Vec::new()};
        let mut context=ironsmith::effects::EffectContext::new_default(source,A).with_decision_maker(&mut decisions);
        for effect in definition.spell_effect.as_ref().unwrap().iter(){ironsmith::effects::execute_effect(&mut game,effect,&mut context).unwrap();}
        drop(context);
        let mut asked=decisions.asked;asked.sort();assert_eq!(asked,vec![A,PlayerId(1),PlayerId(2)]);
        assert_eq!(game.player(A).unwrap().life,20);assert_eq!(game.player(PlayerId(1)).unwrap().life,21);assert_eq!(game.player(PlayerId(2)).unwrap().life,20);
        assert_eq!(game.object(game.find_object_by_stable_id(stable).unwrap()).unwrap().zone,Zone::Hand,"mandatory following sentence belongs only to the controller");
    }
}
