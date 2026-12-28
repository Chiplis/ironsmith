//! Cost calculations use printed definitions and independently chosen targets.
//! Lock-in cases sacrifice the permanent affecting the price to produce the last mana.
use super::myriad::act;
use super::*;
use ironsmith::{
    Ability, AbilityKind,
    CardType::*,
    CastingMethod, DecisionMaker, Effect, LegalAction, ManaCost,
    ManaSymbol::*,
    ObjectFilter, StackEntry, StaticAbility, Subtype, Supertype, Target, TotalCost,
    UnifiedObjectSnapshot, Value, compute_legal_actions,
    costs::Cost,
    decision::{
        SelectFirstDecisionMaker as First,
        calculate_effective_activation_total_cost_with_chosen_targets as activation,
        calculate_effective_mana_cost_for_casting_method as route,
        calculate_effective_mana_cost_with_chosen_targets as quote, spell_mana_cost_for_cast,
    },
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::resolve_stack_entry,
    object::AttachmentTarget,
    static_abilities::{CostIncrease, CostReduction},
};
fn named(route: &str, name: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn put(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, A, Zone::Battlefield)
}
fn hand(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, A, Zone::Hand)
}
fn probe(t: CardType, n: u32) -> CardDefinition {
    let mut d = CardDefinitionBuilder::new(CardId::new(), "Cost witness")
        .card_types(vec![t])
        .mana_cost(ManaCost::from_symbols(vec![Blue]).add_generic(n));
    if t == Creature {
        d = d.power_toughness(PowerToughness::fixed(2, 2));
    }
    if matches!(t, Instant | Sorcery) {
        d = d.with_spell_effect(vec![Effect::gain_life(1)]);
    }
    d.build()
}
fn adjust(g: &mut GameState, n: i32) {
    let v = Value::Fixed(n.abs());
    let a = if n > 0 {
        StaticAbility::new(CostIncrease::new(ObjectFilter::default(), v))
    } else {
        StaticAbility::new(CostReduction::new(ObjectFilter::default(), v))
    };
    let d = CardDefinitionBuilder::new(CardId::new(), "External price")
        .card_types(vec![Enchantment])
        .with_ability(Ability::static_ability(a))
        .build();
    g.create_object_from_definition(&d, B, Zone::Battlefield);
}
fn price(g: &GameState, id: ObjectId) -> ManaCost {
    g.object(id).unwrap().mana_cost_owned().unwrap()
}
#[track_caller]
fn compare(actual: ManaCost, expected: ManaCost) {
    assert_eq!(
        (actual.generic_mana_total(), actual.reduce_generic(100)),
        (expected.generic_mana_total(), expected.reduce_generic(100))
    );
}
fn shifted(m: &ManaCost, n: i32) -> ManaCost {
    if n > 0 {
        m.add_generic(n as u32)
    } else {
        m.reduce_generic(n.unsigned_abs())
    }
}
#[track_caller]
fn check(g: &GameState, id: ObjectId, ts: &[Target], delta: i32) {
    let p = price(g, id);
    let actual = quote(g, A, g.object(id).unwrap(), &p, ts);
    compare(actual, shifted(&p, delta));
    assert_eq!(
        UnifiedObjectSnapshot::from_object_id(g, id)
            .unwrap()
            .mana_value(),
        p.mana_value()
    );
}
fn target(c: &Case) {
    for controller in [A, B] {
        let g = &mut game();
        let s = g.create_object_from_definition(
            if c.id == 367 { &c.faces[1] } else { &c.def },
            controller,
            Zone::Battlefield,
        );
        let p = hand(g, &probe(Instant, 5));
        let d = probe(Creature, 1);
        let other = g.create_object_from_definition(&d, controller, Zone::Battlefield);
        let mut d = d;
        d.card.subtypes = vec![Subtype::Merfolk];
        d.abilities
            .push(Ability::static_ability(StaticAbility::flying()));
        let first = g.create_object_from_definition(&d, controller, Zone::Battlefield);
        let second = g.create_object_from_definition(&d, controller, Zone::Battlefield);
        if matches!(c.id, 21334 | 21335) {
            for x in [first, second] {
                g.set_commander(x);
                g.player_mut(controller).unwrap().add_commander(x);
            }
        }
        if c.id == 367 {
            assert!(g.attach_object_to_target(s, AttachmentTarget::Player(B)));
        }
        g.refresh_continuous_state().unwrap();
        let a = Target::Object(first);
        let b = Target::Object(second);
        let x = Target::Object(s);
        let y = Target::Object(other);
        let tax = i32::from(controller == B);
        check(g, p, &[], 0);
        match c.id {
            367 => {
                check(g, p, &[Target::Player(B), a], tax - 1);
                check(g, p, &[Target::Player(A)], 0);
                let mut d = probe(Enchantment, 3);
                d.card.subtypes.push(Subtype::Aura);
                let id = hand(g, &d);
                check(g, id, &[Target::Player(B)], tax - 1);
                let ability = CardDefinitionBuilder::new(CardId::new(), "Ability")
                    .card_types(vec![Artifact])
                    .with_activated(
                        TotalCost::mana(ManaCost::from_generic(3)),
                        vec![Effect::gain_life(1)],
                    )
                    .build();
                let activator = put(g, &ability);
                let base = TotalCost::mana(ManaCost::from_generic(3));
                let result = activation(g, A, activator, &base, &[Target::Player(B)]);
                assert_eq!(result.mana_cost().unwrap().generic_mana_total(), 3);
            }
            7921 | 11021 | 19703 => {
                let n = if controller == A && c.id == 19703 {
                    -2
                } else {
                    tax * 2
                };
                check(g, p, &[x, b], n);
                check(g, p, &[x, x], n);
                check(g, p, &[x, y], n);
            }
            9461 | 35523 => {
                let n = if c.id == 9461 { tax } else { 2 * tax };
                check(g, p, &[a, a], n);
                check(g, p, &[a, b], 2 * n);
            }
            21334 | 21335 => {
                check(g, p, &[y], 0);
                check(g, p, &[a, b], tax * 3);
                if c.id == 21335 {
                    adjust(g, -2);
                    check(g, p, &[a], tax * 3 - 2);
                }
            }
            31123 => {
                let n = if controller == B { 1 } else { -1 };
                check(g, p, &[x, b], 2 * n);
                check(g, p, &[x, x], n);
                check(g, p, &[x, b, Target::Player(B), x], n * 3);
            }
            36122 | 37397 => {
                check(g, p, &[a, b], tax * 2);
                check(g, p, &[a, a], tax * 2);
                if c.id == 37397 {
                    let base = price(g, p);
                    let src = put(g, &named("icy-manipulator", "Icy Manipulator"));
                    let result = activation(g, A, src, &TotalCost::mana(base.clone()), &[a, b]);
                    assert_eq!(
                        result.mana_cost().unwrap().generic_mana_total(),
                        shifted(&base, tax * 2).generic_mana_total(),
                        "Kopala activation tax"
                    );
                    compare(result.mana_cost().unwrap().clone(), shifted(&base, tax * 2));
                }
            }
            36757 | 36758 => {
                let n = if controller == A { -2 } else { 0 };
                check(g, p, &[a, b], n);
                if c.id == 36757 {
                    let base = ManaCost::from_symbols(vec![Black]).add_generic(2);
                    compare(
                        quote(g, A, g.object(p).unwrap(), &base, &[a]),
                        shifted(&base, n),
                    );
                } else {
                    let d = named("baleful-mastery", "Baleful Mastery");
                    let id = hand(g, &d);
                    let o = g.object(id).unwrap();
                    let alt = spell_mana_cost_for_cast(
                        g,
                        A,
                        o,
                        &CastingMethod::Alternative(0),
                        Zone::Hand,
                    )
                    .unwrap();
                    assert_eq!(alt.generic_mana_total(), 1);
                    compare(quote(g, A, o, &alt, &[a]), shifted(&alt, n));
                }
            }
            61461..=61463 => {
                check(g, p, &[x, x, y], -2);
                let z = put(g, &c.def);
                check(g, p, &[x, Target::Object(z), y], -4);
            }
            _ => unreachable!(),
        }
    }
}
fn board(c: &Case) {
    let mut game = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    let g = &mut game;
    let id = hand(g, &c.def);
    if c.id == 29560 {
        let basic = CardDefinitionBuilder::new(CardId::new(), "Island")
            .card_types(vec![Land])
            .supertypes(vec![Supertype::Basic])
            .subtypes(vec![Subtype::Island])
            .build();
        check(g, id, &[], -1);
        put(g, &basic);
        g.create_object_from_definition(&basic, B, Zone::Battlefield);
        check(g, id, &[], -1);
        g.create_object_from_definition(&basic, PlayerId(2), Zone::Battlefield);
        check(g, id, &[], 0);
        return;
    }
    if c.id == 36641 {
        adjust(g, 1);
        for k in 0..=9 {
            let m = price(g, id);
            let actual = quote(g, A, g.object(id).unwrap(), &m, &[]);
            let expected = ManaCost::from_symbols(vec![Green; 8usize.saturating_sub(k)])
                .add_generic(u32::from(k <= 8));
            compare(actual, expected);
            let d = CardDefinitionBuilder::new(CardId::new(), "Green")
                .card_types(vec![Creature])
                .mana_cost(ManaCost::from_symbols(vec![Green]))
                .power_toughness(PowerToughness::fixed(1, 1))
                .build();
            put(g, &d);
        }
        return;
    }
    check(g, id, &[], 0);
    let mut d = probe(Creature, 2);
    let mut z = Zone::Battlefield;
    let n = match c.id {
        3939 => {
            d.card.card_types = vec![Artifact, Enchantment];
            2
        }
        11200 => {
            d.card.subtypes = vec![Subtype::Zombie];
            1
        }
        25318 => {
            d.card.subtypes = vec![Subtype::Giant, Subtype::Wizard];
            1
        }
        26131 => {
            d.card.card_types.push(Enchantment);
            d.card.subtypes = vec![Subtype::Spirit];
            2
        }
        32249 => {
            z = Zone::Graveyard;
            d = probe(Land, 0);
            2
        }
        75462 => {
            d.abilities
                .push(Ability::static_ability(StaticAbility::flying()));
            1
        }
        _ => unreachable!(),
    };
    for _ in 0..3 {
        g.create_object_from_definition(&d, A, z);
        check(g, id, &[], -n);
    }
}
fn offered(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
}
fn fund_cost(g: &mut GameState, m: &ManaCost) {
    for pip in m.pips() {
        let pool = &mut g.player_mut(A).unwrap().mana_pool;
        match pip[0] {
            Generic(n) => pool.add(Colorless, n.into()),
            s => pool.add(s, 1),
        }
    }
}
fn locked(c: &Case) {
    let g = &mut game();
    let special = matches!(c.id, 27920 | 71913 | 44102 | 69801);
    let mut donor = match c.id {
        21596 | 21833 | 26095 | 41901 | 62826 => probe(Artifact, 1),
        25432 => probe(Land, 0),
        64054 => {
            let mut d = probe(Creature, 2);
            d.card.subtypes.push(Subtype::Elemental);
            d
        }
        41038 | 36640 => {
            let mut d = probe(Creature, 0);
            d.card.mana_cost = Some(ManaCost::from_symbols(vec![if c.id == 41038 {
                Black
            } else {
                Green
            }]));
            d
        }
        _ if special => c.def.clone(),
        _ => probe(Creature, 2),
    };
    let last = match c.id {
        62826 => Blue,
        36640 => Green,
        _ => Colorless,
    };
    // Give the cost-setting permanent a mana ability. It must be sacrificed
    // while producing the final mana, after the total cost has been determined.
    let mut ability = CardDefinitionBuilder::new(CardId::new(), "Source")
        .card_types(vec![Artifact])
        .taps_for(last)
        .build()
        .abilities
        .remove(0);
    let AbilityKind::Activated(a) = &mut ability.kind else {
        panic!("tap ability")
    };
    a.mana_cost = TotalCost::from_costs(vec![Cost::tap(), Cost::sacrifice_self()]);
    donor.abilities.push(ability);
    let src = put(g, &donor);
    g.remove_summoning_sickness(src);
    if c.id == 62826 {
        for _ in 0..2 {
            put(g, &probe(Artifact, 2));
        }
        let pending = g.create_object_from_definition(&probe(Instant, 2), B, Zone::Stack);
        g.push_to_stack(StackEntry::new(pending, B));
    }
    let spell = match c.id {
        27920 => {
            let mut d = probe(Artifact, 6);
            d.card.subtypes.push(Subtype::Equipment);
            d
        }
        71913 => probe(Instant, 6),
        69801 => probe(Instant, 0),
        44102 => {
            let mut d = probe(Creature, 6);
            d.card.card_types.push(Artifact);
            d
        }
        _ => c.def.clone(),
    };
    let id = hand(g, &spell);
    let k = g.object(id).unwrap().stable_id;
    let base = price(g, id);
    let n = match c.id {
        21596 | 25432 | 26095 | 41038 | 44102 | 62826 | 36640 => 1,
        21833 | 41901 => 2,
        64054 => 3,
        69801 => -2,
        _ => g.current_power(src).unwrap(),
    };
    let due = if c.id == 36640 {
        ManaCost::from_symbols(vec![Green; 7])
    } else {
        shifted(&base, -n)
    };
    compare(quote(g, A, g.object(id).unwrap(), &base, &[]), due.clone());
    let rest = match last {
        Blue => ManaCost::from_symbols(vec![Blue]),
        Green => ManaCost::from_symbols(vec![Green; 6]),
        _ => due.reduce_generic(1),
    };
    fund_cost(g, &rest);
    let mut early = g.clone();
    early.move_object_by_effect(src, Zone::Graveyard).unwrap();
    early.player_mut(A).unwrap().mana_pool.add(last, 1);
    early.refresh_continuous_state().unwrap();
    let full = quote(&early, A, early.object(id).unwrap(), &base, &[]);
    compare(full, base.clone());
    if c.id != 69801 {
        assert!(
            offered(&early, id).is_none(),
            "removing the permanent before announcement must lose the discount"
        );
    }
    let a = offered(g, id).expect("discount and source make cast payable");
    act(g, A, a, &mut First).unwrap();
    assert!(!g.battlefield.contains(&src));
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    let x = g.find_object_by_stable_id(k).unwrap();
    assert_eq!(g.object(x).unwrap().zone, Zone::Stack);
    assert_eq!(
        g.object(x).unwrap().mana_spent_to_cast.total(),
        due.mana_value()
    );
}
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g
}
fn lifeturn(c: &Case) {
    let g = &mut three();
    let id = if c.id == 22327 {
        put(g, &c.def);
        hand(g, &probe(Creature, 4))
    } else {
        hand(g, &c.def)
    };
    check(g, id, &[], 0);
    if matches!(c.id, 38668 | 38669 | 22327) {
        for k in [2, 8] {
            let s = g.new_object_id();
            g.push_to_stack(StackEntry::ability(
                s,
                A,
                vec![Effect::gain_life(k), Effect::lose_life(k)],
            ));
            resolve_stack_entry(g).unwrap();
            assert_eq!(g.player(A).unwrap().life, 20);
            check(g, id, &[], if k == 2 { -2 } else { -10 });
        }
    } else if c.id == 50892 {
        for _ in 0..3 {
            let s = creature(g, "Dying", 2, 2);
            g.move_object_by_effect(s, Zone::Graveyard).unwrap();
            check(g, id, &[], -2);
        }
    } else {
        let selfcast = matches!(c.id, 63145 | 63146);
        for i in 0..5 {
            let actor = if selfcast {
                A
            } else if i < 2 {
                B
            } else {
                PlayerId(2)
            };
            g.turn.priority_player = Some(actor);
            let spell = g.create_object_from_definition(&probe(Instant, 0), actor, Zone::Hand);
            g.player_mut(actor).unwrap().mana_pool.add(Blue, 1);
            let a = compute_legal_actions(g, actor)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==spell))
                .unwrap();
            act(g, actor, a, &mut First).unwrap();
            if c.id == 63145 {
                let x = g.stack[0].object_id;
                let s = g.new_object_id();
                g.push_to_stack(StackEntry::ability(
                    s,
                    B,
                    vec![Effect::counter(ironsmith::ChooseSpec::SpecificObject(x))],
                ));
            }
            resolve_stack_entry(g).unwrap();
            assert!(g.stack.is_empty());
            if c.id == 16358 {
                check(g, id, &[], -(i + 1));
            } else {
                let o = g.object(id).unwrap();
                let base = price(g, id);
                let actual = quote(g, A, o, &base, &[]);
                let expected = if selfcast {
                    ManaCost::from_symbols(vec![Generic(1), Blue])
                } else if i == 0 {
                    base
                } else {
                    let mut pips = base.pips().to_vec();
                    let i = pips.iter().position(|p| p[0] == Blue).unwrap();
                    pips.remove(i);
                    ManaCost::from_pips(pips)
                };
                compare(actual, expected);
            }
        }
    }
}
fn price_cases(c: &Case) {
    let g = &mut game();
    let s = put(g, &c.def);
    match c.id {
        8578 | 13523 => {
            let d = if c.id == 8578 {
                named("mulldrifter", "Mulldrifter")
            } else {
                named("cyclonic-rift", "Cyclonic Rift")
            };
            if c.id == 13523 {
                g.set_chosen_named_option(s, d.card.name.clone());
            }
            let x = hand(g, &d);
            let o = g.object(x).unwrap();
            let method = CastingMethod::Alternative(0);
            let alt = spell_mana_cost_for_cast(g, A, o, &method, Zone::Hand).unwrap();
            assert!(alt.generic_mana_total() >= 2);
            compare(
                route(g, A, o, &alt, &method),
                alt.reduce_generic(if c.id == 8578 { 1 } else { 2 }),
            );
        }
        13520 | 13521 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Test spell")
                .card_types(vec![Instant])
                .mana_cost(ManaCost::from_symbols(vec![Generic(1), Blue]))
                .kicker(TotalCost::mana(ManaCost::from_generic(2)))
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build();
            let id = hand(g, &d);
            check(g, id, &[], 0);
            g.set_chosen_named_option(s, d.card.name.clone());
            check(g, id, &[], -2);
            let base = price(g, id).add_generic(2);
            compare(
                quote(g, A, g.object(id).unwrap(), &base, &[]),
                base.reduce_generic(2),
            );
        }
        27614 | 40612 | 47804 | 61270 => {
            if c.id == 47804 {
                g.set_current_controller(s, B).unwrap();
                g.turn.active_player = B;
                g.create_object_from_definition(&c.def, B, Zone::Battlefield);
            } else {
                put(g, &c.def);
            }
            for t in [Instant, Enchantment, Sorcery, Artifact] {
                for n in [0, 3, 4] {
                    let id = hand(g, &probe(t, n));
                    let delta = match c.id {
                        47804 => 2,
                        40612 if matches!(t, Instant | Enchantment) => -4,
                        27614 if matches!(t, Instant | Sorcery) => -2,
                        61270 if n == 4 && matches!(t, Instant | Sorcery) => -2,
                        _ => 0,
                    };
                    check(g, id, &[], delta);
                }
            }
        }
        30669 => {
            let mut d = probe(Creature, 4);
            d.card.subtypes.push(Subtype::Elf);
            let id = hand(g, &d);
            check(g, id, &[], 0);
            g.set_chosen_creature_type(s, Subtype::Elf);
            check(g, id, &[], -1);
        }
        39406..=39408 => {
            let d = probe(Instant, 2);
            let id = if c.id == 39408 {
                let x = g.create_object_from_definition(&d, A, Zone::Graveyard);
                g.move_object_by_effect(x, Zone::Stack).unwrap()
            } else {
                hand(g, &d)
            };
            check(g, id, &[], 0);
            for n in 1..=3 {
                g.create_object_from_definition(&d, A, Zone::Graveyard);
                check(g, id, &[], -n);
            }
        }
        39419 | 39420 => {
            let d = hand(g, &probe(Instant, 0));
            let a = hand(g, &probe(Artifact, 1));
            check(g, d, &[], 1);
            check(g, a, &[], 0);
            adjust(g, -2);
            check(g, d, &[], -1);
        }
        69802 => {
            for n in [0, 1, 4] {
                let mut h = g.clone();
                let id = hand(&mut h, &probe(Instant, n));
                adjust(&mut h, 1);
                adjust(&mut h, -2);
                let base = price(&h, id);
                let due = n.saturating_sub(1).max(2);
                fund_cost(&mut h, &base.reduce_generic(n).add_generic(due));
                let a = offered(&h, id).unwrap();
                act(&mut h, A, a, &mut First).unwrap();
                assert_eq!(h.player(A).unwrap().mana_pool.total(), 0);
            }
        }
        73347 | 73357 => {
            g.move_object_by_effect(s, Zone::Exile).unwrap();
            let id = g.create_object_from_definition(&c.def, A, Zone::Graveyard);
            let method = CastingMethod::Alternative(0);
            let flash =
                spell_mana_cost_for_cast(g, A, g.object(id).unwrap(), &method, Zone::Graveyard)
                    .unwrap();
            let cmd = put(g, &probe(Creature, 12));
            g.set_commander(cmd);
            g.player_mut(A).unwrap().add_commander(cmd);
            adjust(g, 2);
            let paid = route(g, A, g.object(id).unwrap(), &flash, &method);
            compare(paid, flash.reduce_generic(100));
        }
        74242 | 74446 => {
            let mut d = probe(Creature, 3);
            let x = hand(g, &d);
            check(g, x, &[], 0);
            let wings = named("levitation", "Levitation");
            put(g, &wings);
            g.refresh_continuous_state().unwrap();
            check(g, x, &[], 0);
            let y = g.move_object_by_effect(x, Zone::Battlefield).unwrap();
            assert!(g.object_has_ability(y, &StaticAbility::flying()));
            d.abilities
                .push(Ability::static_ability(StaticAbility::flying()));
            let id = hand(g, &d);
            check(g, id, &[], -1);
        }
        _ => unreachable!(),
    }
}
struct March {
    payment: Vec<ObjectId>,
    x: u32,
    victim: ObjectId,
}
impl DecisionMaker for March {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept && !self.payment.is_empty()
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        if c.is_x_value { self.x } else { c.min }
    }
    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
        vec![Target::Object(self.victim)]
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if c.min == 0 && !self.payment.is_empty() {
            return vec![c.options.iter().find(|o| o.legal).unwrap().index];
        }
        First.decide_options(g, c)
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        for id in &self.payment {
            assert!(c.candidates.iter().any(|o| o.id == *id && o.legal));
        }
        self.payment.clone()
    }
}
fn march(c: &Case) {
    for n in [0u32, 1, 2, 3, 4] {
        let g = &mut game();
        let x = if c.id == 40820 { 6 } else { 2 };
        let color = match c.id {
            40819 => Green,
            40820 | 40822 => White,
            40836 => Red,
            40846 => Blue,
            40848 => Black,
            _ => unreachable!(),
        };
        let victim = put(g, &probe(Creature, if c.id == 40820 { 5 } else { 0 }));
        let spell = hand(g, &c.def);
        let key = g.object(spell).unwrap().stable_id;
        let d = CardDefinitionBuilder::new(CardId::new(), "Payment")
            .card_types(vec![Instant])
            .mana_cost(ManaCost::from_symbols(vec![color]))
            .build();
        let payment = (0..n).map(|_| hand(g, &d)).collect();
        let due = (x as u32).saturating_sub(2 * n) + 1;
        g.player_mut(A).unwrap().mana_pool.add(color, due);
        let a = offered(g, spell).unwrap();
        act(g, A, a, &mut March { payment, x, victim }).unwrap();
        assert_eq!(g.exile.len(), n as usize);
        assert_eq!(g.stack[0].x_value, Some(x));
        let o = g.object(g.find_object_by_stable_id(key).unwrap()).unwrap();
        assert_eq!(o.mana_spent_to_cast.total(), due);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        if c.id == 40820 {
            assert_eq!(g.stack[0].targets, vec![Target::Object(victim)]);
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "target" => target(c),
        "board" => board(c),
        "locked" => locked(c),
        "lifeturn" => lifeturn(c),
        "price" => price_cases(c),
        "march" => march(c),
        _ => unreachable!(),
    }
}
