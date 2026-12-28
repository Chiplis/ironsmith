// Independent edge cases for cards 15883, 28223, 50119.
use super::*;
use ironsmith::{
    DecisionMaker, Effect, ObjectFilter, StackEntry, Step, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::BooleanContext,
    game_loop::{
        check_and_apply_sbas, generate_and_queue_step_triggers, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    triggers::Trigger,
};
fn aura(c: &Case) {
    let mut g = game();
    let aura = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let host = creature(&mut g, "Small creature", 1, 1);
    let identity = g.object(host).unwrap().stable_id;
    let sample = CardDefinitionBuilder::new(CardId::new(), "Creature in graveyard")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    g.create_object_from_definition(&sample, B, Zone::Graveyard);
    assert!(g.attach_object_to_target(aura, AttachmentTarget::Object(host)));
    g.refresh_continuous_state().unwrap();
    assert_eq!(g.calculated_toughness(host), Some(1));
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(
            src,
            B,
            EffectTarget::Specific(host),
            Modification::ChangeController(B),
        )
        .until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
    assert_eq!(g.current_controller(host), Some(B));
    assert_eq!(
        g.calculated_toughness(host),
        Some(0),
        "the creature changed controllers"
    );
    check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
    let new = g.find_object_by_stable_id(identity).unwrap();
    assert_eq!(g.object(new).unwrap().zone, Zone::Graveyard);
    assert!(g.player(A).unwrap().graveyard.contains(&new));
}
fn meld(c: &Case) {
    let mut g = game();
    let companion =
        subject(&json!({"route":"midnight-scavengers","faces":["Midnight Scavengers"]})).remove(0);
    let host = subject(&json!({"route":"chittering-host","faces":["Chittering Host"]})).remove(0);
    for d in [&c.def, &companion, &host] {
        g.register_linked_face_definition(d);
    }
    let keys = [&c.def, &companion].map(|d| {
        let id = g.create_object_from_definition(d, A, Zone::Battlefield);
        g.object(id).unwrap().stable_id
    });
    let witness = CardDefinitionBuilder::new(CardId::new(), "Observer")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(
            Trigger::enters_battlefield(ObjectFilter::creature(), None),
            vec![Effect::gain_life(1)],
        )
        .with_trigger(
            Trigger::dies(ObjectFilter::creature()),
            vec![Effect::gain_life(1)],
        )
        .build();
    let observer = g.create_object_from_definition(&witness, B, Zone::Battlefield);
    g.take_pending_trigger_events();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::BeginCombat);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(&mut g, &mut q);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    resolve_stack_entry_with(&mut g, &mut First)
        .unwrap()
        .expect_complete();
    let merged = *g
        .battlefield
        .iter()
        .find(|&&id| g.current_name(id).as_deref() == Some("Chittering Host"))
        .unwrap();
    let observe = |g: &mut GameState| {
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(g, &mut q).unwrap();
        assert_eq!(q.entries.iter().filter(|e| e.source == observer).count(), 1);
    };
    observe(&mut g);
    g.move_object_by_effect(merged, Zone::Graveyard).unwrap();
    observe(&mut g);
    for key in keys {
        let id = g.find_object_by_stable_id(key).unwrap();
        assert!(g.player(A).unwrap().graveyard.contains(&id));
    }
}
struct Bounded {
    max: usize,
    count: usize,
    accept: bool,
}
impl DecisionMaker for Bounded {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.count += 1;
        assert!(self.count <= self.max, "unexpected repeated offer");
        self.accept && c.can_accept
    }
}
fn surge(c: &Case) {
    use Zone::*;
    for (types, accept, max, expected) in [
        (vec![], true, 0, vec![]),
        (
            vec![CardType::Land, CardType::Instant],
            true,
            0,
            vec![Library, Exile],
        ),
        (
            vec![CardType::Land, CardType::Artifact],
            false,
            1,
            vec![Library, Exile],
        ),
        (
            vec![CardType::Land, CardType::Artifact, CardType::Enchantment],
            true,
            3,
            vec![Battlefield; 3],
        ),
    ] {
        let mut g = game();
        let spell = g.create_object_from_definition(&c.def, A, Stack);
        let ids: Vec<_> = types
            .into_iter()
            .map(|t| {
                let card = CardDefinitionBuilder::new(CardId::new(), "Blank")
                    .card_types(vec![t])
                    .build();
                let id = g.create_object_from_definition(&card, A, Library);
                g.object(id).unwrap().stable_id
            })
            .collect();
        g.push_to_stack(StackEntry::new(spell, A));
        let mut dm = Bounded {
            accept,
            max,
            count: 0,
        };
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        assert_eq!(dm.count, max);
        let result: Vec<_> = ids
            .into_iter()
            .map(|k| {
                g.object(g.find_object_by_stable_id(k).unwrap())
                    .unwrap()
                    .zone
            })
            .collect();
        assert_eq!(result, expected);
    }
}
pub(super) fn run(c: &Case) {
    match c.id {
        15883 => aura(c),
        28223 => meld(c),
        50119 => surge(c),
        _ => unreachable!(),
    }
}
