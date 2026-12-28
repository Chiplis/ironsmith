//! Resolve a variable-sized effect after changing its inputs. Where a result lasts,
//! change the inputs again and check that the original value was retained.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    CombatState, DecisionMaker, Effect, ObjectKind, StackEntry, StaticAbility, Step, Subtype,
    Supertype, Target, TriggerQueue, apply_attacker_declarations,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::TargetsContext,
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn sample(t: CardType, sub: Option<Subtype>) -> CardDefinition {
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Witness").card_types(vec![t]);
    if t == Creature {
        b = b.power_toughness(PowerToughness::fixed(2, 8));
    }
    if let Some(s) = sub {
        b = b.subtypes(vec![s]);
    }
    b.build()
}
fn put(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, A, Zone::Battlefield)
}
fn fill(g: &mut GameState, t: CardType, z: Zone, n: usize) {
    let d = sample(t, None);
    for _ in 0..n {
        g.create_object_from_definition(&d, A, z);
    }
}
fn remove(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Zone::Exile).unwrap();
    refresh(g)
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap();
}
fn pt(g: &GameState, x: ObjectId) -> (i32, i32) {
    (g.current_power(x).unwrap(), g.current_toughness(x).unwrap())
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    refresh(g)
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn spell(g: &mut GameState, c: &Case, ts: Vec<Target>) {
    let hand = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let s = g.move_object_by_effect(hand, Zone::Stack).unwrap();
    let req = requirements(g, c.def.spell_effect.as_ref().unwrap(), A, Some(s), None);
    if c.id == 25439 {
        assert!(req.is_empty(), "Fungal Sprouting cannot ask for a target");
    }
    let assignments = build_target_assignments(&req, &ts, 0).unwrap();
    let mut e = StackEntry::new(s, A).with_targets(ts);
    e.target_assignments = assignments;
    g.push_to_stack(e);
}
fn program(g: &mut GameState, s: ObjectId, trigger: bool, n: usize, targets: Vec<Target>) {
    let a = g.current_abilities(s).unwrap();
    let (i, p) = a
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(a) if !trigger => Some((i, a.effects.clone())),
            AbilityKind::Triggered(a) if trigger => Some((i, a.effects.clone())),
            _ => None,
        })
        .nth(n)
        .unwrap();
    let o = g.object(s).unwrap();
    let mut e = StackEntry::ability(s, A, p)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string());
    let req = requirements(g, e.ability_effects.as_ref().unwrap(), A, Some(s), None);
    e.target_assignments = build_target_assignments(&req, &targets, 0).unwrap();
    e.targets = targets;
    g.push_to_stack(e);
}
struct Aim(Vec<Target>);
impl DecisionMaker for Aim {
    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
        self.0.clone()
    }
}
fn place(g: &mut GameState, s: ObjectId, mut q: TriggerQueue, ts: Vec<Target>) {
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Aim(ts)).unwrap();
    assert_eq!(g.stack.len(), 1);
}
fn equip(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    refresh(g)
}
fn buff(c: &Case) {
    let g = &mut game();
    let sub = match c.id {
        1488 => Some(Subtype::Drake),
        38409 => Some(Subtype::Thopter),
        42495 => Some(Subtype::Elf),
        _ => None,
    };
    let x = put(g, &sample(Creature, sub));
    let target = vec![Target::Object(x)];
    let mut hold = None;
    let mut subject = x;
    let mut bump = (3, 3);
    match c.id {
        9572 | 15735 | 74321 => spell(g, c, if c.id == 74321 { target } else { vec![] }),
        57493 => {
            let y = creature(g, "Survivor", 1, 12);
            spell(g, c, vec![Target::Object(x), Target::Object(y)]);
            g.add_counters(x, PLUS, 3).unwrap();
            resolve(g);
            assert_eq!((g.damage_on(x), g.damage_on(y)), (5, 5));
            return;
        }
        _ => {
            let s = put(g, if c.id == 18053 { &c.faces[1] } else { &c.def });
            match c.id {
                1363 => {
                    program(g, s, false, 2, target);
                    g.player_mut(A).unwrap().life = 11;
                    resolve(g);
                    g.player_mut(A).unwrap().life = 4;
                    assert_eq!(g.counter_count(x, PLUS), 11);
                    assert!(g.object_has_ability(x, &StaticAbility::trample()));
                    return;
                }
                1488 => program(g, s, true, 1, vec![]),
                4699 | 38409 | 67611 => program(g, s, false, 0, vec![]),
                11022 | 65394 => {
                    subject = s;
                    program(g, s, false, 0, vec![]);
                }
                18053 => {
                    // Geode Grotto has a mana ability before its pump.
                    program(g, s, false, 1, target);
                    bump = (3, 0);
                }
                18155 => {
                    let wielder = creature(g, "Wielder", 1, 5);
                    equip(g, s, wielder);
                    program(g, wielder, false, 0, vec![]);
                    g.add_counters(wielder, PLUS, 2).unwrap();
                    remove(g, wielder);
                }
                20102 => {
                    program(g, s, false, 2, vec![]);
                    let n = g.devotion_to_color(A, ironsmith::Color::White) as i32;
                    assert!(n > 0);
                    bump = (n, n);
                }
                42495 => program(g, s, true, 0, target),
                47374 => {
                    program(g, s, true, 0, vec![]);
                    g.add_counters(s, PLUS, 2).unwrap();
                    let p = pt(g, s).0;
                    remove(g, s);
                    resolve(g);
                    assert_eq!(g.counter_count(x, PLUS), p as u32);
                    return;
                }
                50053 => {
                    program(g, s, false, 0, target);
                    g.move_object_by_effect(s, Zone::Graveyard).unwrap();
                    bump = (-3, -3);
                }
                63936 | 67569 => {
                    let i = g
                        .current_abilities(s)
                        .unwrap()
                        .iter()
                        .filter_map(|a| match &a.kind {
                            AbilityKind::Triggered(a) => Some(a),
                            _ => None,
                        })
                        .position(|a| a.trigger.saga_chapters().is_some_and(|v| v.contains(&3)))
                        .unwrap();
                    g.add_counters(s, CounterType::Lore, if c.id == 67569 { 1 } else { 3 })
                        .unwrap();
                    program(g, s, true, i, target);
                    if c.id == 67569 {
                        g.add_counters(s, CounterType::Lore, 2).unwrap();
                        hold = Some(s);
                        bump = (3, 0);
                    }
                }
                _ => unreachable!(),
            }
        }
    }
    let mut moving = vec![];
    match c.id {
        4699 => {
            g.add_player_counters_with_source(A, CounterType::Experience, 3, None, None)
                .unwrap();
        }
        1488 | 38409 | 74321 => {
            fill(g, Instant, Zone::Hand, 3);
            if c.id == 74321 {
                bump = (3, -3);
            }
        }
        9572 => {
            fill(g, Instant, Zone::Graveyard, 2);
            fill(g, Sorcery, Zone::Exile, 1);
        }
        65394 => {
            g.add_counters(subject, PLUS, 2).unwrap();
            bump = (pt(g, subject).0, pt(g, subject).0);
        }
        15735 | 50053 | 11022 | 18053 | 42495 | 67611 | 63936 => {
            let d = match c.id {
                15735 | 50053 => CardDefinitionBuilder::new(CardId::new(), "Frozen")
                    .card_types(vec![Land])
                    .supertypes(vec![Supertype::Snow])
                    .build(),
                11022 => {
                    bump = (3, -3);
                    sample(Land, Some(Subtype::Island))
                }
                18053 => sample(Artifact, None),
                42495 => sample(Land, Some(Subtype::Forest)),
                67611 => sample(Land, Some(Subtype::Town)),
                _ => sample(Land, None),
            };
            if c.id == 15735 {
                bump = (-3, -3);
            }
            for _ in 0..3 {
                moving.push(put(g, &d));
            }
        }
        _ => {}
    }
    refresh(g);
    let base = pt(g, subject);
    resolve(g);
    let expected = if matches!(c.id, 9572 | 38409) {
        (3, 3)
    } else {
        (base.0 + bump.0, base.1 + bump.1)
    };
    assert_eq!(pt(g, subject), expected);
    for v in moving {
        remove(g, v);
    }
    if let Some(v) = hold {
        g.add_counters(v, CounterType::Lore, 1).unwrap();
    }
    match c.id {
        4699 => {
            g.add_player_counters_with_source(A, CounterType::Experience, 1, None, None)
                .unwrap();
        }
        1488 | 38409 | 74321 => fill(g, Instant, Zone::Hand, 2),
        9572 => fill(g, Instant, Zone::Exile, 2),
        65394 => {
            g.add_counters(subject, PLUS, 1).unwrap();
            assert_eq!(pt(g, subject), (expected.0 + 1, expected.1 + 1));
            return;
        }
        _ => {}
    }
    let later = put(g, &sample(Creature, sub));
    refresh(g);
    assert_eq!(pt(g, later), (2, 8));
    assert_eq!(pt(g, subject), expected);
    if c.id == 20102 {
        assert!(
            g.object_has_ability(x, &StaticAbility::flying())
                && !g.object_has_ability(later, &StaticAbility::flying())
        );
    }
}
fn counts(c: &Case) {
    for more in [false, true] {
        let g = &mut game();
        let n = if more { 3usize } else { 1usize };
        let k = n as i32;
        let m = n as u32;
        match c.id {
            308 => {
                let s = put(g, &c.def);
                program(g, s, false, 0, vec![]);
                g.move_object_by_effect(s, Zone::Graveyard).unwrap();
                let t = if more { 6 } else { 0 };
                if more {
                    creature(g, "Largest", 2, t);
                }
                resolve(g);
                let ids = tokens(g);
                assert_eq!(ids.len(), 1);
                assert_eq!(pt(g, ids[0]), (t, t));
                ironsmith::game_loop::check_and_apply_sbas(g, &mut TriggerQueue::new()).unwrap();
                assert_eq!(g.battlefield.contains(&ids[0]), more);
            }
            22058 | 32450 => {
                let enemy =
                    g.create_object_from_definition(&sample(Creature, None), B, Zone::Battlefield);
                spell(g, c, vec![]);
                fill(g, Instant, Zone::Graveyard, n);
                fill(g, Creature, Zone::Graveyard, 1);
                resolve(g);
                if c.id == 22058 {
                    let ids = tokens(g);
                    assert_eq!(ids.len(), 1);
                    assert_eq!(pt(g, ids[0]), (k, k));
                } else {
                    assert_eq!(g.damage_on(enemy), m);
                }
            }
            25001 | 40703 => {
                if c.id == 40703 {
                    let s = put(g, &c.def);
                    program(g, s, true, 0, vec![]);
                    fill(g, Instant, Zone::Hand, n);
                } else {
                    spell(g, c, vec![]);
                    fill(g, Instant, Zone::Library, n + 1);
                    let s = g.new_object_id();
                    g.push_to_stack(StackEntry::ability(s, A, vec![Effect::draw(k)]));
                    resolve(g);
                }
                resolve(g);
                let ids = tokens(g);
                assert_eq!(ids.len(), 1);
                let x = ids[0];
                if c.id == 25001 {
                    g.push_to_stack(StackEntry::ability(x, A, vec![Effect::draw(1)]));
                    resolve(g);
                } else {
                    fill(g, Instant, Zone::Hand, 2);
                }
                assert_eq!(g.counter_count(x, PLUS), m);
            }
            27309 => {
                spell(g, c, vec![]);
                fill(g, Land, Zone::Battlefield, n);
                resolve(g);
                fill(g, Land, Zone::Battlefield, 1);
                let ids = tokens(g);
                assert_eq!(ids.len(), 2);
                for x in ids {
                    assert_eq!(g.counter_count(x, PLUS), m);
                }
            }
            45539 => {
                let s = put(g, &c.def);
                g.add_counters(s, CounterType::Loyalty, 1).unwrap();
                program(g, s, false, 0, vec![]);
                g.add_counters(s, CounterType::Loyalty, m).unwrap();
                let value = g.counter_count(s, CounterType::Loyalty) as i32;
                if more {
                    remove(g, s);
                }
                resolve(g);
                let ids = tokens(g);
                assert_eq!(ids.len(), 1);
                assert_eq!(pt(g, ids[0]), (value, value));
            }
            57360 | 13326 => {
                let s = put(g, &c.def);
                let dead = g.move_object_by_effect(s, Zone::Graveyard).unwrap();
                place(
                    g,
                    s,
                    TriggerQueue::new(),
                    if c.id == 13326 {
                        vec![Target::Player(A)]
                    } else {
                        vec![]
                    },
                );
                fill(g, Instant, Zone::Library, 5);
                fill(g, Creature, Zone::Graveyard, 2);
                if !more {
                    remove(g, dead);
                }
                resolve(g);
                let size = if more { 3 } else { 2 };
                if c.id == 13326 {
                    assert_eq!(g.player(A).unwrap().life, 20 - size);
                    assert_eq!(g.player(A).unwrap().hand.len(), size as usize);
                } else {
                    let ids = tokens(g);
                    assert_eq!(ids.len(), 1);
                    assert_eq!(pt(g, ids[0]), (size, size));
                }
            }
            61962 | 38988 => {
                let s = if c.id == 38988 {
                    let s = put(g, &c.def);
                    program(g, s, true, 0, vec![]);
                    seed_library(g);
                    Some(s)
                } else {
                    spell(g, c, vec![]);
                    None
                };
                for _ in 0..n {
                    let x = creature(g, "Dying", 1, 1);
                    g.move_object_by_effect(x, Zone::Graveyard).unwrap();
                }
                if more && let Some(x) = s {
                    g.move_object_by_effect(x, Zone::Graveyard).unwrap();
                }
                resolve(g);
                if s.is_some() {
                    assert_eq!(g.player(A).unwrap().hand.len(), n + usize::from(more));
                } else {
                    let ids = tokens(g);
                    assert_eq!(ids.len(), 1);
                    assert_eq!(pt(g, ids[0]), (k, k));
                }
            }
            62214 => {
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(s, A));
                fill(g, Creature, Zone::Battlefield, n);
                resolve(g);
                let id = *g
                    .battlefield
                    .iter()
                    .find(|&&v| g.object(v).unwrap().name.as_str() == c.name.as_str())
                    .unwrap();
                fill(g, Creature, Zone::Battlefield, 1);
                assert_eq!(g.counter_count(id, PLUS), m);
            }
            21192 => {
                let s = put(g, &c.def);
                program(g, s, true, 0, vec![]);
                let x = creature(g, "Enchanted", 1, 1);
                for _ in 0..n {
                    let a = put(g, &sample(Enchantment, Some(Subtype::Aura)));
                    equip(g, a, x);
                }
                resolve(g);
                assert_eq!(
                    (g.player(A).unwrap().life, g.player(B).unwrap().life),
                    (20 + k, 20 - k)
                );
            }
            70479 => {
                let s = put(g, &c.def);
                let i = g
                    .current_abilities(s)
                    .unwrap()
                    .iter()
                    .filter_map(|a| match &a.kind {
                        AbilityKind::Triggered(a) => Some(a),
                        _ => None,
                    })
                    .position(|a| a.trigger.saga_chapters().is_some_and(|v| v.contains(&3)))
                    .unwrap();
                program(g, s, true, i, vec![]);
                for _ in 0..n {
                    put(g, &sample(Creature, Some(Subtype::Zombie)));
                }
                fill(g, Instant, Zone::Library, 2);
                struct Scry(usize);
                impl DecisionMaker for Scry {
                    fn decide_partition(
                        &mut self,
                        _: &GameState,
                        c: &ironsmith::decisions::context::PartitionContext,
                    ) -> Vec<ObjectId> {
                        self.0 = c.cards.len();
                        vec![]
                    }
                }
                let mut dm = Scry(0);
                resolve_stack_entry_with(g, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert_eq!(dm.0, n.min(2));
                assert_eq!(g.player(A).unwrap().life, 20 + k);
                assert_eq!(g.player(A).unwrap().library.len(), 2);
            }
            _ => unreachable!(),
        }
    }
}
fn seed_library(g: &mut GameState) {
    fill(g, Instant, Zone::Library, 7);
}
fn attack(c: &Case) {
    let g = &mut game();
    let s = put(g, &c.def);
    let x = put(g, &sample(Creature, Some(Subtype::Rat)));
    if c.id == 29746 {
        let before = g.create_object_from_definition(&sample(Creature, None), A, Zone::Hand);
        let newcomer = g.move_object_by_effect(before, Zone::Battlefield).unwrap();
        place(g, s, TriggerQueue::new(), vec![]);
        g.add_counters(newcomer, PLUS, 3).unwrap();
        remove(g, newcomer);
        resolve(g);
        assert_eq!(g.counter_count(s, PLUS), 5);
        return;
    }
    let commander = matches!(c.id, 29883 | 29890);
    let source = if commander {
        let y = creature(g, "Commander", 2, 4);
        g.set_commander(y);
        g.player_mut(A).unwrap().add_commander(y);
        y
    } else {
        s
    };
    let attacker = if c.id == 17941 { x } else { source };
    let mut participants = vec![attacker];
    if c.id == 1432 {
        participants.push(x);
    }
    let mut q = TriggerQueue::new();
    let mut combat = CombatState::default();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    for &id in &participants {
        g.remove_summoning_sickness(id);
    }
    let declarations = participants
        .into_iter()
        .map(|creature| AttackerDeclaration {
            creature,
            target: AttackTarget::Player(B),
        })
        .collect::<Vec<_>>();
    apply_attacker_declarations(g, &mut combat, &mut q, &declarations).unwrap();
    g.combat = Some(combat);
    place(
        g,
        source,
        q,
        if commander {
            vec![Target::Object(x)]
        } else {
            vec![]
        },
    );
    let initial = pt(g, source);
    match c.id {
        1432 => {
            remove(g, x);
            resolve(g);
            assert_eq!(pt(g, s), (initial.0 + 1, initial.1));
        }
        66093 => {
            for _ in 0..3 {
                g.create_object_from_definition(&sample(Land, None), B, Zone::Battlefield);
            }
            resolve(g);
            assert_eq!(pt(g, s), (initial.0 + 3, initial.1));
        }
        35437 => {
            seed_library(g);
            let a = put(g, &sample(Artifact, Some(Subtype::Equipment)));
            equip(g, a, x);
            let b = put(g, &sample(Artifact, Some(Subtype::Equipment)));
            equip(g, b, s);
            resolve(g);
            remove(g, a);
            remove(g, b);
            assert_eq!(pt(g, s), (initial.0 + 2, initial.1 + 2));
        }
        29883 | 29890 => {
            g.add_counters(source, PLUS, 3).unwrap();
            if c.id == 29883 {
                remove(g, source);
            }
            resolve(g);
            if c.id == 29890 {
                g.add_counters(source, PLUS, 2).unwrap();
            }
            assert_eq!(pt(g, x), (7, 13));
        }
        17941 => {
            use ironsmith::{
                Until,
                continuous::{ContinuousEffect, EffectTarget, Modification},
            };
            let boost = |g: &mut GameState| {
                let id = g.new_object_id();
                g.effect_store.continuous_effects.add_effect(
                    ContinuousEffect::new(
                        id,
                        A,
                        EffectTarget::Specific(x),
                        Modification::ModifyPowerToughness {
                            power: 2,
                            toughness: 0,
                        },
                    )
                    .until(Until::EndOfTurn),
                );
                refresh(g);
            };
            boost(g);
            assert_eq!(pt(g, x), (4, 8));
            resolve(g);
            assert_eq!(pt(g, x), (8, 12));
            boost(g);
            assert_eq!(pt(g, x), (10, 12));
        }
        3803 => {
            let y = put(g, &sample(Creature, Some(Subtype::Rat)));
            resolve(g);
            remove(g, y);
            assert_eq!(pt(g, x), (5, 11));
        }
        4580 => {
            fill(g, Creature, Zone::Graveyard, 3);
            resolve(g);
            fill(g, Creature, Zone::Graveyard, 2);
            assert_eq!(tokens(g).len(), 3);
            for id in tokens(g) {
                assert!(g.is_tapped(id));
            }
        }
        27922 => {
            g.add_counters(s, PLUS, 2).unwrap();
            g.add_counters(x, PLUS, 1).unwrap();
            let p = pt(g, s).0;
            resolve(g);
            g.add_counters(s, PLUS, 1).unwrap();
            assert_eq!(pt(g, x), (3 + p, 9 + p));
        }
        _ => unreachable!(),
    }
}
fn greatest(c: &Case) {
    // Keep the rival bigger than all our creatures. Neither their power nor
    // their toughness should contribute. The original leader leaves in response.
    for next in [Some((4, 7)), Some((-2, 3)), None] {
        if c.id == 42197 && next != Some((4, 7)) {
            continue;
        }
        let mut g = game();
        let before = creature(&mut g, "Former leader", 8, 9);
        let rival = CardDefinitionBuilder::new(CardId::new(), "Rival")
            .card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(11, 12))
            .build();
        let other = g.create_object_from_definition(&rival, B, Zone::Battlefield);
        fill(&mut g, Land, Zone::Library, 14);
        fill(&mut g, Land, Zone::Hand, 2);
        match c.id {
            25439 | 42197 => spell(&mut g, c, vec![]),
            41495 => spell(&mut g, c, vec![Target::Object(other)]),
            _ => {
                let s = put(&mut g, &c.def);
                let (trigger, i) = match c.id {
                    3582 => (true, 2),
                    6262 | 25974 | 25976 => (false, 1),
                    31708 | 31712 => (false, 0),
                    48313 => (true, 0),
                    _ => unreachable!(),
                };
                program(&mut g, s, trigger, i, vec![]);
                if matches!(c.id, 6262 | 48313) {
                    g.move_object_by_effect(s, Zone::Graveyard).unwrap();
                }
            }
        }
        remove(&mut g, before);
        let (p, t) = next.unwrap_or_default();
        if next.is_some() {
            creature(&mut g, "Replacement leader", p, t);
        }
        refresh(&mut g);
        resolve(&mut g);
        let n = p.max(0);
        match c.id {
            3582 | 31708 => assert_eq!(g.player(A).unwrap().life, 20 + n),
            6262 | 31712 => assert_eq!(g.player(A).unwrap().life, 20 + t),
            25439 => {
                assert_eq!(tokens(&g).len(), n as usize);
                for id in tokens(&g) {
                    assert!(g.current_has_subtype(id, Subtype::Saproling));
                    assert_eq!(pt(&g, id), (1, 1));
                }
            }
            25974 | 25976 => assert_eq!(g.player(A).unwrap().hand.len(), 2 + n as usize),
            41495 => assert_eq!(g.damage_on(other), n as u32),
            42197 => {
                let [token]: [ObjectId; 1] = tokens(&g).try_into().unwrap();
                assert_eq!(pt(&g, token), (n, n));
                creature(&mut g, "Later arrival", 10, 10);
                refresh(&mut g);
                assert_eq!(pt(&g, token), (n, n));
            }
            48313 => assert_eq!(
                g.player(A).unwrap().counter_count(CounterType::Energy),
                n as u32
            ),
            _ => unreachable!(),
        }
    }
}

fn tie(c: &Case) {
    use ironsmith::decisions::context::SelectObjectsContext;
    struct Pick(ObjectId, bool);
    impl DecisionMaker for Pick {
        fn decide_objects(&mut self, g: &GameState, ctx: &SelectObjectsContext) -> Vec<ObjectId> {
            assert_eq!(g.counter_count(self.0, PLUS), 0);
            assert!(ctx.candidates.iter().any(|v| v.id == self.0 && v.legal));
            self.1 = true;
            vec![self.0]
        }
    }
    for mode in 0..2 {
        let mut g = game();
        let s = put(&mut g, &c.def);
        fill(&mut g, Land, Zone::Library, 4);
        let rival = CardDefinitionBuilder::new(CardId::new(), "Rival")
            .card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(6, 6))
            .build();
        if c.id != 50087 || mode == 1 {
            g.create_object_from_definition(&rival, B, Zone::Battlefield);
        }
        let emp = (50086..=50089).contains(&c.id);
        let end = c.id == 67769;
        let old = if mode == 1 && c.id != 50087 {
            Some(creature(&mut g, "Old leader", 7, 7))
        } else {
            None
        };
        g.turn.phase = if end { Phase::Ending } else { Phase::Beginning };
        g.turn.step = Some(if end { Step::End } else { Step::Upkeep });
        if !end {
            g.mark_upkeep_began(A);
        }
        refresh(&mut g);
        let mut q = TriggerQueue::new();
        ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
        place(&mut g, s, q, vec![]);
        assert!(g.stack[0].targets.is_empty());
        if c.id == 50087 {
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 0);
            continue;
        }
        if let Some(id) = old {
            remove(&mut g, id);
        }
        let (p, t) = if mode == 1 {
            if c.id < 300 { (8, 3) } else { (3, 8) }
        } else {
            (6, 6)
        };
        let x = creature(&mut g, "First", p, t);
        let y = creature(&mut g, "Second", p, t);
        refresh(&mut g);
        let mut choose = Pick(y, false);
        resolve_stack_entry_with(&mut g, &mut choose)
            .unwrap()
            .expect_complete();
        assert_eq!(
            g.player(A).unwrap().hand.len(),
            if mode == 1 {
                0
            } else if end {
                2
            } else {
                1
            }
        );
        assert_eq!(g.counter_count(x, PLUS), 0);
        assert_eq!(g.counter_count(y, PLUS), u32::from(emp && mode == 1));
        assert_eq!(choose.1, emp && mode == 1);
    }
}

pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "greatest" => greatest(c),
        "tie" => tie(c),
        "attack" => attack(c),
        "buff" => buff(c),
        "counts" => counts(c),
        _ => unreachable!(),
    }
}
