//! Compare a price paid with a spell's independent mana value. Cast through
//! priority for prices. For trigger and resolution tests, supply the receipt.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    Ability, AbilityKind,
    CardType::*,
    ChooseSpec, ColorSet, DecisionMaker, Effect, LegalAction, ManaCost,
    ManaSymbol::*,
    ObjectFilter, ObjectKind, StackEntry, StaticAbility, Subtype, Supertype, Target, TriggerEvent,
    TriggerQueue, UnifiedObjectSnapshot, Value, compute_legal_actions,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, NumberContext, SelectObjectsContext, TargetsContext},
    events::SpellCastEvent,
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    special_actions::perform_activate_mana_ability,
    static_abilities::{CostIncrease, CostReduction},
};
fn put(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, A, Zone::Battlefield)
}
fn sample(t: CardType, n: u32) -> CardDefinition {
    let mut d = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![t])
        .mana_cost(ManaCost::from_generic(n));
    if t == Creature {
        d = d.power_toughness(PowerToughness::fixed(2, 6));
    }
    d.build()
}
fn fill(g: &mut GameState, p: PlayerId, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&sample(Instant, 1), p, Zone::Library);
    }
}
fn mv(g: &GameState, x: ObjectId) -> u32 {
    UnifiedObjectSnapshot::from_object_id(g, x)
        .unwrap()
        .mana_value()
}
fn tokens(g: &GameState, p: PlayerId) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| {
            g.object(x).unwrap().kind == ObjectKind::Token && g.current_controller(x) == Some(p)
        })
        .collect()
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn trigger(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn modify(g: &mut GameState, delta: i32) {
    let v = Value::Fixed(delta.abs());
    let a = if delta > 0 {
        StaticAbility::new(CostIncrease::new(ObjectFilter::default(), v))
    } else {
        StaticAbility::new(CostReduction::new(ObjectFilter::default(), v))
    };
    let d = CardDefinitionBuilder::new(CardId::new(), "Price")
        .card_types(vec![Enchantment])
        .with_ability(Ability::static_ability(a))
        .build();
    g.create_object_from_definition(&d, B, Zone::Battlefield);
}
#[derive(Default)]
struct Aim {
    ts: Vec<Target>,
    x: u32,
}
impl DecisionMaker for Aim {
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.ts.is_empty() {
            First.decide_targets(g, c)
        } else {
            self.ts.clone()
        }
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        if c.is_x_value { self.x } else { c.min }
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if c.min == 0 {
            vec![]
        } else {
            First.decide_objects(g, c)
        }
    }
}
fn offered(g: &GameState, id: ObjectId, alt: bool) -> Option<LegalAction> {
    compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..}if *spell_id==id&&(!alt||casting_method.is_alternative())))
}
fn cast(g: &mut GameState, id: ObjectId, alt: bool, targets: Vec<Target>, x: u32) -> ObjectId {
    let action = offered(g, id, alt).expect("cast available");
    act(g, A, action, &mut Aim { ts: targets, x }).unwrap();
    assert!(!g.stack[0].is_ability);
    g.stack[0].object_id
}
fn token(c: &Case) {
    let g = &mut game();
    let src = if c.id == 60336 {
        g.create_object_from_definition(&c.def, A, Zone::Hand)
    } else {
        put(g, &c.def)
    };
    if matches!(c.id, 1292 | 1360 | 12007 | 39313 | 60164) {
        let i = usize::from(matches!(c.id, 1292 | 1360));
        let a = c
            .def
            .abilities
            .iter()
            .filter_map(|a| match &a.kind {
                AbilityKind::Activated(p) => Some(p.effects.clone()),
                _ => None,
            })
            .nth(i)
            .unwrap();
        g.push_to_stack(StackEntry::ability(src, A, a));
        resolve(g);
        let list = tokens(g, A);
        assert_eq!(list.len(), 1);
        let t = list[0];
        assert!(g.object(t).unwrap().mana_cost_owned().is_none());
        assert_eq!(mv(g, t), 0);
        assert_eq!(
            g.object(t).unwrap().name.as_str(),
            match c.id {
                12007 => "Cloud Sprite",
                39313 => "Llanowar Elves",
                60164 => "Metallic Sliver",
                _ => "Ajani's Pridemate",
            }
        );
    } else if c.id == 32949 {
        for n in [0, 3] {
            let d = if n == 0 {
                CardDefinitionBuilder::new(CardId::new(), "Land")
                    .card_types(vec![Land])
                    .build()
            } else {
                sample(Creature, n)
            };
            g.create_object_from_definition(&d, A, Zone::Library);
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(ironsmith::Step::Upkeep);
            let mut q = TriggerQueue::new();
            ironsmith::generate_and_queue_step_triggers(g, &mut q);
            put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
            resolve(g);
            assert_eq!(tokens(g, A).len(), n as usize);
        }
    } else {
        let plain = CardDefinitionBuilder::new(CardId::new(), "Token")
            .card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(1, 2))
            .build();
        let a = g.create_token_object_from_definition(&plain, A, Zone::Battlefield);
        let origin = put(g, &sample(Creature, 5));
        g.push_to_stack(StackEntry::ability(
            origin,
            A,
            vec![Effect::create_token_copy(ChooseSpec::SpecificObject(
                origin,
            ))],
        ));
        resolve(g);
        let b = tokens(g, A).into_iter().find(|&x| x != a).unwrap();
        assert_eq!((mv(g, a), mv(g, b)), (0, 5));
        match c.id {
            2219 => {
                assert_eq!(g.current_power(src), Some(10));
                g.set_face_down(origin);
                g.refresh_continuous_state().unwrap();
                assert_eq!(g.current_power(src), Some(5));
            }
            48506 => {
                let p = c
                    .def
                    .abilities
                    .iter()
                    .find_map(|a| match &a.kind {
                        AbilityKind::Activated(p) => Some(p.effects.clone()),
                        _ => None,
                    })
                    .unwrap();
                let mut e = StackEntry::ability(src, A, p);
                e.x_value = Some(0);
                g.push_to_stack(e);
                g.move_object_by_effect(src, Zone::Graveyard).unwrap();
                resolve(g);
                assert!(!g.battlefield.contains(&a) && g.battlefield.contains(&b));
            }
            60336 => {
                let s = src;
                let req = requirements(g, c.def.spell_effect.as_ref().unwrap(), A, Some(s), None);
                assert!(req[0].legal_targets.contains(&Target::Object(a)));
                assert!(!req[0].legal_targets.contains(&Target::Object(b)));
            }
            _ => unreachable!(),
        }
    }
}
fn alternate(c: &Case) {
    let g = &mut game();
    let id = g.create_object_from_definition(
        &c.def,
        A,
        if c.id == 75975 {
            Zone::Graveyard
        } else {
            Zone::Hand
        },
    );
    if c.id == 3915 {
        fund(g, "br");
        assert_eq!(mv(g, id), 0);
        assert!(g.object(id).unwrap().mana_cost_owned().is_none());
        assert!(offered(g, id, false).is_none());
        g.create_object_from_definition(&sample(Artifact, 2), A, Zone::Hand);
        let src = g.new_object_id();
        g.push_to_stack(StackEntry::ability(src, A, vec![Effect::discard(1)]));
        struct Pick(ObjectId);
        impl DecisionMaker for Pick {
            fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
                vec![
                    c.candidates
                        .iter()
                        .find(|o| o.legal && o.id != self.0)
                        .unwrap()
                        .id,
                ]
            }
        }
        resolve_stack_entry_with(g, &mut Pick(id))
            .unwrap()
            .expect_complete();
        assert!(offered(g, id, true).is_some());
        return;
    }
    if c.id == 75975 {
        fund(g, "wubrg");
    } else {
        assert!(offered(g, id, true).is_none());
        let (d, n) = match c.id {
            16450 | 16451 => (
                CardDefinitionBuilder::new(CardId::new(), "Black creature")
                    .card_types(vec![Creature])
                    .color_indicator(ColorSet::BLACK)
                    .power_toughness(PowerToughness::fixed(1, 1))
                    .build(),
                3,
            ),
            29770 | 29771 => (
                CardDefinitionBuilder::new(CardId::new(), "Spawn")
                    .card_types(vec![Creature])
                    .subtypes(vec![Subtype::Eldrazi, Subtype::Spawn])
                    .power_toughness(PowerToughness::fixed(0, 1))
                    .build(),
                4,
            ),
            _ => (sample(Artifact, 1), 3),
        };
        for _ in 0..n {
            put(g, &d);
        }
    }
    let alt = c.id != 75975;
    let mut test = g.clone();
    test.turn.active_player = B;
    assert!(offered(&test, id, alt).is_none());
    let mut busy = g.clone();
    busy.push_to_stack(StackEntry::ability(id, A, vec![Effect::gain_life(1)]));
    assert!(offered(&busy, id, alt).is_none());
    let initial = mv(g, id);
    let spell = cast(g, id, alt, vec![], 0);
    assert_eq!(mv(g, spell), initial);
    assert_eq!(
        g.object(spell).unwrap().mana_cost_owned(),
        c.def.card.mana_cost
    );
    assert_eq!(
        g.object(spell).unwrap().mana_spent_to_cast.total(),
        if alt { 0 } else { 5 }
    );
    if alt {
        assert!(g.battlefield.is_empty());
    }
    if matches!(c.id, 16450 | 16451) {
        assert_eq!(g.player(A).unwrap().life, 14);
    }
}
fn mastery(c: &Case) {
    for delta in [-1, 1] {
        let g = &mut game();
        modify(g, delta);
        let enemy = g.create_object_from_definition(&sample(Creature, 3), B, Zone::Battlefield);
        fill(g, B, 5);
        if c.id == 23419 {
            g.create_object_from_definition(&sample(Instant, 1), B, Zone::Hand);
        }
        for _ in 0..5 {
            let d = CardDefinitionBuilder::new(CardId::new(), "Forest")
                .card_types(vec![Land])
                .supertypes(vec![Supertype::Basic])
                .subtypes(vec![Subtype::Forest])
                .build();
            g.create_object_from_definition(&d, A, Zone::Library);
        }
        let (n, col) = match c.id {
            4985 => (1, "b"),
            16841 => (2, "ww"),
            23419 => (2, "rr"),
            33072 => (2, "u"),
            72699 => (3, "g"),
            _ => unreachable!(),
        };
        let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
        fund(g, &format!("{}{col}", n + delta));
        let spell = cast(
            g,
            id,
            true,
            if c.id == 4985 {
                vec![Target::Object(enemy)]
            } else {
                vec![]
            },
            0,
        );
        assert_eq!(
            g.object(spell).unwrap().mana_spent_to_cast.total(),
            (n + delta) as u32 + col.len() as u32
        );
        resolve(g);
        match c.id {
            4985 => assert_eq!(g.player(B).unwrap().hand.len(), 1),
            16841 => assert!(!g.player(B).unwrap().hand.is_empty()),
            23419 => assert_eq!(g.player(B).unwrap().library.len(), 4),
            33072 => {
                assert_eq!(g.player(A).unwrap().hand.len(), 3);
                assert_eq!(tokens(g, B).len(), 2);
            }
            72699 => assert_eq!(
                g.battlefield
                    .iter()
                    .filter(
                        |&&x| g.current_controller(x) == Some(B) && g.object_has_card_type(x, Land)
                    )
                    .count(),
                1
            ),
            _ => unreachable!(),
        }
    }
}
fn kirin(c: &Case) {
    for x in [0u32, 2] {
        let g = &mut game();
        let source = put(g, &c.def);
        let low = g.create_object_from_definition(&sample(Creature, 2), B, Zone::Battlefield);
        let high = g.create_object_from_definition(&sample(Creature, 4), B, Zone::Battlefield);
        for n in [2, 4] {
            g.create_object_from_definition(&sample(Instant, n), B, Zone::Hand);
        }
        fill(g, B, 8);
        let d = CardDefinitionBuilder::new(CardId::new(), "Arcane")
            .card_types(vec![Instant])
            .subtypes(vec![Subtype::Arcane])
            .mana_cost(ManaCost::from_symbols(vec![X, White, White]))
            .with_spell_effect(vec![Effect::gain_life(1)])
            .build();
        let s = g.create_object_from_definition(&d, A, Zone::Stack);
        g.object_mut(s).unwrap().x_value = Some(x);
        let mut e = StackEntry::new(s, A);
        e.x_value = Some(x);
        g.push_to_stack(e);
        assert_eq!(mv(g, s), 2 + x);
        let ev = TriggerEvent::new_with_provenance(
            SpellCastEvent::new(s, A, Zone::Hand),
            Default::default(),
        );
        let mut q = TriggerQueue::new();
        for e in ironsmith::check_triggers(g, &ev)
            .into_iter()
            .filter(|e| e.source == source)
        {
            q.add(e);
        }
        let target = if x == 2 { high } else { low };
        let ts = match c.id {
            12005 | 32953 => vec![Target::Player(B)],
            59841 => vec![Target::Object(target)],
            _ => vec![],
        };
        put_triggers_on_stack_with_dm(g, &mut q, &mut Aim { ts, x: 0 }).unwrap();
        assert_eq!(g.stack.len(), 2);
        resolve(g);
        assert_eq!(g.stack.len(), 1);
        match c.id {
            8126 => assert_eq!(g.player(A).unwrap().life, 22 + x as i32),
            10441 => {
                assert_eq!(g.battlefield.contains(&low), x != 0);
                assert_eq!(g.battlefield.contains(&high), x == 0);
            }
            12005 => assert_eq!(g.player(B).unwrap().library.len(), 6 - x as usize),
            32953 => {
                let hand = &g.player(B).unwrap().hand;
                assert_eq!(hand.len(), 1);
                assert_eq!(mv(g, hand[0]), 4 - x);
            }
            59841 => assert_eq!(g.current_controller(target), Some(A)),
            _ => unreachable!(),
        }
    }
}
fn solar(c: &Case) {
    for creature in [false, true] {
        for distinct in [false, true] {
            let g = &mut game();
            let s = put(g, &c.def);
            let lattice = super::subject(
                &serde_json::json!({"route":"mycosynth-lattice","faces":["Mycosynth Lattice"]}),
            )
            .remove(0);
            put(g, &lattice);
            g.refresh_continuous_state().unwrap();
            let index=g.current_abilities(s).unwrap().iter().position(|a|matches!(&a.kind,AbilityKind::Activated(p) if p.is_runtime_mana_ability(g,s,A))).unwrap();
            perform_activate_mana_ability(g, A, s, index, &mut First).unwrap();
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
            g.player_mut(A).unwrap().mana_pool = Default::default();
            let mut d = sample(if creature { Creature } else { Artifact }, 2);
            if creature {
                d.card.card_types.push(Artifact);
            }
            d.card.mana_cost = Some(ManaCost::from_symbols(vec![Blue, Green]));
            let id = g.create_object_from_definition(&d, A, Zone::Hand);
            let key = g.object(id).unwrap().stable_id;
            fund(g, if distinct { "rw" } else { "rr" });
            let spell = cast(g, id, false, vec![], 0);
            let pool = &g.object(spell).unwrap().mana_spent_to_cast;
            assert_eq!(pool.red, if distinct { 1 } else { 2 });
            assert_eq!(pool.white, if distinct { 1 } else { 0 });
            trigger(g);
            assert_eq!(g.stack.len(), 2, "Solar Array delayed trigger");
            for _ in 0..3 {
                if !g.stack.is_empty() {
                    resolve(g);
                }
            }
            let b = g.find_object_by_stable_id(key).unwrap();
            assert!(g.battlefield.contains(&b));
            assert_eq!(
                g.counter_count(
                    b,
                    if creature {
                        CounterType::PlusOnePlusOne
                    } else {
                        CounterType::Charge
                    }
                ),
                if distinct { 2 } else { 1 }
            );
        }
    }
}
fn priced(c: &Case) {
    if c.id == 60570 {
        return solar(c);
    }
    if c.id == 20592 {
        for high in [false, true] {
            let g = &mut game();
            put(g, &c.def);
            fill(g, A, 4);
            let n = if high { 7 } else { 6 };
            let mut d = sample(Creature, n);
            d.card.subtypes.push(Subtype::Eldrazi);
            modify(g, if high { -2 } else { 1 });
            let id = g.create_object_from_definition(&d, A, Zone::Hand);
            fund(g, if high { "5" } else { "7" });
            let s = cast(g, id, false, vec![], 0);
            assert_eq!(mv(g, s), n);
            trigger(g);
            assert_eq!(g.stack.len(), if high { 2 } else { 1 });
            if high {
                resolve(g);
                assert_eq!(g.player(A).unwrap().hand.len(), 2);
            }
        }
        return;
    }
    let march = matches!(c.id, 40818 | 40821 | 40834 | 40845 | 40847);
    for more in [false, true] {
        let g = &mut game();
        let x = if march { 3 } else { 0 };
        let a = creature(g, "First", 2, 3);
        let b = creature(g, "Second", 2, 4);
        let ts = match c.id {
            14878 | 17536 => vec![Target::Object(a), Target::Object(b)],
            40818 | 40821 | 40845 | 40847 => vec![Target::Object(a)],
            _ => vec![],
        };
        let base = c.def.card.mana_cost.as_ref().unwrap();
        let delta = if march {
            if more { 1 } else { -1 }
        } else if more {
            2
        } else {
            0
        };
        if delta != 0 {
            modify(g, delta);
        }
        let expected = base.mana_value_with_x(x);
        let spent = (expected as i32 + delta - if !march && c.id != 50487 { 1 } else { 0 }) as u32;
        let mut generic = spent;
        for pip in base.pips() {
            let s = pip[0];
            if s.unit_color().is_some() {
                g.player_mut(A).unwrap().mana_pool.add(s, 1);
                generic -= 1;
            }
        }
        g.player_mut(A).unwrap().mana_pool.add(Colorless, generic);
        let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
        let s = cast(g, id, false, ts, x);
        assert_eq!(mv(g, s), expected);
        assert_eq!(g.object(s).unwrap().mana_spent_to_cast.total(), spent);
        if c.id == 50487 {
            trigger(g);
            assert_eq!(g.stack.len(), 2);
            resolve(g);
            assert_eq!(tokens(g, A).len(), spent as usize);
        }
    }
}
fn colors(c: &Case) {
    for n in 0..=2 {
        let g = &mut game();
        let x = creature(g, "Ours", 4, 8);
        let opp = CardDefinitionBuilder::new(CardId::new(), "Enemy")
            .card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(4, 8))
            .with_ability(Ability::static_ability(StaticAbility::flying()))
            .build();
        let y = g.create_object_from_definition(&opp, B, Zone::Battlefield);
        let (first, second) = match c.id {
            5655 => (Black, White),
            9606 => (Black, Green),
            18780 => (White, Green),
            34281 => (Blue, Green),
            71497 => (Red, Blue),
            _ => unreachable!(),
        };
        if c.id == 18780 {
            g.tap(x);
        }
        if c.id == 5655 {
            let mut combat = ironsmith::CombatState::default();
            combat.attackers.push(ironsmith::AttackerInfo {
                creature: x,
                target: ironsmith::AttackTarget::Player(B),
            });
            g.combat = Some(combat);
        }
        let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let total = mv(g, s);
        let pool = &mut g.object_mut(s).unwrap().mana_spent_to_cast;
        pool.add(first, n);
        pool.add(second, total - n);
        let ts = if c.id == 9606 {
            vec![Target::Object(y), Target::Object(x)]
        } else {
            vec![]
        };
        let req = requirements(g, c.def.spell_effect.as_ref().unwrap(), A, Some(s), None);
        let mut e = StackEntry::new(s, A);
        e.target_assignments = build_target_assignments(&req, &ts, 0).unwrap();
        e.targets = ts;
        g.push_to_stack(e);
        resolve(g);
        let yes = n > 0;
        match c.id {
            5655 => assert_eq!(g.player(A).unwrap().life, 20 - i32::from(yes)),
            9606 => {
                assert_eq!(g.current_power(y), Some(if yes { 1 } else { 4 }));
                assert_eq!(g.current_power(x), Some(7));
            }
            18780 => assert_eq!(g.is_tapped(x), !yes),
            34281 => {
                assert_eq!(g.object_has_ability(x, &StaticAbility::flying()), yes);
                assert!(!g.object_has_ability(y, &StaticAbility::flying()));
            }
            71497 => {
                assert_eq!(g.current_power(x), Some(if yes { 5 } else { 4 }));
                assert_eq!(g.current_power(y), Some(3));
            }
            _ => unreachable!(),
        }
    }
}
fn spent(c: &Case) {
    if c.id == 45620 {
        for paid in [false, true] {
            let g = &mut game();
            let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
                .card_types(vec![Instant])
                .mana_cost(ManaCost::from_generic(if paid { 0 } else { 5 }))
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build();
            let x = g.create_object_from_definition(&d, A, Zone::Stack);
            if paid {
                g.object_mut(x).unwrap().mana_spent_to_cast.add(Blue, 1);
            }
            g.push_to_stack(StackEntry::new(x, A));
            let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(s, A).with_targets(vec![Target::Object(x)]));
            resolve(g);
            assert_eq!(g.stack.len(), usize::from(paid));
        }
    } else {
        let g = &mut game();
        fill(g, A, 8);
        let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.object_mut(s).unwrap().mana_spent_to_cast.add(Blue, 4);
        g.object_mut(s).unwrap().caster_mana_spent_to_cast = Some(4);
        g.push_to_stack(StackEntry::new(s, A));
        let id = g.new_object_id();
        g.push_to_stack(StackEntry::ability(
            id,
            A,
            vec![Effect::copy_spell_n(ChooseSpec::SpecificObject(s), 1)],
        ));
        resolve(g);
        assert_eq!(g.stack.len(), 2);
        let copy = g.stack[1].object_id;
        assert_eq!(g.object(copy).unwrap().mana_spent_to_cast.total(), 0);
        resolve(g);
        if c.id == 41584 {
            assert!(g.player(A).unwrap().hand.is_empty());
            resolve(g);
            assert_eq!(g.player(A).unwrap().hand.len(), 2);
        } else {
            let t = tokens(g, A);
            assert_eq!(t.len(), 1);
            assert_eq!(g.counter_count(t[0], CounterType::PlusOnePlusOne), 0);
            resolve(g);
            let origin = *g.battlefield.iter().find(|&&x| x != t[0]).unwrap();
            assert_eq!(g.counter_count(origin, CounterType::PlusOnePlusOne), 4);
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "tokens" => token(c),
        "alternate" => alternate(c),
        "mastery" => mastery(c),
        "kirin" => kirin(c),
        "priced" => priced(c),
        "colors" => colors(c),
        "spent" => spent(c),
        _ => unreachable!(),
    }
}
use ironsmith::ability::ActivatedAbilityRuntimeExt;
