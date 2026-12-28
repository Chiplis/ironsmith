//! CR 601.2f prices and cast receipts. Isolate the cost step for nonmana
//! alternatives and exercise the priority loop for X and mana-spent effects.
use super::myriad::{act, fund};
use super::*;
use CardType::{Artifact, Creature, Instant};
use ManaSymbol::{Blue, Generic, Red, White, X};
use Zone::{Battlefield as BF, Graveyard as GY, Hand, Library};
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerDeclaration, CastingMethod, ChooseSpec,
    CombatState, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, ObjectFilter,
    StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue, UnifiedObjectSnapshot, Value,
    apply_attacker_declarations, compute_legal_actions,
    decision::{
        SelectFirstDecisionMaker as First,
        calculate_effective_mana_cost_with_chosen_targets_for_casting_method as price,
        spell_mana_cost_for_cast,
    },
    decisions::context::{NumberContext, ViewCardsContext},
    game_loop::resolve_stack_entry_with,
    static_abilities::{CostIncrease, CostReduction},
};
fn put(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, A, z)
}
fn named(r: &str, n: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":r,"faces":[n]})).remove(0)
}
fn mana(pips: Vec<ManaSymbol>) -> ManaCost {
    ManaCost::from_symbols(pips)
}
fn probe(ty: CardType, sub: Vec<Subtype>, pips: Vec<ManaSymbol>) -> CardDefinition {
    let mut d = CardDefinitionBuilder::new(CardId::new(), "Probe")
        .card_types(vec![ty])
        .subtypes(sub)
        .mana_cost(mana(pips));
    if ty == Creature {
        d = d.power_toughness(PowerToughness::fixed(2, 3));
    }
    if ty == Instant {
        d = d.with_spell_effect(vec![Effect::gain_life(1)]);
    }
    d.build()
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn effect(g: &mut GameState, s: ObjectId, e: Effect) {
    g.push_to_stack(StackEntry::ability(s, A, vec![e]));
    resolve(g);
}
fn modifier(g: &mut GameState, delta: i32) {
    let v = Value::Fixed(delta.abs());
    let a = if delta > 0 {
        StaticAbility::new(CostIncrease::new(ObjectFilter::default(), v))
    } else {
        StaticAbility::new(CostReduction::new(ObjectFilter::default(), v))
    };
    let d = CardDefinitionBuilder::new(CardId::new(), "Price adjustment")
        .card_types(vec![CardType::Enchantment])
        .with_ability(Ability::static_ability(a))
        .build();
    g.create_object_from_definition(&d, B, BF);
}
fn quote(g: &GameState, x: ObjectId, alt: bool, extra: u32, targets: &[Target]) -> ManaCost {
    let o = g.object(x).unwrap();
    let m = if alt {
        CastingMethod::Alternative(0)
    } else {
        CastingMethod::Normal
    };
    let z = if alt {
        o.alternative_casts[0].cast_from_zone()
    } else {
        Hand
    };
    let base = spell_mana_cost_for_cast(g, A, o, &m, z)
        .unwrap()
        .add_generic(extra);
    price(g, A, o, &base, targets, &m)
}
fn check(g: &GameState, x: ObjectId, n: u32) {
    let paid = quote(g, x, false, 0, &[]);
    let printed = g.object(x).unwrap().mana_cost_owned().unwrap();
    assert_eq!(paid.generic_mana_total(), n, "total {}", paid.to_oracle());
    assert_eq!(
        paid.reduce_generic(n).pips(),
        printed.reduce_generic(printed.generic_mana_total()).pips()
    );
}
fn mv(g: &GameState, x: ObjectId) -> u32 {
    UnifiedObjectSnapshot::from_object_id(g, x)
        .unwrap()
        .mana_value()
}
fn alternate(c: &Case) {
    let g = &mut game();
    let (printed, base, color) = match c.id {
        15660 | 60411 => (2, 0, None),
        16452 | 29772 => (9, 0, None),
        20851 => (7, 3, Some(Blue)),
        34290 => (3, 0, None),
        52261 => (4, 0, None),
        55790 => (6, 0, None),
        57679 => (7, 0, Some(White)),
        _ => unreachable!(),
    };
    let id = put(g, &c.def, Zone::Stack);
    let route = c
        .def
        .alternative_casts
        .first()
        .expect("printed alternative")
        .clone();
    g.object_mut(id).unwrap().cast_alternative_method = Some(Box::new(route));
    let mut entry = StackEntry::new(id, A);
    entry.casting_method = CastingMethod::Alternative(0);
    g.push_to_stack(entry);
    let test = |g: &GameState, n| {
        let paid = quote(g, id, true, 0, &[]);
        assert_eq!(paid.generic_mana_total(), n);
        assert_eq!(
            paid.reduce_generic(n).pips(),
            mana(color.clone().into_iter().collect()).pips()
        );
        assert_eq!(mv(g, id), printed);
    };
    test(g, base);
    modifier(g, -(base as i32 + 1));
    test(g, 0);
    modifier(g, 2);
    test(g, 1);
}
#[derive(Default)]
struct Dm {
    x: u32,
    look: usize,
}
impl DecisionMaker for Dm {
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        if c.is_x_value { self.x } else { c.min }
    }
    fn view_cards(&mut self, _: &GameState, _: PlayerId, cards: &[ObjectId], _: &ViewCardsContext) {
        self.look = self.look.max(cards.len());
    }
}
fn cast(g: &mut GameState, id: ObjectId, pips: &str, alt: bool, x: u32) -> ObjectId {
    g.turn.priority_player = Some(A);
    fund(g, pips);
    let a=compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..} if *spell_id==id && matches!(casting_method,CastingMethod::Alternative(_))==alt)).expect("cast offered");
    act(
        g,
        A,
        a,
        &mut Dm {
            x,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    g.stack[0].object_id
}
fn heliod(c: &Case) {
    for draws in [0, 2] {
        let g = &mut game();
        let h = put(g, &c.faces[1], BF);
        let d = probe(Artifact, vec![], vec![Generic(3)]);
        for _ in 0..draws {
            g.create_object_from_definition(&d, B, Library);
        }
        if draws > 0 {
            g.push_to_stack(StackEntry::ability(h, B, vec![Effect::draw(draws)]));
            resolve(g);
        }
        assert_eq!(g.player(B).unwrap().hand.len(), draws as usize);
        let cheap = draws == 2;
        let (d, budget, x, v) = match c.id {
            30463 => (
                probe(Instant, vec![], vec![X, Red]),
                if cheap { "3r" } else { "5r" },
                5,
                6,
            ),
            30464 => {
                modifier(g, 2);
                (
                    probe(Instant, vec![], vec![Blue]),
                    if cheap { "u" } else { "2u" },
                    0,
                    1,
                )
            }
            30465 => (
                probe(Instant, vec![], vec![Generic(1), Blue, Red]),
                if cheap { "ur" } else { "1ur" },
                0,
                3,
            ),
            30466 => (
                CardDefinitionBuilder::new(CardId::new(), "Replay")
                    .card_types(vec![Instant])
                    .mana_cost(mana(vec![Blue]))
                    .flashback(mana(vec![Generic(3), Blue]))
                    .with_spell_effect(vec![Effect::gain_life(1)])
                    .build(),
                if cheap { "1u" } else { "3u" },
                0,
                1,
            ),
            30467 => (d, if cheap { "1" } else { "3" }, 0, 3),
            _ => unreachable!(),
        };
        let alt = c.id == 30466;
        let id = put(g, &d, if alt { GY } else { Hand });
        let s = cast(g, id, budget, alt, x);
        assert_eq!(mv(g, s), v);
        assert_eq!(g.object(s).unwrap().mana_cost_owned(), d.card.mana_cost);
    }
}
fn many() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g
}
fn own(c: &Case) {
    let g = &mut many();
    let x = put(g, &c.def, Hand);
    match c.id {
        337 | 62148 => {
            let (sub, n) = if c.id == 337 {
                (Subtype::Wizard, 3)
            } else {
                (Subtype::Giant, 1)
            };
            check(g, x, 4);
            for _ in 0..2 {
                put(g, &probe(Creature, vec![sub.clone()], vec![Blue]), BF);
                check(g, x, n);
            }
        }
        10328 | 33487 => {
            let (ty, z, base) = if c.id == 10328 {
                (Artifact, BF, 7)
            } else {
                (Creature, GY, 5)
            };
            let d = probe(ty, vec![], vec![Generic(2)]);
            for _ in 0..8 {
                put(g, &d, z);
            }
            check(g, x, base);
            for (p, count, n) in if c.id == 10328 {
                [(B, 2, 5), (PlayerId(2), 3, 4)]
            } else {
                [(B, 14, 2), (PlayerId(2), 7, 2)]
            } {
                for _ in 0..count {
                    g.create_object_from_definition(&d, p, z);
                }
                check(g, x, n);
            }
        }
        10764 => {
            check(g, x, 5);
            let s = creature(g, "Flame", 2, 3);
            effect(g, s, Effect::deal_damage(8, ChooseSpec::SpecificPlayer(B)));
            check(g, x, 0);
        }
        16414 => {
            modifier(g, 1);
            let d = probe(Instant, vec![], vec![Blue]);
            for i in 1..=5 {
                let y = put(g, &d, Hand);
                cast(g, y, "1u", false, 0);
                resolve(g);
                if i >= 4 {
                    assert_eq!(quote(g, x, false, 0, &[]).mana_value(), 5 - i);
                }
            }
        }
        44866 | 57762 => {
            check(g, x, if c.id == 44866 { 4 } else { 5 });
            for _ in 0..10 {
                put(
                    g,
                    &probe(
                        if c.id == 44866 { Creature } else { Instant },
                        vec![],
                        vec![Blue],
                    ),
                    GY,
                );
            }
            check(g, x, 0);
            if c.id == 44866 {
                let y = put(g, &c.def, BF);
                let active = |g: &GameState| {
                    compute_legal_actions(g, A)
                        .unwrap()
                        .into_iter()
                        .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if source==y))
                };
                fund(g, "g");
                assert!(!active(g));
                fund(g, "g");
                assert!(active(g));
            }
        }
        64055 => {
            let key = g.object(x).unwrap().stable_id;
            modifier(g, 2);
            check(g, x, 9);
            for n in [3, 5] {
                put(
                    g,
                    &probe(Creature, vec![Subtype::Elemental], vec![Generic(n as u8)]),
                    BF,
                );
                check(g, x, 9 - n);
            }
            cast(g, x, "4uu", false, 0);
            assert_eq!(mv(g, g.find_object_by_stable_id(key).unwrap()), 9);
        }
        _ => unreachable!(),
    }
}
fn attack(c: &Case) {
    for (p, q, n) in [(A, B, 3), (B, PlayerId(2), 4), (A, B, 10)] {
        let g = &mut many();
        let x = put(g, &c.def, Hand);
        check(g, x, 10);
        g.turn.active_player = p;
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        let mut combat = CombatState::default();
        let mut triggers = TriggerQueue::new();
        let ids: Vec<_> = (0..n)
            .map(|_| {
                let y =
                    g.create_object_from_definition(&probe(Creature, vec![], vec![White]), p, BF);
                g.remove_summoning_sickness(y);
                AttackerDeclaration {
                    creature: y,
                    target: AttackTarget::Player(q),
                }
            })
            .collect();
        apply_attacker_declarations(g, &mut combat, &mut triggers, &ids).unwrap();
        g.combat = Some(combat);
        check(g, x, 10 - n);
    }
}
fn types(c: &Case) {
    let g = &mut game();
    let both = match c.id {
        25618 => vec![Subtype::Klingon, Subtype::Warrior],
        66734 => vec![
            Subtype::Cleric,
            Subtype::Rogue,
            Subtype::Warrior,
            Subtype::Wizard,
        ],
        _ => vec![Subtype::Angel, Subtype::Human],
    };
    let s = put(g, &c.def, BF);
    let d = probe(Creature, both, vec![Generic(4), White]);
    let id = put(g, &d, Hand);
    let control = put(
        g,
        &probe(Creature, vec![Subtype::Elf], vec![Generic(4), White]),
        Hand,
    );
    if matches!(c.id, 25618 | 66734) {
        check(g, id, 3);
    } else {
        check(g, id, 4);
        g.add_counters(s, CounterType::PlusOnePlusOne, 2).unwrap();
        check(g, id, 2);
        g.add_counters(s, CounterType::PlusOnePlusOne, 1).unwrap();
        check(g, id, 1);
        if c.id == 30646 {
            let cost = mana(vec![White]);
            let k = CardDefinitionBuilder::new(CardId::new(), "Kicked Angel")
                .card_types(vec![Creature])
                .subtypes(vec![Subtype::Angel])
                .power_toughness(PowerToughness::fixed(1, 1))
                .mana_cost(cost.clone())
                .kicker_mana(ManaCost::from_generic(4))
                .build();
            let y = put(g, &k, Zone::Stack);
            let mut receipt = ironsmith::OptionalCostsPaid::from_costs(&k.optional_costs);
            receipt.pay_times(0, 1);
            g.object_mut(y).unwrap().optional_costs_paid = receipt;
            let charge = k.optional_costs[0]
                .cost
                .mana_cost()
                .unwrap()
                .generic_mana_total();
            assert_eq!(quote(g, y, false, charge, &[]).mana_value(), 2);
            assert_eq!(mv(g, y), 1);
        }
    }
    check(g, control, 4);
}
fn temporary(c: &Case) {
    let g = &mut game();
    let s = put(g, &c.def, BF);
    let activated = matches!(c.id, 36266 | 36267 | 75348);
    let n = match c.id {
        29870 => 1,
        36266 | 36267 => {
            put(g, &probe(Creature, vec![Subtype::Wizard], vec![Red]), BF);
            2
        }
        75348 => {
            effect(g, s, Effect::gain_life(3));
            effect(g, s, Effect::lose_life(3));
            assert_eq!(g.player(A).unwrap().life, 20);
            3
        }
        _ => 2,
    };
    let mut d = probe(Instant, vec![], vec![Generic(4), Blue]);
    let id = put(g, &d, Hand);
    check(g, id, 4);
    let (i, p) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .find_map(|(i, a)| match a.kind {
            AbilityKind::Activated(a) if activated => Some((i, a.effects)),
            AbilityKind::Triggered(t) if !activated => Some((i, t.effects)),
            _ => None,
        })
        .unwrap();
    let o = g.object(s).unwrap();
    g.push_to_stack(
        StackEntry::ability(s, A, p)
            .with_ability_index(i)
            .with_source_info(o.stable_id, o.name.to_string()),
    );
    resolve(g);
    check(g, id, 4 - n);
    assert_eq!(mv(g, id), 5);
    d.card.mana_cost = Some(mana(vec![Blue]));
    let y = put(g, &d, Hand);
    check(g, y, 0);
    assert_eq!(quote(g, y, false, n, &[]).pips(), mana(vec![Blue]).pips());
    modifier(g, n as i32 + 1);
    check(g, y, 1);
}
fn special(c: &Case) {
    let g = &mut game();
    let s = put(g, &c.def, BF);
    match c.id {
        17676 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Replay")
                .card_types(vec![Instant])
                .mana_cost(mana(vec![Generic(1), Blue]))
                .flashback(mana(vec![Generic(1), Blue]))
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build();
            let hand = put(g, &d, Hand);
            check(g, hand, 1);
            let id = put(g, &d, GY);
            let y = cast(g, id, "u", true, 0);
            assert_eq!(mv(g, y), 2);
        }
        19700 | 19701 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Spark")
                .card_types(vec![Instant])
                .mana_cost(mana(vec![Red]))
                .flashback(mana(vec![Generic(3), Red]))
                .with_spell_effect(vec![Effect::deal_damage(1, ChooseSpec::target_creature())])
                .build();
            let id = put(g, &d, Hand);
            let t = creature(g, "Control", 2, 4);
            for (target, n) in [(t, 3), (s, 1)] {
                let ts = [Target::Object(target)];
                assert_eq!(quote(g, id, false, 0, &ts).pips(), mana(vec![Red]).pips());
                for alt in [false, true] {
                    let p = quote(g, id, alt, if alt { 0 } else { 3 }, &ts);
                    assert_eq!(p.generic_mana_total(), n);
                    assert_eq!(p.reduce_generic(n).pips(), mana(vec![Red]).pips());
                }
            }
        }
        41579 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Buyback")
                .card_types(vec![Instant])
                .mana_cost(mana(vec![Generic(2), Blue]))
                .buyback_mana(ManaCost::from_generic(1))
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build();
            let id = put(g, &d, Zone::Stack);
            let mut costs = ironsmith::OptionalCostsPaid::from_costs(&d.optional_costs);
            costs.pay_times(0, 1);
            g.object_mut(id).unwrap().optional_costs_paid = costs;
            assert_eq!(quote(g, id, false, 1, &[]).generic_mana_total(), 2);
        }
        49564 => {
            let d = named("sea-dasher-octopus", "Sea-Dasher Octopus");
            let id = put(g, &d, Hand);
            check(g, id, 0);
            put(g, &c.def, BF);
            check(g, id, 0);
            assert_eq!(quote(g, id, false, 0, &[]).mana_value(), 2);
        }
        62875 => {
            let d = probe(Instant, vec![], vec![Generic(2), Blue]);
            let id = put(g, &d, Hand);
            let x = cast(g, id, "1u", false, 0);
            assert_eq!(mv(g, x), 3);
            assert_eq!(g.object(x).unwrap().mana_cost_owned(), d.card.mana_cost);
        }
        74217 => {
            let d = named("mardu-scout", "Mardu Scout");
            let id = put(g, &d, Hand);
            assert_eq!(quote(g, id, true, 0, &[]).pips(), mana(vec![Red]).pips());
            let x = cast(g, id, "r", true, 0);
            assert_eq!(mv(g, x), 2);
        }
        _ => unreachable!(),
    }
}
fn value(c: &Case) {
    for n in [0u32, 1, 4] {
        let g = &mut game();
        let s = put(g, &c.def, BF);
        let d = probe(Artifact, vec![], vec![Generic(3)]);
        let x = put(g, &d, Hand);
        modifier(g, n as i32 - 3);
        let spell = cast(g, x, &n.to_string(), false, 0);
        assert_eq!(mv(g, spell), 3);
        assert_eq!(g.object(spell).unwrap().mana_spent_to_cast.total(), n);
        let count = usize::from(c.id != 38610 || n > 1);
        assert_eq!(g.stack.len(), 1 + count);
        if count == 1 {
            resolve(g);
        }
        match c.id {
            38610 => assert_eq!(
                g.counter_count(s, CounterType::PlusOnePlusOne),
                count as u32
            ),
            40643 => {
                let y = *g
                    .battlefield
                    .iter()
                    .find(|&&id| g.object(id).unwrap().kind == ironsmith::ObjectKind::Token)
                    .unwrap();
                assert_eq!(
                    (g.current_power(y), g.current_toughness(y)),
                    (Some(n as i32), Some(n as i32))
                );
            }
            40646 => assert_eq!(g.current_power(s), Some(4)),
            _ => unreachable!(),
        }
    }
}
fn variable(c: &Case) {
    for big in [false, true] {
        let g = &mut game();
        let id = put(g, &c.def, Hand);
        match c.id {
            19154 => {
                modifier(g, if big { 2 } else { -1 });
                let key = g.object(id).unwrap().stable_id;
                let spell = cast(g, id, if big { "4gw" } else { "1gw" }, false, 2);
                assert_eq!(mv(g, spell), 4);
                resolve(g);
                assert_eq!(
                    g.counter_count(
                        g.find_object_by_stable_id(key).unwrap(),
                        CounterType::PlusOnePlusOne
                    ),
                    if big { 6 } else { 3 }
                );
            }
            41046 => {
                let witness = creature(g, "Witness", 2, 2);
                modifier(g, if big { -3 } else { 3 });
                let x = if big { 5 } else { 4 };
                cast(g, id, if big { "2ww" } else { "7ww" }, false, x);
                resolve(g);
                assert_eq!(g.battlefield.contains(&witness), !big);
                assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&id| g.object(id).unwrap().kind == ironsmith::ObjectKind::Token)
                        .count(),
                    x as usize
                );
            }
            63217 => {
                let y =
                    g.create_object_from_definition(&probe(Creature, vec![], vec![Blue]), B, BF);
                modifier(g, -5);
                if big {
                    modifier(g, 2);
                }
                let spell = cast(g, id, if big { "1rr" } else { "rr" }, true, 2);
                assert_eq!(mv(g, spell), 3);
                resolve(g);
                assert_eq!(g.damage_on(y), 2);
            }
            _ => unreachable!(),
        }
    }
}
fn deluge(c: &Case) {
    for (alt, delta, pips, n) in [
        (false, 0, "2uu", 4),
        (true, 0, "5uu", 7),
        (false, 2, "4uu", 6),
        (true, -2, "3uu", 5),
    ] {
        let g = &mut game();
        for _ in 0..10 {
            put(g, &probe(Artifact, vec![], vec![Blue]), Library);
        }
        let id = put(g, &c.def, if alt { GY } else { Hand });
        if delta != 0 {
            modifier(g, delta);
        }
        let s = cast(g, id, pips, alt, 0);
        assert_eq!(mv(g, s), 4);
        let mut dm = Dm::default();
        resolve_stack_entry_with(g, &mut dm)
            .unwrap()
            .expect_complete();
        assert_eq!(dm.look, n);
        assert_eq!(g.player(A).unwrap().hand.len(), 2);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "alternate" => alternate(c),
        "heliod" => heliod(c),
        "self" => own(c),
        "attack" => attack(c),
        "types" => types(c),
        "temporary" => temporary(c),
        "special" => special(c),
        "value" => value(c),
        "variable" => variable(c),
        "deluge" => deluge(c),
        _ => unreachable!(),
    }
}
