//! Experience belongs to a player. Combine awards from different sources,
//! then measure the named card's effect independently of its counters.
use super::myriad::{act, fund};
use super::*;
use CounterType::{Energy, Experience, PlusOnePlusOne as Plus, Poison, Rad};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, AttackerInfo, CastingMethod, ChooseSpec,
    CombatState, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, StackEntry, Step,
    Target, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, NumberContext},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};
fn sample(ty: CardType, cost: ManaCost) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Marker")
        .card_types(vec![ty])
        .power_toughness(PowerToughness::fixed(2, 5))
        .mana_cost(cost)
        .build()
}
fn mark(g: &mut GameState, p: PlayerId, ty: CardType, z: Zone) -> ObjectId {
    g.create_object_from_definition(&sample(ty, ManaCost::from_generic(0)), p, z)
}
fn named(route: &str, name: &str) -> CardDefinition {
    super::subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn grant(g: &mut GameState, p: PlayerId, kind: CounterType, n: u32) {
    if n > 0 {
        g.add_player_counters_with_source(p, kind, n, None, None)
            .unwrap();
    }
}
fn count(g: &GameState, p: PlayerId, kind: CounterType) -> u32 {
    g.player(p).unwrap().counter_count(kind)
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn action(g: &mut GameState, s: ObjectId, e: Effect) {
    g.push_to_stack(StackEntry::ability(s, A, vec![e]));
    resolve(g)
}
fn ability(
    g: &mut GameState,
    d: &CardDefinition,
    id: ObjectId,
    activated: bool,
    index: usize,
    ts: Vec<Target>,
) {
    let ps: Vec<_> = d
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Triggered(t) if !activated => Some(t.effects.clone()),
            AbilityKind::Activated(t) if activated => Some(t.effects.clone()),
            _ => None,
        })
        .collect();
    let prog = if index == usize::MAX {
        ps.last().unwrap()
    } else {
        &ps[index]
    };
    g.push_to_stack(StackEntry::ability(id, A, prog.clone()).with_targets(ts));
}
fn stack(g: &mut GameState, q: &mut TriggerQueue) {
    put_triggers_on_stack_with_dm(g, q, &mut First).unwrap();
}
fn drain(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    stack(g, &mut q);
}
fn combat(g: &mut GameState, id: ObjectId) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.remove_summoning_sickness(id);
    g.refresh_continuous_state().unwrap();
    let mut fight = CombatState::default();
    let mut q = TriggerQueue::new();
    ironsmith::apply_attacker_declarations(
        g,
        &mut fight,
        &mut q,
        &[AttackerDeclaration {
            creature: id,
            target: AttackTarget::Player(B),
        }],
    )
    .unwrap();
    g.combat = Some(fight);
    stack(g, &mut q);
}
fn offer(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
}
fn cast(g: &mut GameState, id: ObjectId) {
    g.turn.priority_player = Some(A);
    let a = offer(g, id).unwrap();
    act(g, A, a, &mut First).unwrap();
}
fn pt(g: &GameState, id: ObjectId) -> (i32, i32) {
    (
        g.calculated_power(id).unwrap(),
        g.calculated_toughness(id).unwrap(),
    )
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| g.object(id).unwrap().kind == ironsmith::ObjectKind::Token)
        .collect()
}
fn persist(g: &mut GameState, id: ObjectId) {
    assert_eq!(count(g, A, Experience), 3);
    assert_eq!(count(g, B, Experience), 0);
    assert_eq!(g.counter_count(id, Experience), 0);
    assert_eq!(count(g, A, Poison), 1);
    g.move_object_by_effect(id, Zone::Graveyard).unwrap();
    assert_eq!(count(g, A, Experience), 3);
}
fn award(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let initial = pt(&g, src);
    let kind = c.scenario.as_str();
    grant(&mut g, A, Experience, 2);
    grant(&mut g, A, Poison, 1);
    let mut land = None;
    match kind {
        "aang" | "azlask" | "meren" => {
            let id = creature(&mut g, "Departure", 1, 2);
            g.move_object_by_effect(
                id,
                if kind == "aang" {
                    Zone::Hand
                } else {
                    Zone::Graveyard
                },
            )
            .unwrap();
            drain(&mut g);
        }
        "toph" | "ezuri" => {
            let id = mark(
                &mut g,
                A,
                if kind == "ezuri" {
                    CardType::Creature
                } else {
                    CardType::Land
                },
                Zone::Hand,
            );
            land = Some(g.move_object_by_effect(id, Zone::Battlefield).unwrap());
            drain(&mut g);
        }
        "azula" => {
            mark(&mut g, A, CardType::Instant, Zone::Hand);
            combat(&mut g, src);
        }
        _ => {
            let (ty, mv) = match kind {
                "daxos" => (CardType::Enchantment, 0),
                "kalemne" => {
                    fund(&mut g, "5");
                    (CardType::Creature, 5)
                }
                "katara" => {
                    g.turn.active_player = B;
                    (CardType::Instant, 0)
                }
                "zuko" => {
                    g.turn.phase = Phase::Combat;
                    g.turn.step = Some(Step::BeginCombat);
                    (CardType::Instant, 0)
                }
                _ => unreachable!(),
            };
            let spell = g.create_object_from_definition(
                &sample(ty, ManaCost::from_generic(mv)),
                A,
                Zone::Hand,
            );
            cast(&mut g, spell);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[1].object_id, src);
        }
    }
    assert_eq!(count(&g, A, Experience), 2);
    assert!(!g.stack.is_empty());
    while !g.stack.is_empty() {
        resolve(&mut g);
    }
    assert_eq!(count(&g, A, Experience), 3, "named experience award");
    match kind {
        "aang" => {
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            let mut q = TriggerQueue::new();
            ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
            stack(&mut g, &mut q);
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g);
            assert_eq!(tokens(&g).len(), 3);
        }
        "azlask" | "azula" => {
            let ally = creature(&mut g, "Ally", 1, 2);
            ability(&mut g, &c.def, src, true, 0, vec![]);
            resolve(&mut g);
            assert_eq!(pt(&g, src), (initial.0 + 3, initial.1 + 3));
            assert_eq!(pt(&g, ally), if kind == "azlask" { (4, 5) } else { (1, 2) });
        }
        "daxos" => {
            // Finish the original enchantment spell's entry before introducing
            // the constellation observer. Only the subsequent token should count.
            drain(&mut g);
            assert!(g.stack.is_empty());
            let observer = named("eidolon-of-blossoms", "Eidolon of Blossoms");
            let watcher = g.create_object_from_definition(&observer, A, Zone::Battlefield);
            ability(&mut g, &c.def, src, true, 0, vec![]);
            resolve(&mut g);
            let id = tokens(&g)[0];
            assert_eq!(pt(&g, id), (3, 3));
            drain(&mut g);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].object_id, watcher);
            mark(&mut g, A, CardType::Instant, Zone::Library);
            resolve(&mut g);
            action(
                &mut g,
                src,
                Effect::create_token_copy(ChooseSpec::SpecificObject(id)),
            );
            assert_eq!(tokens(&g).len(), 2);
            grant(&mut g, A, Experience, 1);
            for t in tokens(&g) {
                assert_eq!(pt(&g, t), (4, 4));
            }
            return;
        }
        "ezuri" => {
            let other = land.unwrap();
            ability(&mut g, &c.def, src, false, 1, vec![Target::Object(other)]);
            resolve(&mut g);
            assert_eq!(g.counter_count(other, Plus), 3);
        }
        "kalemne" => assert_eq!(pt(&g, src), (initial.0 + 3, initial.1 + 3)),
        "katara" => {
            g.turn.active_player = A;
            for _ in 0..5 {
                mark(&mut g, A, CardType::Instant, Zone::Library);
            }
            combat(&mut g, src);
            resolve(&mut g);
            let p = g.player(A).unwrap();
            assert_eq!(p.library.len(), 2);
            assert_eq!(p.hand.len(), 2);
        }
        "meren" => {
            for (mv, want) in [(3, Zone::Battlefield), (4, Zone::Hand)] {
                let cost = ManaCost::from_symbols(vec![ManaSymbol::X, ManaSymbol::Generic(mv)]);
                let id = g.create_object_from_definition(
                    &sample(CardType::Creature, cost),
                    A,
                    Zone::Graveyard,
                );
                let key = g.object(id).unwrap().stable_id;
                ability(&mut g, &c.def, src, false, 1, vec![Target::Object(id)]);
                resolve(&mut g);
                assert_eq!(
                    g.object(g.find_object_by_stable_id(key).unwrap())
                        .unwrap()
                        .zone,
                    want
                );
            }
        }
        "toph" | "zuko" => {
            combat(&mut g, src);
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g);
            if kind == "toph" {
                assert_eq!(g.counter_count(land.unwrap(), Plus), 3);
            } else {
                assert_eq!(g.player(A).unwrap().mana_pool.red, 3);
            }
        }
        _ => unreachable!(),
    }
    persist(&mut g, src);
}
fn kelsien(c: &Case) {
    for n in [0, 1, 2] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let victim = mark(&mut g, B, CardType::Creature, Zone::Battlefield);
        let base = pt(&g, src);
        for _ in 0..n.max(1) {
            ability(&mut g, &c.def, src, true, 0, vec![Target::Object(victim)]);
            if n == 0 {
                g.move_object_by_effect(victim, Zone::Graveyard).unwrap();
            }
            resolve(&mut g);
        }
        if n > 0 {
            assert_eq!(g.damage_on(victim), n);
            g.move_object_by_effect(victim, Zone::Graveyard).unwrap();
        }
        drain(&mut g);
        assert_eq!(g.stack.len(), n as usize);
        while !g.stack.is_empty() {
            resolve(&mut g);
        }
        assert_eq!(count(&g, A, Experience), n);
        assert_eq!(pt(&g, src), (base.0 + n as i32, base.1 + n as i32));
        g.move_object_by_effect(src, Zone::Graveyard).unwrap();
        assert_eq!(count(&g, A, Experience), n);
    }
}
struct X;
impl DecisionMaker for X {
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        assert!(c.max >= 5);
        5
    }
}
fn mizzix(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    grant(&mut g, A, Experience, 1);
    let x = c.id == 43000;
    let tax = c.id == 43001;
    let flash = c.id == 43004;
    let colored = c.id == 43002;
    if tax {
        let thalia = named("thalia-guardian-of-thraben", "Thalia, Guardian of Thraben");
        g.create_object_from_definition(&thalia, B, Zone::Battlefield);
    }
    if colored {
        grant(&mut g, A, Experience, 4);
    }
    let d = if flash {
        named("think-twice", "Think Twice")
    } else {
        let cost = ManaCost::from_symbols(vec![
            if x {
                ManaSymbol::X
            } else {
                ManaSymbol::Generic(if tax { 0 } else { 2 })
            },
            ManaSymbol::Red,
        ]);
        CardDefinitionBuilder::new(CardId::new(), "Test spell")
            .card_types(vec![CardType::Instant])
            .mana_cost(cost)
            .with_spell_effect(vec![Effect::gain_life(1)])
            .build()
    };
    let spell =
        g.create_object_from_definition(&d, A, if flash { Zone::Graveyard } else { Zone::Hand });
    if flash {
        mark(&mut g, A, CardType::Instant, Zone::Library);
    }
    if colored {
        fund(&mut g, "1");
        assert!(offer(&g, spell).is_none());
        g.player_mut(A).unwrap().mana_pool.colorless = 0;
    }
    fund(
        &mut g,
        if x {
            "4r"
        } else if flash {
            "1u"
        } else if colored || tax {
            "r"
        } else {
            "1r"
        },
    );
    let before = count(&g, A, Experience);
    let a = offer(&g, spell).expect("reduced price should suffice");
    if x {
        act(&mut g, A, a, &mut X).unwrap();
    } else {
        act(&mut g, A, a, &mut First).unwrap();
    }
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    assert_eq!(count(&g, A, Experience), before);
    let entry = &g.stack[0];
    if x {
        assert_eq!(entry.x_value, Some(5));
    }
    assert_eq!(
        g.object(entry.object_id).unwrap().mana_cost.as_deref(),
        d.card.mana_cost.as_ref()
    );
    let mv = ironsmith::UnifiedObjectSnapshot::from_object_id(&g, entry.object_id)
        .unwrap()
        .mana_value();
    assert_eq!(
        mv,
        if x {
            6
        } else if flash {
            2
        } else if tax {
            1
        } else {
            3
        }
    );
    let gain = mv > before;
    assert_eq!(g.stack.len(), 1 + usize::from(gain));
    if gain {
        assert_eq!(g.stack[1].object_id, id);
        resolve(&mut g);
    }
    assert_eq!(count(&g, A, Experience), before + u32::from(gain));
    assert_eq!(g.player(A).unwrap().life, 20);
    resolve(&mut g);
    if flash {
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
    } else {
        assert_eq!(g.player(A).unwrap().life, 21);
    }
}
fn kinds() -> [CounterType; 5] {
    [
        Experience,
        Energy,
        Rad,
        Poison,
        CounterType::Named("ticket".into()),
    ]
}
fn wipe(c: &Case) {
    let mut g = game();
    for kind in kinds() {
        for p in [A, B] {
            grant(&mut g, p, kind.clone(), 2);
        }
    }
    if c.id == 67779 {
        let d = CardDefinitionBuilder::new(CardId::new(), "Walker")
            .card_types(vec![CardType::Planeswalker])
            .loyalty(4)
            .build();
        let walker = g.create_object_from_definition(&d, A, Zone::Battlefield);
        if g.counter_count(walker, CounterType::Loyalty) == 0 {
            g.add_counters(walker, CounterType::Loyalty, 4).unwrap();
        }
        assert_eq!(g.counter_count(walker, CounterType::Loyalty), 4);
        let thief = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let key = g.object(thief).unwrap().stable_id;
        g.push_to_stack(StackEntry::new(thief, A));
        resolve(&mut g);
        assert_eq!(g.counter_count(walker, CounterType::Loyalty), 0);
        assert_eq!(
            g.counter_count(g.find_object_by_stable_id(key).unwrap(), Plus),
            4
        );
    } else {
        let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
        if c.id == 23677 {
            g.push_to_stack(StackEntry::new(spell, A).with_chosen_modes(Some(vec![4])));
        } else {
            g.push_to_stack(StackEntry::new(spell, A));
            ability(&mut g, &c.def, spell, false, 0, vec![Target::Player(B)]);
        }
        resolve(&mut g);
    }
    for kind in kinds() {
        assert_eq!(count(&g, A, kind.clone()), 2);
        assert_eq!(count(&g, B, kind), if c.id == 67779 { 2 } else { 0 });
    }
}
fn poison(c: &Case) {
    let mut g = game();
    let add = |g: &mut GameState, p, n| grant(g, p, Poison, n);
    match c.id {
        32160 => {
            for p in [A, B] {
                add(&mut g, p, 9);
            }
            let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            ability(&mut g, &c.def, src, false, 0, vec![]);
            resolve(&mut g);
            for p in [A, B] {
                assert_eq!(count(&g, p, Poison), 10);
            }
            ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
            assert_eq!(g.players_in_game(), 0);
        }
        41557 => {
            let id = creature(&mut g, "Marked", 4, 4);
            g.add_counters(id, CounterType::MinusOneMinusOne, 1)
                .unwrap();
            add(&mut g, A, 2);
            g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            assert_eq!(count(&g, A, Poison), 2);
            assert_eq!(pt(&g, id), (3, 3));
            // Direct fixture placement bypasses the priority loop where the
            // game normally rebuilds static prohibitions before another effect.
            g.refresh_continuous_state().unwrap();
            assert!(!g.can_get_poison_counters(A));
            assert!(g.can_get_poison_counters(B));
            add(&mut g, A, 3);
            assert_eq!(count(&g, A, Poison), 2);
        }
        41559 => {
            g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            for n in [3, 2, 1] {
                add(&mut g, A, n);
                assert_eq!(count(&g, A, Poison), 1);
            }
            g.next_turn();
            add(&mut g, A, 3);
            assert_eq!(count(&g, A, Poison), 2);
        }
        45779 => {
            for n in 0..=2 {
                let mut h = g.clone();
                h.create_object_from_definition(&c.def, A, Zone::Battlefield);
                add(&mut h, B, n);
                let id = creature(&mut h, "Attacker", 1, 2);
                combat(&mut h, id);
                assert_eq!(h.stack.len(), usize::from(n > 0));
            }
        }
        73909 => {
            for melira in [false, true] {
                let mut h = g.clone();
                add(&mut h, B, 3);
                if melira {
                    let d = named("melira-the-living-cure", "Melira, the Living Cure");
                    h.create_object_from_definition(&d, B, Zone::Battlefield);
                }
                let src = h.create_object_from_definition(&c.def, A, Zone::Battlefield);
                ability(
                    &mut h,
                    &c.def,
                    src,
                    true,
                    usize::MAX,
                    vec![Target::Player(B)],
                );
                resolve(&mut h);
                assert_eq!(count(&h, B, Poison), if melira { 4 } else { 9 });
            }
        }
        73286 => {
            for later in [false, true] {
                let mut h = g.clone();
                let x = mark(&mut h, B, CardType::Creature, Zone::Battlefield);
                let s = h.create_object_from_definition(&c.def, A, Zone::Stack);
                h.push_to_stack(StackEntry::new(s, A).with_targets(vec![Target::Object(x)]));
                resolve(&mut h);
                assert_eq!(h.counter_count(x, CounterType::MinusOneMinusOne), 1);
                if later {
                    ironsmith::turn::execute_cleanup_step(&mut h);
                    h.next_turn();
                }
                h.move_object_by_effect(x, Zone::Graveyard).unwrap();
                drain(&mut h);
                while !h.stack.is_empty() {
                    resolve(&mut h);
                }
                assert_eq!(count(&h, B, Poison), u32::from(!later));
            }
        }
        _ => {
            let target = if c.id == 48851 {
                Some(mark(&mut g, B, CardType::Creature, Zone::Battlefield))
            } else {
                None
            };
            let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(s, A));
            resolve(&mut g);
            assert_eq!(count(&g, B, Poison), 1);
            assert_eq!(count(&g, A, Poison), 0);
            if let Some(id) = target {
                assert_eq!(pt(&g, id), (1, 4));
                add(&mut g, B, 2);
                assert_eq!(pt(&g, id), (1, 4));
                g.set_current_controller(id, A).unwrap();
                assert_eq!(pt(&g, id), (1, 4));
            }
        }
    }
}
fn quantity(c: &Case) {
    for large in [false, true] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        match c.id {
            7401 | 68521 => {
                ability(&mut g, &c.def, src, true, usize::MAX, vec![]);
                resolve(&mut g);
                assert_eq!(count(&g, A, CounterType::Named("ticket".into())), 1);
                assert_eq!(g.battlefield.len(), 1);
                assert!(g.stack.is_empty());
            }
            23362 => {
                if large {
                    g.add_counters(src, Plus, 3).unwrap();
                }
                let power = pt(&g, src).0;
                g.move_object_by_effect(src, Zone::Graveyard).unwrap();
                drain(&mut g);
                assert_eq!(g.stack.len(), 1);
                resolve(&mut g);
                assert_eq!(count(&g, B, Rad), power as u32);
                assert_eq!(count(&g, A, Rad), 0);
            }
            72330 => {
                grant(&mut g, A, Rad, 2);
                ability(&mut g, &c.def, src, false, 1, vec![]);
                if large {
                    grant(&mut g, B, Rad, 3);
                }
                resolve(&mut g);
                assert_eq!(tokens(&g).len(), if large { 5 } else { 2 });
            }
            28078 => {
                for n in [if large { 4 } else { 1 }, 3] {
                    action(&mut g, src, Effect::lose_life(n));
                    drain(&mut g);
                    while !g.stack.is_empty() {
                        resolve(&mut g);
                    }
                    assert_eq!(count(&g, A, Energy), 1);
                }
            }
            54542 => {
                ability(&mut g, &c.def, src, false, 0, vec![]);
                let d = CardDefinitionBuilder::new(CardId::new(), "Machine")
                    .card_types(vec![CardType::Artifact, CardType::Creature])
                    .power_toughness(PowerToughness::fixed(2, 2))
                    .build();
                g.create_object_from_definition(&d, A, Zone::Battlefield);
                g.create_object_from_definition(&d, B, Zone::Battlefield);
                if !large {
                    g.move_object_by_effect(src, Zone::Exile).unwrap();
                }
                resolve(&mut g);
                assert_eq!(count(&g, A, Energy), 1 + u32::from(large));
            }
            57671 => {
                g.turn.active_player = B;
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                let mut combat = CombatState::default();
                for _ in 0..3 {
                    let id = mark(&mut g, B, CardType::Creature, Zone::Battlefield);
                    combat.attackers.push(AttackerInfo {
                        creature: id,
                        target: AttackTarget::Player(A),
                    });
                }
                g.combat = Some(combat);
                ability(&mut g, &c.def, src, false, 0, vec![]);
                if !large {
                    g.combat.as_mut().unwrap().attackers.truncate(1);
                }
                resolve(&mut g);
                assert_eq!(count(&g, A, Energy), if large { 3 } else { 1 });
            }
            67262 => {
                ability(&mut g, &c.def, src, false, 0, vec![Target::Player(B)]);
                mark(&mut g, A, CardType::Land, Zone::Battlefield);
                let basic = CardDefinitionBuilder::new(CardId::new(), "Basic")
                    .card_types(vec![CardType::Land])
                    .supertypes(vec![ironsmith::Supertype::Basic])
                    .build();
                g.create_object_from_definition(&basic, B, Zone::Battlefield);
                if large {
                    for _ in 0..2 {
                        mark(&mut g, B, CardType::Land, Zone::Battlefield);
                    }
                }
                resolve(&mut g);
                assert_eq!(count(&g, A, Energy), if large { 2 } else { 0 });
            }
            _ => unreachable!(),
        }
    }
}
fn rider(c: &Case) {
    for pay in [false, true] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let d = CardDefinitionBuilder::new(CardId::new(), "Marker")
            .card_types(vec![CardType::Instant])
            .mana_cost(ManaCost::from_generic(1))
            .kicker_mana(ManaCost::from_generic(1))
            .with_spell_effect(vec![Effect::gain_life(1)])
            .build();
        let spell = g.create_object_from_definition(&d, A, Zone::Stack);
        let mut paid = ironsmith::OptionalCostsPaid::from_costs(&d.optional_costs);
        paid.pay_times(0, 1);
        g.object_mut(spell).unwrap().optional_costs_paid = paid.clone();
        let mut e = StackEntry::new(spell, A).with_optional_costs_paid(paid);
        e.casting_method = CastingMethod::PlayFrom {
            source: src,
            zone: Zone::Exile,
            use_alternative: None,
        };
        g.push_to_stack(e.clone());
        g.record_resolving_spell_lki(&e);
        let event = ironsmith::triggers::TriggerEvent::new(
            ironsmith::events::SpellCastEvent::from_completed_cast(spell, A, Zone::Exile, &g),
            Default::default(),
        );
        let snapshot = ironsmith::UnifiedObjectSnapshot::from_object_id(&g, spell);
        g.turn_store
            .turn_history
            .record_event(&event, snapshot, None);
        let mut q = TriggerQueue::new();
        q.entries.extend(ironsmith::check_triggers(&g, &event));
        stack(&mut g, &mut q);
        assert_eq!(g.stack.len(), 2);
        if pay {
            fund(&mut g, "2uu");
        }
        resolve(&mut g);
        drain(&mut g);
        assert_eq!(g.stack.len(), 1 + usize::from(pay));
        if pay {
            let copy = &g.stack[1];
            assert_ne!(copy.object_id, spell);
            assert_eq!(copy.controller, A);
            assert!(copy.targets.is_empty());
            assert!(copy.optional_costs_paid.was_kicked());
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
            assert_eq!(g.turn_store.turn_history.total_spells_cast_this_turn(), 1);
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().life, 21);
        }
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().life, 21 + i32::from(pay));
    }
}
struct Accept(bool);
impl DecisionMaker for Accept {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
    fn decide_options(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        if !self.0 && c.min == 0 {
            vec![]
        } else {
            First.decide_options(g, c)
        }
    }
}
fn mastery(c: &Case) {
    for accept in [false, true] {
        let mut g = game();
        let d = CardDefinitionBuilder::new(CardId::new(), "X spell")
            .card_types(vec![CardType::Sorcery])
            .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::X, ManaSymbol::Red]))
            .with_spell_effect(vec![Effect::gain_life(1)])
            .build();
        let id = g.create_object_from_definition(&d, A, Zone::Graveyard);
        let key = g.object(id).unwrap().stable_id;
        let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(src, A).with_targets(vec![Target::Object(id)]));
        resolve_stack_entry_with(&mut g, &mut Accept(accept))
            .unwrap()
            .expect_complete();
        assert_eq!(g.stack.len(), usize::from(accept));
        if accept {
            let spell = g.stack[0].object_id;
            assert_eq!(g.stack[0].x_value.unwrap_or(0), 0);
            assert_eq!(
                ironsmith::UnifiedObjectSnapshot::from_object_id(&g, spell)
                    .unwrap()
                    .mana_value(),
                1
            );
            resolve(&mut g);
        }
        ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
        assert_eq!(
            g.object(g.find_object_by_stable_id(key).unwrap())
                .unwrap()
                .zone,
            Zone::Exile
        );
        assert_eq!(g.objects_in_zone(Zone::Exile).len(), 2);
        assert_eq!(g.player(A).unwrap().life, 20 + i32::from(accept));
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "mizzix" => mizzix(c),
        "kelsien" => kelsien(c),
        "wipe" => wipe(c),
        "poison" => poison(c),
        "energy" | "ticket" | "rad" => quantity(c),
        "rider" => rider(c),
        "mastery" => mastery(c),
        _ => award(c),
    }
}
