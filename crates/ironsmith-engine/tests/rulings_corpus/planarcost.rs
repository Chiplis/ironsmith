use super::*;
use ironsmith::{
    LegalAction, PlanarCardKind, compute_legal_actions,
    decision::SelectFirstDecisionMaker as First, game_loop::resolve_stack_entry_with,
};
fn enable(g: &mut GameState) {
    let deck = |owner| {
        (0..10)
            .map(|i| {
                (
                    CardDefinitionBuilder::new(CardId::new(), format!("{owner} Plane {i}"))
                        .card_types(vec![CardType::Sorcery])
                        .build(),
                    PlanarCardKind::Plane,
                )
            })
            .collect::<Vec<_>>()
    };
    g.enable_planechase(vec![(A, deck("A")), (B, deck("B"))])
        .unwrap();
    g.reveal_starting_plane().unwrap();
}
pub(super) fn run(c: &Case) {
    if c.scenario == "walk" {
        return walk(c);
    }
    let mut g = game();
    enable(&mut g);
    let s = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    for cost in 0..2 {
        assert_eq!(g.planar_die_roll_cost(A), Some(cost));
        g.force_next_die_roll(2);
        g.roll_planar_die(A, true).unwrap();
    }
    assert_eq!(g.turn_store.turn_history.completed_die_roll_count(A), 2);
    let action = compute_legal_actions(&g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==s))
        .unwrap();
    super::myriad::act(&mut g, A, action, &mut First).unwrap();
    g.force_next_die_roll(2);
    resolve_stack_entry_with(&mut g, &mut First)
        .unwrap()
        .expect_complete();
    assert!(g.is_tapped(s));
    assert_eq!(g.turn_store.turn_history.completed_die_roll_count(A), 3);
    assert_eq!(g.planar_die_roll_cost(A), Some(2));
}
use ironsmith::{
    AttackTarget, AttackerDeclaration, CombatState, DecisionMaker, Step, Subtype, TriggerQueue,
    Until, apply_attacker_declarations,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decisions::context::BooleanContext,
    game_loop::put_triggers_on_stack_with_dm,
};
struct Pick(bool);
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
}
fn walk(c: &Case) {
    for (plane, accept) in [(false, true), (true, false), (true, true)] {
        if (c.id == 64990) == plane {
            continue;
        }
        let mut g = game();
        if plane {
            enable(&mut g);
        }
        let before = g.face_up_planar_objects().to_vec();
        let vehicle = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let lord = CardDefinitionBuilder::new(CardId::new(), "Pilot")
            .card_types(vec![CardType::Creature])
            .subtypes(vec![Subtype::TimeLord])
            .power_toughness(PowerToughness::fixed(3, 3))
            .build();
        g.create_object_from_definition(&lord, A, Zone::Battlefield);
        let src = g.new_object_id();
        g.effect_store.continuous_effects.add_effect(
            ContinuousEffect::new(
                src,
                A,
                EffectTarget::Specific(vehicle),
                Modification::AddCardTypes(vec![CardType::Creature]),
            )
            .until(Until::EndOfTurn),
        );
        g.refresh_continuous_state().unwrap();
        g.remove_summoning_sickness(vehicle);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        let mut co = CombatState::default();
        let mut q = TriggerQueue::new();
        apply_attacker_declarations(
            &mut g,
            &mut co,
            &mut q,
            &[AttackerDeclaration {
                creature: vehicle,
                target: AttackTarget::Player(B),
            }],
        )
        .unwrap();
        g.combat = Some(co);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.face_up_planar_objects(), before);
        resolve_stack_entry_with(&mut g, &mut Pick(accept))
            .unwrap()
            .expect_complete();
        assert_eq!(
            g.face_up_planar_objects() != before,
            plane && accept,
            "planechase={plane}, accept={accept}"
        );
    }
}
