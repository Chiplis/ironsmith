//! Distinguish owning a commander from controlling one.
use super::*;
use ironsmith::{
    AbilityKind, CastingMethod, LegalAction, ManaCost, PriorityLoopState, PriorityResponse,
    TriggerQueue,
    decision::{GameProgress, SelectFirstDecisionMaker},
    decisions::context::DecisionContext,
    game_loop::apply_priority_response_with_dm,
};

fn grants(c: &Case) {
    let mut g = game();
    let cultist = c.scenario == "cultist";
    let a = if cultist {
        creature(&mut g, "First", 2, 2)
    } else {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield)
    };
    let b = creature(&mut g, "Second", 3, 3);
    let other = creature(&mut g, "Ordinary", 2, 2);
    g.set_as_commander(a, A);
    g.set_as_commander(b, A);
    let triggers = |g: &GameState| {
        [a, b, other].map(|id| {
            g.current_abilities(id)
                .unwrap()
                .iter()
                .filter(|ab| matches!(ab.kind, AbilityKind::Triggered(_)))
                .count()
        })
    };
    let base = triggers(&g);
    let bg = if cultist {
        c.def.clone()
    } else {
        subject(&serde_json::json!({"route":"flaming-fist","faces":["Flaming Fist"]})).remove(0)
    };
    let src = g.create_object_from_definition(&bg, A, Zone::Battlefield);
    assert_eq!(triggers(&g), [base[0] + 1, base[1] + 1, base[2]]);
    if cultist {
        assert_eq!(
            [a, b, other].map(|id| g.current_power(id)),
            [Some(5), Some(6), Some(2)]
        );
    }
    g.move_object_by_effect(src, Zone::Exile).unwrap();
    assert_eq!(triggers(&g), base);
}

fn creature_for(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Opponent's creature")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 3))
        .build();
    g.create_object_from_definition(&d, p, Zone::Battlefield)
}

fn modes(c: &Case, stolen: bool) {
    let mut g = game();
    let cmd = creature_for(&mut g, B);
    g.set_as_commander(cmd, B);
    creature_for(&mut g, B);
    creature(&mut g, "Ordinary", 2, 2);
    if stolen {
        g.set_current_controller(cmd, A).unwrap();
    }
    assert_eq!(g.current_controller(cmd) == Some(A), stolen);
    assert_eq!(g.object(cmd).unwrap().owner, B);
    // Isolate the modal decision from X selection and payment.
    let mut spell = c.def.clone();
    spell.card.mana_cost = Some(ManaCost::new());
    let id = g.create_object_from_definition(&spell, A, Zone::Hand);
    let mut state = PriorityLoopState::new(g.players_in_game());
    let cast = LegalAction::CastSpell {
        spell_id: id,
        from_zone: Zone::Hand,
        casting_method: CastingMethod::Normal,
    };
    let p = apply_priority_response_with_dm(
        &mut g,
        &mut TriggerQueue::new(),
        &mut state,
        &PriorityResponse::PriorityAction(cast),
        &mut SelectFirstDecisionMaker,
    )
    .unwrap();
    let GameProgress::NeedsDecisionCtx(DecisionContext::Modes(m)) = p else {
        panic!("expected modal choice: {p:?}")
    };
    assert_eq!(m.spec.min_modes, 1);
    assert_eq!(m.spec.max_modes, if stolen { 2 } else { 1 });
}

fn lieutenant(c: &Case) {
    let mut g = game();
    let own = creature(&mut g, "Our leader", 3, 3);
    let theirs = creature_for(&mut g, B);
    g.set_as_commander(own, A);
    g.set_as_commander(theirs, B);
    g.set_current_controller(own, B).unwrap();
    g.set_current_controller(theirs, A).unwrap();
    let id = g.create_object_from_definition(&c.def, B, Zone::Battlefield);
    g.set_current_controller(id, A).unwrap();
    let base = g.object(id).unwrap().toughness().unwrap();
    assert_eq!(g.current_toughness(id), Some(base));
    g.set_current_controller(own, A).unwrap();
    assert_eq!(g.current_toughness(id), Some(base + 2));
    g.mark_damage(id, base as u32);
    ironsmith::apply_state_based_actions(&mut g).unwrap();
    assert!(g.object(id).is_some());
    let stable = g.object(id).unwrap().stable_id;
    g.move_object_by_effect(own, Zone::Command).unwrap();
    assert_eq!(g.current_toughness(id), Some(base));
    ironsmith::apply_state_based_actions(&mut g).unwrap();
    assert_eq!(
        g.object(g.find_object_by_stable_id(stable).unwrap())
            .unwrap()
            .zone,
        Zone::Graveyard
    );
}

pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "background-recipients" | "cultist" => grants(c),
        "stolen-commander" => {
            for stolen in [false, true] {
                modes(c, stolen)
            }
        }
        "lieutenant" => lieutenant(c),
        _ => unreachable!(),
    }
}
