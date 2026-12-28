//! Distinguish ownership, control and the lifetime of a control effect.
use super::myriad::act;
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo, ChooseSpec, CombatState, DecisionMaker, Effect,
    LegalAction, ManaCost, ObjectFilter, OptionalCostsPaid, StackEntry, Step, Subtype, Target,
    TriggerEvent, TriggerQueue, TurnRunner, TurnRunnerState, Until,
    combat_state::{declare_attackers, declare_blockers},
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::BooleanContext,
    game_loop::{
        check_and_apply_sbas, execute_combat_damage_step, put_triggers_on_stack_with_dm,
        queue_block_declaration_events, resolve_stack_entry_with,
    },
    object::AttachmentTarget,
};
const C: PlayerId = PlayerId(2);
const BF: Zone = Zone::Battlefield;
struct Yes;
impl DecisionMaker for Yes {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
}
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn body() -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(1, 6))
        .mana_cost(ManaCost::from_generic(1))
}
fn named(r: &str, n: &str) -> CardDefinition {
    subject(&json!({"route":r,"faces":[n]})).remove(0)
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap();
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    refresh(g)
}
fn cleanup(g: &mut GameState) {
    g.effect_store.continuous_effects.cleanup_end_of_turn();
    refresh(g)
}
fn pop(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Yes)
        .unwrap()
        .expect_complete();
    refresh(g)
}
fn apply(g: &mut GameState, e: Effect) {
    let s = g.new_object_id();
    g.push_to_stack(StackEntry::ability(s, A, vec![e]));
    pop(g)
}
fn process(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn step(g: &mut GameState, state: TurnRunnerState) {
    let mut q = TriggerQueue::new();
    TurnRunner::from_state_for_sync(state)
        .advance(g, &mut q)
        .unwrap();
    process(g, q)
}
fn ctrl(g: &GameState, x: ObjectId, p: PlayerId) {
    assert_eq!(g.current_controller(x), Some(p));
}
fn legal(g: &GameState, x: ObjectId, t: Option<AttackTarget>) -> bool {
    let mut h = g.clone();
    h.turn.phase = Phase::Combat;
    h.turn.step = Some(Step::DeclareAttackers);
    refresh(&mut h);
    declare_attackers(
        &mut h,
        &mut CombatState::default(),
        t.into_iter().map(|t| (x, t)).collect(),
    )
    .is_ok()
}
fn alexios(c: &Case) {
    let mut g = three();
    let x = g.create_object_from_definition(&c.def, A, BF);
    refresh(&mut g);
    if matches!(c.id, 1565 | 1569) {
        // Use a noncreature outlet so that only Alexios could pay the cost.
        let altar = g.create_object_from_definition(
            &named("goblin-bombardment", "Goblin Bombardment"),
            A,
            BF,
        );
        let can = |g: &GameState| {
            ironsmith::compute_legal_actions(g, A)
                .unwrap()
                .iter()
                .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==altar))
        };
        assert!(!can(&g));
        apply(&mut g, Effect::sacrifice(ObjectFilter::creature(), 1));
        assert!(g.battlefield.contains(&x));
        let other = creature(&mut g, "Other", 1, 1);
        assert!(can(&g));
        apply(&mut g, Effect::sacrifice(ObjectFilter::creature(), 1));
        assert!(g.battlefield.contains(&x));
        assert!(!g.battlefield.contains(&other));
        return;
    }
    g.tap(x);
    g.turn.active_player = B;
    g.turn.priority_player = Some(B);
    step(&mut g, TurnRunnerState::Upkeep);
    pop(&mut g);
    ctrl(&g, x, B);
    assert!(!g.is_tapped(x));
    match c.id {
        1564 => {
            let w = g.create_object_from_definition(
                &CardDefinitionBuilder::new(CardId::new(), "Walker")
                    .card_types(vec![CardType::Planeswalker])
                    .loyalty(5)
                    .build(),
                A,
                BF,
            );
            let b = g.create_object_from_definition(
                &CardDefinitionBuilder::new(CardId::new(), "Battle")
                    .card_types(vec![CardType::Battle])
                    .subtypes(vec![Subtype::Siege])
                    .defense(5)
                    .build(),
                B,
                BF,
            );
            assert!(g.set_battle_protector(b, A));
            assert!(!legal(&g, x, Some(AttackTarget::Player(A))));
            assert!(legal(&g, x, Some(AttackTarget::Player(C))));
            let destinations = [AttackTarget::Planeswalker(w), AttackTarget::Battle(b)];
            assert_eq!(
                destinations.map(|t| legal(&g, x, Some(t))),
                [true, true],
                "owner's walker and protected battle"
            );
        }
        1566 => {
            assert!(!legal(&g, x, None));
            g.tap(x);
            assert!(legal(&g, x, None));
            assert!(!legal(&g, x, Some(AttackTarget::Player(C))));
            g.untap(x);
            g.create_object_from_definition(&named("ghostly-prison", "Ghostly Prison"), C, BF);
            assert!(legal(&g, x, None));
        }
        1567 => {
            g.turn.active_player = C;
            g.turn.priority_player = Some(C);
            g.turn.turn_number += 1;
            step(&mut g, TurnRunnerState::Upkeep);
            pop(&mut g);
            ctrl(&g, x, C);
            assert!(g.leave_game(C).unwrap());
            refresh(&mut g);
            ctrl(&g, x, B);
        }
        1568 => {
            assert!(g.leave_game(A).unwrap());
            assert!(!g.battlefield.contains(&x));
        }
        _ => unreachable!(),
    }
}
fn tap_vale(g: &mut GameState, p: PlayerId, x: ObjectId) {
    g.turn.priority_player = Some(p);
    let a = ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==x))
        .expect("mana ability");
    let n = g.player(p).unwrap().mana_pool.total();
    act(g, p, a, &mut First).unwrap();
    assert!(g.is_tapped(x));
    assert_eq!(g.player(p).unwrap().mana_pool.total(), n + 1);
    assert!(g.stack.is_empty());
}
fn vale(c: &Case) {
    for untapped in [false, true] {
        let mut g = if c.id == 51666 { three() } else { game() };
        let x = g.create_object_from_definition(&c.def, A, BF);
        if c.id == 51661 {
            let mut h = g.clone();
            h.tap(x);
            step(&mut h, TurnRunnerState::EndStep);
            assert!(h.stack.is_empty());
            ctrl(&h, x, A);
        }
        if c.id == 51663 {
            step(&mut g, TurnRunnerState::EndStep);
        }
        tap_vale(&mut g, A, x);
        if c.id == 51663 {
            g.next_turn();
            g.untap(x);
            tap_vale(&mut g, A, x);
        }
        if c.id == 51665 {
            g.untap(x);
            change(&mut g, x, Modification::ChangeController(B));
            tap_vale(&mut g, B, x);
        }
        if untapped {
            g.untap(x);
        }
        step(&mut g, TurnRunnerState::EndStep);
        assert_eq!(
            g.stack.len(),
            if matches!(c.id, 51663 | 51665) { 2 } else { 1 }
        );
        assert_eq!(g.stack[0].controller, A);
        assert!(g.stack.iter().all(|e| e.targets.is_empty()));
        if c.id == 51666 {
            // Either opponent can depart while the same trigger is pending.
            let mut h = g.clone();
            assert!(h.leave_game(B).unwrap());
            pop(&mut h);
            ctrl(&h, x, C);
            assert!(g.leave_game(C).unwrap());
        }
        if c.id == 51664 {
            change(&mut g, x, Modification::ChangeController(B));
        }
        if c.id == 51665 {
            assert_eq!(g.stack[1].controller, B);
            pop(&mut g);
            ctrl(&g, x, A);
        }
        if c.id == 51663 {
            pop(&mut g);
            ctrl(&g, x, B);
        }
        pop(&mut g);
        ctrl(&g, x, B);
        assert_eq!(g.is_tapped(x), !untapped);
    }
}
fn wretched(c: &Case) {
    let mut g = game();
    let x = g.create_object_from_definition(&c.def, A, BF);
    let y = g.create_object_from_definition(
        &if c.id == 67686 {
            body().power_toughness(PowerToughness::fixed(7, 7))
        } else {
            body()
        }
        .build(),
        B,
        BF,
    );
    let z = g.create_object_from_definition(&body().build(), B, BF);
    let mut cs = CombatState::default();
    cs.attackers.push(AttackerInfo {
        creature: x,
        target: AttackTarget::Player(B),
    });
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareBlockers);
    g.combat = Some(cs.clone());
    let pairs = [(y, x)];
    declare_blockers(&g, &mut cs, pairs.to_vec()).unwrap();
    g.combat = Some(cs.clone());
    let mut q = TriggerQueue::new();
    queue_block_declaration_events(&mut g, &cs, &mut q, &pairs, None);
    process(&mut g, q);
    if c.id == 68927 {
        pop(&mut g);
        g.move_object_by_effect(x, Zone::Exile).unwrap();
    }
    if c.id == 67682 {
        let token = g.create_token_object_from_definition(&body().build(), B, BF);
        g.combat
            .as_mut()
            .unwrap()
            .blockers
            .get_mut(&x)
            .unwrap()
            .push(token);
    }
    if matches!(c.id, 67680 | 67681) {
        let who = if c.id == 67680 { y } else { x };
        apply(
            &mut g,
            Effect::regenerate(ChooseSpec::SpecificObject(who), Until::EndOfTurn),
        );
        apply(&mut g, Effect::destroy(ChooseSpec::SpecificObject(who)));
        assert!(g.battlefield.contains(&who) && g.is_tapped(who));
    }
    if c.id == 67686 {
        g.turn.step = Some(Step::CombatDamage);
        execute_combat_damage_step(&mut g, &cs, false);
        check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
        assert!(!g.battlefield.contains(&x));
    }
    g.turn.step = Some(Step::EndCombat);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
    process(&mut g, q);
    if c.id == 67686 {
        assert!(g.stack.is_empty());
        return;
    }
    assert_eq!(g.stack.len(), 1);
    if c.id == 67684 {
        change(&mut g, x, Modification::ChangeController(B));
    }
    pop(&mut g);
    ctrl(&g, z, B);
    ctrl(
        &g,
        y,
        if matches!(c.id, 67680 | 67681 | 67684) {
            B
        } else {
            A
        },
    );
    if c.id == 67682 {
        assert_eq!(
            g.battlefield
                .iter()
                .filter(|&&id| g.current_controller(id) == Some(A))
                .count(),
            3
        );
    }
    if c.id == 67683 {
        g.move_object_by_effect(x, Zone::Exile).unwrap();
        refresh(&mut g);
        ctrl(&g, y, B);
    }
    if c.id == 67685 {
        change(
            &mut g,
            y,
            Modification::SetCardTypes(vec![CardType::Artifact]),
        );
        assert!(!g.current_is_creature(y));
        ctrl(&g, y, A);
    }
    if c.id == 68927 {
        cleanup(&mut g);
        ctrl(&g, y, A);
        change(&mut g, y, Modification::ChangeController(B));
        ctrl(&g, y, B);
    }
}
// Stage an announced spell or ability, retaining event information for
// effects which refer to the permanent that triggered the ability.
fn announce(g: &mut GameState, c: &Case, s: ObjectId, ts: Vec<Target>) {
    let mut e = if c.def.spell_effect.is_some() && !matches!(c.id, 26668 | 26669) {
        StackEntry::new(s, A)
    } else {
        let ps: Vec<_> = c
            .def
            .abilities
            .iter()
            .filter_map(|a| match &a.kind {
                AbilityKind::Triggered(t) => Some(t.effects.clone()),
                AbilityKind::Activated(t) => Some(t.effects.clone()),
                _ => None,
            })
            .collect();
        let p = match c.id {
            15065 | 15066 => &ps[1],
            22283 | 26875 | 34788 | 36932 => ps.last().unwrap(),
            _ => &ps[0],
        };
        let obj = g.object(s).unwrap();
        StackEntry::ability(s, A, p.clone()).with_source_info(obj.stable_id, obj.name.to_string())
    };
    if matches!(c.id, 61118 | 61119) {
        e = e.with_triggering_event(TriggerEvent::new_with_provenance(
            ironsmith::events::MutatedEvent::new(s, A),
            Default::default(),
        ));
    }
    if c.id == 67814 {
        let mut paid = OptionalCostsPaid::from_costs(&c.def.optional_costs);
        paid.pay_times(0, 1);
        g.object_mut(s).unwrap().optional_costs_paid = paid.clone();
        e = e.with_optional_costs_paid(paid);
    }
    if matches!(c.id, 41158 | 67814) {
        g.object_mut(s).unwrap().x_value = Some(1);
        e = e.with_x(1);
    }
    if c.id == 29107 {
        e = e.with_chosen_modes(Some(vec![1]));
    }
    g.push_to_stack(e.with_targets(ts));
}
fn exchange(c: &Case) {
    if c.id == 29934 {
        for (h, y) in [(0, 0), (0, 2), (2, 0), (2, 1)] {
            let mut g = game();
            let mut moved = vec![];
            for (n, z, dest) in [
                (h, Zone::Hand, Zone::Graveyard),
                (y, Zone::Graveyard, Zone::Hand),
            ] {
                for _ in 0..n {
                    let id = g.create_object_from_definition(&body().build(), A, z);
                    moved.push((g.object(id).unwrap().stable_id, dest));
                }
            }
            let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
            announce(&mut g, c, x, vec![]);
            pop(&mut g);
            for (key, dest) in moved {
                assert_eq!(
                    g.object(g.find_object_by_stable_id(key).unwrap())
                        .unwrap()
                        .zone,
                    dest
                );
            }
            assert_eq!(g.exile.len(), 1);
        }
        return;
    }
    let mut g = game();
    g.player_mut(B).unwrap().life = 9;
    let x = g.create_object_from_definition(&c.def, A, BF);
    announce(&mut g, c, x, vec![Target::Player(A), Target::Player(B)]);
    let mut h = g.clone();
    h.create_object_from_definition(&named("leyline-of-sanctity", "Leyline of Sanctity"), B, BF);
    refresh(&mut h);
    pop(&mut h);
    assert_eq!(
        (h.player(A).unwrap().life, h.player(B).unwrap().life),
        (20, 9)
    );
    pop(&mut g);
    assert_eq!(
        (g.player(A).unwrap().life, g.player(B).unwrap().life),
        (9, 20)
    );
}
fn control(c: &Case) {
    use CardType::*;
    let mut g = three();
    let s = g.create_object_from_definition(
        &c.def,
        if c.id == 10951 { B } else { A },
        if (c.def.spell_effect.is_some() && !matches!(c.id, 26668 | 26669)) || c.id == 20634 {
            Zone::Stack
        } else {
            BF
        },
    );
    let t = match c.id {
        12772 | 15065 | 15066 | 61118 | 61119 | 67814 => {
            CardDefinitionBuilder::new(CardId::new(), "Relic")
                .card_types(vec![Artifact])
                .mana_cost(ManaCost::from_generic(1))
                .build()
        }
        26875 => CardDefinitionBuilder::new(CardId::new(), "Island")
            .card_types(vec![Land])
            .build(),
        36084 | 36085 => body().subtypes(vec![Subtype::Dragon]).build(),
        _ => body().build(),
    };
    let owner = if c.id == 29107 { A } else { B };
    let x = g.create_object_from_definition(&t, owner, BF);
    if c.id == 10951 {
        // Two permanents. A prior effect gave the opponent's creature to Alice.

        change(&mut g, s, Modification::ChangeController(A));
        ctrl(&g, s, A);
        announce(&mut g, c, s, vec![Target::Player(B)]);
        pop(&mut g);
        ctrl(&g, s, B);
        return;
    }
    if c.id == 29107 {
        change(&mut g, x, Modification::ChangeController(B));
        ctrl(&g, x, B);
    }
    if c.id == 21893 {
        g.object_mut(s).unwrap().mana_spent_to_cast.blue = 5;
    }
    let giant = if matches!(c.id, 26668 | 26669) {
        let y =
            g.create_object_from_definition(&body().subtypes(vec![Subtype::Giant]).build(), A, BF);
        assert!(g.attach_object_to_target(s, AttachmentTarget::Object(y)));
        Some(y)
    } else {
        None
    };
    let aura = if c.id == 54860 {
        let y = g.create_object_from_definition(&named("pacifism", "Pacifism"), B, BF);
        assert!(g.attach_object_to_target(y, AttachmentTarget::Object(x)));
        g.tap(s);
        Some(y)
    } else {
        None
    };
    let ours = if matches!(c.id, 36084 | 36085) {
        let y = g.create_object_from_definition(&t, A, BF);
        g.tap(x);
        g.tap(y);
        Some(y)
    } else {
        None
    };
    if c.id == 17791 || c.id == 36932 {
        g.tap(x);
    }
    let ts = match c.id {
        20634 | 26875 => vec![Target::Player(B)],
        29107 | 36084 | 36085 => vec![],
        _ => vec![Target::Object(x)],
    };
    refresh(&mut g);
    announce(&mut g, c, s, ts);
    if c.id == 26668 {
        g.move_object_by_effect(s, Zone::Exile).unwrap();
        pop(&mut g);
        ctrl(&g, x, B);
        return;
    }
    if c.id == 73527 {
        let mut h = g.clone();
        h.add_counters(x, CounterType::PlusOnePlusOne, 2);
        refresh(&mut h);
        pop(&mut h);
        ctrl(&h, x, B);
    }
    pop(&mut g);
    ctrl(&g, x, A);
    if c.id == 22283 {
        ctrl(&g, s, B);
    }
    if let Some(y) = ours {
        assert!(!g.is_tapped(y) && !g.is_tapped(x));
    }
    if matches!(c.id, 17791 | 36932) {
        assert!(!g.is_tapped(x));
    }
    if let Some(y) = giant {
        change(&mut g, y, Modification::ChangeController(B));
        change(&mut g, s, Modification::ChangeController(B));
        ctrl(&g, s, B);
        ctrl(&g, x, A);
        g.move_object_by_effect(s, Zone::Exile).unwrap();
        refresh(&mut g);
        ctrl(&g, x, B);
        return;
    }
    if let Some(y) = aura {
        assert!(g.is_tapped(s));
        assert!(g.can_untap(s));
        g.untap(s);
        refresh(&mut g);
        ctrl(&g, x, A);
        g.move_object_by_effect(y, Zone::Exile).unwrap();
        refresh(&mut g);
        ctrl(&g, x, B);
        return;
    }
    if matches!(c.id, 73527 | 21893) {
        g.add_counters(x, CounterType::PlusOnePlusOne, 7);
        refresh(&mut g);
        ctrl(&g, x, A);
    }
    if c.id == 61118 {
        change(
            &mut g,
            x,
            Modification::SetCardTypes(vec![Artifact, Creature]),
        );
        assert!(g.current_is_creature(x));
        ctrl(&g, x, A);
    }
    if c.id == 34788 {
        change(&mut g, s, Modification::ChangeController(B));
        ctrl(&g, s, B);
        ctrl(&g, x, A);
    }
    if c.id == 20634 {
        g.move_object_by_effect(s, BF).unwrap();
        let em = *g.battlefield.iter().find(|&&id| id != x).unwrap();
        g.move_object_by_effect(em, Zone::Exile).unwrap();
        refresh(&mut g);
        ctrl(&g, x, A);
    }
    if matches!(c.id, 17791 | 36084 | 61119 | 67814) {
        g.move_object_by_effect(s, Zone::Exile).unwrap();
        refresh(&mut g);
        ctrl(&g, x, A);
    }
    cleanup(&mut g);
    ctrl(&g, x, if c.id == 17791 { B } else { A });
    if c.id == 26875 {
        change(&mut g, x, Modification::ChangeController(B));
        ctrl(&g, x, B);
    }
    if matches!(c.id, 12772 | 15065 | 22283 | 61119) {
        let mut h = g.clone();
        assert!(h.leave_game(B).unwrap());
        assert!(!h.battlefield.contains(&x));
    }
    if matches!(c.id, 12772 | 15066 | 22283 | 36084 | 36932 | 61119 | 67814) {
        assert!(g.leave_game(A).unwrap());
        refresh(&mut g);
        ctrl(&g, x, B);
        if c.id == 22283 {
            assert!(!g.battlefield.contains(&s));
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "alexios" => alexios(c),
        "vale" => vale(c),
        "wretched" => wretched(c),
        "exchange" => exchange(c),
        "control" => control(c),
        _ => unreachable!(),
    }
}
