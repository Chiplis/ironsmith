//! Announce a printed program, change the relevant value before it resolves,
//! then change it again to check that the result is fixed.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ColorSet, CombatState, DecisionMaker, ManaCost,
    ManaSymbol, SelectObjectsContext, StackEntry, Step, Subtype, Supertype, Target, TriggerQueue,
    UnifiedObjectSnapshot, apply_attacker_declarations,
    decision::SelectFirstDecisionMaker,
    decisions::context::BooleanContext,
    game_loop::{put_triggers_on_stack_with_dm, resolve_stack_entry_with},
};
const P: CounterType = CounterType::PlusOnePlusOne;
const C: CounterType = CounterType::Charge;
struct Take;
impl DecisionMaker for Take {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|o| o.legal)
            .take(c.max.unwrap_or(c.candidates.len()))
            .map(|o| o.id)
            .collect()
    }
}
fn pop(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Take)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn card(name: &str, ty: CardType, subs: &[Subtype]) -> CardDefinitionBuilder {
    let mut d = CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![ty])
        .subtypes(subs.to_vec());
    if ty == CardType::Creature {
        d = d.power_toughness(PowerToughness::fixed(3, 9));
    }
    d
}
fn add(g: &mut GameState, who: PlayerId, z: Zone, ty: CardType, subs: &[Subtype]) -> ObjectId {
    g.create_object_from_definition(&card("Input", ty, subs).build(), who, z)
}
fn body(g: &mut GameState, who: PlayerId) -> ObjectId {
    add(g, who, Zone::Battlefield, CardType::Creature, &[])
}
fn shelf(g: &mut GameState, p: PlayerId) {
    for _ in 0..10 {
        add(g, p, Zone::Library, CardType::Land, &[]);
    }
}
fn pt(g: &GameState, id: ObjectId) -> (i32, i32) {
    (
        g.calculated_power(id).unwrap(),
        g.calculated_toughness(id).unwrap(),
    )
}
fn plus(g: &GameState, id: ObjectId, old: (i32, i32), x: i32, y: i32) {
    assert_eq!(pt(g, id), (old.0 + x, old.1 + y));
}
fn exile(g: &mut GameState, id: ObjectId) {
    g.move_object_by_effect(id, Zone::Exile).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn source(g: &mut GameState, c: &Case) -> ObjectId {
    let d = if c.id == 49528 {
        c.faces.last().unwrap()
    } else {
        &c.def
    };
    let spell = d
        .card
        .card_types
        .iter()
        .any(|t| matches!(t, CardType::Instant | CardType::Sorcery));
    g.create_object_from_definition(
        d,
        A,
        if spell {
            Zone::Stack
        } else {
            Zone::Battlefield
        },
    )
}
fn stage(g: &mut GameState, c: &Case, id: ObjectId, targets: Vec<Target>) {
    // The compiled "it" instructions reference the object on the trigger event.
    if matches!(c.id, 2770 | 4868 | 12816 | 19507 | 30593 | 32581 | 50949) {
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        g.mark_combat_phase_started();
        g.remove_summoning_sickness(id);
        g.refresh_continuous_state().unwrap();
        let mut q = TriggerQueue::new();
        let mut combat = CombatState::default();
        apply_attacker_declarations(
            g,
            &mut combat,
            &mut q,
            &[AttackerDeclaration {
                creature: id,
                target: AttackTarget::Player(B),
            }],
        )
        .unwrap();
        g.combat = Some(combat);
        q.entries.retain(|e| e.source == id);
        assert_eq!(q.entries.len(), 1);
        put_triggers_on_stack_with_dm(g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
        return;
    }
    let obj = g.object(id).unwrap();
    let mut e = if obj.zone == Zone::Stack {
        StackEntry::new(id, A)
    } else {
        let active = matches!(
            c.id,
            1365 | 1662
                | 3527
                | 7358
                | 11016
                | 12536
                | 16774
                | 20168
                | 33414
                | 35748
                | 36335
                | 39757
                | 40213
                | 42097
                | 43599
                | 45216
                | 55559
                | 59262
                | 63238
                | 72271
                | 75105
        );
        let mut entries = c.def.abilities.iter().enumerate().filter_map(|(i, a)| {
            let p = match &a.kind {
                AbilityKind::Activated(a) if active => a.effects.clone(),
                AbilityKind::Triggered(a) if !active => a.effects.clone(),
                _ => return None,
            };
            Some(
                StackEntry::ability(id, A, p)
                    .with_ability_index(i)
                    .with_source_info(obj.stable_id, obj.name.to_string())
                    .with_source_snapshot(UnifiedObjectSnapshot::from_object(obj, g)),
            )
        });
        match c.id {
            21821 | 30393 | 50949 | 51063 | 55771 => entries.next(),
            55559 => entries.nth(1),
            _ => entries.last(),
        }
        .expect("named ability")
    };
    if matches!(c.id, 15201 | 25276 | 33247 | 75336) {
        e.chosen_modes = Some(vec![if c.id == 33247 { 2 } else { 1 }]);
    }
    g.push_to_stack(e.with_targets(targets));
    if matches!(c.id, 1662 | 7358 | 35748 | 42097 | 43599 | 45216 | 75105) {
        g.move_object_by_effect(id, Zone::Graveyard).unwrap();
    }
}
fn new_objects(g: &GameState, before: &[ObjectId]) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|x| !before.contains(x))
        .collect()
}
fn vivid(c: &Case, n: i32) {
    let mut g = game();
    let hero = body(&mut g, if c.id == 22111 { B } else { A });
    let src = if c.id == 22111 {
        let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
        let src = g.move_object_by_effect(id, Zone::Battlefield).unwrap();
        let mut q = TriggerQueue::new();
        ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        q.entries.retain(|e| e.source == src);
        assert_eq!(q.entries.len(), 1);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
        assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(hero)]);
        src
    } else {
        let src = source(&mut g, c);
        let targets = if c.id == 27322 {
            vec![Target::Object(hero)]
        } else {
            vec![]
        };
        stage(&mut g, c, src, targets);
        src
    };
    let old = g.current_colors(src).unwrap();
    let mut colors = old;
    let mut inputs = vec![];
    for color in ironsmith::Color::ALL {
        if colors.contains(color) {
            continue;
        }
        let d = card("Tint", CardType::Enchantment, &[])
            .color_indicator([color].into_iter().collect())
            .build();
        inputs.push(g.create_object_from_definition(&d, A, Zone::Battlefield));
        colors = colors.union([color].into_iter().collect());
        if inputs.len() == n as usize {
            break;
        }
    }
    let x = ironsmith::Color::ALL
        .iter()
        .filter(|&&co| colors.contains(co))
        .count();
    let foe = card("Ignored", CardType::Enchantment, &[])
        .color_indicator(ColorSet::GREEN)
        .build();
    g.create_object_from_definition(&foe, B, Zone::Battlefield);
    if c.id == 4343 {
        for _ in 0..6 {
            add(&mut g, A, Zone::Library, CardType::Land, &[]);
            add(&mut g, A, Zone::Library, CardType::Instant, &[]);
        }
    }
    let before = g.battlefield.to_vec();
    pop(&mut g);
    exile(&mut g, inputs[0]);
    match c.id {
        4343 | 37036 => {
            let result = new_objects(&g, &before);
            assert_eq!(result.len(), x);
            for id in result {
                if c.id == 4343 {
                    assert!(g.current_has_card_type(id, CardType::Land));
                } else {
                    assert!(g.current_has_subtype(id, Subtype::Kithkin));
                }
            }
        }
        22111 => assert_eq!(g.damage_on(hero), x as u32),
        27322 => plus(&g, hero, (3, 9), x as i32, x as i32),
        58579 => assert_eq!((life(&g, A), life(&g, B)), (20 + x as i32, 20 - x as i32)),
        _ => unreachable!(),
    }
}
fn land(c: &Case, n: i32) {
    let mut g = game();
    let src = source(&mut g, c);
    let hero = body(&mut g, A);
    let dest = if c.id == 55559 {
        add(&mut g, A, Zone::Battlefield, CardType::Land, &[])
    } else {
        hero
    };
    let targets = if matches!(c.id, 8491 | 55559 | 75336) {
        vec![Target::Object(dest)]
    } else {
        vec![]
    };
    stage(&mut g, c, src, targets);
    let mut lands = vec![];
    for i in 0..n {
        let ty = match c.id {
            8491 => [Subtype::Plains, Subtype::Forest, Subtype::Mountain][i as usize],
            55559 => Subtype::Gate,
            _ => Subtype::Island,
        };
        let d = card(&format!("Land {i}"), CardType::Land, &[ty]).build();
        lands.push(g.create_object_from_definition(&d, A, Zone::Battlefield));
        if i == 0
            && matches!(
                c.id,
                1662 | 8273 | 16122 | 20898 | 21821 | 47714 | 66746 | 8491
            )
        {
            g.create_object_from_definition(&d, A, Zone::Battlefield);
        }
    }
    let foe = add(
        &mut g,
        B,
        Zone::Battlefield,
        CardType::Land,
        &[Subtype::Swamp],
    );
    if c.id == 56746 {
        for t in [n, n + 1] {
            let d = card("Bound", CardType::Creature, &[])
                .power_toughness(PowerToughness::fixed(1, t))
                .build();
            g.create_object_from_definition(&d, B, Zone::Battlefield);
        }
    }
    shelf(&mut g, A);
    shelf(&mut g, B);
    let before = g.battlefield.to_vec();
    pop(&mut g);
    exile(&mut g, lands[0]);
    assert!(g.battlefield.contains(&foe));
    let new = new_objects(&g, &before);
    match c.id {
        1662 | 16122 => assert_eq!(hand(&g, A), n as usize),
        8273 | 21821 => {
            assert_eq!(new.len(), n as usize);
            for x in new {
                if c.id == 8273 {
                    assert!(g.is_tapped(x));
                } else {
                    assert!(g.current_has_subtype(x, Subtype::Officer));
                }
            }
        }
        20898 => assert_eq!(g.player(B).unwrap().library.len(), 10 - n as usize),
        47714 => plus(&g, hero, (3, 9), n, 0),
        66746 => plus(&g, hero, (3, 9), -n, -n),
        15201 => {
            assert_eq!(new.len(), 1);
            assert_eq!(pt(&g, new[0]), (n, n));
        }
        8491 | 75336 => assert_eq!(g.counter_count(hero, P), n as u32),
        56746 => {
            assert_eq!(hand(&g, B), 1);
            assert_eq!(
                g.calculated_toughness(g.player(B).unwrap().hand[0]),
                Some(n)
            );
        }
        55559 => assert_eq!(pt(&g, dest), (2 * n, 2 * n)),
        _ => unreachable!(),
    }
}
fn grave(c: &Case, n: i32) {
    let mut g = game();
    let src = source(&mut g, c);
    let host = body(&mut g, if c.id == 11952 { B } else { A });
    let targets = match c.id {
        11952 | 63241 => vec![Target::Object(host)],
        36335 | 33247 => vec![Target::Player(B)],
        _ => vec![],
    };
    stage(&mut g, c, src, targets);
    let (owner, z, ty) = match c.id {
        33247 => (B, Zone::Hand, CardType::Land),
        35748 => (A, Zone::Hand, CardType::Land),
        36335 => (B, Zone::Graveyard, CardType::Land),
        22059 => (A, Zone::Graveyard, CardType::Instant),
        24854 | 11952 | 66191 => (A, Zone::Graveyard, CardType::Land),
        _ => (A, Zone::Graveyard, CardType::Creature),
    };
    let subs: &[Subtype] = if c.id == 43599 { &[Subtype::Elf] } else { &[] };
    for _ in 0..n {
        add(&mut g, owner, z, ty, subs);
    }
    if c.id == 36335 {
        shelf(&mut g, B);
    }
    if matches!(c.id, 59001 | 63466) {
        add(&mut g, A, Zone::Library, CardType::Creature, &[]);
        add(&mut g, A, Zone::Library, CardType::Land, &[]);
        if c.id == 59001 {
            add(&mut g, A, Zone::Library, CardType::Instant, &[]);
        }
    }
    let before = g.battlefield.to_vec();
    let old = if c.id == 63466 {
        pt(&g, src)
    } else {
        pt(&g, host)
    };
    pop(&mut g);
    add(&mut g, owner, z, ty, subs);
    let new = new_objects(&g, &before);
    match c.id {
        11952 | 66191 | 35748 => plus(&g, host, old, -n, -n),
        63241 => plus(&g, host, old, n, n),
        22059 | 24854 | 33247 => {
            assert_eq!(new.len(), 1);
            assert_eq!(pt(&g, new[0]), (n, n));
        }
        43599 | 54200 => {
            assert_eq!(new.len(), (n + i32::from(c.id == 43599)) as usize);
            for id in new {
                assert!(g.current_has_subtype(
                    id,
                    if c.id == 43599 {
                        Subtype::Elf
                    } else {
                        Subtype::Varmint
                    }
                ));
            }
        }
        59001 => assert_eq!(g.counter_count(src, P), 2 * (n + 1) as u32),
        63466 => plus(&g, src, old, n + 1, n + 1),
        36335 => assert_eq!(g.player(B).unwrap().library.len(), 10 - n as usize),
        _ => unreachable!(),
    }
}
fn stats(c: &Case, n: i32) {
    let mut g = game();
    let src = source(&mut g, c);
    let host = body(&mut g, A);
    shelf(&mut g, A);
    let targets = if matches!(c.id, 1365 | 30564 | 71536) {
        vec![Target::Object(host)]
    } else {
        vec![]
    };
    if c.id == 75105 {
        g.add_counters(src, C, n as u32).unwrap();
    }
    stage(&mut g, c, src, targets);
    match c.id {
        1365 | 39757 => g.player_mut(A).unwrap().life = n,
        5793 | 56383 => {
            g.add_counters(src, C, n as u32).unwrap();
        }
        3527 | 30564 | 71536 => {
            g.add_counters(src, P, n as u32).unwrap();
        }
        40213 => {
            g.add_counters(host, C, n as u32).unwrap();
        }
        50778 => {
            let d = card("Titan", CardType::Creature, &[Subtype::Giant])
                .power_toughness(PowerToughness::fixed(4 + n, 5))
                .build();
            g.create_object_from_definition(&d, A, Zone::Battlefield);
        }
        _ => {}
    }
    let before = g.battlefield.to_vec();
    let old = if matches!(c.id, 1365 | 75105) {
        pt(&g, host)
    } else {
        pt(&g, src)
    };
    pop(&mut g);
    match c.id {
        1365 => {
            g.player_mut(A).unwrap().life = 18;
            assert_eq!(g.counter_count(host, P), n as u32);
        }
        39757 => {
            g.player_mut(A).unwrap().life = 18;
            plus(&g, src, old, n, n);
        }
        3527 => {
            g.add_counters(src, P, 1).unwrap();
            plus(&g, src, old, old.1 + 1, 1);
        }
        30564 => {
            g.add_counters(src, P, 1).unwrap();
            plus(&g, host, (3, 9), old.0, old.0);
        }
        71536 => {
            g.add_counters(src, P, 1).unwrap();
            assert_eq!(pt(&g, host), (old.0, old.0));
        }
        5793 | 56383 => {
            let want = n + i32::from(c.id == 56383);
            assert_eq!(hand(&g, A), want as usize);
            assert_eq!(life(&g, A), 20 - want);
        }
        40213 => {
            g.add_counters(host, C, 1).unwrap();
            assert_eq!(g.counter_count(src, P), n as u32);
        }
        50778 => assert_eq!(life(&g, A), 24 + n),
        75105 => {
            let result = new_objects(&g, &before);
            assert_eq!(result.len(), n as usize);
            for id in result {
                assert!(g.current_has_subtype(id, Subtype::Scarecrow));
                assert!(g.is_tapped(id));
            }
        }
        _ => unreachable!(),
    }
}
fn gain(c: &Case, n: i32) {
    let mut g = game();
    shelf(&mut g, B);
    let src = source(&mut g, c);
    let host = body(&mut g, A);
    let targets = match c.id {
        58883 => vec![Target::Object(host)],
        42097 => vec![Target::Player(B)],
        _ => vec![],
    };
    stage(&mut g, c, src, targets);
    g.push_to_stack(StackEntry::ability(
        host,
        A,
        vec![ironsmith::Effect::gain_life(n)],
    ));
    pop(&mut g);
    assert_eq!(life(&g, A), 20 + n);
    g.player_mut(A).unwrap().life -= 1;
    pop(&mut g);
    g.push_to_stack(StackEntry::ability(
        host,
        A,
        vec![ironsmith::Effect::gain_life(1)],
    ));
    pop(&mut g);
    match c.id {
        58883 => assert_eq!(g.counter_count(host, P), n as u32 + 1),
        31424 => assert_eq!(g.player(B).unwrap().library.len(), 10 - n as usize),
        _ => assert_eq!(life(&g, B), 20 - n),
    }
}
fn attacks(c: &Case, n: i32) {
    let mut g = game();
    let src = source(&mut g, c);
    let host = if c.id == 1784 { src } else { body(&mut g, A) };
    let mut ids = vec![host];
    if c.id == 51063 {
        ids.push(src);
    }
    let mut others = vec![];
    if matches!(c.id, 1784 | 41017 | 63243) {
        for _ in 0..n {
            others.push(body(&mut g, A));
        }
        ids.extend_from_slice(&others);
    }
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let list: Vec<_> = ids
        .iter()
        .map(|&creature| {
            g.remove_summoning_sickness(creature);
            AttackerDeclaration {
                creature,
                target: AttackTarget::Player(B),
            }
        })
        .collect();
    let mut state = CombatState::default();
    let mut q = TriggerQueue::new();
    apply_attacker_declarations(&mut g, &mut state, &mut q, &list).unwrap();
    g.combat = Some(state);
    if c.id == 63243 {
        stage(&mut g, c, src, vec![Target::Object(host)]);
    } else {
        q.entries.retain(|e| e.source == src);
        assert_eq!(q.entries.len(), 1);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
    }
    let x = match c.id {
        1784 | 41017 | 63243 => {
            exile(&mut g, others.pop().unwrap());
            n - i32::from(c.id == 1784)
        }
        51063 => {
            g.add_counters(src, C, n as u32).unwrap();
            n
        }
        _ => {
            for _ in 0..n {
                others.push(add(
                    &mut g,
                    A,
                    Zone::Battlefield,
                    CardType::Creature,
                    &[Subtype::Kithkin],
                ));
            }
            n + 1
        }
    };
    let target = if c.id == 41017 {
        let Target::Object(t) = g.stack[0].targets[0] else {
            panic!()
        };
        t
    } else {
        host
    };
    let old = pt(&g, target);
    pop(&mut g);
    if c.id == 51063 {
        g.add_counters(src, C, 1).unwrap();
    } else if let Some(other) = others.into_iter().find(|&id| id != target) {
        exile(&mut g, other);
    }
    plus(
        &g,
        target,
        old,
        x,
        if matches!(c.id, 1784 | 51063) { 0 } else { x },
    );
}
fn count(c: &Case, n: i32) {
    use CardType::*;
    let mut g = game();
    let src = source(&mut g, c);
    shelf(&mut g, A);
    let host = if matches!(c.id, 16774 | 20168 | 72271) {
        add(&mut g, A, Zone::Battlefield, Land, &[Subtype::Forest])
    } else {
        body(&mut g, A)
    };
    let opp = body(&mut g, B);
    let target = Target::Object(host);
    let targets = match c.id {
        1688 | 2706 | 16774 | 19726 | 20168 | 25276 | 30393 | 49528 | 63238 | 72271 => vec![target],
        18340 | 35537 | 59262 | 7358 => vec![Target::Object(opp)],
        27360 | 43419 => vec![target, Target::Object(opp)],
        _ => vec![],
    };
    if c.id == 12816 {
        g.set_saddled_until_end_of_turn(src);
    }
    stage(&mut g, c, src, targets);
    let mut input = vec![];
    for i in 0..n {
        let (d, z, owner) = match c.id {
            1688 | 18340 => (
                card(
                    "Party",
                    Creature,
                    &[[Subtype::Cleric, Subtype::Wizard, Subtype::Warrior][i as usize]],
                ),
                Zone::Battlefield,
                A,
            ),
            2770 => (
                card("Small", Creature, &[]).power_toughness(PowerToughness::fixed(2, 2)),
                Zone::Battlefield,
                A,
            ),
            4868 => (
                card(&format!("Hero {i}"), Creature, &[]).supertypes(vec![Supertype::Legendary]),
                Zone::Battlefield,
                A,
            ),
            5593 => (
                card("Machine", Creature, &[]).card_types(vec![Artifact, Creature]),
                Zone::Battlefield,
                A,
            ),
            11016 | 33414 | 63238 => (
                card("Extra", Artifact, &[Subtype::Bobblehead]),
                Zone::Battlefield,
                A,
            ),
            12536 => (
                card("Visitor", Planeswalker, &[]).loyalty(4),
                Zone::Battlefield,
                A,
            ),
            12816 => (
                card("Steed", Creature, &[Subtype::Mount]),
                Zone::Battlefield,
                A,
            ),
            16774 => (card("Field", Enchantment, &[]), Zone::Battlefield, A),
            18207 => (
                card("Large", Creature, &[]).power_toughness(PowerToughness::fixed(4, 4)),
                Zone::Battlefield,
                A,
            ),
            19507 | 50949 => (
                card("Machine", Artifact, &[]).mana_cost(ManaCost::from_symbols(vec![
                    ManaSymbol::Generic((i + 3) as u8),
                ])),
                Zone::Battlefield,
                A,
            ),
            19726 => (
                card("Spawn", Creature, &[Subtype::Eldrazi]),
                Zone::Battlefield,
                A,
            ),
            20168 | 27360 => (
                card("Elven", Creature, &[Subtype::Elf]),
                if c.id == 27360 && i == 0 {
                    Zone::Graveyard
                } else {
                    Zone::Battlefield
                },
                A,
            ),
            30393 => (
                card("Recruit", Creature, &[Subtype::Soldier]),
                Zone::Battlefield,
                A,
            ),
            30593 => (
                card("Blessing", Enchantment, &[Subtype::Aura]),
                Zone::Battlefield,
                A,
            ),
            32581 => (
                card("Rival", Creature, &[]).power_toughness(PowerToughness::fixed(i + 3, 8)),
                Zone::Battlefield,
                B,
            ),
            32650 | 43419 => (card("Relic", Artifact, &[]), Zone::Battlefield, A),
            35537 => (
                card("Boots", Artifact, &[Subtype::Equipment]),
                Zone::Battlefield,
                A,
            ),
            45216 => (
                card("Meal", Artifact, &[Subtype::Food]),
                Zone::Battlefield,
                A,
            ),
            59262 => (
                card("Hybrid", Creature, &[Subtype::Merfolk, Subtype::Faerie]),
                Zone::Battlefield,
                A,
            ),
            72062 => (
                card("Hybrid", Creature, &[Subtype::Squirrel, Subtype::Bat]),
                Zone::Battlefield,
                A,
            ),
            72271 => (
                card("Vanguard", Creature, &[Subtype::Ally]),
                Zone::Battlefield,
                A,
            ),
            _ => (card("Body", Creature, &[]), Zone::Battlefield, A),
        };
        let id = if c.id == 7358 {
            g.create_token_object_from_definition(
                &card("Blood", Artifact, &[Subtype::Blood]).build(),
                A,
                Zone::Battlefield,
            )
        } else {
            g.create_object_from_definition(&d.build(), owner, z)
        };
        if c.id == 32581 {
            g.tap(id);
        }
        if c.id == 15101 {
            g.add_counters(id, P, 2).unwrap();
        }
        if c.id == 30593 {
            assert!(
                g.attach_object_to_target(id, ironsmith::object::AttachmentTarget::Object(src))
            );
        }
        input.push(id);
    }
    if c.id == 32650 {
        for _ in 0..2 {
            add(&mut g, A, Zone::Battlefield, Artifact, &[]);
        }
    }
    let before = g.battlefield.to_vec();
    let boosted = matches!(c.id, 4868 | 12816 | 19507 | 30593 | 32581 | 50949);
    let old = if boosted { pt(&g, src) } else { (3, 9) };
    pop(&mut g);
    exile(&mut g, input.pop().unwrap());
    let x = n + 1;
    match c.id {
        1688 | 45216 => plus(&g, host, old, n, n),
        2706 | 25276 | 49528 => plus(&g, host, old, x, x),
        2770 | 15101 | 72062 => {
            let amount = if c.id == 2770 { x } else { n };
            assert_eq!((life(&g, A), life(&g, B)), (20 + amount, 20 - amount));
        }
        4868 | 30593 => plus(&g, src, old, n, n),
        5593 => plus(&g, host, old, -n, -n),
        7358 => plus(&g, opp, old, -2 * n, -2 * n),
        11016 | 55771 => {
            let created = new_objects(&g, &before);
            assert_eq!(created.len(), (x + i32::from(c.id == 55771)) as usize);
            for id in created {
                assert!(g.current_has_subtype(
                    id,
                    if c.id == 55771 {
                        Subtype::Mutant
                    } else {
                        Subtype::Soldier
                    }
                ));
            }
        }
        12536 => assert_eq!((hand(&g, A), life(&g, B)), (x as usize, 20 - x)),
        12816 => plus(&g, src, old, x, x),
        16774 | 20168 | 72271 => assert_eq!(pt(&g, host), (x, x)),
        18207 => assert_eq!(g.player(A).unwrap().library.len(), 10 - x as usize),
        18340 => plus(&g, opp, old, -x, -x),
        19507 | 50949 | 32581 => plus(&g, src, old, n + 2, 0),
        19726 | 30393 => plus(&g, host, old, x, 0),
        27360 | 43419 => {
            plus(&g, host, old, x, 0);
            plus(&g, opp, old, 0, -x);
        }
        32650 => {
            let amount = (n + 2) / 2;
            assert_eq!((hand(&g, A), life(&g, A)), (amount as usize, 20 - amount));
        }
        33414 => assert_eq!(hand(&g, A), x as usize),
        35537 => assert_eq!((g.damage_on(opp), life(&g, B)), (5, 20 - n)),
        59262 => plus(&g, opp, old, -x, 0),
        63238 => assert_eq!(g.counter_count(host, P), x as u32),
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    for n in [1, 3] {
        match c.scenario.as_str() {
            "count" => count(c, n),
            "vivid" => vivid(c, n),
            "land" => land(c, n),
            "grave" => grave(c, n),
            "stat" => stats(c, n),
            "life" => gain(c, n),
            "attacks" => attacks(c, n),
            _ => unreachable!(),
        }
    }
}
