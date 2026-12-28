//! Adapted from ironsmith-tools' a_killer_among_us. Use two live entries and
//! an unrelated attacker, including one that the other player controls.
use super::*;
use ironsmith::{
    LegalAction, Subtype, TriggerQueue, check_triggers,
    combat_state::{AttackTarget, AttackerInfo, CombatState},
    compute_legal_actions,
    decision::{DecisionMaker, SelectFirstDecisionMaker},
    decisions::context::SelectOptionsContext,
    static_abilities::StaticAbilityId,
};
struct ChooseSubtype(Subtype);
impl DecisionMaker for ChooseSubtype {
    fn decide_options(&mut self, game: &GameState, ctx: &SelectOptionsContext) -> Vec<usize> {
        if ctx.options.len() == 3
            && ctx
                .options
                .iter()
                .any(|o| o.description == self.0.to_string())
        {
            return vec![
                ctx.options
                    .iter()
                    .find(|o| o.description == self.0.to_string())
                    .unwrap()
                    .index,
            ];
        }
        SelectFirstDecisionMaker.decide_options(game, ctx)
    }
}

fn enter(g: &mut GameState, c: &Case, choice: Subtype) -> ObjectId {
    let hand = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let receipt = g
        .move_object_with_etb_processing(hand, Zone::Battlefield)
        .unwrap();
    assert!(!receipt.pending && receipt.programs.is_empty());
    let source = receipt.original.into_result().unwrap().new_id;
    let mut q = TriggerQueue::new();
    for event in g.take_pending_trigger_events() {
        for entry in check_triggers(g, &event) {
            q.add(entry);
        }
    }
    assert_eq!(q.entries.len(), 1);
    ironsmith::game_loop::run_priority_loop_with(g, &mut q, &mut ChooseSubtype(choice))
        .unwrap()
        .expect_complete();
    assert_eq!(g.secret_chosen_subtype(source, B), None);
    assert_eq!(g.secret_chosen_subtype(source, A), Some(choice));
    source
}
pub(super) fn run(c: &Case) {
    for subtype in [Subtype::Human, Subtype::Goblin] {
        let mut g = game();
        let src = enter(&mut g, c, Subtype::Human);
        if c.scenario == "multiple" {
            let second = enter(&mut g, c, subtype);
            assert_ne!(src, second);
            assert_eq!(g.secret_chosen_subtype(src, A), Some(Subtype::Human));
            continue;
        }
        let x = creature(&mut g, "Another token", 2, 2);
        let o = g.object_mut(x).unwrap();
        o.subtypes = vec![subtype].into();
        o.kind = ironsmith::object::ObjectKind::Token;
        g.set_current_controller(x, B).unwrap();
        g.turn.phase = Phase::Combat;
        g.turn.active_player = B;
        g.turn.priority_player = Some(A);
        let offered = |g: &GameState, p| {
            compute_legal_actions(g, p)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==src))
        };
        assert!(offered(&g, A).is_none());
        let mut combat = CombatState::default();
        combat.attackers.push(AttackerInfo {
            creature: x,
            target: AttackTarget::Player(A),
        });
        g.combat = Some(combat);
        let action = offered(&g, A).expect("another player's attacking token");
        match c.scenario.as_str() {
            "stolen" => {
                g.set_current_controller(src, B).unwrap();
                g.turn.priority_player = Some(B);
                assert!(offered(&g, B).is_none());
            }
            "outsider" => {
                super::myriad::act(&mut g, A, action, &mut SelectFirstDecisionMaker).unwrap();
                assert!(g.object(src).is_none());
                ironsmith::game_loop::resolve_stack_entry(&mut g).unwrap();
                let chosen = subtype == Subtype::Human;
                assert_eq!(
                    g.object(x)
                        .unwrap()
                        .counters
                        .get(&CounterType::PlusOnePlusOne)
                        .copied()
                        .unwrap_or(0),
                    if chosen { 3 } else { 0 }
                );
                assert_eq!(
                    g.object_has_static_ability_id(x, StaticAbilityId::Deathtouch),
                    chosen
                );
            }
            _ => panic!("unrecognized private choice"),
        }
    }
}
