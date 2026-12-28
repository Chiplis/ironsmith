//! Compare simultaneous departures with earlier departures and surviving sources.
use super::*;
use ironsmith::{
    AbilityKind, DecisionMaker, Effect, ManaCost, ManaSymbol, ObjectFilter, StackEntry, Subtype,
    Supertype, Target, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, PartitionContext},
    game_loop::{
        check_and_apply_sbas, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
const FIELD: Zone = Zone::Battlefield;
const GY: Zone = Zone::Graveyard;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Choices {
    yes: bool,
    scry: Vec<usize>,
}
impl DecisionMaker for Choices {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.yes && c.can_accept
    }
    fn decide_partition(&mut self, _: &GameState, c: &PartitionContext) -> Vec<ObjectId> {
        self.scry.push(c.cards.len());
        vec![]
    }
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn batch(g: &mut GameState, e: Effect) {
    let id = g.new_object_id();
    g.push_to_stack(StackEntry::ability(id, A, vec![e]));
    resolve(g)
}
fn gather(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    check_and_apply_sbas(g, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn finish(g: &mut GameState, yes: bool) -> Choices {
    let mut dm = Choices {
        yes,
        ..Default::default()
    };
    for _ in 0..g.stack.len() {
        resolve_stack_entry_with(g, &mut dm)
            .unwrap()
            .expect_complete();
    }
    dm
}
fn body(t: Subtype) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![t])
        .power_toughness(PowerToughness::fixed(4, 4))
        .mana_cost(ManaCost::from_generic(2))
}
fn place(g: &mut GameState, p: PlayerId, t: Subtype) -> ObjectId {
    g.create_object_from_definition(&body(t).build(), p, FIELD)
}
fn deck(g: &mut GameState) {
    for _ in 0..6 {
        g.create_object_from_definition(&body(Subtype::Human).build(), A, Zone::Library);
    }
}
// The April 2024 row predates the grouped, once-per-turn Oracle text.
// Retain its identity for the historical audit. See afterdeath_findings.md.
fn historical_investigator(c: &Case) {
    for others in [0usize, 2] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, FIELD);
        g.mark_damage(src, 100);
        for _ in 0..others {
            let id = place(&mut g, A, Subtype::Human);
            g.mark_damage(id, 100);
        }
        let q = gather(&mut g);
        assert_eq!(g.player(A).unwrap().graveyard.len(), others + 1);
        let count = q.entries.iter().filter(|e| e.source == src).count();
        assert_eq!(
            count,
            1,
            "Current Oracle groups one or more simultaneous deaths, including its own."
        );
    }
}

fn sweep(c: &Case) {
    use Subtype::*;
    for mode in 0..if matches!(c.id, 11159 | 64941) { 3 } else { 2 } {
        let many = mode != 0;
        let mut g = game();
        deck(&mut g);
        let d = if matches!(c.id, 34158 | 49141 | 49568) {
            &c.faces[1]
        } else {
            &c.def
        };
        let src = g.create_object_from_definition(d, A, FIELD);
        let n = if !many {
            0
        } else {
            match c.id {
                52511 => 5,
                57686 => 4,
                _ => 2,
            }
        };
        let mut dead = vec![src];
        for i in 0..n {
            let p = if matches!(c.id, 11159 | 34158 | 53662 | 76289) {
                B
            } else {
                A
            };
            let mut b = body(match c.id {
                56 => Insect,
                7563 => Goblin,
                49568 => Hydra,
                53015 if i == 0 => Cleric,
                65002 => Cleric,
                _ => Human,
            });
            if c.id == 30093 {
                b = b.supertypes(vec![Supertype::Legendary]);
            }
            let mut v = b.build();
            if c.id == 30093 {
                v.card.name = format!("Hero {i}");
            }
            let x = g.create_object_from_definition(&v, p, FIELD);
            if c.id == 11159 {
                g.add_counters(x, CounterType::Bounty, 1);
            }
            if c.id == 27037 {
                g.add_counters(x, PLUS, 1);
            }
            dead.push(x);
        }
        if mode == 2 && c.id == 11159 {
            g.move_object_by_effect(src, Zone::Hand).unwrap();
            for x in &dead[1..] {
                g.mark_damage(*x, 100);
            }
            let q = gather(&mut g);
            assert!(q.entries.is_empty());
            assert_eq!(g.player(B).unwrap().graveyard.len(), n);
            continue;
        }
        match c.id {
            64941 if mode == 2 => batch(&mut g, Effect::exile_all(ObjectFilter::permanent())),
            1311 => {
                dead.remove(0);
                for x in &dead {
                    g.mark_damage(*x, 100);
                }
            }
            18008 | 65005 => batch(&mut g, Effect::exile_all(ObjectFilter::permanent())),
            30108 | 21164 => batch(
                &mut g,
                Effect::sacrifice(ObjectFilter::permanent(), (n + 1) as i32),
            ),
            3813 | 7563 | 10259 | 46955 | 53015 | 53662 | 72032 => {
                batch(&mut g, Effect::destroy_all(ObjectFilter::permanent()))
            }
            _ => {
                for x in &dead {
                    g.mark_damage(*x, 100);
                }
            }
        }
        let q = gather(&mut g);
        assert!(dead.iter().all(|x| !g.battlefield.contains(x)));
        let count = match c.id {
            4449 | 30093 | 30108 | 49141 | 49568 | 74204 | 74373 => n + 1,
            18008 | 25533 => usize::from(many),
            _ => n,
        };
        assert_eq!(q.entries.iter().filter(|e| e.source == src).count(), count);
        if matches!(c.id, 4449 | 21164 | 30093 | 30108 | 72032 | 74204) {
            continue;
        }
        stack(&mut g, q);
        assert_eq!(g.stack.len(), count);
        let dm = finish(&mut g, true);
        let a = g.player(A).unwrap();
        let b = g.player(B).unwrap();
        match c.id {
            56 => assert_eq!(b.life, 20 - n as i32),
            1311 => {
                assert_eq!(g.battlefield.len(), 1);
                assert_eq!(g.battlefield.contains(&src), !many);
                if many {
                    assert_eq!(g.calculated_power(g.battlefield[0]), Some(4));
                }
            }
            3813 | 34158 | 64941 => assert_eq!(a.life, 20 + n as i32),
            7563 | 10259 | 49141 | 53015 | 57686 => {
                assert_eq!((a.life, b.life), (20 + count as i32, 20 - count as i32))
            }
            11159 => assert_eq!((a.life, a.hand.len()), (20 + 3 * n as i32, n)),
            18008 | 25533 => assert_eq!(a.hand.len(), count),
            27037 => assert_eq!(a.life, 20 + 2 * n as i32),
            46955 | 53662 => {
                assert_eq!(g.battlefield.len(), n);
                for x in &g.battlefield {
                    assert!(g.object(*x).unwrap().subtypes.contains(if c.id == 46955 {
                        &Zombie
                    } else {
                        &Treasure
                    }));
                }
            }
            49568 => assert_eq!(g.battlefield.len(), 2 * count),
            52511 | 74373 | 65005 => assert_eq!(dm.scry, vec![1; count]),
            65002 => assert_eq!((a.life, a.hand.len()), (20 - count as i32, count)),
            _ => assert!(g.battlefield.is_empty()),
        }
        assert!(dead.iter().all(|x| !g.battlefield.contains(x)));
    }
}
fn grave(c: &Case) {
    for prior in [true, false] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, if prior { GY } else { FIELD });
        let x = place(
            &mut g,
            A,
            match c.id {
                7819 => Subtype::Dragon,
                64943 => Subtype::Phoenix,
                _ => Subtype::Human,
            },
        );
        if !prior {
            g.mark_damage(src, 100);
        }
        g.mark_damage(x, 100);
        let q = gather(&mut g);
        assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
        assert_eq!(q.entries.len(), usize::from(prior));
    }
}
fn replacement(c: &Case) {
    for earlier in [false, true] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, FIELD);
        if earlier {
            g.move_object_by_effect(src, Zone::Hand).unwrap();
        }
        let mut keys = vec![];
        for _ in 0..2 {
            let x = place(&mut g, B, Subtype::Human);
            keys.push(g.object(x).unwrap().stable_id);
        }
        batch(&mut g, Effect::destroy_all(ObjectFilter::permanent()));
        let q = gather(&mut g);
        assert!(!g.battlefield.contains(&src));
        if c.id == 58382 {
            stack(&mut g, q);
            finish(&mut g, true);
        }
        for key in keys {
            let id = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(
                g.object(id).unwrap().zone,
                if earlier { GY } else { Zone::Exile }
            );
            if c.id == 52310 && !earlier {
                assert_eq!(g.counter_count(id, CounterType::Blood), 1);
            }
        }
        if c.id == 35829 {
            assert_eq!(g.battlefield.len(), if earlier { 0 } else { 2 });
            for x in &g.battlefield {
                assert!(g.object(*x).unwrap().subtypes.contains(&Subtype::Zombie));
            }
        }
        if c.id == 66703 {
            assert_eq!(g.player(A).unwrap().life, if earlier { 20 } else { 24 });
        }
    }
}
fn coin(c: &Case) {
    let coin = CounterType::Named("coin".into());
    for exile in [false, true] {
        for variant in [false, true] {
            let mut g = if c.id == 4134 && variant {
                let mut z = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
                z.turn.active_player = A;
                z
            } else {
                game()
            };
            let src = g.create_object_from_definition(&c.def, A, FIELD);
            let mut expect = A;
            if c.id == 4134 {
                g.create_object_from_definition(&c.def, B, FIELD);
                expect = B;
                if variant {
                    expect = PlayerId(2);
                    g.create_object_from_definition(&c.def, expect, FIELD);
                }
            }
            let x = match c.id {
                4123 => {
                    let d = CardDefinitionBuilder::new(CardId::new(), "Devotion")
                        .card_types(vec![CardType::Enchantment])
                        .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Black]; 5]))
                        .build();
                    g.create_object_from_definition(&d, A, FIELD);
                    g.refresh_continuous_state().unwrap();
                    assert!(g.calculated_power(src).is_some());
                    src
                }
                4129 => {
                    let mut d = body(Subtype::Human).build();
                    d.card.is_token = true;
                    g.create_token_object_from_definition(&d, B, FIELD)
                }
                4121 => place(&mut g, A, Subtype::Human),
                _ => place(&mut g, B, Subtype::Human),
            };
            let key = g.object(x).unwrap().stable_id;
            let marked = variant || matches!(c.id, 4122 | 4126 | 4134);
            if marked {
                g.add_counters(x, coin, 1);
            }
            if c.id == 4122 {
                g.move_object_by_effect(src, Zone::Hand).unwrap();
                assert_eq!(g.counter_count(x, coin), 1);
                if variant {
                    g.create_object_from_definition(&c.def, A, FIELD);
                }
            }
            let z = if exile { Zone::Exile } else { GY };
            if c.id == 4121 {
                batch(
                    &mut g,
                    if exile {
                        Effect::exile_all(ObjectFilter::permanent())
                    } else {
                        Effect::sacrifice(ObjectFilter::permanent(), 2)
                    },
                );
                assert!(!g.battlefield.contains(&src));
            } else {
                g.move_object_by_effect(x, z).unwrap();
            }
            let q = gather(&mut g);
            let triggers = marked && (c.id != 4122 || variant);
            assert_eq!(
                q.entries.len(),
                if c.id == 4134 {
                    if variant { 3 } else { 2 }
                } else {
                    usize::from(triggers)
                }
            );
            stack(&mut g, q);
            let mut destination = if triggers { FIELD } else { z };
            if c.id == 4126 && variant {
                destination = if exile { GY } else { Zone::Exile };
                let old = g.find_object_by_stable_id(key).unwrap();
                g.move_object_by_effect(old, destination).unwrap();
            }
            finish(&mut g, true);
            if c.id == 4129 {
                assert!(g.find_object_by_stable_id(key).is_none());
            } else {
                let next = g.find_object_by_stable_id(key).unwrap();
                assert_eq!(g.object(next).unwrap().zone, destination);
                if destination == FIELD {
                    assert_eq!(g.current_controller(next), Some(expect));
                    assert_eq!(g.counter_count(next, coin), 0);
                }
            }
        }
    }
}
fn passage(c: &Case) {
    use ironsmith::continuous::{ContinuousEffect, EffectTarget, Modification};
    for variant in [false, true] {
        for pay in [false, true] {
            let mut g = game();
            g.create_object_from_definition(&c.def, A, FIELD);
            let owner = if c.id == 4105 && variant { B } else { A };
            let mut d = body(Subtype::Human).build();
            let x = if c.id == 4103 {
                d.card.is_token = true;
                g.create_token_object_from_definition(&d, A, FIELD)
            } else {
                g.create_object_from_definition(&d, owner, FIELD)
            };
            if c.id == 4105 {
                let from = g.new_object_id();
                let p = if owner == A { B } else { A };
                g.effect_store.continuous_effects.add_effect(
                    ContinuousEffect::new(
                        from,
                        p,
                        EffectTarget::Specific(x),
                        Modification::ChangeController(p),
                    )
                    .until(ironsmith::Until::EndOfTurn),
                );
                g.refresh_continuous_state().unwrap();
                assert_eq!(g.current_controller(x), Some(p));
            }
            let key = g.object(x).unwrap().stable_id;
            g.mark_damage(x, 100);
            let q = gather(&mut g);
            assert_eq!(q.entries.len(), usize::from(owner == A));
            stack(&mut g, q);
            assert_eq!(g.player(B).unwrap().life, 20);
            let moved = c.id == 4106 && variant;
            if moved {
                let id = g.find_object_by_stable_id(key).unwrap();
                g.move_object_by_effect(id, Zone::Exile).unwrap();
            }
            finish(&mut g, pay);
            assert_eq!(
                g.player(B).unwrap().life,
                if owner == A && pay { 17 } else { 20 }
            );
            assert_eq!(
                g.player(A).unwrap().hand.len(),
                usize::from(!pay && !moved && owner == A && c.id != 4103)
            );
        }
    }
}
fn activated(g: &mut GameState, d: &CardDefinition, id: ObjectId, n: usize, targets: Vec<Target>) {
    let prog = d
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Activated(t) => Some(t.effects.clone()),
            _ => None,
        })
        .nth(n)
        .unwrap();
    g.push_to_stack(StackEntry::ability(id, A, prog).with_targets(targets));
    resolve(g);
}
fn undying(c: &Case) {
    for guard in [false, true] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, FIELD);
        let x = if matches!(c.id, 60866 | 71381) {
            g.create_object_from_definition(&body(Subtype::Human).undying().build(), B, FIELD)
        } else {
            src
        };
        if c.id == 71381 {
            assert!(g.attach_object_to_target(src, AttachmentTarget::Object(x)));
        }
        if c.id == 21723 {
            activated(&mut g, &c.def, src, 0, vec![]);
            assert_eq!(g.calculated_power(src), Some(2));
            assert_eq!(g.counter_count(src, PLUS), 0);
        }
        if guard {
            g.add_counters(x, PLUS, 1);
        }
        let key = g.object(x).unwrap().stable_id;
        if c.id == 60866 {
            g.add_counters(src, CounterType::Loyalty, 6);
            activated(&mut g, &c.def, src, 2, vec![Target::Object(x)]);
        } else {
            g.mark_damage(x, 100);
        }
        let q = gather(&mut g);
        assert_eq!(
            q.entries.len(),
            usize::from(!guard) + usize::from(c.id == 71381)
        );
        stack(&mut g, q);
        if c.id == 60866 {
            let id = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(g.current_controller(id), Some(A));
        }
        finish(&mut g, true);
        let id = g.find_object_by_stable_id(key).unwrap();
        match c.id {
            60866 => {
                assert_eq!(g.current_controller(id), Some(A));
                assert_eq!(g.counter_count(id, PLUS), 0);
            }
            71381 => {
                assert_eq!(g.current_controller(id), Some(if guard { A } else { B }));
                assert_eq!(g.counter_count(id, PLUS), u32::from(!guard));
            }
            _ => {
                assert_eq!(g.object(id).unwrap().zone, if guard { GY } else { FIELD });
                if !guard {
                    assert_eq!(g.counter_count(id, PLUS), 1);
                }
                if c.id == 16523 {
                    let q = gather(&mut g);
                    assert_eq!(q.entries.len(), usize::from(!guard));
                }
            }
        }
    }
}
fn on_death(c: &Case) {
    for variant in [false, true] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, FIELD);
        let mut d = body(Subtype::Knight).build();
        if matches!(c.id, 44141 | 27308) {
            d.card.card_types.push(CardType::Artifact);
        }
        let x = g.create_object_from_definition(&d, if c.id == 55114 { B } else { A }, FIELD);
        let key = g.object(x).unwrap().stable_id;
        let rescue = matches!(c.id, 72512 | 27566);
        let survivor = if rescue {
            Some(place(&mut g, A, Subtype::Knight))
        } else {
            None
        };
        if c.id == 27308 {
            if variant {
                g.stage_initial_controller_for_assembly(x, B);
                g.refresh_continuous_state().unwrap();
                assert_eq!(g.current_controller(x), Some(B));
            } else {
                let y = place(&mut g, B, Subtype::Human);
                g.mark_damage(y, 100);
            }
        } else {
            g.mark_damage(src, 100);
        }
        if !variant || c.id == 27308 {
            g.mark_damage(x, 100);
        } else if rescue {
            g.mark_damage(survivor.unwrap(), 100);
        }
        let q = gather(&mut g);
        stack(&mut g, q);
        if rescue {
            let live = if variant { x } else { survivor.unwrap() };
            assert_eq!(g.battlefield.len(), 1);
            assert_eq!(g.stack[0].targets, vec![Target::Object(live)]);
            resolve(&mut g);
            assert_eq!(g.counter_count(live, PLUS), 1);
        } else if variant && c.id != 27308 {
            assert!(g.stack.is_empty());
        } else {
            let grave = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(g.object(grave).unwrap().zone, GY);
            assert_eq!(g.stack[0].targets, vec![Target::Object(grave)]);
            finish(&mut g, true);
            let next = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(
                g.object(next).unwrap().zone,
                match c.id {
                    18600 => FIELD,
                    55114 => Zone::Exile,
                    _ => Zone::Hand,
                }
            );
        }
    }
}
fn living(c: &Case) {
    let mut g = game();
    let artist =
        super::subject(&json!({"route":"blood-artist","faces":["Blood Artist"]})).remove(0);
    let warden = super::subject(&json!({"route":"soul-warden","faces":["Soul Warden"]})).remove(0);
    let mut moved = vec![];
    for p in [A, B] {
        let old = g.create_object_from_definition(&artist, p, FIELD);
        let new = g.create_object_from_definition(&warden, p, GY);
        let land = CardDefinitionBuilder::new(CardId::new(), "Field")
            .card_types(vec![CardType::Land])
            .build();
        let other = g.create_object_from_definition(&land, p, GY);
        moved.push((
            old,
            g.object(old).unwrap().stable_id,
            g.object(new).unwrap().stable_id,
            other,
        ));
    }
    let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(src, A));
    resolve(&mut g);
    let q = gather(&mut g);
    assert_eq!(g.battlefield.len(), 2);
    for (old, out, into, other) in moved {
        let enter = g.find_object_by_stable_id(into).unwrap();
        assert_eq!(
            g.object(g.find_object_by_stable_id(out).unwrap())
                .unwrap()
                .zone,
            GY
        );
        assert_eq!(g.object(other).unwrap().zone, GY);
        assert!(g.battlefield.contains(&enter));
        // Each Artist sees both sacrifices. Each Warden sees the other enter.
        assert_eq!(q.entries.iter().filter(|e| e.source == old).count(), 2);
        assert_eq!(q.entries.iter().filter(|e| e.source == enter).count(), 1);
    }
}
fn inga(c: &Case) {
    for mode in 0..3 {
        let mut g = game();
        deck(&mut g);
        let src = g.create_object_from_definition(&c.def, A, FIELD);
        let a = place(&mut g, A, Subtype::Human);
        let b = place(&mut g, B, Subtype::Human);
        for x in [a, src] {
            g.mark_damage(x, 100);
        }
        if mode == 1 {
            g.mark_damage(b, 100);
        }
        let q = gather(&mut g);
        stack(&mut g, q);
        assert_eq!(g.stack.len(), 1);
        if mode == 2 {
            g.mark_damage(b, 100);
            let _ = gather(&mut g);
        }
        resolve(&mut g);
        assert_eq!(
            g.player(A).unwrap().hand.len(),
            if mode == 0 { 0 } else { 3 }
        );
    }
}
fn insect(c: &Case) {
    for both in [true, false] {
        let mut g = game();
        for ty in [
            vec![CardType::Creature],
            vec![CardType::Artifact],
            vec![CardType::Land],
            vec![CardType::Artifact, CardType::Creature],
        ] {
            let d = CardDefinitionBuilder::new(CardId::new(), "Remains")
                .card_types(ty.clone())
                .build();
            g.create_object_from_definition(&d, if both || ty.len() == 1 { A } else { B }, GY);
        }
        let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(src, A));
        resolve(&mut g);
        let q = gather(&mut g);
        stack(&mut g, q);
        resolve(&mut g);
        let tokens = g
            .battlefield
            .iter()
            .filter(|&&x| {
                g.object(x).unwrap().kind == ironsmith::ObjectKind::Token
                    && g.calculated_subtypes(x).contains(&Subtype::Insect)
            })
            .count();
        assert_eq!(tokens, if both { 3 } else { 2 });
    }
}
fn zero(c: &Case) {
    for life in [0, 1] {
        let mut g = game();
        deck(&mut g);
        let src = g.create_object_from_definition(&c.def, A, FIELD);
        let x = if c.id == 29164 {
            src
        } else {
            place(&mut g, A, Subtype::Human)
        };
        g.player_mut(A).unwrap().life = life;
        g.mark_damage(x, 100);
        let q = gather(&mut g);
        if life == 0 {
            assert!(!g.player(A).unwrap().is_in_game());
        } else {
            stack(&mut g, q);
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().life, if c.id == 29164 { 4 } else { 2 });
        }
    }
}
fn aura(c: &Case) {
    let mut g = game();
    deck(&mut g);
    let x = place(&mut g, A, Subtype::Human);
    let src = g.create_object_from_definition(&c.def, A, FIELD);
    assert!(g.attach_object_to_target(src, AttachmentTarget::Object(x)));
    batch(&mut g, Effect::destroy_all(ObjectFilter::permanent()));
    let q = gather(&mut g);
    assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
    assert_eq!(q.entries.len(), if c.id == 24658 { 2 } else { 1 });
    stack(&mut g, q);
    finish(&mut g, true);
    assert_eq!(g.battlefield.len(), usize::from(c.id != 30404));
    assert_eq!(g.player(A).unwrap().hand.len(), usize::from(c.id != 28769));
}
fn tribal(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, FIELD);
    let lynx = c.id == 31784;
    let kind = if lynx { Subtype::Cat } else { Subtype::Vampire };
    let lost = place(&mut g, A, kind);
    let live = place(&mut g, A, kind);
    let other = place(&mut g, B, if lynx { Subtype::Rat } else { Subtype::Human });
    for x in [lost, src, other] {
        g.mark_damage(x, 100);
    }
    let q = gather(&mut g);
    assert_eq!(g.battlefield.len(), 1);
    stack(&mut g, q);
    finish(&mut g, true);
    assert_eq!(
        g.counter_count(live, PLUS),
        if c.id == 13293 { 3 } else { 1 }
    );
    assert_eq!(g.battlefield.len(), 1);
}
fn scorpion(c: &Case) {
    for mark in [0, 1, 2] {
        let mut g = game();
        deck(&mut g);
        let src = g.create_object_from_definition(&c.def, A, FIELD);
        let x = place(&mut g, B, Subtype::Human);
        if mark != 0 {
            g.add_counters(
                if mark == 1 { src } else { x },
                CounterType::MinusOneMinusOne,
                1,
            );
        }
        for id in [src, x] {
            g.mark_damage(id, 100);
        }
        let q = gather(&mut g);
        stack(&mut g, q);
        finish(&mut g, true);
        assert_eq!(g.player(A).unwrap().hand.len(), usize::from(mark != 0));
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "historical:investigator" => historical_investigator(c),
        "coin" => coin(c),
        "passage" => passage(c),
        "undying" => undying(c),
        "grave" => grave(c),
        "sweep" => sweep(c),
        "replacement" => replacement(c),
        "on_death" => on_death(c),
        "living" => living(c),
        "inga" => inga(c),
        "insect" => insect(c),
        "zero" => zero(c),
        "aura" => aura(c),
        "tribal" => tribal(c),
        "scorpion" => scorpion(c),
        _ => unreachable!(),
    }
}
