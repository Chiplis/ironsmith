use super::myriad::{act, fund};
use super::*;
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Exile, Graveyard as GY, Hand, Library, Stack};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, CombatState, DecisionMaker, Effect,
    LegalAction, StackEntry, Step, Subtype, Target, TriggerEvent, TriggerQueue,
    apply_attacker_declarations, check_triggers,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    events::{DamageEvent, DamageTarget, EventCause},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};
use ironsmith::{
    CardType::*,
    ChooseSpec, ColorSet, ManaCost, ManaSymbol, ObjectKind, StaticAbility, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    object::AttachmentTarget,
};
fn real(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(',',"").replace([' ','\''],"-"),"faces":[n]}))
        .remove(0)
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    let v = ids
        .iter()
        .map(|&x| {
            g.remove_summoning_sickness(x);
            AttackerDeclaration {
                creature: x,
                target: AttackTarget::Player(B),
            }
        })
        .collect::<Vec<_>>();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut q = TriggerQueue::new();
    let mut state = CombatState::default();
    apply_attacker_declarations(g, &mut state, &mut q, &v).unwrap();
    g.combat = Some(state);
    q
}
fn hit(g: &GameState, x: ObjectId, n: u32) -> TriggerQueue {
    let e = TriggerEvent::new_with_provenance(
        DamageEvent::with_cause(
            x,
            DamageTarget::Player(B),
            n,
            true,
            EventCause::combat_damage(x),
        ),
        Default::default(),
    );
    let mut q = TriggerQueue::new();
    q.entries.extend(check_triggers(g, &e));
    q
}
fn sba(g: &mut GameState) {
    for _ in 0..6 {
        if !ironsmith::rules::state_based::apply_state_based_actions_with(g, &mut First).unwrap() {
            return;
        }
    }
    panic!("attachments not stable")
}
fn add(g: &mut GameState, d: &CardDefinition, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, p, z)
}
fn permanent(g: &mut GameState, n: &str, p: PlayerId) -> ObjectId {
    add(g, &real(n), p, BF)
}
fn put(g: &mut GameState, c: &Case) -> ObjectId {
    add(g, &c.def, A, BF)
}
fn body(p: i32, t: i32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(p, t))
        .build()
}
fn fill(g: &mut GameState, n: usize) {
    for _ in 0..n {
        add(g, &body(2, 2), A, Library);
    }
}
fn draw_count(g: &GameState) -> usize {
    g.player(A).unwrap().hand.len()
}
fn resolve(g: &mut GameState) {
    finish(g, &mut First);
}
fn finish(g: &mut GameState, dm: &mut impl DecisionMaker) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn stage(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) -> ObjectId {
    let s = add(g, d, p, Stack);
    g.push_to_stack(StackEntry::new(s, p).with_targets(ts));
    s
}
fn enter(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let s = stage(g, d, p, vec![]);
    let k = g.object(s).unwrap().stable_id;
    resolve(g);
    let x = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&x));
    x
}
fn pend(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(
    g: &mut GameState,
    mut q: TriggerQueue,
    s: ObjectId,
    n: usize,
    dm: &mut impl DecisionMaker,
) {
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), n, "matching triggers");
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
}
fn trigger(g: &mut GameState, s: ObjectId, n: usize) {
    let q = pend(g);
    stack(g, q, s, n, &mut First);
}
fn program(g: &mut GameState, s: ObjectId, active: bool, n: usize, ts: Vec<Target>) {
    let (index, effects) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Triggered(t) if !active => Some((i, t.effects)),
            AbilityKind::Activated(t) if active => Some((i, t.effects)),
            _ => None,
        })
        .nth(n)
        .unwrap();
    let source = g.object(s).unwrap();
    g.push_to_stack(
        StackEntry::ability(s, A, effects)
            .with_source_info(source.stable_id, source.name.to_string())
            .with_ability_index(index)
            .with_targets(ts),
    );
}
fn activate(g: &mut GameState, s: ObjectId, dm: &mut impl DecisionMaker) {
    g.turn.priority_player = Some(A);
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==s))
        .expect("legal activation");
    act(g, A, a, dm).unwrap()
}
fn play(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let x = add(g, d, p, Hand);
    let k = g.object(x).unwrap().stable_id;
    g.turn.priority_player = Some(p);
    let a = ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
        .expect("legal cast");
    act(g, p, a, &mut First).unwrap();
    g.find_object_by_stable_id(k).unwrap()
}
#[derive(Default)]
struct Pick {
    ts: Vec<Target>,
    yes: bool,
    choice: Option<ObjectId>,
    who: Vec<PlayerId>,
    num: u32,
    last: bool,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.yes && c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.num.clamp(c.min, c.max)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.ts.is_empty() {
            First.decide_targets(g, c)
        } else {
            for t in &self.ts {
                assert!(c.requirements.iter().any(|r| r.legal_targets.contains(t)));
            }
            self.ts.clone()
        }
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.who.push(c.player);
        if let Some(x) = self.choice {
            assert!(c.candidates.iter().any(|i| i.id == x && i.legal));
            vec![x]
        } else if self.yes {
            First.decide_objects(g, c)
        } else {
            c.candidates
                .iter()
                .filter(|i| i.legal)
                .take(c.min)
                .map(|i| i.id)
                .collect()
        }
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if !self.yes && c.min == 0 {
            return vec![];
        }
        if self.last && c.description.to_lowercase().contains("replacement") {
            vec![c.options.iter().rev().find(|o| o.legal).unwrap().index]
        } else {
            First.decide_options(g, c)
        }
    }
}
fn sword(c: &Case) {
    for alt in [false, true] {
        let g = &mut game();
        match c.id {
            64718 => {
                let s = put(g, c);
                let x = creature(g, "Equipped", 2, 4);
                assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
                if alt {
                    let q = hit(g, x, 4);
                    stack(g, q, s, 1, &mut First);
                    resolve(g);
                }
                permanent(g, "Guttersnipe", A);
                let spell = CardDefinitionBuilder::new(CardId::new(), "Test instant")
                    .card_types(vec![Instant])
                    .mana_cost(ManaCost::new())
                    .with_spell_effect(vec![Effect::gain_life(1)])
                    .build();
                play(g, &spell, A);
                while !g.stack.is_empty() {
                    resolve(g);
                }
                assert_eq!(g.player(A).unwrap().life, if alt { 22 } else { 21 });
                assert_eq!(g.player(B).unwrap().life, 18);
            }
            64720 => {
                let s = put(g, c);
                let x = creature(g, "Sacrifice", 2, 5);
                if alt {
                    g.add_counters(x, CounterType::PlusOnePlusOne, 3).unwrap();
                }
                let key = g.object(x).unwrap().stable_id;
                activate(
                    g,
                    s,
                    &mut Pick {
                        ts: vec![P(B)],
                        yes: true,
                        ..Default::default()
                    },
                );
                assert!(!g.battlefield.contains(&x));
                resolve(g);
                assert_eq!(g.player(B).unwrap().life, if alt { 15 } else { 18 });
                assert!(g.exile.contains(&g.find_object_by_stable_id(key).unwrap()));
            }
            _ => {
                let s = add(g, &c.def, A, GY);
                let key = g.object(s).unwrap().stable_id;
                let boosted = c.id == 64723 && alt;
                if boosted {
                    permanent(g, "Glorious Anthem", A);
                }
                let x = enter(g, &body(1, 1), A);
                assert_eq!(g.current_power(x), Some(if boosted { 2 } else { 1 }));
                trigger(g, s, usize::from(!boosted));
                if !boosted {
                    if alt {
                        g.add_counters(x, CounterType::PlusOnePlusOne, 2).unwrap();
                    }
                    resolve(g);
                    let now = g.find_object_by_stable_id(key).unwrap();
                    assert_eq!(
                        g.object(now).unwrap().attached_to,
                        Some(AttachmentTarget::Object(x))
                    );
                } else {
                    assert!(g.player(A).unwrap().graveyard.contains(&s));
                }
            }
        }
    }
}
fn gift(c: &Case) {
    for alt in [false, true] {
        let g = &mut game();
        let mut d = body(3, 5);
        d.card.card_types.push(Artifact);
        let x = add(g, &d, A, BF);
        if c.id == 64742 {
            let s = put(g, c);
            for _ in 0..if alt { 2 } else { 1 } {
                program(g, s, true, 1, vec![O(x)]);
                resolve(g);
            }
            assert!(g.object_has_ability(x, &StaticAbility::deathtouch()));
            g.push_to_stack(StackEntry::ability(
                x,
                A,
                vec![Effect::deal_damage(3, ChooseSpec::SpecificPlayer(B))],
            ));
            resolve(g);
            assert_eq!(g.player(A).unwrap().life, 23);
        } else {
            let s = add(g, &c.faces[1], A, BF);
            if alt {
                program(g, s, false, 0, vec![O(x)]);
                resolve(g);
            }
            for color in [
                ColorSet::WHITE,
                ColorSet::BLUE,
                ColorSet::BLACK,
                ColorSet::RED,
                ColorSet::GREEN,
                ColorSet::COLORLESS,
            ] {
                let src = CardDefinitionBuilder::new(CardId::new(), "Source")
                    .card_types(vec![Instant])
                    .color_indicator(color)
                    .build();
                let id = add(g, &src, B, Stack);
                // Check the targeting pipeline including protection. The
                // cant-effects store alone only checks targeting restrictions.
                let legal = ironsmith::game_loop::compute_legal_targets(
                    g, &ChooseSpec::target_permanent(), B, Some(id),
                );
                assert_eq!(
                    legal.contains(&O(x)),
                    !alt || color == ColorSet::COLORLESS,
                    "source {color:?}, protection active {alt}"
                );
            }
        }
    }
}
fn primordial(c: &Case) {
    let third = PlayerId(2);
    let g = &mut GameState::new(vec!["a".into(), "b".into(), "c".into()], 20);
    let b = permanent(g, "Island", B);
    let y = permanent(g, "Mountain", third);
    add(g, &body(2, 2), B, BF);
    for _ in 0..3 {
        add(g, &real("Forest"), A, Library);
    }
    let s = enter(g, &c.def, A);
    let q = pend(g);
    stack(
        g,
        q,
        s,
        1,
        &mut Pick {
            ts: vec![O(b), O(y)],
            ..Default::default()
        },
    );
    assert_eq!(g.stack[0].targets.len(), 2);
    resolve(g);
    assert!(!g.battlefield.contains(&b) && !g.battlefield.contains(&y));
    assert_eq!(
        g.battlefield
            .iter()
            .filter(|&&x| g.current_has_subtype(x, Subtype::Forest) && g.is_tapped(x))
            .count(),
        2
    );
    assert_eq!(
        g.turn_store
            .turn_history
            .event_records
            .iter()
            .filter(|r| r
                .event
                .downcast::<ironsmith::events::other::ShuffleLibraryEvent>()
                .is_some())
            .count(),
        1
    );
}
fn delayed(g: &mut GameState, step: Step, dm: &mut Pick) {
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.phase = if step == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(step);
    let event = ironsmith::generate_step_trigger_events(g).unwrap();
    let mut q = TriggerQueue::new();
    for t in ironsmith::triggers::check_delayed_triggers(g, &event) {
        q.add(t);
    }
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
}
fn destiny(c: &Case) {
    let g = &mut game();
    let s = creature(g, "Commander", 2, 2);
    g.set_commander(s);
    g.player_mut(A).unwrap().add_commander(s);
    let key = g.object(s).unwrap().stable_id;
    creature(g, "Companion", 1, 1);
    fill(g, 3);
    stage(g, &c.def, A, vec![]);
    resolve(g);
    let x = g.find_object_by_stable_id(key).unwrap();
    assert!(g.exile.contains(&x));
    sba(g);
    assert!(
        g.command_zone
            .contains(&g.find_object_by_stable_id(key).unwrap())
    );
    delayed(g, Step::End, &mut Pick::default());
    resolve(g);
    assert_eq!(g.battlefield.len(), 2);
}
fn depart(c: &Case) {
    for alt in [false, true] {
        let g = &mut game();
        match c.id {
            64942 | 65243 => {
                let s = put(g, c);
                fill(g, 1);
                let donor = if c.id == 64942 {
                    body(2, 3)
                } else {
                    real("Forest")
                };
                let x = add(g, &donor, A, if alt { BF } else { GY });
                g.move_object_by_effect(x, if c.id == 64942 { Exile } else { Hand })
                    .unwrap();
                trigger(g, s, usize::from(alt));
                if alt {
                    resolve(g);
                }
                if c.id == 64942 {
                    assert_eq!(g.player(A).unwrap().life, 20 + i32::from(alt));
                    assert_eq!(
                        g.counter_count(s, CounterType::PlusOnePlusOne),
                        u32::from(alt)
                    );
                } else {
                    assert_eq!(draw_count(g), 1 + usize::from(alt));
                }
            }
            64944 => {
                let s = put(g, c);
                let y = add(g, &body(8, 8), A, GY);
                g.move_object_by_effect(y, Exile).unwrap();
                if alt {
                    g.add_counters(s, CounterType::PlusOnePlusOne, 2).unwrap();
                }
                let p = g.current_power(s).unwrap();
                assert_ne!(p, 8);
                g.turn.phase = Phase::Ending;
                g.turn.step = Some(Step::End);
                let mut q = TriggerQueue::new();
                ironsmith::generate_and_queue_step_triggers(g, &mut q);
                stack(
                    g,
                    q,
                    s,
                    1,
                    &mut Pick {
                        ts: vec![O(s), P(B)],
                        ..Default::default()
                    },
                );
                resolve(g);
                assert_eq!(g.player(B).unwrap().life, 20 - p);
            }
            _ => {
                let s = add(g, &c.def, A, GY);
                let mut phoenix = body(1, 1);
                phoenix.card.subtypes.push(Subtype::Phoenix);
                let y = add(g, &phoenix, A, BF);
                fund(g, if alt { "2br" } else { "1br" });
                g.move_object_by_effect(y, GY).unwrap();
                trigger(g, s, 1);
                resolve(g);
                assert_eq!(g.stack.len(), usize::from(alt));
                if alt {
                    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                    resolve(g);
                } else {
                    fund(g, "1");
                    g.turn.priority_player = Some(A);
                    assert!(
                        !ironsmith::compute_legal_actions(g, A).unwrap().iter().any(
                            |a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==s)
                        )
                    );
                }
            }
        }
    }
}
fn casting(c: &Case) {
    for alt in [false, true] {
        let g = &mut game();
        fill(g, 2);
        if c.id == 64946 {
            fund(g, "gw");
            play(g, &c.def, A);
            assert_eq!(g.stack.len(), 1);
            resolve(g);
            let d = CardDefinitionBuilder::new(CardId::new(), "Test spell")
                .mana_cost(ManaCost::new())
                .card_types(vec![if alt { Enchantment } else { Artifact }])
                .build();
            play(g, &d, A);
            assert_eq!(g.stack.len(), 1 + usize::from(alt));
            if alt {
                resolve(g);
            }
            assert_eq!(draw_count(g), usize::from(alt));
            assert_eq!(g.player(A).unwrap().life, 20 + i32::from(alt));
        } else {
            let n = if c.id == 65198 && alt { 10 } else { 1 };
            let s = stage(g, &c.def, A, vec![]);
            let k = g.object(s).unwrap().stable_id;
            finish(
                g,
                &mut Pick {
                    num: n,
                    yes: true,
                    ..Default::default()
                },
            );
            let s = g.find_object_by_stable_id(k).unwrap();
            // Talion's number belongs to its linked pair, not the legacy
            // named-option store. Require exactly one choice on this host.
            let choices = g.numeric_choice_memory(s);
            assert_eq!(choices.len(), 1);
            assert_eq!(choices.values().next().unwrap().number, n);
            if c.id == 65196 {
                permanent(
                    g,
                    if alt {
                        "Helm of Awakening"
                    } else {
                        "Sphere of Resistance"
                    },
                    A,
                );
            }
            let d = CardDefinitionBuilder::new(CardId::new(), "Test instant")
                .card_types(vec![Instant])
                .mana_cost(ManaCost::from_generic(n))
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build();
            let cost = if c.id == 65198 {
                n
            } else if alt {
                0
            } else {
                2
            };
            g.player_mut(B)
                .unwrap()
                .mana_pool
                .add(ManaSymbol::Colorless, cost);
            play(g, &d, B);
            assert_eq!(g.player(B).unwrap().mana_pool.total(), 0);
            assert_eq!(g.stack.len(), 2);
            resolve(g);
            assert_eq!(g.player(B).unwrap().life, 18);
            assert_eq!(draw_count(g), 1);
        }
    }
}
fn tablet(c: &Case) {
    for doubled in [false, true] {
        let g = &mut game();
        if doubled {
            permanent(g, "Bruvac the Grandiloquent", B);
        }
        for _ in 0..3 {
            add(g, &real("Forest"), A, Library);
        }
        let s = enter(g, &c.def, A);
        trigger(g, s, 1);
        resolve(g);
        let cards = &g.player(A).unwrap().graveyard;
        assert_eq!(cards.len(), if doubled { 2 } else { 1 });
        let actions = ironsmith::compute_legal_actions(g, A).unwrap();
        for &id in cards {
            assert!(actions.contains(&LegalAction::PlayLand { land_id: id }));
        }
    }
}
fn rebound(c: &Case) {
    let mut replacement_results = vec![];
    for alt in [false, true] {
        let g = &mut game();
        let s = put(g, c);
        g.mark_creature_attacked_this_turn(s);
        fill(g, 12);
        if c.id == 65054 {
            permanent(g, "Rest in Peace", B);
        }
        let count = if c.id == 65050 { 2 } else { 1 };
        let mut keys = vec![];
        for _ in 0..count {
            fund(g, "2u");
            let a = play(g, &real("Divination"), A);
            keys.push(g.object(a).unwrap().stable_id);
            assert_eq!(g.stack.len(), 2);
            resolve(g);
            finish(
                g,
                &mut Pick {
                    yes: true,
                    last: alt,
                    ..Default::default()
                },
            );
            assert!(
                g.exile
                    .contains(&g.find_object_by_stable_id(*keys.last().unwrap()).unwrap())
            );
        }
        let mut dm = Pick {
            yes: c.id != 65051 || alt,
            ..Default::default()
        };
        if c.id == 65057 {
            // Taigam would otherwise protect the second cast from counterspells.
            g.move_object_by_effect(s, GY).unwrap();
            g.refresh_continuous_state().unwrap();
        }
        if c.id == 65057 {
            g.next_turn();
            g.next_turn();
        } else {
            g.turn.turn_number += 1;
        }
        delayed(g, Step::Upkeep, &mut dm);
        if c.id == 65054 {
            replacement_results.push(g.stack.len());
            continue;
        }
        assert_eq!(g.stack.len(), count);
        for left in (0..count).rev() {
            finish(g, &mut dm);
            assert_eq!(g.stack.len(), left + usize::from(dm.yes));
            if dm.yes {
                assert!(!g.stack.last().unwrap().is_ability);
                if c.id == 65057 && alt {
                    let id = g.stack.last().unwrap().object_id;
                    stage(g, &real("Counterspell"), B, vec![O(id)]);
                    resolve(g);
                } else {
                    resolve(g);
                }
                assert_eq!(g.stack.len(), left);
            }
        }
        for k in keys {
            let id = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(g.object(id).unwrap().zone, if dm.yes { GY } else { Exile });
        }
        if c.id == 65057 {
            g.next_turn();
            g.next_turn();
        } else {
            g.turn.turn_number += 1;
        }
        delayed(g, Step::Upkeep, &mut dm);
        assert!(g.stack.is_empty());
    }
    if c.id == 65054 {
        replacement_results.sort_unstable();
        assert_eq!(replacement_results, [0, 1]);
    }
}
fn reflex(c: &Case) {
    for alt in [false, true] {
        let g = &mut game();
        let s;
        if c.id == 65063 {
            s = enter(g, &c.def, A);
            trigger(g, s, 1);
            fund(g, if alt { "4bb" } else { "2b" });
            finish(
                g,
                &mut Pick {
                    yes: true,
                    num: if alt { 2 } else { 1 },
                    ..Default::default()
                },
            );
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            assert_eq!(g.battlefield.len(), 1);
        } else {
            s = put(g, c);
            fill(g, 1);
            let q = attack(g, &[s]);
            stack(g, q, s, 1, &mut First);
            assert!(g.stack[0].targets.is_empty());
            resolve(g);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        }
        if g.stack.is_empty() {
            trigger(g, s, 1);
        }
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.counter_count(s, CounterType::PlusOnePlusOne), 0);
        if c.id == 65195 {
            assert_eq!(g.stack[0].targets, vec![O(s)]);
        }
        if c.id == 65195 && alt {
            let t = g.stack[0].target_id();
            stage(g, &real("Stifle"), B, vec![O(t)]);
        }
        resolve(g);
        let n = if alt && c.id == 65195 {
            0
        } else if alt {
            2
        } else {
            1
        };
        assert_eq!(g.counter_count(s, CounterType::PlusOnePlusOne), n);
        if c.id == 65063 {
            assert_eq!(g.battlefield.len(), 1 + 2 * n as usize);
        }
    }
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::Forever),
    );
    g.refresh_continuous_state().unwrap();
}
fn choice(c: &Case) {
    let mut discard_choices = vec![];
    let mut damage_results = vec![];
    for alt in [false, true] {
        let g = &mut game();
        match c.id {
            65096 => {
                let s = put(g, c);
                let watcher = permanent(g, "Sangromancer", A);
                add(g, &real("Forest"), B, Hand);
                program(g, s, true, 0, vec![P(B)]);
                finish(
                    g,
                    &mut Pick {
                        yes: alt,
                        ..Default::default()
                    },
                );
                let discarded = g.player(B).unwrap().graveyard.len();
                discard_choices.push(discarded);
                assert_eq!(g.player(B).unwrap().library.len() + discarded, 1);
                trigger(g, watcher, discarded);
                damage_results.push((g.player(B).unwrap().life, 20 - discarded as i32));
                // The discard trigger is the primary ruling. Check the independent
                // damage consequence after confirming both decision branches.
            }
            65116 => {
                let y = permanent(g, "Serra Angel", B);
                let s = enter(g, &c.def, A);
                trigger(g, s, 1);
                assert_eq!(g.stack[0].targets, vec![O(y)]);
                finish(
                    g,
                    &mut Pick {
                        yes: alt,
                        ..Default::default()
                    },
                );
                assert_eq!(g.damage_on(y), u32::from(alt));
            }
            _ => {
                let s = put(g, c);
                let x = enter(g, &body(2, 3), B);
                trigger(g, s, 1);
                assert_eq!(g.stack[0].controller, A);
                let switch = c.id == 65070 && alt;
                if switch {
                    change(g, x, Modification::ChangeController(A));
                }
                let player = if switch { A } else { B };
                let y = if alt {
                    permanent(g, "Forest", player)
                } else {
                    x
                };
                let mut dm = Pick {
                    choice: Some(y),
                    yes: true,
                    ..Default::default()
                };
                finish(g, &mut dm);
                assert!(!g.battlefield.contains(&y));
                if alt {
                    assert_eq!(dm.who, vec![player]);
                    assert!(g.battlefield.contains(&x));
                }
            }
        }
    }
    if c.id == 65096 {
        for (actual, expected) in damage_results {
            assert_eq!(actual, expected);
        }
        discard_choices.sort_unstable();
        assert_eq!(discard_choices, [0, 1]);
    }
}
fn preserver(c: &Case) {
    for protected in [false, true] {
        let g = &mut game();
        fill(g, 5);
        if protected {
            put(g, c);
        }
        let src = permanent(g, "Excavation", B);
        let land = permanent(g, "Forest", A);
        fund(g, "1");
        activate(g, src, &mut First);
        assert!(!g.battlefield.contains(&land));
        resolve(g);
        assert_eq!(draw_count(g), 1);
        if c.id == 65132 {
            let victim = creature(g, "Victim", 1, 1);
            fund(g, "b");
            let spell = add(g, &real("Village Rites"), A, Hand);
            g.turn.priority_player = Some(A);
            let a = ironsmith::compute_legal_actions(g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==spell))
                .unwrap();
            act(
                g,
                A,
                a,
                &mut Pick {
                    choice: Some(victim),
                    yes: true,
                    ..Default::default()
                },
            )
            .unwrap();
            assert!(!g.battlefield.contains(&victim));
            resolve(g);
            assert_eq!(draw_count(g), 3);
            stage(g, &real("Spawning Breath"), A, vec![P(B)]);
            resolve(g);
            let spawn = *g
                .battlefield
                .iter()
                .find(|&&id| g.current_has_subtype(id, Subtype::Spawn))
                .unwrap();
            g.turn.priority_player = Some(A);
            let a = ironsmith::compute_legal_actions(g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==spawn))
                .unwrap();
            act(g, A, a, &mut First).unwrap();
            assert!(!g.battlefield.contains(&spawn));
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
        }
        let x = creature(g, "Edict victim", 3, 3);
        stage(g, &real("Diabolic Edict"), B, vec![P(A)]);
        resolve(g);
        assert_eq!(g.battlefield.contains(&x), protected);
        if protected {
            stage(g, &real("Diabolic Edict"), A, vec![P(A)]);
            finish(
                g,
                &mut Pick {
                    yes: true,
                    choice: Some(x),
                    ..Default::default()
                },
            );
            assert!(!g.battlefield.contains(&x));
        }
    }
}
fn aura(c: &Case) {
    for alt in [false, true] {
        let g = &mut game();
        let s = put(g, c);
        let key = g.object(s).unwrap().stable_id;
        let x = add(g, &body(2, 2), B, BF);
        assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
        let grave = c.id != 65165 || alt;
        g.move_object_by_effect(x, if grave { GY } else { Exile })
            .unwrap();
        let q = pend(g);
        sba(g);
        let gy = g.find_object_by_stable_id(key).unwrap();
        assert!(g.player(A).unwrap().graveyard.contains(&gy));
        stack(g, q, s, usize::from(grave), &mut First);
        if !grave {
            assert!(g.stack.is_empty());
            continue;
        }
        assert!(g.stack[0].targets.is_empty());
        let invalid = creature(g, "Protected", 2, 2);
        change(
            g,
            invalid,
            Modification::AddAbility(StaticAbility::protection(
                ironsmith_core::ProtectionFrom::Color(ColorSet::BLACK),
            )),
        );
        let none = c.id == 65167 && !alt;
        let mut dm = Pick {
            yes: true,
            ..Default::default()
        };
        if !none {
            let target = creature(g, "Shrouded", 2, 2);
            change(g, target, Modification::AddAbility(StaticAbility::shroud()));
            permanent(g, "Grizzly Bears", B);
            dm.choice = Some(target);
        }
        finish(g, &mut dm);
        let returned = g.find_object_by_stable_id(key).unwrap();
        assert!(g.battlefield.contains(&returned));
        assert_eq!(g.current_controller(returned), Some(A));
        assert_eq!(
            g.object(returned).unwrap().attached_to,
            dm.choice.map(AttachmentTarget::Object)
        );
        if none {
            assert!(!g.current_has_subtype(returned, Subtype::Aura));
            g.turn.active_player = B;
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            let mut q = TriggerQueue::new();
            ironsmith::generate_and_queue_step_triggers(g, &mut q);
            stack(g, q, returned, 1, &mut First);
            resolve(g);
            assert_eq!(g.player(B).unwrap().life, 19);
        } else {
            assert!(dm.who.contains(&B));
        }
    }
}
fn hand(c: &Case) {
    for alt in [false, true] {
        let g = &mut game();
        if c.id == 65170 {
            let n = if alt { 3 } else { 1 };
            for _ in 0..n {
                add(g, &body(2, 2), B, GY);
            }
            add(g, &real("Boneyard Wurm"), B, Hand);
            stage(g, &c.def, A, vec![P(B)]);
            resolve(g);
            assert_eq!(g.player(A).unwrap().life, 20 + n);
            assert!(g.player(B).unwrap().hand.is_empty());
        } else {
            let s = enter(
                g,
                &real(if alt {
                    "Wall of Omens"
                } else {
                    "Walking Ballista"
                }),
                B,
            );
            trigger(g, s, usize::from(alt));
            let id = add(g, &c.def, A, Hand);
            fund(g, "1u");
            let opts = ironsmith::compute_legal_actions(g, A).unwrap();
            let a = opts
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id));
            assert_eq!(a.is_some(), alt);
            if let Some(a) = a {
                act(g, A, a, &mut First).unwrap();
                resolve(g);
                assert!(g.stack.is_empty());
            }
        }
    }
}
fn talent(c: &Case) {
    for alt in [false, true] {
        let g = &mut game();
        let mastery = c.id == 65181;
        if mastery {
            for _ in 0..2 {
                add(g, &real("Opt"), A, GY);
            }
        }
        for _ in 0..5 {
            add(g, &real("Forest"), B, Library);
        }
        let none = c.id == 65182;
        for n in if none && alt {
            ["Murder", "Murder"]
        } else {
            ["Sacred Nectar", "Revitalize"]
        } {
            add(g, &real(n), B, Library);
        }
        fill(g, 3);
        stage(g, &c.def, A, vec![P(B)]);
        finish(
            g,
            &mut Pick {
                yes: !none || alt,
                ..Default::default()
            },
        );
        let count = if none {
            0
        } else if mastery {
            2
        } else {
            1
        };
        assert_eq!(g.stack.len(), count);
        assert_eq!(g.player(B).unwrap().graveyard.len(), 7 - count);
        let ids: Vec<_> = g
            .stack
            .iter()
            .map(|e| g.object(e.object_id).unwrap().stable_id)
            .collect();
        for k in ids.into_iter().rev() {
            assert_eq!(
                g.object(g.stack.last().unwrap().object_id)
                    .unwrap()
                    .stable_id,
                k
            );
            resolve(g);
            assert!(
                g.player(B)
                    .unwrap()
                    .graveyard
                    .contains(&g.find_object_by_stable_id(k).unwrap())
            );
        }
        assert_eq!(g.player(B).unwrap().graveyard.len(), 7);
    }
}
fn source(c: &Case) {
    for creature in [false, true] {
        let g = &mut game();
        let s = put(g, c);
        let donor = if creature {
            real("Gempalm Incinerator")
        } else {
            real("Shock")
        };
        let id = add(g, &donor, A, if creature { GY } else { Stack });
        g.push_to_stack(StackEntry::ability(
            id,
            A,
            vec![Effect::deal_damage(2, ChooseSpec::SpecificPlayer(B))],
        ));
        resolve(g);
        assert_eq!(g.player(B).unwrap().life, 18);
        trigger(g, s, usize::from(!creature));
        if !creature {
            resolve(g);
        }
        assert_eq!(g.player(A).unwrap().life, if creature { 20 } else { 22 });
    }
}
fn clues(c: &Case) {
    for n in [1, 2] {
        let g = &mut game();
        let s = put(g, c);
        for _ in 0..n {
            add(g, &body(2, 2), A, Hand);
        }
        program(g, s, false, 1, vec![]);
        resolve(g);
        assert_eq!(draw_count(g), 0);
        assert_eq!(
            g.battlefield
                .iter()
                .filter(|&&x| g.current_has_subtype(x, Subtype::Clue))
                .count(),
            2 * n
        );
        let events = g
            .turn_store
            .turn_history
            .event_records
            .iter()
            .filter_map(|r| r.event.downcast::<ironsmith::events::KeywordActionEvent>())
            .filter(|e| e.action == ironsmith::events::KeywordActionKind::Investigate)
            .count();
        assert_eq!(events, 2 * n);
    }
}
fn tamiyo(c: &Case) {
    for alt in [false, true] {
        let g = &mut game();
        let s = put(g, c);
        if c.id == 65285 {
            fill(g, 4);
            let x = add(g, &body(2, 3), B, BF);
            let y = add(g, &body(1, 3), B, BF);
            g.tap(x);
            program(g, s, true, 1, vec![P(B)]);
            if alt {
                g.tap(y);
            } else {
                g.untap(x);
            }
            resolve(g);
            assert_eq!(draw_count(g), if alt { 2 } else { 0 });
        } else {
            program(g, s, true, 2, vec![]);
            resolve(g);
            let emblems: Vec<_> = g
                .command_zone
                .iter()
                .copied()
                .filter(|&x| g.object(x).unwrap().kind == ObjectKind::Emblem)
                .collect();
            assert_eq!(emblems.len(), 1);
            let emblem = emblems[0];
            assert_eq!(g.object(emblem).unwrap().abilities.len(), 2);
            let x = add(g, &body(3, 3), A, if alt { BF } else { Library });
            let k = g.object(x).unwrap().stable_id;
            g.move_object_by_effect(x, GY).unwrap();
            trigger(g, emblem, 1);
            resolve(g);
            assert!(
                g.player(A)
                    .unwrap()
                    .hand
                    .contains(&g.find_object_by_stable_id(k).unwrap())
            );
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "sword" => sword(c),
        "gift" => gift(c),
        "primordial" => primordial(c),
        "destiny" => destiny(c),
        "depart" => depart(c),
        "cast" => casting(c),
        "tablet" => tablet(c),
        "rebound" => rebound(c),
        "reflex" => reflex(c),
        "choice" => choice(c),
        "preserver" => preserver(c),
        "aura" => aura(c),
        "hand" => hand(c),
        "talent" => talent(c),
        "source" => source(c),
        "clues" => clues(c),
        "tamiyo" => tamiyo(c),
        _ => unreachable!(),
    }
}
