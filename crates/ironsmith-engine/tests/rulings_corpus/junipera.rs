//! First Juniper section. Inspect payment, trigger and zone outcomes on the named cards.
use super::*;
use Target::{Object as O, Player as P};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo,
    CardType::*,
    CombatState, DecisionMaker, Effect, ManaCost, StackEntry, StaticAbility, Step, Subtype, Target,
    TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, TargetsContext},
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes as reqs,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
        validate_stack_entry_targets,
    },
    resolution::ResolutionProgram as Program,
    triggers::Trigger,
};
const BF: Zone = Zone::Battlefield;
const GY: Zone = Zone::Graveyard;
const ST: Zone = Zone::Stack;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn body(n: i32) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Creature])
        .mana_cost(ManaCost::from_generic(1))
        .power_toughness(PowerToughness::fixed(n, n))
}
fn unit(g: &mut GameState, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(&body(2).build(), p, BF)
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap();
    g.update_cant_effects();
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    refresh(g);
}
fn hide(g: &mut GameState, id: ObjectId) {
    change(g, id, Modification::AddAbility(StaticAbility::shroud()));
}
fn invalid(g: &GameState) -> bool {
    validate_stack_entry_targets(g, g.stack.last().unwrap())
        .unwrap()
        .2
}
fn program(g: &GameState, s: ObjectId, i: usize) -> (StackEntry, Program) {
    let o = g.object(s).unwrap();
    if o.zone == ST {
        return (
            StackEntry::new(s, A),
            o.spell_effect.as_deref().unwrap().clone(),
        );
    }
    let mut choices = o
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(j, a)| match &a.kind {
            AbilityKind::Triggered(t) => Some((j, t.effects.clone())),
            AbilityKind::Activated(t) => Some((j, t.effects.clone())),
            _ => None,
        });
    let (j, p) = if i == usize::MAX {
        choices.last()
    } else {
        choices.nth(i)
    }
    .expect("ability");
    (
        StackEntry::ability(s, A, p.clone())
            .with_source_info(o.stable_id, o.name.to_string())
            .with_ability_index(j),
        p,
    )
}
fn announce(g: &mut GameState, s: ObjectId, i: usize, ts: Vec<Target>) {
    refresh(g);
    let (mut e, p) = program(g, s, i);
    let r = reqs(g, &p, A, Some(s), None);
    for t in &ts {
        assert!(
            r.iter().any(|q| q.legal_targets.contains(t)),
            "missing legal target {t:?}"
        );
    }
    e.target_assignments = build_target_assignments(&r, &ts, 0).unwrap();
    e.targets = ts;
    g.push_to_stack(e);
    assert!(!invalid(g), "legal initially");
}
use ironsmith::{
    LegalAction, ManaSymbol, compute_legal_actions,
    decisions::context::{NumberContext, SelectObjectsContext},
    game_loop::execute_combat_damage_step,
};
struct Choice {
    ts: Vec<Target>,
    yes: bool,
    x: u32,
}
impl DecisionMaker for Choice {
    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
        self.ts.clone()
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.yes && c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.x.clamp(c.min, c.max)
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|o| o.legal)
            .take(if self.yes {
                c.max.unwrap_or(c.candidates.len())
            } else {
                c.min
            })
            .map(|o| o.id)
            .collect()
    }
}
fn pop_as(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(
        g,
        &mut Choice {
            ts: vec![],
            yes,
            x: 4,
        },
    )
    .unwrap()
    .expect_complete();
    refresh(g);
}
fn pop(g: &mut GameState) {
    pop_as(g, true)
}
fn pending(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == id);
    q
}
fn damage(g: &mut GameState, s: ObjectId, attacker: ObjectId) {
    let mut t = CombatState::default();
    t.attackers.push(AttackerInfo {
        creature: attacker,
        target: AttackTarget::Player(B),
    });
    execute_combat_damage_step(g, &t, false);
    let mut q = pending(g, s);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Choice {
            ts: vec![],
            yes: true,
            x: 0,
        },
    )
    .unwrap();
    assert_eq!(g.stack.len(), 1);
}
fn stock(g: &mut GameState, p: PlayerId, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&body(1).build(), p, Zone::Library);
    }
}
fn attack(g: &mut GameState, ds: &[(ObjectId, At)]) -> TriggerQueue {
    ready(g);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = ds
        .iter()
        .map(|(x, t)| AttackerDeclaration {
            creature: *x,
            target: t.clone(),
        })
        .collect::<Vec<_>>();
    apply_attacker_declarations_with_dm(g, &mut combat, &mut q, &ds, &mut First).unwrap();
    g.combat = Some(combat);
    q
}
fn block(g: &mut GameState, ds: &[(ObjectId, ObjectId)]) -> TriggerQueue {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut combat = g.combat.take().unwrap();
    let ds = ds
        .iter()
        .map(|&(b, x)| BlockerDeclaration {
            blocker: b,
            blocking: x,
        })
        .collect::<Vec<_>>();
    let mut q = TriggerQueue::new();
    apply_blocker_declarations(g, &mut combat, &mut q, &ds, B).unwrap();
    g.combat = Some(combat);
    q
}
use super::myriad::{act, fund};
use ironsmith::{
    AttackTarget as At, AttackerDeclaration, ChooseSpec, ObjectFilter, ObjectKind, Supertype,
    TotalCost,
    costs::{Cost, PaymentReason},
    decision::BlockerDeclaration,
    game_loop::{
        apply_attacker_declarations_with_dm, apply_blocker_declarations,
        generate_and_queue_step_triggers,
    },
    mana_payment::{
        ManaPaymentExecution, ManaPaymentRequest, execute_mana_payment_plan,
        plan_first_mana_payment,
    },
};
fn ready(g: &mut GameState) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    for x in g.battlefield.clone() {
        g.remove_summoning_sickness(x);
    }
    refresh(g);
}
fn put(g: &mut GameState, c: &Case) -> ObjectId {
    let s = g.create_object_from_definition(&c.def, A, BF);
    refresh(g);
    s
}
fn named(route: &str, n: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[n]})).remove(0)
}
fn step(g: &mut GameState, p: PlayerId, step: Step) -> TriggerQueue {
    g.turn.active_player = p;
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(step);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue, s: ObjectId, n: usize, ts: Vec<Target>) {
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Choice {
            ts,
            yes: true,
            x: 2,
        },
    )
    .unwrap();
}
fn offer(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
}
fn activations(g: &GameState, id: ObjectId) -> Vec<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
        .collect()
}
fn effect(g: &mut GameState, id: ObjectId, p: PlayerId, e: Effect) {
    g.push_to_stack(StackEntry::ability(id, p, vec![e]));
    pop(g);
}
fn krrik(c: &Case) {
    use ManaSymbol::*;
    for reason in [
        PaymentReason::CastSpell,
        PaymentReason::ActivateAbility,
        PaymentReason::TurnFaceUp,
        PaymentReason::Effect,
    ] {
        let g = &mut game();
        let z = if matches!(reason, PaymentReason::CastSpell) {
            ST
        } else {
            BF
        };
        let x = g.create_object_from_definition(&body(2).build(), A, z);
        let cost = match c.id {
            35671 => ManaCost::from_pips(vec![vec![Black, Red]]),
            35674 => ManaCost::from_generic(1),
            _ => ManaCost::from_symbols(vec![Black, Black]),
        };
        let mv = cost.mana_value();
        let mut r = ManaPaymentRequest::new(A, x, reason, cost.clone());
        r.allow_mana_abilities = false;
        assert!(plan_first_mana_payment(g, &r).is_err());
        put(g, c);
        r.life_payments = g.player_mana_life_payments(A, Some(x));
        assert!(!r.life_payments.is_empty());
        if c.id == 35674 {
            assert!(plan_first_mana_payment(g, &r).is_err());
            continue;
        }
        let plan = plan_first_mana_payment(g, &r).unwrap();
        assert_eq!(
            execute_mana_payment_plan(g, &r, &plan, &mut First).unwrap(),
            ManaPaymentExecution::Paid
        );
        assert_eq!(
            g.player(A).unwrap().life,
            if c.id == 35671 { 18 } else { 16 }
        );
        assert_eq!(cost.mana_value(), mv);
    }
}
fn early(c: &Case) {
    let g = &mut game();
    let s = put(g, c);
    match c.id {
        35702 => {
            for t in [
                vec![Subtype::Angel, Subtype::Dragon],
                vec![Subtype::Demon],
                vec![Subtype::Angel],
                vec![Subtype::Angel],
            ] {
                g.create_object_from_definition(&body(2).subtypes(t).build(), A, Zone::Library);
            }
            stock(g, A, 2);
            announce(g, s, 0, vec![]);
            // Keep the dual-typed card available for Dragon when choosing the Angel.
            struct Reveal;
            impl DecisionMaker for Reveal {
                fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                    c.can_accept
                }
                fn decide_objects(
                    &mut self,
                    g: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    let mut ids: Vec<_> = c
                        .candidates
                        .iter()
                        .filter(|o| o.legal)
                        .map(|o| o.id)
                        .collect();
                    ids.sort_by_key(|&x| {
                        if g.current_has_subtype(x, Subtype::Demon) {
                            0
                        } else if g.current_has_subtype(x, Subtype::Dragon) {
                            1
                        } else if g.current_has_subtype(x, Subtype::Angel) {
                            2
                        } else {
                            3
                        }
                    });
                    if c.max == Some(1)
                        && ids.iter().any(|&x| {
                            g.current_has_subtype(x, Subtype::Angel)
                                && !g.current_has_subtype(x, Subtype::Dragon)
                        })
                    {
                        ids.sort_by_key(|&x| g.current_has_subtype(x, Subtype::Dragon));
                    }
                    ids.into_iter().take(c.max.unwrap_or(3)).collect()
                }
            }
            resolve_stack_entry_with(g, &mut Reveal)
                .unwrap()
                .expect_complete();
            let h = &g.player(A).unwrap().hand;
            assert_eq!(h.len(), 3, "one Angel, one Demon, one Angel Dragon");
            for t in [Subtype::Angel, Subtype::Demon, Subtype::Dragon] {
                assert!(h.iter().any(|&x| g.current_has_subtype(x, t)));
            }
        }
        35725 | 35728 | 35729 => {
            let forest = g.create_object_from_definition(&named("forest", "Forest"), B, BF);
            let id = g.create_object_from_definition(
                &named("azorius-guildgate", "Azorius Guildgate"),
                B,
                Zone::Hand,
            );
            let key = g.object(id).unwrap().stable_id;
            g.turn.active_player = B;
            g.turn.priority_player = Some(B);
            act(g, B, LegalAction::PlayLand { land_id: id }, &mut First).unwrap();
            let x = g.find_object_by_stable_id(key).unwrap();
            assert!(g.is_tapped(x), "Guildgate should enter tapped when played");
            g.add_counters(x, PLUS, 2).unwrap();
            if c.id == 35728 {
                let i = g
                    .current_abilities(forest)
                    .unwrap()
                    .iter()
                    .position(|a| matches!(a.kind, AbilityKind::Activated(_)))
                    .unwrap();
                ironsmith::special_actions::perform_activate_mana_ability(
                    g, B, forest, i, &mut First,
                )
                .unwrap();
                assert!(g.stack.is_empty());
            }
            g.push_to_stack(StackEntry::ability(x, B, vec![Effect::gain_life(2)]));
            g.push_to_stack(StackEntry::ability(s, A, vec![Effect::gain_life(1)]));
            announce(g, s, 0, vec![]);
            pop(g);
            assert_eq!(g.stack.len(), 1);
            pop(g);
            assert!(g.is_tapped(x));
            assert_eq!(g.counter_count(x, PLUS), 2);
            assert_eq!(g.player(B).unwrap().life, 20);
            if c.id == 35728 {
                assert_eq!(g.player(B).unwrap().mana_pool.total(), 1);
            }
            effect(g, x, B, Effect::gain_life(2));
            assert_eq!(g.player(B).unwrap().life, 22);
        }
        35731 => {
            let d = body(3).mana_cost(ManaCost::from_generic(5)).build();
            let x = g.create_object_from_definition(&d, B, ST);
            g.push_to_stack(StackEntry::new(x, B));
            g.object_mut(x)
                .unwrap()
                .mana_spent_to_cast
                .add(ManaSymbol::Colorless, 2);
            let ev = ironsmith::TriggerEvent::new_with_provenance(
                ironsmith::events::SpellCastEvent::from_completed_cast(x, B, Zone::Hand, g),
                Default::default(),
            );
            let mut q = TriggerQueue::new();
            q.entries.extend(ironsmith::check_triggers(g, &ev));
            stack(g, q, s, 1, vec![P(B)]);
            pop(g);
            assert_eq!(g.player(B).unwrap().life, 15);
        }
        35739 | 35743 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Dark copy")
                .card_types(vec![Sorcery])
                .mana_cost(ManaCost::from_symbols(if c.id == 35739 {
                    vec![ManaSymbol::X, ManaSymbol::Black]
                } else {
                    vec![ManaSymbol::Black]
                }))
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build();
            let x = g.create_object_from_definition(&d, A, GY);
            if c.id == 35743 {
                g.create_object_from_definition(
                    &named("aven-interrupter", "Aven Interrupter"),
                    B,
                    BF,
                );
            }
            fund(g, "2b");
            announce(g, s, 0, vec![O(x)]);
            resolve_stack_entry_with(
                g,
                &mut Choice {
                    ts: vec![],
                    yes: true,
                    x: 2,
                },
            )
            .unwrap()
            .expect_complete();
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            assert_eq!(g.player(A).unwrap().life, 18);
            if c.id == 35739 {
                assert_eq!(g.object(g.stack[0].object_id).unwrap().x_value, Some(2));
            }
        }
        35751 | 35753 => {
            let mut d = body(2).build();
            if c.id == 35751 {
                d.additional_cost =
                    TotalCost::from_cost(Cost::sacrifice(ObjectFilter::specific(s)));
            }
            let x = g.create_object_from_definition(&d, A, Zone::Library);
            let id = g.move_object_by_effect(x, GY).unwrap();
            assert!(offer(g, id).is_none());
            fund(g, "1");
            let action = offer(g, id).unwrap();
            act(g, A, action, &mut First).unwrap();
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            assert_eq!(g.battlefield.contains(&s), c.id != 35751);
        }
        35754 | 35756 => {
            let d = [
                Subtype::Cat,
                Subtype::Elemental,
                Subtype::Nightmare,
                Subtype::Dinosaur,
                Subtype::Beast,
            ]
            .map(|t| body(2).subtypes(vec![t, Subtype::Wizard]).build());
            if c.id == 35756 {
                assert!(g.validate_companion_definition(&c.def, &d, 5).is_ok());
                let mut v = d.to_vec();
                v.push(body(1).build());
                assert!(g.validate_companion_definition(&c.def, &v, 6).is_err());
            } else {
                let x = g.create_object_from_definition(
                    &body(2).subtypes(vec![Subtype::Cat, Subtype::Beast]).build(),
                    A,
                    BF,
                );
                refresh(g);
                assert_eq!(g.calculated_power(x), Some(3));
                assert!(g.object_has_ability(x, &StaticAbility::vigilance()));
            }
        }
        35783 => {
            g.add_counters(s, CounterType::Loyalty, 3).unwrap();
            refresh(g);
            let before = g.counter_count(s, CounterType::Loyalty);
            assert_eq!(g.current_card_types(s).unwrap(), vec![Creature]);
            let x = unit(g, B);
            effect(
                g,
                x,
                B,
                Effect::deal_damage(1, ChooseSpec::SpecificObject(s)),
            );
            assert_eq!(g.counter_count(s, CounterType::Loyalty), before);
            assert_eq!(g.damage_on(s), 1);
            assert!(!activations(g, s).is_empty());
        }
        35789 | 35790 => {
            stock(g, A, 4);
            g.add_counters(s, CounterType::Loyalty, 3).unwrap();
            for _ in 0..if c.id == 35789 { 2 } else { 1 } {
                let x = unit(g, A);
                damage(g, s, x);
                pop(g);
                assert!(!g.battlefield.contains(&x));
            }
            g.turn.phase = Phase::NextMain;
            g.turn.step = None;
            for _ in 0..2 {
                g.turn.priority_player = Some(A);
                let a = activations(g, s);
                act(g, A, a[1].clone(), &mut First).unwrap();
                pop(g);
            }
            g.turn.priority_player = Some(A);
            assert!(activations(g, s).is_empty());
        }
        35793 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Convoke instant")
                .card_types(vec![Instant])
                .mana_cost(ManaCost::from_generic(1))
                .convoke()
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build();
            let x = g.create_object_from_definition(&d, A, Zone::Hand);
            let a = offer(g, x).unwrap();
            act(g, A, a, &mut First).unwrap();
            assert!(g.is_tapped(s));
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[1].object_id, s);
            pop(g);
            assert_eq!(g.stack.len(), 2);
        }
        _ => unreachable!(),
    }
}
fn combat_cases(c: &Case) {
    let g = &mut GameState::new((0..4).map(|i| i.to_string()).collect(), 20);
    g.turn.turn_number = 3;
    g.turn.active_player = A;
    let s = put(g, c);
    let x = unit(g, A);
    let y = unit(g, B);
    match c.id {
        35700 => {
            let d = body(2).subtypes(vec![Subtype::Angel]).build();
            let a = g.create_object_from_definition(&d, A, Zone::Hand);
            let k = g.object(a).unwrap().stable_id;
            let q = attack(g, &[(s, At::Player(B))]);
            stack(g, q, s, 1, vec![]);
            assert!(g.leave_game(B).unwrap());
            pop(g);
            let z = g.find_object_by_stable_id(k).unwrap();
            assert!(g.battlefield.contains(&z));
            assert!(g.is_tapped(z));
            assert!(
                !g.combat
                    .as_ref()
                    .unwrap()
                    .attackers
                    .iter()
                    .any(|a| a.creature == z)
            );
        }
        35907 => {
            let q = attack(g, &[(s, At::Player(B)), (x, At::Player(B))]);
            stack(g, q, s, 1, vec![]);
            let z = unit(g, A);
            change(g, x, Modification::AddAbility(StaticAbility::flying()));
            pop(g);
            change(g, z, Modification::AddAbility(StaticAbility::flying()));
            assert_eq!(g.calculated_power(x), Some(4));
            assert_eq!(g.calculated_power(z), Some(2));
        }
        35965 => {
            announce(g, s, 0, vec![]);
            pop(g);
            g.turn.active_player = B;
            ready(g);
            for p in [A, PlayerId(2), PlayerId(3)] {
                assert_eq!(super::myriad::attacks(g, &[(y, p)]), p != A);
            }
        }
        35969 => {
            for (p, a, to) in [(A, x, B), (B, y, PlayerId(2))] {
                let h = &mut g.clone();
                h.turn.active_player = p;
                let _ = attack(h, &[(a, At::Player(to))]);
                h.move_object_by_effect(a, GY).unwrap();
                let q = pending(h, s);
                stack(h, q, s, 1, vec![]);
                pop(h);
                assert_eq!(h.player(A).unwrap().life, 21);
                assert_eq!(h.player(B).unwrap().life, 19);
            }
        }
        36003 => {
            let q = attack(g, &[(x, At::Player(B))]);
            assert!(g.is_tapped(x));
            stack(g, q, s, 1, vec![]);
            pop(g);
            assert!(!g.is_tapped(x));
            assert!(g.object_has_ability(x, &StaticAbility::first_strike()));
            assert!(!g.object_has_ability(s, &StaticAbility::first_strike()));
        }
        36062 => {
            let z = unit(g, B);
            let _ = attack(g, &[(s, At::Player(B))]);
            let q = block(g, &[(y, s), (z, s)]);
            stack(g, q, s, 1, vec![]);
            pop(g);
            assert_eq!(g.calculated_power(s), Some(0));
            assert_eq!(g.calculated_toughness(s), Some(8));
        }
        _ => unreachable!(),
    }
}
fn mid(c: &Case) {
    let g = &mut game();
    match c.id {
        35803..=35805 => {
            let s = put(g, c);
            let x = g.create_object_from_definition(
                &body(1).subtypes(vec![Subtype::Vampire]).build(),
                A,
                BF,
            );
            if c.id == 35803 {
                let src = g.new_object_id();
                effect(g, src, A, Effect::destroy_all(ObjectFilter::creature()));
            } else {
                g.move_object_by_effect(x, GY).unwrap();
            }
            let q = pending(g, s);
            let n = if c.id == 35803 { 2 } else { 1 };
            stack(g, q, s, n, vec![P(B)]);
            assert!(g.stack.iter().all(|e| e.targets == vec![P(B)]));
            fund(g, "bb");
            if c.id == 35804 {
                g.create_object_from_definition(
                    &named("leyline-of-sanctity", "Leyline of Sanctity"),
                    B,
                    BF,
                );
                refresh(g);
                assert!(invalid(g));
            }
            for _ in 0..n {
                pop(g);
            }
            let paid = if c.id == 35804 { 0 } else { n as i32 };
            assert_eq!(g.player(A).unwrap().life, 20 + paid * 2);
            assert_eq!(g.player(B).unwrap().life, 20 - paid * 2);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 2 - paid as u32);
        }
        35825 | 35826 => {
            let s = put(g, c);
            let x = g.create_object_from_definition(&body(2).flying().build(), B, BF);
            g.add_counters(x, PLUS, 2).unwrap();
            announce(g, s, 0, vec![O(x)]);
            pop(g);
            assert!(!g.battlefield.contains(&x));
            let z = *g
                .battlefield
                .iter()
                .find(|&&id| g.object(id).unwrap().kind == ObjectKind::Token)
                .unwrap();
            assert_eq!(g.current_controller(z), Some(A));
            assert_eq!(g.calculated_power(z), Some(4));
            assert_eq!(g.calculated_toughness(z), Some(4));
            assert!(!g.object_has_ability(z, &StaticAbility::flying()));
        }
        35835 => {
            for n in ["One", "Two"] {
                let d = CardDefinitionBuilder::new(CardId::new(), n)
                    .card_types(vec![Creature])
                    .supertypes(vec![Supertype::Legendary])
                    .power_toughness(PowerToughness::fixed(1, 1))
                    .mana_cost(ManaCost::from_generic(1))
                    .with_trigger(
                        Trigger::enters_battlefield(ObjectFilter::creature(), None),
                        vec![Effect::gain_life(1)],
                    )
                    .build();
                g.create_object_from_definition(&d, A, Zone::Library);
            }
            let s = g.create_object_from_definition(&c.def, A, ST);
            g.object_mut(s).unwrap().x_value = Some(2);
            g.push_to_stack(StackEntry::new(s, A).with_x(2));
            pop(g);
            assert_eq!(
                g.battlefield.len(),
                2,
                "both eligible legendary creatures entered"
            );
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(g, &mut q).unwrap();
            for x in &g.battlefield {
                assert_eq!(
                    q.entries.iter().filter(|e| e.source == *x).count(),
                    2,
                    "each creature sees both entries"
                );
            }
        }
        35841 | 35842 => {
            let commander = unit(g, A);
            g.set_as_commander(commander, A);
            let d = body(1).card_types(vec![Land]).build();
            let x = g.create_object_from_definition(&d, A, BF);
            let y = g.create_object_from_definition(&d, A, BF);
            let t = unit(g, B);
            let s = g.create_object_from_definition(&c.def, A, ST);
            let modes = vec![0, 1];
            let r = reqs(
                g,
                c.def.spell_effect.as_ref().unwrap(),
                A,
                Some(s),
                Some(&modes),
            );
            let ts = vec![O(x), O(y), O(t)];
            let mut e = StackEntry::new(s, A).with_chosen_modes(Some(modes));
            e.target_assignments = build_target_assignments(&r, &ts, 0).unwrap();
            g.push_to_stack(e.with_targets(ts));
            for id in [None, Some(x), Some(t)] {
                let h = &mut g.clone();
                if let Some(z) = id {
                    hide(h, z);
                }
                pop(h);
                assert_eq!(
                    h.current_card_types(x).unwrap().contains(&Creature),
                    id != Some(x)
                );
                assert_eq!(
                    h.damage_on(t),
                    if id == Some(t) {
                        0
                    } else if id == Some(x) {
                        3
                    } else {
                        4
                    }
                );
            }
        }
        35863 => {
            let s = put(g, c);
            let d = named("dragon-fodder", "Dragon Fodder");
            let x = g.create_object_from_definition(&d, B, ST);
            g.push_to_stack(StackEntry::new(x, B));
            pop(g);
            let q = pending(g, s);
            stack(g, q, s, 1, vec![]);
            for z in g.battlefield.clone() {
                if z != s {
                    g.add_counters(z, PLUS, 2).unwrap();
                }
            }
            pop(g);
            let mut n = 0;
            for &z in &g.battlefield {
                if z != s && g.current_controller(z) == Some(A) {
                    n += 1;
                    assert!(g.is_tapped(z));
                    assert_eq!(g.calculated_power(z), Some(1));
                }
            }
            assert_eq!(n, 2);
        }
        35875 => {
            for both in [false, true] {
                let h = &mut g.clone();
                let d = body(1)
                    .card_types(if both {
                        vec![Artifact, Enchantment]
                    } else {
                        vec![Artifact]
                    })
                    .build();
                h.create_object_from_definition(&d, A, BF);
                stock(h, A, 1);
                let k = h.create_object_from_definition(&c.def, A, Zone::Hand);
                let s = h.move_object_by_effect(k, BF).unwrap();
                let q = pending(h, s);
                stack(h, q, s, usize::from(both), vec![]);
                if both {
                    pop(h);
                }
                assert_eq!(h.player(A).unwrap().hand.len(), usize::from(both));
                assert_eq!(h.player(A).unwrap().life, 20 + i32::from(both));
            }
        }
        35881 => {
            let s = put(g, c);
            stock(g, B, 2);
            g.turn.active_player = B;
            g.turn.turn_number = 2;
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Draw);
            ironsmith::turn::execute_draw_step(g).unwrap();
            assert_eq!(g.player(B).unwrap().hand.len(), 1);
            let q = step(g, B, Step::Draw);
            stack(g, q, s, 1, vec![]);
            pop(g);
            assert_eq!(g.player(B).unwrap().hand.len(), 2);
        }
        35935 => {
            let s = put(g, c);
            unit(g, A);
            let x = g.create_object_from_definition(
                &named("nyxborn-shieldmate", "Nyxborn Shieldmate"),
                A,
                Zone::Hand,
            );
            fund(g, "2w");
            for alt in [false, true] {
                let h = &mut g.clone();
                let a=compute_legal_actions(h,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..}if *spell_id==x&&casting_method.is_alternative()==alt)).unwrap();
                act(h, A, a, &mut First).unwrap();
                assert_eq!(
                    h.stack.iter().filter(|e| e.object_id == s).count(),
                    usize::from(!alt)
                );
            }
        }
        35964 => {
            let s = put(g, c);
            let x = unit(g, A);
            announce(g, s, 0, vec![]);
            assert!(g.stack[0].targets.is_empty());
            resolve_stack_entry_with(
                g,
                &mut Choice {
                    ts: vec![P(B)],
                    yes: true,
                    x: 0,
                },
            )
            .unwrap()
            .expect_complete();
            assert!(!g.battlefield.contains(&x));
            if g.stack.is_empty() {
                let q = pending(g, s);
                stack(g, q, s, 1, vec![P(B)]);
            }
            assert_eq!(g.player(B).unwrap().life, 20);
            assert_eq!(g.stack[0].targets, vec![P(B)]);
            pop(g);
            assert_eq!(g.player(B).unwrap().life, 17);
        }
        35980 => {
            let s = put(g, c);
            let t = put(g, c);
            fund(g, "2");
            for x in [s, t] {
                g.turn.priority_player = Some(A);
                let before = g.calculated_power(x).unwrap();
                act(g, A, activations(g, x).remove(0), &mut First).unwrap();
                assert_eq!(g.stack[0].chosen_modes, Some(vec![0]));
                pop(g);
                assert_eq!(g.calculated_power(x), Some(before + 1));
            }
        }
        _ => unreachable!(),
    }
}
fn late(c: &Case) {
    let g = &mut game();
    let s = put(g, c);
    match c.id {
        36012 => {
            let d = body(1)
                .card_types(vec![Land])
                .subtypes(vec![Subtype::Swamp])
                .build();
            g.create_object_from_definition(&d, B, BF);
            let q = step(g, B, Step::Upkeep);
            stack(g, q, s, 1, vec![]);
            g.create_object_from_definition(&d, B, BF);
            pop(g);
            assert_eq!(g.player(B).unwrap().life, 18);
        }
        36015 | 36016 => {
            let x = unit(g, B);
            let d = body(1).card_types(vec![Artifact]).build();
            let y = if c.id == 36015 {
                s
            } else {
                g.create_object_from_definition(&d, A, BF)
            };
            if c.id == 36015 {
                effect(g, x, B, Effect::destroy(ChooseSpec::SpecificObject(y)));
            } else {
                effect(g, y, A, Effect::sacrifice_source());
            }
            assert!(!g.battlefield.contains(&y));
            let q = pending(g, s);
            stack(g, q, s, usize::from(c.id == 36015), vec![O(x)]);
            if c.id == 36015 {
                pop(g);
            }
            assert_eq!(g.battlefield.contains(&x), c.id != 36015);
        }
        36046 | 36048 => {
            for n in 0..if c.id == 36046 { 2 } else { 3 } {
                let h = &mut g.clone();
                let (observer, d) = if c.id == 36046 {
                    if n == 1 {
                        h.create_object_from_definition(
                            &named("opalescence", "Opalescence"),
                            A,
                            BF,
                        );
                    }
                    (
                        h.create_object_from_definition(
                            &named("agent-of-erebos", "Agent of Erebos"),
                            A,
                            BF,
                        ),
                        body(2).card_types(vec![Enchantment]).build(),
                    )
                } else {
                    (
                        h.create_object_from_definition(
                            &named("tireless-tracker", "Tireless Tracker"),
                            A,
                            BF,
                        ),
                        body(1)
                            .card_types(match n {
                                0 => vec![Land],
                                1 => vec![Artifact, Land],
                                _ => vec![Creature, Land],
                            })
                            .build(),
                    )
                };
                let a = h.create_object_from_definition(&d, A, Zone::Hand);
                let y = h.move_object_by_effect(a, BF).unwrap();
                refresh(h);
                if c.id == 36046 {
                    assert_eq!(h.current_card_types(y).unwrap().contains(&Creature), n == 1);
                }
                assert_eq!(pending(h, observer).entries.len(), usize::from(n == 0));
            }
        }
        36052 => {
            let artifact =
                g.create_object_from_definition(&body(1).card_types(vec![Artifact]).build(), A, BF);
            let x = unit(g, A);
            let q = step(g, A, Step::Upkeep);
            stack(g, q, s, 1, vec![]);
            pop(g);
            assert_eq!(
                g.player(A).unwrap().mana_pool.total(),
                2,
                "Karn counts itself and one artifact"
            );
            g.turn.phase = Phase::FirstMain;
            g.turn.step = None;
            g.turn.priority_player = Some(A);
            let legal = g.create_object_from_definition(
                &body(1).card_types(vec![Artifact]).build(),
                A,
                Zone::Hand,
            );
            let banned = g.create_object_from_definition(&body(1).build(), A, Zone::Hand);
            assert!(offer(g, legal).is_some(), "artifact spell");
            assert!(
                offer(g, banned).is_none(),
                "nonartifact spell with only Karn mana"
            );
            for t in [artifact, x] {
                let mut req = ManaPaymentRequest::new(
                    A,
                    t,
                    PaymentReason::ActivateAbility,
                    ManaCost::from_generic(1),
                );
                req.allow_mana_abilities = false;
                assert!(plan_first_mana_payment(g, &req).is_ok());
            }
            fund(g, "1");
            assert!(
                offer(g, banned).is_some(),
                "nonartifact spell with ordinary mana"
            );
        }
        36054..=36056 => {
            stock(g, A, 5);
            announce(g, s, 1, vec![]);
            assert_eq!(g.player(A).unwrap().library.len(), 5);
            let n = if c.id == 36055 { 0 } else { 2 };
            if n > 0 {
                fund(g, "2");
            }
            resolve_stack_entry_with(
                g,
                &mut Choice {
                    ts: vec![],
                    yes: n > 0,
                    x: n,
                },
            )
            .unwrap()
            .expect_complete();
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            assert_eq!(g.player(A).unwrap().hand.len(), usize::from(n > 0));
            assert_eq!(g.player(A).unwrap().library.len(), 5 - usize::from(n > 0));
        }
        36057 => {
            let a = g.create_object_from_definition(
                &body(1).card_types(vec![Artifact, Creature]).build(),
                A,
                BF,
            );
            g.set_summoning_sick(a);
            announce(g, s, 2, vec![]);
            pop(g);
            let emblem = *g
                .command_zone
                .iter()
                .find(|&&x| g.object(x).unwrap().kind == ObjectKind::Emblem)
                .unwrap();
            let action = activations(g, emblem).remove(0);
            act(
                g,
                A,
                action,
                &mut Choice {
                    ts: vec![P(B)],
                    yes: true,
                    x: 0,
                },
            )
            .unwrap();
            assert!(g.is_tapped(a));
            pop(g);
            assert_eq!(g.player(B).unwrap().life, 19);
        }
        36061 => {
            assert!(!g.current_card_types(s).unwrap().contains(&Artifact));
            assert_eq!(g.current_colors(s), Some(ironsmith::ColorSet::COLORLESS));
            announce(g, s, 2, vec![]);
            pop(g);
            let t = *g.battlefield.iter().find(|&&x| x != s).unwrap();
            assert_eq!(g.calculated_power(t), Some(1));
            g.create_object_from_definition(&body(1).card_types(vec![Artifact]).build(), A, BF);
            refresh(g);
            assert_eq!(g.calculated_power(t), Some(2));
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.id {
        35671..=35676 => krrik(c),
        35700 | 35907 | 35965 | 35969 | 36003 | 36062 => combat_cases(c),
        35702..=35793 => early(c),
        35803..=35980 => mid(c),
        36012..=36061 => late(c),
        _ => unreachable!(),
    }
}
