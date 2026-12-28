use super::*;
use ironsmith::{
    AttackTarget, AttackerDeclaration, CombatState, LegalAction, PriorityLoopState,
    PriorityResponse, Step, Subtype, TriggerQueue, apply_attacker_declarations,
    compute_legal_actions, decision::SelectFirstDecisionMaker,
    game_loop::apply_priority_response_with_dm,
};
pub(super) fn run(c: &Case) {
    let enemy = PlayerId(2);
    let other = PlayerId(3);
    for (attack, plains) in [
        (None, true),
        (Some(B), true),
        (Some(A), false),
        (Some(A), true),
    ] {
        let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
        g.enable_two_headed_giant(vec![vec![A, B], vec![enemy, other]])
            .unwrap();
        g.turn.active_player = enemy;
        g.turn.turn_number = 3;
        g.turn.priority_player = Some(enemy);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        g.mark_combat_phase_started();
        let land = CardDefinitionBuilder::new(CardId::new(), "Dual")
            .card_types(vec![CardType::Land])
            .subtypes(if plains {
                vec![Subtype::Forest, Subtype::Plains]
            } else {
                vec![Subtype::Forest]
            })
            .build();
        g.create_object_from_definition(&land, A, Zone::Battlefield);
        let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
        let mut q = TriggerQueue::new();
        let mut co = CombatState::default();
        if let Some(p) = attack {
            let d = CardDefinitionBuilder::new(CardId::new(), "Attacker")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(2, 2))
                .build();
            let x = g.create_object_from_definition(&d, enemy, Zone::Battlefield);
            g.remove_summoning_sickness(x);
            apply_attacker_declarations(
                &mut g,
                &mut co,
                &mut q,
                &[AttackerDeclaration {
                    creature: x,
                    target: AttackTarget::Player(p),
                }],
            )
            .unwrap();
        }
        g.combat = Some(co);
        g.turn.priority_player = Some(A);
        g.refresh_continuous_state().unwrap();
        for step in [
            Step::DeclareAttackers,
            Step::DeclareBlockers,
            Step::CombatDamage,
            Step::EndCombat,
        ] {
            g.turn.step = Some(step);
            let action = compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id));
            assert_eq!(
                action.is_some(),
                attack == Some(A) && plains,
                "{attack:?} {plains} {step:?}"
            );
            if let Some(a) = action {
                let mut h = g.clone();
                let mut state = PriorityLoopState::new(h.players_in_game());
                apply_priority_response_with_dm(
                    &mut h,
                    &mut TriggerQueue::new(),
                    &mut state,
                    &PriorityResponse::PriorityAction(a),
                    &mut SelectFirstDecisionMaker,
                )
                .unwrap();
                assert_eq!(h.stack.len(), 1, "{step:?}");
                assert_eq!(h.object(h.stack[0].object_id).unwrap().name, c.name);
            }
        }
    }
}
