//! Test transfers, losing counters, and changing zones with and without retention.
use super::*;
use CounterType::{MinusOneMinusOne as Minus, PlusOnePlusOne as Plus};
use ironsmith::{
    AbilityKind,
    CardType::*,
    ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, StackEntry, Step,
    Subtype, Target, TriggerQueue, compute_legal_actions,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, OrderContext, SelectObjectsContext, TargetsContext},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    triggers::Trigger,
};
#[derive(Default)]
struct Pay {
    no: bool,
    last: bool,
}
impl DecisionMaker for Pay {
    fn decide_number(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::NumberContext,
    ) -> u32 {
        c.max.min(3).max(c.min)
    }
    fn decide_counters(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::CountersContext,
    ) -> Vec<(CounterType, u32)> {
        assert_eq!(c.player, A);
        let mut left = c.max_total as u32;
        let mut available = c.available_counters.clone();
        available.sort_by_key(|(k, _)| *k != Time);
        available
            .into_iter()
            .filter_map(|(k, n)| {
                let use_n = n.min(left);
                left -= use_n;
                (use_n > 0).then_some((k, use_n))
            })
            .collect()
    }
    fn decide_boolean(&mut self, _: &GameState, b: &BooleanContext) -> bool {
        !self.no && b.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut v: Vec<_> = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect();
        if self.last {
            v.reverse();
        }
        v.truncate(if self.no { c.min } else { c.min.max(1) });
        v
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        c.requirements
            .iter()
            .flat_map(|r| r.legal_targets.iter().take(r.min_targets.max(1)).copied())
            .collect()
    }
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        let mut v: Vec<_> = c.items.iter().map(|o| o.0).collect();
        if self.last {
            v.reverse();
        }
        v
    }
}
fn resolve(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(
        g,
        &mut Pay {
            no: !yes,
            last: false,
        },
    )
    .unwrap()
    .expect_complete();
}
fn part(g: &mut GameState, p: PlayerId, step: Step) -> TriggerQueue {
    g.turn.active_player = p;
    g.turn.priority_player = Some(p);
    g.turn.phase = if step == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(step);
    if step == Step::Upkeep {
        g.mark_upkeep_began(p);
    }
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut Pay::default()).unwrap();
}
fn upkeep(g: &mut GameState, p: PlayerId, id: ObjectId) {
    let mut q = part(g, p, Step::Upkeep);
    q.entries.retain(|e| e.source == id);
    stack(g, q);
}
fn pending(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == id);
    q
}
fn named(route: &str, name: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn stifle(g: &mut GameState) {
    let target = g.stack[0].target_id();
    let d = CardDefinitionBuilder::new(CardId::new(), "Stifle probe")
        .card_types(vec![CardType::Instant])
        .with_spell_effect(vec![Effect::counter_activated_or_triggered_ability()])
        .build();
    let response = g.create_object_from_definition(&d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(response, A).with_targets(vec![Target::Object(target)]));
    resolve(g, true);
    assert!(
        g.stack.is_empty(),
        "countered trigger remained on the stack"
    );
}
use CounterType::{Charge, Time};
use Zone::Battlefield as BF;
use ironsmith::{
    EffectContext, EffectExecutor, ObjectFilter, TriggerEvent, Until,
    continuous::EffectTarget,
    effects::{ApplyContinuousEffect, CreateTokenCopyEffect, RuntimeModification},
    events::{DamageEvent, DamageTarget, EventCause},
    rules::state_based::apply_state_based_actions_with,
};
fn ability(g: &GameState, id: ObjectId, activated: bool) -> StackEntry {
    let (i, e) = g
        .current_abilities(id)
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(a) if activated && !a.is_mana_ability() => {
                Some((i, a.effects.clone()))
            }
            AbilityKind::Triggered(a) if !activated => Some((i, a.effects.clone())),
            _ => None,
        })
        .last()
        .unwrap();
    StackEntry::ability(id, A, e).with_ability_index(i)
}
fn pop(g: &mut GameState, e: StackEntry) {
    g.push_to_stack(e);
    resolve(g, true)
}
fn take(g: &mut GameState, id: ObjectId, k: CounterType, n: u32) {
    let (removed, e) = g.remove_counters(id, k, n, None, None).unwrap();
    assert_eq!(removed, n);
    g.queue_trigger_event(e.provenance(), e);
}
fn copy(g: &mut GameState, id: ObjectId, from: ObjectId) {
    let e = Effect::new(ApplyContinuousEffect::new_runtime(
        EffectTarget::Specific(id),
        RuntimeModification::CopyOf {
            source: ChooseSpec::SpecificObject(from),
            preserve_source_abilities: false,
            name_override: None,
            name_override_surface: None,
            add_supertypes: vec![],
            copy_exception_surface: None,
        },
        Until::EndOfTurn,
    ));
    pop(g, StackEntry::ability(id, A, vec![e]));
    assert_eq!(g.current_name(id), g.current_name(from));
}
fn hit(g: &mut GameState, id: ObjectId, p: PlayerId, n: u32, combat: bool) {
    let e = TriggerEvent::new_with_provenance(
        DamageEvent::with_cause(
            id,
            DamageTarget::Player(p),
            n,
            combat,
            if combat {
                EventCause::combat_damage(id)
            } else {
                EventCause::effect()
            },
        ),
        Default::default(),
    );
    g.queue_trigger_event(e.provenance(), e);
}
fn retain(c: &Case) {
    for z in [
        Zone::Hand,
        Zone::Library,
        Zone::Exile,
        Zone::Graveyard,
        Zone::Command,
    ] {
        let mut g = game();
        let subject = g.create_object_from_definition(&c.def, A, BF);
        let plain = creature(&mut g, "Other", 3, 3);
        let id = if matches!(c.id, 59711 | 41399) {
            copy(&mut g, plain, subject);
            plain
        } else {
            subject
        };
        for k in [Plus, Time, Charge] {
            g.add_counters(id, k, 1).unwrap();
        }
        let next = g.move_object_by_effect(id, z).unwrap();
        let expected = u32::from(!matches!(z, Zone::Hand | Zone::Library));
        for k in [Plus, Time, Charge] {
            assert_eq!(g.counter_count(next, k), expected, "{z:?}");
        }
        if c.id == 59709 {
            assert_eq!(g.current_power(next), Some(1 + expected as i32));
            assert_eq!(g.current_toughness(next), Some(1 + expected as i32));
        }
        if matches!(c.id, 59711 | 41399) {
            let again = g.move_object_by_effect(next, BF).unwrap();
            assert_eq!(g.counter_count(again, Plus), 0);
        }
        if z == Zone::Graveyard && matches!(c.id, 59714 | 59715 | 41400 | 41401) {
            for active in [false, true] {
                let mut h = g.clone();
                let jail = matches!(c.id, 59714 | 41400);
                if active {
                    let d = if jail {
                        named("yixlid-jailer", "Yixlid Jailer")
                    } else {
                        named("doubling-season", "Doubling Season")
                    };
                    h.create_object_from_definition(&d, A, BF);
                    h.refresh_continuous_state().unwrap();
                }
                let back = h
                    .move_object_with_etb_processing(next, BF)
                    .unwrap()
                    .original
                    .into_result()
                    .unwrap()
                    .new_id;
                assert_eq!(h.counter_count(back, Plus), u32::from(!(active && jail)));
            }
        }
    }
}
fn vanish(c: &Case) {
    for n in [0, 1] {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, BF);
        let other = creature(&mut g, "Other", 2, 2);
        let mut src = id;
        if matches!(c.id, 18550 | 11413) {
            if c.id == 11413 && n == 1 {
                copy(&mut g, id, other);
            } else {
                copy(&mut g, other, id);
                src = other;
            }
        }
        if n > 0 && c.id != 11413 {
            g.add_counters(src, Time, 1).unwrap();
        }
        match c.id {
            11412..=11414 | 15816 => {
                g.move_object_by_effect(src, Zone::Graveyard).unwrap();
                let q = pending(&mut g, src);
                assert_eq!(q.entries.len(), usize::from(n == 0));
                if n == 0 {
                    stack(&mut g, q);
                    resolve(&mut g, true);
                    let tokens: Vec<_> = g
                        .battlefield
                        .iter()
                        .filter(|&&x| x != other && x != id)
                        .copied()
                        .collect();
                    assert_eq!(tokens.len(), if c.id == 15816 { 1 } else { 2 });
                    for t in tokens {
                        if c.id == 15816 {
                            assert_eq!(g.current_power(t), Some(6));
                        } else {
                            assert_eq!(g.counter_count(t, Time), 3);
                            assert_eq!(
                                g.current_abilities(t).unwrap().len(),
                                c.def.abilities.len()
                            );
                        }
                    }
                }
            }
            18550 | 18552 => {
                upkeep(&mut g, A, src);
                assert_eq!(g.stack.len(), n);
                if n == 1 {
                    resolve(&mut g, true);
                    assert_eq!(g.counter_count(src, Time), 0);
                    let q = pending(&mut g, src);
                    assert_eq!(q.entries.len(), 1);
                    stack(&mut g, q);
                    if c.id == 18552 {
                        stifle(&mut g);
                    } else {
                        resolve(&mut g, true);
                        assert!(!g.battlefield.contains(&src));
                        continue;
                    }
                }
                g.turn.turn_number += 1;
                upkeep(&mut g, A, src);
                assert!(g.stack.is_empty() && g.battlefield.contains(&src));
            }
            68558 | 68559 => {
                let src = if c.id == 68558 {
                    g.move_object_by_effect(id, Zone::Graveyard).unwrap();
                    if n > 0 {
                        let d = CardDefinitionBuilder::new(CardId::new(), "Island")
                            .card_types(vec![Land])
                            .subtypes(vec![Subtype::Island])
                            .build();
                        g.create_object_from_definition(&d, A, BF);
                    }
                    let h = g.create_object_from_definition(&c.def, A, Zone::Hand);
                    let x = g
                        .move_object_with_etb_processing(h, BF)
                        .unwrap()
                        .original
                        .into_result()
                        .unwrap()
                        .new_id;
                    assert_eq!(g.counter_count(x, Time), n as u32);
                    assert!(pending(&mut g, x).entries.is_empty());
                    x
                } else {
                    g.add_counters(src, Time, 1).unwrap();
                    take(&mut g, src, Time, 1);
                    let q = pending(&mut g, src);
                    assert_eq!(q.entries.len(), usize::from(n == 0));
                    src
                };
                apply_state_based_actions_with(&mut g, &mut First).unwrap();
                assert_eq!(g.battlefield.contains(&src), n > 0);
            }
            _ => unreachable!(),
        }
    }
}
fn hydra(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, BF);
    g.add_counters(id, Plus, 4).unwrap();
    if c.id == 50501 {
        part(&mut g, A, Step::End);
    }
    let n = if c.id == 50502 { 3 } else { 1 };
    if c.id == 50500 {
        g.add_counters(id, Minus, 1).unwrap();
        apply_state_based_actions_with(&mut g, &mut First).unwrap();
    } else {
        take(&mut g, id, Plus, n);
    }
    assert_eq!(g.counter_count(id, Plus), 4 - n);
    let q = pending(&mut g, id);
    assert_eq!(q.entries.len(), n as usize);
    stack(&mut g, q);
    for _ in 0..n {
        resolve(&mut g, true);
    }
    assert_eq!(g.counter_count(id, Plus), 4 - n);
    if c.id == 50501 {
        g.turn.turn_number += 1;
    }
    let q = part(&mut g, if c.id == 50501 { B } else { A }, Step::End);
    stack(&mut g, q);
    assert_eq!(g.stack.len(), n as usize);
    for _ in 0..n {
        resolve(&mut g, true);
    }
    assert_eq!(g.counter_count(id, Plus), 4 + n);
}
fn steel(c: &Case) {
    for combat in [false, true] {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, BF);
        if c.id == 59713 {
            for p in [A, B] {
                hit(&mut g, id, p, 4, combat);
                let q = pending(&mut g, id);
                assert_eq!(q.entries.len(), usize::from(combat));
                stack(&mut g, q);
                if combat {
                    resolve(&mut g, true);
                }
            }
            assert_eq!(g.counter_count(id, Plus), if combat { 2 } else { 0 });
            continue;
        }
        let x = match c.id {
            62603 | 62604 | 62611 => 0,
            62610 => 5,
            _ => 2,
        };
        let mut d = CardDefinitionBuilder::new(CardId::new(), "Appropriate")
            .card_types(vec![Artifact])
            .build();
        if x == 5 {
            d.card.mana_cost = Some(
                ManaCost::from_symbols(vec![ManaSymbol::Blue, ManaSymbol::Blue]).add_generic(3),
            );
        } else if x > 0 {
            d.card.mana_cost = Some(ManaCost::from_generic(2));
        }
        let ours = g.create_object_from_definition(&d, A, BF);
        let switched = g.create_object_from_definition(&d, A, BF);
        let earlier = g.create_object_from_definition(&d, B, BF);
        hit(&mut g, id, B, 5, combat);
        pending(&mut g, id);
        assert_eq!(g.source_dealt_combat_damage_to_player_this_turn(id), combat);
        g.set_current_controller(switched, B).unwrap();
        d.card.is_token = c.id == 62604;
        let later = g.create_object_from_definition(&d, B, BF);
        let mut targets = vec![earlier, switched, later];
        if c.id == 62605 {
            CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(ours))
                .execute(&mut g, &mut EffectContext::new_default(earlier, B))
                .unwrap();
            let copy = *g.battlefield.last().unwrap();
            assert_ne!(copy, later);
            targets.push(copy);
        }
        d.card.card_types = vec![Land];
        let land = g.create_object_from_definition(&d, B, BF);
        d.card.card_types = vec![Artifact];
        d.card.mana_cost = Some(ManaCost::from_generic(1));
        let wrong = g.create_object_from_definition(&d, B, BF);
        if c.id == 62611 {
            assert!(compute_legal_actions(&g,A).unwrap().iter().any(|a|matches!(a,LegalAction::ActivateAbility{source,ability_index,..} if *source==id && *ability_index==c.def.abilities.len()-1)));
        }
        let e = ability(&g, id, true).with_x(x);
        pop(&mut g, e);
        for t in targets {
            assert_eq!(g.battlefield.contains(&t), !combat);
        }
        for t in [land, ours, wrong] {
            assert!(g.battlefield.contains(&t));
        }
    }
}
fn transfer(c: &Case) {
    for gone in [false, true] {
        let mut g = game();
        let spell = matches!(c.id, 6385 | 45093);
        let id = g.create_object_from_definition(&c.def, A, if spell { Zone::Stack } else { BF });
        let src = if matches!(c.id, 22089 | 56902 | 56903 | 59323) {
            id
        } else {
            let v = creature(&mut g, "Donor", 2, 2);
            if c.id == 54024 {
                g.set_current_controller(v, B).unwrap();
            }
            v
        };
        let dst = creature(&mut g, "Recipient", 3, 3);
        g.add_counters(src, Plus, 1).unwrap();
        let mut ts = vec![Target::Object(dst)];
        if src != id {
            ts.insert(0, Target::Object(src));
        }
        let mut e = if spell {
            StackEntry::new(id, A)
        } else if c.id == 68572 {
            first_trigger(&g, id)
        } else {
            ability(&g, id, !matches!(c.id, 56902 | 56903))
        };
        if c.id == 45093 {
            e = e.with_chosen_modes(Some(vec![0]));
        }
        g.push_to_stack(e.with_targets(ts));
        if gone {
            g.move_object_by_effect(dst, Zone::Exile).unwrap();
        }
        if c.id == 56903 && !gone {
            g.add_counters(src, Plus, 1).unwrap();
        }
        pending(&mut g, id);
        let observer = CardDefinitionBuilder::new(CardId::new(), "Listener")
            .card_types(vec![Artifact])
            .with_trigger(
                Trigger::counter_removed_from(ObjectFilter::permanent()),
                vec![Effect::gain_life(1)],
            )
            .with_trigger(
                Trigger::counter_put_on(ObjectFilter::permanent()),
                vec![Effect::gain_life(2)],
            )
            .build();
        let witness = g.create_object_from_definition(&observer, A, BF);
        resolve(&mut g, true);
        assert_eq!(g.counter_count(src, Plus), u32::from(gone));
        if !gone {
            assert_eq!(
                g.counter_count(dst, Plus),
                if c.id == 56903 { 2 } else { 1 }
            );
        }
        let q = pending(&mut g, witness);
        assert_eq!(q.entries.is_empty(), gone);
        if !gone {
            assert!(q.entries.len() >= 2);
        }
    }
}
fn empty(c: &Case) {
    for mode in 0..3 {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, BF);
        let t = creature(&mut g, "Receiver", 2, 3);
        if matches!(c.id, 8508 | 64266 | 70057) {
            let k = if c.id == 8508 {
                CounterType::Gem
            } else {
                Charge
            };
            g.add_counters(id, k, 1).unwrap();
            let art = CardDefinitionBuilder::new(CardId::new(), "Artifact")
                .card_types(vec![Artifact])
                .build();
            g.create_object_from_definition(&art, A, BF);
            super::myriad::fund(&mut g, "1");
            let can = |g: &GameState| {
                compute_legal_actions(g, A)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
            };
            assert!(can(&g));
            take(&mut g, id, k, 1);
            apply_state_based_actions_with(&mut g, &mut First).unwrap();
            assert!(g.battlefield.contains(&id));
            assert!(!can(&g));
            break;
        }
        let mob = matches!(c.id, 45740 | 45742);
        g.add_counters(id, Plus, if mob { 3 } else { 1 }).unwrap();
        if mob {
            g.add_counters(id, CounterType::PlusZeroPlusOne, 1).unwrap();
        }
        let e =
            ability(&g, id, !mob).with_targets(if mob { vec![] } else { vec![Target::Object(t)] });
        g.push_to_stack(e);
        if mode == 1 {
            g.move_object_by_effect(id, Zone::Graveyard).unwrap();
        }
        if mode == 2 {
            take(&mut g, id, Plus, if mob { 3 } else { 1 });
            apply_state_based_actions_with(&mut g, &mut First).unwrap();
            assert!(g.battlefield.contains(&id));
        }
        let before = g.battlefield.len();
        resolve(&mut g, c.id != 45742);
        if mob {
            assert_eq!(g.battlefield.len(), before + usize::from(mode == 0));
            if mode == 0 {
                assert_eq!(g.counter_count(id, Plus), 2);
            }
        } else {
            assert_eq!(g.counter_count(t, Plus), u32::from(mode == 0));
        }
    }
}
fn sarulf(c: &Case) {
    for action in 0..3 {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, BF);
        g.add_counters(id, Plus, 3).unwrap();
        g.add_counters(id, Charge, 1).unwrap();
        let small = creature(&mut g, "Cheap", 2, 3);
        let d = CardDefinitionBuilder::new(CardId::new(), "Expensive")
            .card_types(vec![Artifact])
            .mana_cost(ManaCost::from_generic(4))
            .build();
        let large = g.create_object_from_definition(&d, B, BF);
        upkeep(&mut g, A, id);
        assert_eq!(g.stack.len(), 1);
        if action == 2 {
            g.move_object_by_effect(id, Zone::Graveyard).unwrap();
        } else if c.id == 56182 {
            g.mark_damage(id, 4);
        }
        resolve(&mut g, action != 1);
        assert_eq!(g.battlefield.contains(&small), action != 0);
        assert!(g.battlefield.contains(&large));
        if action != 2 {
            assert_eq!(g.counter_count(id, Plus), if action == 0 { 0 } else { 3 });
            assert_eq!(g.counter_count(id, Charge), 1);
            apply_state_based_actions_with(&mut g, &mut First).unwrap();
            assert_eq!(g.battlefield.contains(&id), action != 0 || c.id != 56182);
        }
    }
}
fn mixed(c: &Case) {
    for owner in [A, B] {
        if c.id == 6976 && owner == A {
            continue;
        }
        let mut g = game();
        let spell = matches!(c.id, 852 | 30270..=30273 | 49996 | 53096);
        let id = g.create_object_from_definition(&c.def, A, if spell { Zone::Stack } else { BF });
        let v = creature(&mut g, "Target", 2, 2);
        g.set_current_controller(v, owner).unwrap();
        let t = creature(&mut g, "Other", 3, 3);
        g.add_counters(t, Charge, 1).unwrap();
        let mut e = if spell {
            StackEntry::new(id, A)
        } else {
            ability(&g, id, matches!(c.id, 30813 | 30814))
        };
        if c.id == 21496 {
            // The combat trigger needs the player damage event, and its
            // reflexive trigger has a separate target announcement.
            hit(&mut g, id, B, 1, true);
            let q = pending(&mut g, id);
            assert_eq!(q.entries.len(), 1);
            stack(&mut g, q);
            resolve(&mut g, true);
            assert_eq!(g.counter_count(id, Plus), 1);
            let mut q = pending(&mut g, id);
            struct TargetPermanent(ObjectId);
            impl DecisionMaker for TargetPermanent {
                fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
                    let t = Target::Object(self.0);
                    assert!(c.requirements[0].legal_targets.contains(&t));
                    vec![t]
                }
            }
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut TargetPermanent(v)).unwrap();
            assert_eq!(g.stack.len(), 1);
            e = g.stack.pop().unwrap();
            assert_eq!(e.targets, vec![Target::Object(v)]);
        }
        if !matches!(c.id, 852 | 21496) {
            e = e.with_targets(vec![Target::Object(v)]);
        }
        if matches!(c.id, 30270 | 30272) {
            for mode in 0..2 {
                for respond in [false, true] {
                    let mut h = g.clone();
                    if mode == 1 {
                        h.add_counters(v, Charge, 1).unwrap();
                    }
                    h.push_to_stack(e.clone().with_chosen_modes(Some(vec![mode])));
                    if respond {
                        if mode == 1 {
                            take(&mut h, v, Charge, 1);
                        } else {
                            h.add_counters(v, Charge, 1).unwrap();
                        }
                    }
                    resolve(&mut h, true);
                    assert_eq!(h.battlefield.contains(&v), respond || mode == 1);
                    assert_eq!(h.counter_count(v, Charge), u32::from(respond && mode == 0));
                }
            }
            continue;
        }
        if matches!(c.id, 30271 | 30273) {
            e = e.with_chosen_modes(Some(vec![1]));
        }
        if matches!(c.id, 30813 | 30814) {
            e = e.with_x(8);
        }
        if c.id == 27298 {
            e = e.with_chosen_modes(Some(vec![2]));
        }
        if c.id == 53096 {
            g.create_object_from_definition(&c.def, A, Zone::Library);
        }
        if c.id == 67896 {
            let elf = CardDefinitionBuilder::new(CardId::new(), "Elf")
                .card_types(vec![Creature])
                .subtypes(vec![Subtype::Elf])
                .power_toughness(PowerToughness::fixed(1, 1))
                .build();
            for _ in 0..3 {
                g.create_object_from_definition(&elf, A, BF);
            }
            e = e.with_chosen_modes(Some(vec![0]));
        }
        g.push_to_stack(e);
        g.add_counters(v, Charge, 2).unwrap();
        g.add_counters(v, Time, 1).unwrap();
        if c.id == 6976 {
            g.add_counters(v, CounterType::Flying, 1).unwrap();
        }
        resolve(&mut g, true);
        let single = matches!(c.id, 21496 | 23408 | 41467 | 61654);
        assert_eq!(g.counter_count(v, Charge), if single { 2 } else { 0 });
        assert_eq!(g.counter_count(v, Time), 0);
        assert_eq!(g.counter_count(t, Charge), u32::from(c.id != 852));
        if c.id == 6976 {
            assert_eq!(g.counter_count(v, CounterType::Flying), 0);
            assert_eq!(g.current_toughness(v), Some(0));
            apply_state_based_actions_with(&mut g, &mut First).unwrap();
            assert!(!g.battlefield.contains(&v));
        }
        if matches!(c.id, 30813 | 30814) {
            assert_eq!(g.current_power(id), Some(4));
        }
    }
}
fn status(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, BF);
    let t = creature(&mut g, "Witness", 2, 3);
    match c.id {
        13051 | 21404 | 71605 => {
            assert!(g.attach_object_to_target(id, AttachmentTarget::Object(t)));
            let k = if c.id == 21404 {
                CounterType::MinusZeroMinusOne
            } else {
                Minus
            };
            // Consuming Fervor grants the trigger to the enchanted creature.
            upkeep(&mut g, A, if c.id == 13051 { t } else { id });
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, true);
            assert_eq!(g.counter_count(t, k), 1);
            if k == Minus {
                assert_eq!(g.current_power(t), Some(4));
            }
            g.move_object_by_effect(id, Zone::Graveyard).unwrap();
            assert_eq!(g.counter_count(t, k), 1);
            assert_eq!(g.current_power(t), Some(if k == Minus { 1 } else { 2 }));
            assert_eq!(g.current_toughness(t), Some(2));
        }
        3896 | 57612 | 76220 => {
            let k = match c.id {
                3896 => Plus,
                57612 => CounterType::Training,
                _ => CounterType::Petrification,
            };
            let e = ability(&g, id, true).with_targets(vec![Target::Object(t)]);
            pop(&mut g, e);
            assert_eq!(g.counter_count(t, k), 1);
            take(&mut g, t, k, 1);
            if c.id == 57612 {
                assert!(g.current_subtypes(t).unwrap().contains(&Subtype::Samurai));
                assert!(!g.current_abilities(t).unwrap().is_empty());
            } else {
                assert!(g.current_card_types(t).unwrap().contains(&Artifact));
            }
        }
        59014 => {
            g.add_counters(t, Plus, 1).unwrap();
            assert_eq!(g.current_power(t), Some(5));
            g.mark_damage(t, 4);
            for remove in [false, true] {
                let mut h = g.clone();
                if remove {
                    take(&mut h, t, Plus, 1);
                } else {
                    h.move_object_by_effect(id, Zone::Exile).unwrap();
                }
                assert_eq!(h.current_power(t), Some(if remove { 2 } else { 3 }));
                apply_state_based_actions_with(&mut h, &mut First).unwrap();
                assert!(!h.battlefield.contains(&t));
            }
        }
        51304 | 76266 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Plains")
                .card_types(vec![Land])
                .subtypes(vec![Subtype::Plains])
                .build();
            let land = g.create_object_from_definition(&d, A, BF);
            if c.id == 51304 {
                upkeep(&mut g, A, id);
                assert_eq!(g.stack.len(), 1);
                assert_eq!(g.stack[0].targets, vec![Target::Object(land)]);
                resolve(&mut g, true);
            } else {
                let e = first_trigger(&g, id).with_targets(vec![Target::Object(land)]);
                pop(&mut g, e);
            }
            assert_eq!(g.counter_count(land, CounterType::Flood), 1);
            g.move_object_by_effect(id, Zone::Exile).unwrap();
            assert!(g.current_subtypes(land).unwrap().contains(&Subtype::Island));
            take(&mut g, land, CounterType::Flood, 1);
            assert!(!g.current_subtypes(land).unwrap().contains(&Subtype::Island));
        }
        _ => unreachable!(),
    }
}
fn first_trigger(g: &GameState, id: ObjectId) -> StackEntry {
    g.current_abilities(id)
        .unwrap()
        .iter()
        .enumerate()
        .find_map(|(i, a)| match &a.kind {
            AbilityKind::Triggered(x) => {
                Some(StackEntry::ability(id, A, x.effects.clone()).with_ability_index(i))
            }
            _ => None,
        })
        .unwrap()
}
fn clocks(c: &Case) {
    for n in [0, 1, 2] {
        let mut g = game();
        let id = g.create_object_from_definition(
            &c.def,
            A,
            if matches!(c.id, 25476 | 50765) {
                Zone::Stack
            } else {
                BF
            },
        );
        match c.id {
            42063 | 42064 => {
                g.create_object_from_definition(&c.def, A, Zone::Library);
                if n > 0 {
                    g.add_counters(id, CounterType::Hour, n).unwrap();
                }
                let q = part(&mut g, A, Step::Draw);
                stack(&mut g, q);
                assert_eq!(g.stack.len(), 1);
                resolve(&mut g, true);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
                assert_eq!(g.counter_count(id, CounterType::Hour), 0);
            }
            5992 | 17125 => {
                let s = g.create_object_from_definition(&c.def, A, Zone::Exile);
                g.add_counters(s, Time, n + 1).unwrap();
                take(&mut g, s, Time, 1);
                let q = pending(&mut g, s);
                assert_eq!(q.entries.len(), if n == 0 { 2 } else { 1 });
                assert_eq!(
                    q.entries
                        .iter()
                        .filter(|e| e
                            .ability
                            .effects
                            .all_effects()
                            .into_iter()
                            .any(|x| x.0.contains_current_source_suspend_cast()))
                        .count(),
                    usize::from(n == 0)
                );
            }
            2052 | 2058 | 25476 | 50765 | 53985 | 54897 => {
                let d = named("ancestral-vision", "Ancestral Vision");
                let s = g.create_object_from_definition(
                    &d,
                    if c.id == 50765 { B } else { A },
                    Zone::Exile,
                );
                g.add_counters(s, Time, n + 1).unwrap();
                let decoy = g.create_object_from_definition(&d, A, Zone::Exile);
                let wrong = g.create_object_from_definition(&c.def, A, Zone::Exile);
                g.add_counters(wrong, Time, 1).unwrap();
                if c.id == 54897 {
                    g.turn.phase = Phase::Combat;
                    g.turn.step = Some(Step::DeclareAttackers);
                    g.remove_summoning_sickness(id);
                    let mut combat = ironsmith::CombatState::default();
                    let mut q = TriggerQueue::new();
                    ironsmith::apply_attacker_declarations(
                        &mut g,
                        &mut combat,
                        &mut q,
                        &[ironsmith::AttackerDeclaration {
                            creature: id,
                            target: ironsmith::AttackTarget::Player(B),
                        }],
                    )
                    .unwrap();
                    g.combat = Some(combat);
                    q.entries.retain(|e| e.source == id);
                    assert_eq!(q.entries.len(), 1);
                    stack(&mut g, q);
                    resolve(&mut g, true);
                    assert_eq!(g.counter_count(id, Time), 1);
                    continue;
                }
                if matches!(c.id, 2052 | 2058) {
                    hit(&mut g, id, B, 1, true);
                    let q = pending(&mut g, id);
                    stack(&mut g, q);
                    resolve(&mut g, true);
                } else {
                    let mut e = if c.id == 53985 {
                        ability(&g, id, false)
                    } else {
                        StackEntry::new(id, A)
                    };
                    if c.id == 25476 {
                        e = e.with_chosen_modes(Some(vec![2]));
                    }
                    pop(&mut g, e.with_targets(vec![Target::Object(s)]));
                }
                assert_eq!(g.counter_count(decoy, Time), 0);
                assert_eq!(g.counter_count(wrong, Time), 1);
                let q = pending(&mut g, s);
                if matches!(c.id, 50765 | 53985) {
                    assert!(q.entries.is_empty());
                    let zone = if c.id == 50765 {
                        &g.player(B).unwrap().graveyard
                    } else {
                        &g.player(A).unwrap().library
                    };
                    assert_eq!(zone.len(), 1);
                    assert_eq!(g.counter_count(zone[0], Time), 0);
                } else {
                    let left = (n + 1).saturating_sub(if c.id == 25476 { 2 } else { 1 });
                    assert_eq!(g.counter_count(s, Time), left);
                    assert_eq!(q.entries.len(), usize::from(left == 0));
                    if c.id == 2058 && left == 0 {
                        stack(&mut g, q);
                        resolve(&mut g, true);
                        assert_eq!(g.stack.len(), 1);
                        assert!(!g.stack[0].is_ability);
                    }
                }
            }
            56180 => {
                let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
                    .card_types(vec![Artifact])
                    .build();
                let v = g.create_object_from_definition(&d, if n == 0 { B } else { A }, BF);
                g.set_current_controller(v, if n == 2 { B } else { A })
                    .unwrap();
                g.move_object_by_effect(v, Zone::Graveyard).unwrap();
                let q = pending(&mut g, id);
                assert_eq!(q.entries.len(), usize::from(n == 2));
            }
            _ => unreachable!(),
        }
    }
}
fn prevention(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, BF);
    let other = creature(&mut g, "Other", 4, 4);
    let unpreventable = matches!(c.id, 7025 | 54555 | 57465);
    if unpreventable {
        let spell = g.create_object_from_definition(
            &named("unstable-footing", "Unstable Footing"),
            A,
            Zone::Stack,
        );
        pop(&mut g, StackEntry::new(spell, A));
        assert!(!g.can_prevent_damage_of_kind(false));
    }
    let n = match c.id {
        71042 | 57466 => 0,
        57464 => 8,
        46148 | 71043 => 4,
        7025 | 54555 | 57465 => 5,
        _ => 2,
    };
    let damage = if c.id == 57464 { 9 } else { 3 };
    if n > 0 {
        g.add_counters(id, Plus, n).unwrap();
    }
    if matches!(c.id, 50499 | 57466 | 70796 | 71042) {
        g.add_counters(id, CounterType::PlusZeroPlusOne, 1).unwrap();
    }
    let before = g.battlefield.len();
    let fire = || {
        StackEntry::ability(
            other,
            A,
            vec![Effect::deal_damage(damage, ChooseSpec::SpecificObject(id))],
        )
    };
    pop(&mut g, fire());
    assert_eq!(
        g.damage_on(id),
        if unpreventable { damage as u32 } else { 0 }
    );
    assert_eq!(
        g.counter_count(id, Plus),
        if matches!(c.id, 46148 | 71043) {
            3
        } else {
            n.saturating_sub(damage as u32)
        }
    );
    if matches!(c.id, 57464..=57466) {
        assert_eq!(g.battlefield.len(), before + damage as usize);
    }
    if c.id == 7025 {
        for p in [A, B] {
            assert_eq!(g.player(p).unwrap().counter_count(CounterType::Rad), 3);
        }
    }
    if matches!(c.id, 50499 | 70796 | 49573) {
        apply_state_based_actions_with(&mut g, &mut First).unwrap();
        assert_eq!(g.battlefield.contains(&id), c.id != 49573);
    }
    if matches!(c.id, 50499 | 70796) {
        pop(&mut g, fire());
        assert_eq!(g.damage_on(id), if c.id == 50499 { 0 } else { 3 });
    }
}

pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "retain" => retain(c),
        "steel" => steel(c),
        "vanish" => vanish(c),
        "hydra" => hydra(c),
        "transfer" => transfer(c),
        "empty" => empty(c),
        "sarulf" => sarulf(c),
        "mixed" => mixed(c),
        "status" => status(c),
        "clocks" => clocks(c),
        "prevention" => prevention(c),
        _ => unreachable!(),
    }
}
