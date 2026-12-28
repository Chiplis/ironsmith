//! Observe the difference between a destruction attempt, successful destruction,
//! and a permanent reaching the graveyard. Exercise one-shot shields twice.
use super::*;
use ironsmith::{
    AbilityKind, ChooseSpec, ColorSet, DecisionMaker, Effect, EffectContext, EffectExecutor,
    LegalAction, ManaCost, ManaSymbol, ObjectKind, StackEntry, Step, Subtype, Target, TriggerQueue,
    Until,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::BooleanContext,
    effects::{DealDamageEffect, DestroyEffect},
    game_loop::{
        check_and_apply_sbas, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
const FIELD: Zone = Zone::Battlefield;
const GY: Zone = Zone::Graveyard;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
const MINUS: CounterType = CounterType::MinusOneMinusOne;
struct Pick(bool);
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Pick(true))
        .unwrap()
        .expect_complete();
}
fn run_entry(g: &mut GameState, e: StackEntry) {
    g.push_to_stack(e);
    resolve(g);
}
fn queue(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    check_and_apply_sbas(g, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn sba(g: &mut GameState) {
    let _ = queue(g);
}
fn ability(c: &Case, s: ObjectId, trigger: bool, to: Option<ObjectId>) -> StackEntry {
    let p = c
        .def
        .abilities
        .iter()
        .find_map(|a| match &a.kind {
            AbilityKind::Triggered(t) if trigger => Some(t.effects.clone()),
            AbilityKind::Activated(t) if !trigger => Some(t.effects.clone()),
            _ => None,
        })
        .unwrap();
    StackEntry::ability(s, A, p).with_targets(to.into_iter().map(Target::Object).collect())
}
fn activate(g: &mut GameState, s: ObjectId) {
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==s))
        .expect("activation available");
    super::myriad::act(g, A, a, &mut First).unwrap();
}
fn cast(c: &Case, g: &mut GameState, to: Option<ObjectId>) {
    let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let mut e = StackEntry::new(src, A).with_targets(to.into_iter().map(Target::Object).collect());
    if c.id == 38096 {
        e.x_value = Some(3);
        g.object_mut(src).unwrap().x_value = Some(3);
    }
    run_entry(g, e);
}
fn shield(g: &mut GameState, x: ObjectId) {
    let src = g.new_object_id();
    run_entry(
        g,
        StackEntry::ability(
            src,
            A,
            vec![Effect::regenerate(
                ChooseSpec::SpecificObject(x),
                Until::EndOfTurn,
            )],
        ),
    );
}
fn destroy(g: &mut GameState, x: ObjectId) {
    DestroyEffect::with_spec(ChooseSpec::SpecificObject(x))
        .execute(g, &mut EffectContext::new_default(x, A))
        .unwrap();
}
fn hit(g: &mut GameState, s: ObjectId, x: ObjectId, n: i32) {
    let p = g.current_controller(s).unwrap();
    DealDamageEffect::new(n, ChooseSpec::SpecificObject(x))
        .execute(g, &mut EffectContext::new_default(s, p))
        .unwrap();
}
fn body() -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![Subtype::Human])
        .power_toughness(PowerToughness::fixed(3, 4))
        .mana_cost(ManaCost::from_generic(3))
}
fn place(g: &mut GameState, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(&body().build(), p, FIELD)
}
fn actual(route: &str, name: &str) -> CardDefinition {
    super::subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|x| g.object(*x).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn step(g: &mut GameState, end: bool) {
    g.turn.phase = if end { Phase::Ending } else { Phase::Beginning };
    g.turn.step = Some(if end { Step::End } else { Step::Upkeep });
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    stack(g, q);
}
fn target_destroy(c: &Case) {
    for mode in 0..if matches!(c.id, 35827 | 66028 | 70055) {
        3
    } else {
        2
    } {
        let mut g = game();
        let ty = match c.id {
            4272 => CardType::Enchantment,
            17578 | 31204 | 58273 | 66028 | 70055 => CardType::Artifact,
            54703 => CardType::Land,
            _ => CardType::Creature,
        };
        let d = body().card_types(vec![ty]).build();
        let x = g.create_object_from_definition(&d, B, FIELD);
        let key = g.object(x).unwrap().stable_id;
        let other = place(&mut g, B);
        if mode == 1 {
            shield(&mut g, x);
        }
        if mode == 2 {
            g.create_object_from_definition(&actual("rest-in-peace", "Rest in Peace"), A, FIELD);
            g.refresh_continuous_state().unwrap();
        }
        match c.id {
            3942 => {
                g.create_object_from_definition(&d, B, Zone::Hand);
            }
            4272 => {
                g.create_object_from_definition(&d, A, Zone::Library);
            }
            22234 => {
                g.add_counters(x, CounterType::Doom, 1);
            }
            54300 => {
                g.add_counters(x, PLUS, 1);
            }
            54703 => {
                g.create_object_from_definition(&d, B, GY);
            }
            _ => {}
        }
        let mut src = None;
        if matches!(c.id, 1835 | 22234 | 28840 | 31204 | 35827 | 66028 | 70055) {
            let s = g.create_object_from_definition(&c.def, A, FIELD);
            src = Some(s);
            if c.id == 28840 {
                // Grimgrin targets a defending player's creature. Establish that
                // player through the attack instead of inventing a bare trigger.
                g.untap(s);
                g.remove_summoning_sickness(s);
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                let mut q = TriggerQueue::new();
                let mut combat = ironsmith::CombatState::default();
                ironsmith::apply_attacker_declarations(
                    &mut g,
                    &mut combat,
                    &mut q,
                    &[ironsmith::AttackerDeclaration {
                        creature: s,
                        target: ironsmith::AttackTarget::Player(B),
                    }],
                )
                .unwrap();
                g.combat = Some(combat);
                struct AttackPick(ObjectId);
                impl DecisionMaker for AttackPick {
                    fn decide_targets(
                        &mut self,
                        _: &GameState,
                        c: &ironsmith::decisions::context::TargetsContext,
                    ) -> Vec<Target> {
                        let target = Target::Object(self.0);
                        assert!(c.requirements[0].legal_targets.contains(&target));
                        vec![target]
                    }
                }
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut AttackPick(x)).unwrap();
                assert_eq!(g.stack.last().unwrap().targets, [Target::Object(x)]);
                resolve(&mut g);
            } else {
                let e = ability(
                    c,
                    s,
                    matches!(c.id, 66028 | 70055),
                    (c.id != 22234).then_some(x),
                );
                run_entry(&mut g, e);
            }
        } else {
            cast(c, &mut g, Some(x));
        }
        assert_eq!(
            g.battlefield.contains(&x),
            mode == 1,
            "destruction mode {mode}"
        );
        if mode == 2 {
            assert_eq!(
                g.object(g.find_object_by_stable_id(key).unwrap())
                    .unwrap()
                    .zone,
                Zone::Exile
            );
        }
        match c.id {
            1835 => assert_eq!(g.counter_count(src.unwrap(), CounterType::Charge), 1),
            3942 => assert!(g.player(B).unwrap().hand.is_empty()),
            4272 => assert_eq!(g.player(A).unwrap().hand.len(), 1),
            15886 => assert_eq!(g.player(A).unwrap().life, 24),
            16667 | 35827 | 66028 => assert_eq!(
                tokens(&g).len(),
                usize::from(mode == 0),
                "token mode {mode}"
            ),
            17578 => assert_eq!(g.player(A).unwrap().life, 23),
            22234 if mode == 1 => assert_eq!(g.counter_count(x, CounterType::Doom), 1),
            28840 => assert_eq!(g.counter_count(src.unwrap(), PLUS), 1),
            31204 => assert_eq!(g.calculated_power(src.unwrap()), Some(8)),
            50752 => assert_eq!(g.calculated_power(other), Some(1)),
            54300 => assert_eq!(tokens(&g).len(), 1),
            54703 => assert_eq!(g.player(B).unwrap().life, if mode == 1 { 19 } else { 18 }),
            70055 => assert_eq!(
                g.player(B).unwrap().life,
                if mode == 0 { 19 } else { 20 },
                "damage mode {mode}"
            ),
            _ => {}
        }
    }
}
fn mass(c: &Case) {
    for save in [false, true] {
        let mut g = game();
        let d = if matches!(c.id, 5083 | 25022) {
            body().card_types(vec![CardType::Artifact]).build()
        } else {
            body().flying().build()
        };
        let x = g.create_object_from_definition(&d, B, FIELD);
        let y = g.create_object_from_definition(&d, A, FIELD);
        let disk = matches!(c.id, 40375 | 45058);
        let src = if matches!(c.id, 5083 | 74919 | 40375 | 45058) {
            Some(g.create_object_from_definition(&c.def, A, FIELD))
        } else {
            None
        };
        let protected = if disk { src.unwrap() } else { x };
        if save {
            shield(&mut g, protected);
        }
        if let Some(s) = src {
            if disk {
                g.remove_summoning_sickness(s);
                g.untap(s);
                super::myriad::fund(&mut g, "1");
                activate(&mut g, s);
                assert!(g.battlefield.contains(&s));
                resolve(&mut g);
            } else {
                run_entry(&mut g, ability(c, s, true, None));
            }
        } else {
            cast(c, &mut g, None);
        }
        assert!(!g.battlefield.contains(&y));
        assert_eq!(g.battlefield.contains(&protected), save);
        let count = if save { 1 } else { 2 };
        match c.id {
            5083 | 74919 => assert_eq!(g.counter_count(src.unwrap(), PLUS), count as u32),
            7077 => {
                let ts = tokens(&g);
                assert_eq!(ts.len(), count);
                assert!(ts.iter().all(|x| g.is_tapped(*x)));
            }
            15820 => assert_eq!(
                (g.player(A).unwrap().life, g.player(B).unwrap().life),
                (19, if save { 20 } else { 19 })
            ),
            25022 => assert_eq!(g.player(A).unwrap().life, 20 + 2 * count as i32),
            30497 => assert_eq!(g.player(A).unwrap().life, 17 - count as i32),
            48940 => {
                let ts = tokens(&g);
                assert_eq!(ts.len(), 1);
                assert_eq!(g.calculated_power(ts[0]), Some(count as i32));
                assert_eq!(g.calculated_toughness(ts[0]), Some(count as i32));
            }
            _ => assert!(!g.battlefield.contains(&x)),
        }
    }
}
fn damage(c: &Case) {
    for save in [false, true] {
        let mut g = game();
        let tough = match c.id {
            50782 => 1,
            50783 => 2,
            9813 | 32734 => 5,
            _ => 3,
        };
        let x = if c.id == 2176 {
            g.create_object_from_definition(&c.def, A, FIELD)
        } else {
            g.create_object_from_definition(
                &body()
                    .color_indicator(ColorSet::WHITE)
                    .power_toughness(PowerToughness::fixed(3, tough))
                    .build(),
                B,
                FIELD,
            )
        };
        let key = g.object(x).unwrap().stable_id;
        if save && c.id != 32734 {
            shield(&mut g, x);
        }
        match c.id {
            2176 => {
                g.mark_damage(x, 1);
                g.refresh_continuous_state().unwrap();
                ironsmith::turn::execute_cleanup_step(&mut g);
                assert_eq!(g.damage_on(x), 1);
                if save {
                    shield(&mut g, x);
                }
                destroy(&mut g, x);
            }
            21865 | 38572 | 71582 => {
                let src = if c.id == 71582 {
                    cast(c, &mut g, None);
                    place(&mut g, A)
                } else {
                    g.create_object_from_definition(&c.def, A, FIELD)
                };
                hit(&mut g, src, x, 3);
            }
            _ => {
                cast(c, &mut g, Some(x));
                if matches!(c.id, 9813 | 32734) {
                    assert_eq!(g.damage_on(x), 3);
                    if c.id == 32734 && save {
                        shield(&mut g, x);
                    }
                    destroy(&mut g, x);
                }
            }
        }
        sba(&mut g);
        let lives = save && !matches!(c.id, 9813 | 32734 | 50782);
        assert_eq!(g.battlefield.contains(&x), lives);
        if lives {
            assert!(g.is_tapped(x));
            assert_eq!(g.damage_on(x), 0);
            if c.id == 50783 {
                assert_eq!(g.calculated_toughness(x), Some(1));
            }
        } else {
            let new = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(
                g.object(new).unwrap().zone,
                if matches!(c.id, 9813 | 2535) {
                    Zone::Exile
                } else {
                    GY
                }
            );
        }
    }
}
fn debt(c: &Case) {
    for control in [false, true] {
        let mut g = game();
        let p = if c.id == 15962 && !control { A } else { B };
        let d = if c.id == 15963 && !control {
            body().indestructible().build()
        } else {
            body().build()
        };
        let x = g.create_object_from_definition(&d, p, FIELD);
        cast(c, &mut g, Some(x));
        assert_eq!(g.current_controller(x), Some(p));
        assert!(!g.is_tapped(x));
        if c.id == 15961 && !control {
            ironsmith::turn::execute_cleanup_step(&mut g);
            g.next_turn();
            shield(&mut g, x);
        }
        destroy(&mut g, x);
        assert!(g.battlefield.contains(&x));
        assert_eq!(g.is_tapped(x), control || c.id != 15963);
        assert_eq!(
            g.current_controller(x),
            Some(if control || c.id == 15962 { A } else { B })
        );
    }
}
fn shields(c: &Case) {
    for mode in 0..match c.id {
        72089 => 5,
        _ => 2,
    } {
        let mut g = game();
        let x = match c.id {
            30183 | 76049 => place(&mut g, A),
            52956 => {
                let d = CardDefinitionBuilder::new(CardId::new(), "Walker")
                    .card_types(vec![CardType::Planeswalker])
                    .build();
                let x = g.create_object_from_definition(&d, A, FIELD);
                g.add_counters(x, CounterType::Loyalty, 3);
                x
            }
            _ => g.create_object_from_definition(&c.def, A, FIELD),
        };
        match c.id {
            30183 => {
                cast(c, &mut g, Some(x));
                assert_eq!(g.player(A).unwrap().life, 24);
                if mode == 1 {
                    destroy(&mut g, x);
                    assert!(g.is_tapped(x));
                    assert_eq!(g.player(A).unwrap().life, 24);
                }
            }
            43712 => {
                for _ in 0..3 {
                    if mode == 1 {
                        g.mark_damage(x, 100);
                        sba(&mut g);
                    } else {
                        destroy(&mut g, x);
                    }
                    assert!(g.battlefield.contains(&x));
                    assert_eq!(g.damage_on(x), 0);
                    assert!(g.is_tapped(x));
                }
            }
            52956 => {
                cast(c, &mut g, Some(x));
                if mode == 0 {
                    destroy(&mut g, x);
                } else {
                    g.remove_counters(x, CounterType::Loyalty, 3, None, None);
                }
                sba(&mut g);
                assert_eq!(g.battlefield.contains(&x), mode == 0);
            }
            76049 => {
                let y = place(&mut g, A);
                let b = place(&mut g, B);
                cast(c, &mut g, None);
                let z = place(&mut g, A);
                for id in [
                    if mode == 0 { x } else { y },
                    if mode == 0 { y } else { x },
                    b,
                    z,
                ] {
                    destroy(&mut g, id);
                }
                assert_eq!(g.battlefield.len(), 2);
                for id in [x, y] {
                    assert!(g.is_tapped(id));
                    destroy(&mut g, id);
                }
                assert!(g.battlefield.is_empty());
            }
            59642 => {
                let y = place(&mut g, A);
                super::myriad::fund(&mut g, "1b");
                activate(&mut g, x);
                if mode == 1 {
                    g.move_object_by_effect(y, Zone::Exile).unwrap();
                }
                resolve(&mut g);
                destroy(&mut g, x);
                assert!(g.battlefield.contains(&x));
                assert!(g.is_tapped(x));
            }
            _ => {
                let y = place(&mut g, A);
                activate(&mut g, x);
                assert!(!g.battlefield.contains(&y));
                if c.id == 72091 && mode == 0 {
                    destroy(&mut g, x);
                    resolve(&mut g);
                    assert!(!g.battlefield.contains(&x));
                    continue;
                }
                resolve(&mut g);
                match (c.id, mode) {
                    (72089, 1) => {
                        g.add_counters(x, MINUS, 20);
                        sba(&mut g);
                    }
                    (72089, 2) => run_entry(
                        &mut g,
                        StackEntry::ability(x, A, vec![Effect::sacrifice_source()]),
                    ),
                    (72089, 3) => {
                        ironsmith::turn::execute_cleanup_step(&mut g);
                        g.next_turn();
                        destroy(&mut g, x);
                    }
                    (72090, _) | (72089, 4) => {
                        let d = body().deathtouch().build();
                        let src = g.create_object_from_definition(&d, B, FIELD);
                        hit(&mut g, src, x, 1);
                        if c.id == 72090 && mode == 1 {
                            g.mark_damage(x, 10);
                        }
                        assert!(g.has_deathtouch_damage_since_sba(x));
                        sba(&mut g);
                    }
                    _ => destroy(&mut g, x),
                }
                if c.id == 72089 && (1..=3).contains(&mode) {
                    assert!(!g.battlefield.contains(&x));
                } else {
                    assert!(g.battlefield.contains(&x));
                    assert!(g.is_tapped(x));
                    assert_eq!(g.damage_on(x), 0);
                    destroy(&mut g, x);
                    assert!(!g.battlefield.contains(&x));
                }
            }
        }
    }
}
fn sacrifice(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, FIELD);
    super::myriad::fund(&mut g, "b");
    activate(&mut g, src);
    assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
    assert!(g.battlefield.is_empty());
    if c.id == 28104 {
        assert_eq!(g.stack[0].targets, vec![Target::Object(src)]);
    }
    resolve(&mut g);
    assert!(g.battlefield.is_empty());
    assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
}
fn cost(c: &Case) {
    for damaged in [false, true] {
        let mut g = game();
        let x = g.create_object_from_definition(&c.def, A, FIELD);
        let scars = c.id == 16326;
        let ty = if scars { MINUS } else { PLUS };
        g.add_counters(x, ty, 2);
        super::myriad::fund(&mut g, "b");
        if damaged && !scars {
            g.mark_damage(x, 1);
        }
        assert_eq!(
            g.calculated_toughness(x),
            Some(match c.id {
                16326 => 5,
                21997 => 3,
                _ => 2,
            })
        );
        let key = g.object(x).unwrap().stable_id;
        activate(&mut g, x);
        let lives = scars || !damaged;
        // A priority action may already have performed lethal damage SBAs.
        if g.battlefield.contains(&x) {
            assert_eq!(g.counter_count(x, ty), if c.id == 21997 { 0 } else { 1 });
        }
        sba(&mut g);
        if !lives {
            let dead = g.find_object_by_stable_id(key).unwrap();
            assert!(g.player(A).unwrap().graveyard.contains(&dead));
            assert_eq!(g.stack.len(), 1);
        }
        assert_eq!(g.battlefield.contains(&x), lives);
        if scars {
            assert_eq!(g.calculated_toughness(x), Some(6));
        }
        resolve(&mut g);
        if lives {
            if scars && damaged {
                g.mark_damage(x, 5);
                sba(&mut g);
                assert_eq!(g.damage_on(x), 5);
                assert!(!g.is_tapped(x));
            }
            destroy(&mut g, x);
            assert!(g.is_tapped(x));
            assert_eq!(g.damage_on(x), 0);
        } else {
            assert!(g.battlefield.is_empty());
        }
    }
}
fn targets(c: &Case) {
    for late in [false, true] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, FIELD);
        let mut d = body().build();
        d.card.name = "Vampire".to_owned();
        let plain = g.create_object_from_definition(&d, A, FIELD);
        let vamp = g.create_object_from_definition(
            &body()
                .subtypes(vec![Subtype::Vampire])
                .power_toughness(PowerToughness::fixed(5, 5))
                .build(),
            B,
            FIELD,
        );
        let p = c
            .def
            .abilities
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Activated(t) => Some(&t.effects),
                _ => None,
            })
            .unwrap();
        let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            &g,
            p,
            A,
            Some(src),
            None,
        );
        let legal = |x| req[0].legal_targets.contains(&Target::Object(x));
        let id = match c.id {
            3773 => {
                assert!(legal(plain) && legal(vamp));
                if late { vamp } else { plain }
            }
            5292 | 5293 => {
                assert!(!legal(src) && !legal(plain) && legal(vamp));
                vamp
            }
            7801 => {
                assert!(legal(src));
                src
            }
            _ => {
                assert!(!legal(plain) && legal(vamp));
                vamp
            }
        };
        let e = ability(c, src, false, Some(id));
        if c.id == 71926 && !late {
            g.add_counters(id, MINUS, 1);
        }
        run_entry(&mut g, e);
        if c.id == 71926 && late {
            g.add_counters(id, MINUS, 1);
        }
        destroy(&mut g, id);
        assert_eq!(g.battlefield.contains(&id), c.id != 71926 || late);
    }
}
fn past(c: &Case) {
    let mut g = game();
    let src =
        g.create_object_from_definition(&c.def, A, if c.id == 22876 { Zone::Stack } else { FIELD });
    let x = place(&mut g, B);
    let y = place(&mut g, B);
    let dealer = place(&mut g, A);
    shield(&mut g, x);
    let amount = if c.id == 74897 { 2 } else { 4 };
    hit(&mut g, dealer, x, amount);
    if amount == 2 {
        destroy(&mut g, x);
    } else {
        sba(&mut g);
    }
    assert!(g.is_tapped(x));
    assert_eq!(g.damage_on(x), 0);
    let trigger = matches!(c.id, 23712 | 31396);
    let p = if c.id == 22876 {
        c.def.spell_effect.as_ref().unwrap()
    } else {
        c.def
            .abilities
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Triggered(t) if trigger => Some(&t.effects),
                AbilityKind::Activated(t) if !trigger => Some(&t.effects),
                _ => None,
            })
            .unwrap()
    };
    let mode = [1usize];
    let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        &g,
        p,
        A,
        Some(src),
        if c.id == 31396 { Some(&mode) } else { None },
    );
    assert!(req[0].legal_targets.contains(&Target::Object(x)));
    if c.id != 74897 {
        assert!(!req[0].legal_targets.contains(&Target::Object(y)));
    }
    let mut e = if c.id == 22876 {
        StackEntry::new(src, A).with_targets(vec![Target::Object(x)])
    } else {
        ability(c, src, trigger, Some(x))
    };
    if c.id == 31396 {
        e.chosen_modes = Some(mode.to_vec());
    }
    run_entry(&mut g, e);
    if c.id == 74897 {
        assert_eq!(g.damage_on(x), 2);
    } else {
        assert!(!g.battlefield.contains(&x));
    }
}
fn gisa(c: &Case) {
    for live in [false, true] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, FIELD);
        if !live {
            g.move_object_by_effect(src, Zone::Hand).unwrap();
        }
        let victim = actual("guardian-automaton", "Guardian Automaton");
        let x = g.create_object_from_definition(&victim, B, FIELD);
        let key = g.object(x).unwrap().stable_id;
        destroy(&mut g, x);
        let q = queue(&mut g);
        assert_eq!(q.entries.len(), usize::from(!live));
        assert_eq!(
            g.object(g.find_object_by_stable_id(key).unwrap())
                .unwrap()
                .zone,
            if live { Zone::Exile } else { GY }
        );
        if live && c.id == 26942 {
            step(&mut g, false);
            resolve(&mut g);
            let id = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(g.current_controller(id), Some(A));
            assert!(g.is_summoning_sick(id));
            assert!(!super::myriad::attacks(&g, &[(id, B)]));
            g.remove_summoning_sickness(id);
            assert!(super::myriad::attacks(&g, &[(id, B)]));
        }
    }
}
fn star(c: &Case) {
    for before in [false, true] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, FIELD);
        let use_shield = |g: &mut GameState| {
            run_entry(g, ability(c, src, false, None));
            destroy(g, src);
            assert!(g.battlefield.contains(&src));
        };
        if before {
            use_shield(&mut g);
            assert_eq!(g.regenerated_this_turn_count(src), 1, "shield replacement");
        }
        step(&mut g, true);
        assert_eq!(g.stack.len(), usize::from(before), "end trigger");
        if before {
            if c.id == 61702 {
                use_shield(&mut g);
            }
            resolve(&mut g);
        }
        assert_eq!(
            tokens(&g).len(),
            if before {
                if c.id == 61702 { 2 } else { 1 }
            } else {
                0
            }
        );
        if c.id == 61699 || !before {
            use_shield(&mut g);
            let q = queue(&mut g);
            assert!(q.entries.is_empty());
            assert_eq!(tokens(&g).len(), usize::from(before));
        }
    }
}
fn mantle(c: &Case) {
    for variant in [false, true] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, FIELD);
        let d = if c.id == 45398 {
            actual("tel-jilad-chosen", "Tel-Jilad Chosen")
        } else {
            body().color_indicator(ColorSet::GREEN).build()
        };
        let x = g.create_object_from_definition(&d, A, FIELD);
        let key = g.object(x).unwrap().stable_id;
        if matches!(c.id, 45396 | 45397) || (c.id == 45399 && variant) {
            assert_eq!(g.current_colors(x), Some(ColorSet::GREEN));
            assert!(g.attach_object_to_target(src, AttachmentTarget::Object(x)));
        } else {
            let other = place(&mut g, A);
            if c.id == 45398 && variant {
                assert!(g.attach_object_to_target(src, AttachmentTarget::Object(other)));
            }
            g.mark_damage(x, 99);
            if c.id == 45394 {
                g.mark_damage(other, 99);
            }
            let mut q = queue(&mut g);
            let count = if c.id == 45394 { 2 } else { 1 };
            assert_eq!(q.entries.len(), count);
            if variant {
                q.entries.reverse();
            }
            super::myriad::fund(&mut g, if count == 2 { "8" } else { "4" });
            stack(&mut g, q);
            assert_eq!(g.stack.len(), count);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 4 * count as u32);
            let moved = c.id == 45395 && variant;
            if moved {
                let id = g.find_object_by_stable_id(key).unwrap();
                g.move_object_by_effect(id, Zone::Exile).unwrap();
            }
            let pay = c.id != 45401 || variant;
            for _ in 0..count {
                let prior = g.battlefield.clone();
                resolve_stack_entry_with(&mut g, &mut Pick(pay))
                    .unwrap()
                    .expect_complete();
                let entered: Vec<_> = g
                    .battlefield
                    .iter()
                    .filter(|id| !prior.contains(id))
                    .copied()
                    .collect();
                assert_eq!(entered.len(), usize::from(pay && !moved));
                if pay && !moved && c.id != 45398 {
                    assert_eq!(g.current_controller(entered[0]), Some(A));
                    assert_eq!(
                        g.object(src).unwrap().attached_to,
                        Some(AttachmentTarget::Object(entered[0]))
                    );
                }
            }
            assert_eq!(
                g.player(A).unwrap().mana_pool.total(),
                if pay { 0 } else { 4 }
            );
            if moved || !pay {
                assert_eq!(
                    g.object(g.find_object_by_stable_id(key).unwrap())
                        .unwrap()
                        .zone,
                    if moved { Zone::Exile } else { GY }
                );
                continue;
            }
            if c.id == 45398 {
                assert_eq!(
                    g.object(src).unwrap().attached_to,
                    variant.then_some(AttachmentTarget::Object(other))
                );
                continue;
            }
            if c.id == 45394 {
                assert_eq!(g.battlefield.len(), 3);
                continue;
            }
        }
        let next = g.find_object_by_stable_id(key).unwrap();
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.current_colors(next), Some(ColorSet::BLACK));
        assert_eq!(g.calculated_subtypes(next), vec![Subtype::Zombie]);
        assert!(g.detach_object_from_current_target(src));
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.current_colors(next), Some(ColorSet::GREEN));
        assert_eq!(g.calculated_subtypes(next), vec![Subtype::Human]);
        ironsmith::turn::execute_cleanup_step(&mut g);
        g.next_turn();
        assert!(g.battlefield.contains(&next));
    }
}
fn separator(c: &Case) {
    for extra in [false, true] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, FIELD);
        let sage = || {
            super::subject(&json!({
                "route":"sage-of-ancient-lore",
                "faces":["Sage of Ancient Lore","Werewolf of Ancient Hunger"]
            }))
            .remove(0)
        };
        let d = match c.id {
            60929 if extra => actual("liliana-s-elite", "Liliana's Elite"),
            60929 | 60931 | 60936 => sage(),
            60930 if extra => actual("arcbound-worker", "Arcbound Worker"),
            60930 => actual("elvish-visionary", "Elvish Visionary"),
            60935 => actual("soul-warden", "Soul Warden"),
            60932 => actual("walking-ballista", "Walking Ballista"),
            _ => body()
                .mana_cost(ManaCost::from_pips(vec![
                    vec![ManaSymbol::Blue],
                    vec![ManaSymbol::Blue],
                ]))
                .build(),
        };
        let n = if extra { 4 } else { 2 };
        for _ in 0..n {
            g.create_object_from_definition(&body().build(), A, Zone::Hand);
        }
        g.create_object_from_definition(&body().build(), A, Zone::Library);
        let x = g.create_object_from_definition(&d, A, GY);
        let key = g.object(x).unwrap().stable_id;
        run_entry(&mut g, ability(c, src, false, Some(x)));
        assert_eq!(
            g.object(g.find_object_by_stable_id(key).unwrap())
                .unwrap()
                .zone,
            Zone::Exile
        );
        let ts = tokens(&g);
        assert_eq!(ts.len(), 2);
        let one = |t| {
            *ts.iter()
                .find(|&&id| g.calculated_subtypes(id).contains(&t))
                .unwrap()
        };
        let spirit = one(Subtype::Spirit);
        let zombie = *ts
            .iter()
            .find(|&&id| id != spirit && g.calculated_subtypes(id).contains(&Subtype::Zombie))
            .unwrap();
        assert_ne!(spirit, zombie);
        let mv = |id| {
            ironsmith::UnifiedObjectSnapshot::from_object(g.object(id).unwrap(), &g).mana_value()
        };
        match c.id {
            60929 | 60931 | 60936 => {
                let expected = if c.id == 60929 && extra { 1 } else { n };
                assert_eq!(g.calculated_power(spirit), Some(1));
                assert_eq!(g.calculated_toughness(spirit), Some(1));
                for _ in 0..2 {
                    assert_eq!(g.calculated_power(zombie), Some(expected));
                    assert_eq!(g.calculated_toughness(zombie), Some(expected));
                    g.create_object_from_definition(&body().build(), A, Zone::Hand);
                    g.refresh_continuous_state().unwrap();
                }
            }
            60930 if extra => assert_eq!(g.counter_count(spirit, PLUS), 1),
            60930 | 60935 => {
                let ids: Vec<_> = g
                    .turn_store
                    .turn_history
                    .event_records
                    .iter()
                    .filter_map(|r| {
                        r.event
                            .downcast::<ironsmith::events::EnterBattlefieldEvent>()
                    })
                    .map(|e| e.object)
                    .filter(|id| ts.contains(id))
                    .collect();
                if c.id == 60935 {
                    assert_eq!(ids, vec![spirit, zombie]);
                }
                let q = queue(&mut g);
                assert_eq!(q.entries.len(), 1);
                assert_eq!(q.entries[0].source, spirit);
                stack(&mut g, q);
                resolve(&mut g);
                if c.id == 60930 {
                    assert_eq!(g.player(A).unwrap().hand.len(), n as usize + 1);
                } else {
                    assert_eq!(g.player(A).unwrap().life, 21);
                }
            }
            60932 => {
                assert_eq!(mv(spirit), 0);
                assert_eq!(g.counter_count(spirit, PLUS), 0);
            }
            _ => {
                assert_eq!(g.current_colors(spirit), Some(ColorSet::BLUE));
                assert_eq!(mv(spirit), 2);
                assert_eq!(mv(zombie), 0);
            }
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "mantle" => mantle(c),
        "separator" => separator(c),
        "destroy" => target_destroy(c),
        "mass" => mass(c),
        "damage" => damage(c),
        "debt" => debt(c),
        "shield" => shields(c),
        "targets" => targets(c),
        "sac" => sacrifice(c),
        "cost" => cost(c),
        "past" => past(c),
        "gisa" => gisa(c),
        "star" => star(c),
        _ => unreachable!(),
    }
}
