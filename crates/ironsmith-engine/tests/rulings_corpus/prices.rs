//! Compare the cost actually quoted by the engine with the unmodified mana value.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    Ability, AttackEventTarget,
    CardType::*,
    CastingMethod, ColorSet, DecisionMaker, LegalAction, ManaCost,
    ManaSymbol::{Blue, Colorless, Green, Red},
    ObjectFilter, StackEntry, StaticAbility, Step, Subtype, Supertype, Target, TriggerEvent,
    TriggerQueue, UnifiedObjectSnapshot, Value, check_triggers, compute_legal_actions,
    decision::{
        SelectFirstDecisionMaker as First,
        calculate_effective_mana_cost_with_chosen_targets as quote,
    },
    decisions::context::{BooleanContext, PartitionContext},
    events::{BeginningOfUpkeepEvent, CreatureAttackedEvent},
    game_loop::{put_triggers_on_stack_with_dm, resolve_stack_entry_with},
    object::AttachmentTarget,
    static_abilities::{CostIncrease, CostReduction},
    turn::execute_untap_step,
};
fn probe(types: &[CardType], sub: Option<Subtype>, cost: ManaCost) -> CardDefinition {
    let mut d = CardDefinitionBuilder::new(CardId::new(), "Sample")
        .card_types(types.to_vec())
        .mana_cost(cost);
    if let Some(s) = sub {
        d = d.subtypes(vec![s]);
    }
    if types.contains(&Creature) {
        d = d.power_toughness(PowerToughness::fixed(2, 2));
    }
    d.build()
}
fn simple(t: CardType) -> CardDefinition {
    probe(&[t], None, ManaCost::from_generic(2))
}
fn put(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, A, Zone::Battlefield)
}
fn mv(g: &GameState, x: ObjectId) -> u32 {
    UnifiedObjectSnapshot::from_object_id(g, x)
        .unwrap()
        .mana_value()
}
fn change(g: &mut GameState, amount: i32) {
    let v = Value::Fixed(amount.abs());
    let a = if amount > 0 {
        StaticAbility::new(CostIncrease::new(ObjectFilter::default(), v))
    } else {
        StaticAbility::new(CostReduction::new(ObjectFilter::default(), v))
    };
    let d = CardDefinitionBuilder::new(CardId::new(), "Other modifier")
        .card_types(vec![Enchantment])
        .with_ability(Ability::static_ability(a))
        .build();
    g.create_object_from_definition(&d, B, Zone::Battlefield);
}
fn check(g: &GameState, id: ObjectId, base: &ManaCost, targets: &[Target], delta: i32) {
    let o = g.object(id).unwrap();
    let initial = o.mana_cost_owned().unwrap();
    let expected = if delta >= 0 {
        base.add_generic(delta as u32)
    } else {
        base.reduce_generic(delta.unsigned_abs())
    };
    let actual = quote(g, A, o, base, targets);
    assert_eq!(
        (actual.generic_mana_total(), actual.reduce_generic(100)),
        (expected.generic_mana_total(), expected.reduce_generic(100)),
        "price adjustment {delta}, base {base:?}, targets {targets:?}"
    );
    assert_eq!(mv(g, id), initial.mana_value());
    assert_eq!(o.mana_cost_owned().unwrap(), initial);
}
fn printed(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let p = c.def.card.mana_cost.clone().unwrap();
    check(&g, id, &p, &[], 0);
    if c.id == 66837 {
        g.player_mut(A).unwrap().life = 6;
        check(&g, id, &p, &[], 0);
        g.player_mut(A).unwrap().life = 5;
        check(&g, id, &p, &[], -2);
        assert_eq!(mv(&g, id), 4);
        return;
    }
    let mut amount = 0;
    for _ in 0..=p.generic_mana_total().max(2) {
        let (d, z, discount) = match c.id {
            1693 => (
                probe(&[Creature], Some(Subtype::Ally), ManaCost::from_generic(1)),
                Zone::Battlefield,
                1,
            ),
            9649 => (
                probe(&[Creature], Some(Subtype::Elf), ManaCost::from_generic(1)),
                Zone::Battlefield,
                1,
            ),
            7934 | 7947 => (
                probe(&[Creature, Artifact], None, ManaCost::from_generic(1)),
                Zone::Battlefield,
                1,
            ),
            11243 => (
                probe(&[Creature, Artifact], None, ManaCost::from_generic(1)),
                Zone::Graveyard,
                1,
            ),
            14374 => (
                simple(if amount % 2 == 0 { Instant } else { Sorcery }),
                Zone::Graveyard,
                1,
            ),
            21589 => (simple(Artifact), Zone::Battlefield, 1),
            21830 => (simple(Artifact), Zone::Battlefield, 2),
            26391 => (simple(Creature), Zone::Battlefield, 2),
            31272 | 47602 => (simple(Creature), Zone::Graveyard, 1),
            36642 => (
                probe(&[Creature], None, ManaCost::from_symbols(vec![Green])),
                Zone::Battlefield,
                1,
            ),
            38436 | 75680 => (simple(Creature), Zone::Battlefield, 1),
            39916 => (simple(Artifact), Zone::Battlefield, 1),
            55156 => (simple(Land), Zone::Graveyard, 1),
            _ => panic!(),
        };
        if amount == 0 && c.id != 39916 {
            g.create_object_from_definition(&d, B, z);
            check(&g, id, &p, &[], 0);
        }
        let x = g.create_object_from_definition(&d, A, z);
        if c.id == 39916 {
            g.add_counters(x, CounterType::Charge, 1).unwrap();
        }
        amount += discount;
        if c.id == 36642 {
            assert_eq!(
                quote(&g, A, g.object(id).unwrap(), &p, &[]).mana_value(),
                p.mana_value() - amount as u32
            );
            assert_eq!(mv(&g, id), 8);
        } else {
            check(&g, id, &p, &[], -amount);
        }
    }
    if c.id != 36642 {
        change(&mut g, 2);
        check(&g, id, &p, &[], 2 - amount);
    }
}
fn granting(c: &Case) {
    let mut g = game();
    let aura = c.name.starts_with("Pearl-Ear");
    let bloom = c.name.starts_with("Witherbloom");
    let golem = c.name == "Mycosynth Golem";
    let d = if aura {
        let target = g.create_object_from_definition(&simple(Creature), B, Zone::Battlefield);
        for _ in 0..2 {
            let a = CardDefinitionBuilder::new(CardId::new(), "Granted aura")
                .card_types(vec![Enchantment])
                .subtypes(vec![Subtype::Aura])
                .enchants(ObjectFilter::default())
                .build();
            let x = put(&mut g, &a);
            assert!(g.attach_object_to_target(x, AttachmentTarget::Object(target)));
            assert_eq!(g.current_controller(x), Some(A));
        }
        simple(Enchantment)
    } else if bloom {
        simple(Instant)
    } else {
        for _ in 0..2 {
            put(&mut g, &simple(Artifact));
        }
        if golem {
            probe(&[Artifact, Creature], None, ManaCost::from_generic(2))
        } else {
            simple(Creature)
        }
    };
    let color = ManaCost::from_symbols(vec![Blue]);
    let mut d = d;
    d.card.mana_cost = Some(color.add_generic(5));
    let id = g.create_object_from_definition(&d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A));
    let p = d.card.mana_cost.clone().unwrap();
    check(&g, id, &p, &[], 0);
    for count in 1..=2 {
        put(&mut g, &c.def);
        let amount = count
            * if bloom {
                count
            } else if golem {
                2 + count
            } else {
                2
            };
        check(&g, id, &p, &[], -amount);
        check(&g, id, &color, &[], -amount);
        let mut taxed = g.clone();
        change(&mut taxed, 3);
        check(&taxed, id, &color, &[], 3 - amount);
    }
}
fn passive(c: &Case) {
    let mut g = game();
    let def = if c.id == 19076 { &c.faces[1] } else { &c.def };
    if c.id == 66365 {
        put(&mut g, &simple(Artifact));
    }
    let own = g.create_object_from_definition(def, A, Zone::Hand);
    let own_cost = def.card.mana_cost.clone();
    if let Some(cost) = &own_cost {
        check(&g, own, cost, &[], 0);
    }
    let source = put(&mut g, def);
    let (ty, subs, discount): (CardType, Vec<Subtype>, i32) = match c.id {
        2456 => {
            g.add_counters(source, CounterType::PlusOnePlusOne, 2)
                .unwrap();
            (Creature, vec![], 2)
        }
        3209 | 43105 | 68377 => (Instant, vec![], 1),
        3716 | 3718 => {
            g.set_class_level(source, 2);
            (Sorcery, vec![], 1)
        }
        11430 => (Artifact, vec![Subtype::Equipment, Subtype::Vehicle], 1),
        11949 | 11950 | 62655 | 62656 | 70998 => {
            g.set_chosen_card_type(source, Artifact);
            (Artifact, vec![], 1)
        }
        18228 | 18229 | 18233 | 56168 => (Creature, vec![Subtype::Dragon], 1),
        19076 | 31346 | 40791 => (Creature, vec![], 1),
        21573 | 35280 => (Artifact, vec![], 1),
        25917 => (Creature, vec![Subtype::Hydra], 4),
        26051 | 26052 | 30670 | 30671 => {
            g.set_chosen_creature_type(source, Subtype::Elf);
            (Creature, vec![Subtype::Elf], 1)
        }
        26360 => {
            g.turn.active_player = B;
            (Instant, vec![], 1)
        }
        30626 | 30627 => (Artifact, vec![], 1),
        36880 | 47345 => (Creature, vec![Subtype::Dinosaur], 1),
        39489 => (Instant, vec![Subtype::Arcane], 1),
        40085 => (Sorcery, vec![], 1),
        43001..=43004 => {
            g.add_player_counters_with_source(A, CounterType::Experience, 2, None, None)
                .unwrap();
            (Sorcery, vec![], 2)
        }
        49344 | 51410 | 51411 | 51413 | 51414 => (Creature, vec![], 2),
        57076..=57079 => {
            g.set_chosen_colors(source, ColorSet::RED.union(ColorSet::BLUE));
            (Creature, vec![], 2)
        }
        60097 => (Creature, vec![Subtype::Beast], 2),
        66365 => {
            check(&g, own, &own_cost.unwrap(), &[], -1);
            (Creature, vec![], 1)
        }
        66735 => (
            Creature,
            vec![
                Subtype::Rogue,
                Subtype::Warrior,
                Subtype::Wizard,
                Subtype::Cleric,
            ],
            1,
        ),
        71319 | 71320 => (Creature, vec![Subtype::Sphinx], 2),
        _ => panic!(),
    };
    if matches!(c.id, 43004 | 51414 | 57079) {
        use ironsmith::decision::{
            calculate_effective_mana_cost_for_casting_method, spell_mana_cost_for_cast,
        };
        // Quote an actual alternative method on a stack incarnation.
        let (other, z, n) = if c.id == 43004 {
            (
                CardDefinitionBuilder::new(CardId::new(), "Repeat")
                    .card_types(vec![Sorcery])
                    .mana_cost(ManaCost::from_symbols(vec![Red]))
                    .flashback(ManaCost::from_symbols(vec![Red]).add_generic(3))
                    .build(),
                Zone::Graveyard,
                2,
            )
        } else {
            (
                super::subject(&json!({"route":"mulldrifter","faces":["Mulldrifter"]})).remove(0),
                Zone::Hand,
                if c.id == 51414 { 2 } else { 1 },
            )
        };
        let id = g.create_object_from_definition(&other, A, Zone::Stack);
        let method = CastingMethod::Alternative(0);
        let obj = g.object(id).unwrap();
        let cost = spell_mana_cost_for_cast(&g, A, obj, &method, z).unwrap();
        let charged = calculate_effective_mana_cost_for_casting_method(&g, A, obj, &cost, &method);
        assert_eq!(charged, cost.reduce_generic(n));
        assert_eq!(mv(&g, id), if c.id == 43004 { 1 } else { 5 });
    }
    let mut options: Vec<_> = subs.into_iter().map(Some).collect();
    if options.is_empty() {
        options.push(None);
    }
    for sub in options {
        let pips = if matches!(c.id, 30626 | 30627) {
            ManaCost::from_symbols(vec![Colorless])
        } else {
            ManaCost::from_symbols(vec![Red, Blue])
        };
        let p = pips.add_generic(5);
        let d = probe(&[ty], sub, p.clone());
        let id = g.create_object_from_definition(&d, A, Zone::Stack);
        check(&g, id, &p, &[], -discount);
        // Costs already include any alternative payment and additional costs
        // before the engine applies the increases and reductions.
        check(&g, id, &pips, &[], -discount);
        check(&g, id, &pips.add_generic(1), &[], -discount);
        let mut taxed = g.clone();
        change(&mut taxed, 2);
        check(&taxed, id, &pips, &[], 2 - discount);
        if c.id == 39489 {
            for (printed, extra) in [
                (ManaCost::from_symbols(vec![Red]), 1),
                (ManaCost::from_symbols(vec![Blue]).add_generic(4), 5),
            ] {
                let spell = probe(&[Instant], Some(Subtype::Arcane), printed);
                let target = g.create_object_from_definition(&spell, A, Zone::Stack);
                check(&g, target, &pips.add_generic(extra), &[], -1);
            }
        }
    }
}
fn zone(c: &Case) {
    let mut g = game();
    put(&mut g, &c.def);
    let amount = if matches!(c.id, 6308 | 56415 | 56416) {
        1
    } else {
        2
    };
    for z in [Zone::Hand, Zone::Graveyard, Zone::Exile] {
        let p = ManaCost::from_symbols(vec![Blue]).add_generic(4);
        let d = probe(&[Instant], None, p.clone());
        let x = g.create_object_from_definition(&d, A, z);
        let applies = z == Zone::Graveyard || (z == Zone::Exile && !matches!(c.id, 20491 | 20492));
        let n = if applies { amount } else { 0 };
        check(&g, x, &p, &[], -n);
        let color = p.reduce_generic(4);
        check(&g, x, &color, &[], -n);
        let mut taxed = g.clone();
        change(&mut taxed, 2);
        check(&taxed, x, &color, &[], 2 - n);
    }
}
fn targeted(c: &Case) {
    let mut g = game();
    let plain = creature(&mut g, "Other", 2, 2);
    let p = ManaCost::from_symbols(vec![Blue]).add_generic(4);
    if c.id == 2487 {
        let d = CardDefinitionBuilder::new(CardId::new(), "Legend")
            .card_types(vec![Creature])
            .supertypes(vec![Supertype::Legendary])
            .power_toughness(PowerToughness::fixed(3, 4))
            .build();
        let legend = put(&mut g, &d);
        let other = g.create_object_from_definition(&simple(Creature), B, Zone::Battlefield);
        let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
        for (target, cost) in [(plain, 0), (legend, -2)] {
            check(
                &g,
                id,
                &c.def.card.mana_cost.clone().unwrap(),
                &[Target::Object(target), Target::Object(other)],
                cost,
            );
        }
    } else if matches!(c.id, 5608 | 5612 | 5613 | 5614) {
        let x = put(&mut g, &c.def);
        let id =
            g.create_object_from_definition(&probe(&[Instant], None, p.clone()), A, Zone::Stack);
        for (targets, n) in [
            (vec![Target::Player(B)], 0),
            (vec![Target::Object(plain)], 1),
            (vec![Target::Object(plain), Target::Object(plain)], 1),
            (vec![Target::Object(plain), Target::Object(x)], 2),
        ] {
            check(&g, id, &p, &targets, -n);
            check(&g, id, &p.reduce_generic(4), &targets, -n);
            let mut taxed = g.clone();
            change(&mut taxed, 1);
            check(&taxed, id, &p.reduce_generic(4), &targets, 1 - n);
        }
    } else {
        let subject = g.create_object_from_definition(&c.def, B, Zone::Battlefield);
        let target = if c.id == 36123 {
            g.create_object_from_definition(&simple(Creature), B, Zone::Battlefield)
        } else {
            subject
        };
        let id =
            g.create_object_from_definition(&probe(&[Instant], None, p.clone()), A, Zone::Stack);
        let tax = if c.id == 50900 { 3 } else { 2 };
        check(&g, id, &p, &[Target::Object(plain)], 0);
        check(&g, id, &p, &[Target::Object(target)], tax);
        change(&mut g, -2);
        check(
            &g,
            id,
            &p.reduce_generic(4),
            &[Target::Object(target)],
            tax - 2,
        );
    }
}
fn alternate(c: &Case) {
    let mut g = game();
    let cost = match c.id {
        4989 => "1b",
        16845 => "2ww",
        23424 => "2rr",
        33076 => "2u",
        72703 => "3g",
        _ => panic!(),
    };
    if c.id == 4989 {
        creature(&mut g, "Target", 1, 2);
    }
    let x = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let key = g.object(x).unwrap().stable_id;
    let p = c.def.card.mana_cost.clone().unwrap();
    fund(&mut g, cost);
    let a=compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..}if *spell_id==x&&matches!(casting_method.origin_method(),CastingMethod::Alternative(_)))).expect("alternative mastery cost");
    // Probe a small positive X if it is offered despite the fixed alternative cost.
    struct Probe;
    impl DecisionMaker for Probe {
        fn decide_number(
            &mut self,
            g: &GameState,
            c: &ironsmith::decisions::context::NumberContext,
        ) -> u32 {
            if c.is_x_value {
                1u32.clamp(c.min, c.max)
            } else {
                First.decide_number(g, c)
            }
        }
    }
    if c.id == 33076 {
        act(&mut g, A, a, &mut Probe).unwrap();
    } else {
        act(&mut g, A, a, &mut First).unwrap();
    }
    let e = g.stack.last().unwrap();
    assert_eq!(g.object(e.object_id).unwrap().stable_id, key);
    assert!(matches!(
        e.casting_method.origin_method(),
        CastingMethod::Alternative(_)
    ));
    assert_eq!(g.players[0].mana_pool.total(), 0);
    assert_eq!(mv(&g, e.object_id), p.mana_value());
    assert_eq!(g.object(e.object_id).unwrap().mana_cost_owned().unwrap(), p);
}
fn threshold(c: &Case) {
    for (before, remove) in [(6, false), (7, true), (7, false)] {
        let mut g = game();
        let x = put(&mut g, &c.def);
        let victim = creature(&mut g, "Subject", 5, 5);
        let mut grave = vec![];
        for _ in 0..before {
            grave.push(g.create_object_from_definition(&simple(Land), A, Zone::Graveyard));
        }
        let ev = if c.id == 15695 {
            assert!(g.attach_object_to_target(x, AttachmentTarget::Object(victim)));
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            TriggerEvent::new_with_provenance(BeginningOfUpkeepEvent::new(A), Default::default())
        } else {
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            TriggerEvent::new_with_provenance(
                CreatureAttackedEvent::new(x, AttackEventTarget::Player(B)),
                Default::default(),
            )
        };
        let mut q = TriggerQueue::new();
        for t in check_triggers(&g, &ev) {
            if t.source == x {
                q.add(t);
            }
        }
        assert_eq!(q.entries.len(), usize::from(before == 7));
        let power = g.current_power(x);
        let stable = g.object(victim).unwrap().stable_id;
        if before == 7 {
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            if remove {
                g.move_object_by_effect(grave[0], Zone::Exile).unwrap();
            }
            resolve_stack_entry_with(&mut g, &mut First)
                .unwrap()
                .expect_complete();
        }
        let success = before == 7 && !remove;
        match c.id {
            14309 => assert_eq!(
                g.current_power(x).unwrap(),
                power.unwrap() + if success { 2 } else { 0 }
            ),
            15695 => assert_eq!(
                g.object(g.find_object_by_stable_id(stable).unwrap())
                    .unwrap()
                    .zone,
                if success {
                    Zone::Exile
                } else {
                    Zone::Battlefield
                }
            ),
            36960 => assert_eq!(
                g.battlefield
                    .iter()
                    .any(|&x| g.current_has_subtype(x, Subtype::Octopus)
                        && g.current_power(x) == Some(8)),
                success
            ),
            _ => panic!(),
        }
    }
}
struct Choices {
    pay: bool,
    scry: Vec<usize>,
}
impl DecisionMaker for Choices {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.pay && c.can_accept
    }
    fn decide_partition(&mut self, _: &GameState, c: &PartitionContext) -> Vec<ObjectId> {
        self.scry.push(c.cards.len());
        vec![]
    }
}
fn mastery(c: &Case) {
    for full in [false, true] {
        let mut g = game();
        let num = usize::from(full) + usize::from(c.id != 9310);
        for _ in 0..num {
            g.create_object_from_definition(&simple(Instant), A, Zone::Graveyard);
        }
        let cast = |g: &mut GameState, ts| {
            let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(x, A).with_targets(ts));
        };
        match c.id {
            9309 | 9310 => {
                for _ in 0..3 {
                    g.create_object_from_definition(&simple(Land), A, Zone::Library);
                }
                let pay = c.id == 9309;
                let who = if pay { B } else { A };
                g.player_mut(who).unwrap().mana_pool.add(Colorless, 3);
                let s = g.create_object_from_definition(&simple(Instant), who, Zone::Stack);
                g.push_to_stack(StackEntry::new(s, who));
                cast(&mut g, vec![Target::Object(s)]);
                let mut dm = Choices { pay, scry: vec![] };
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert_eq!(g.stack.iter().any(|e| e.object_id == s), pay);
                assert_eq!(
                    g.player(who).unwrap().mana_pool.total(),
                    if pay { 0 } else { 3 }
                );
                assert_eq!(dm.scry, if full { vec![2usize] } else { vec![] });
            }
            45530 => {
                let forest =
                    super::subject(&json!({"route":"forest","faces":["Forest"]})).remove(0);
                for _ in 0..3 {
                    g.create_object_from_definition(&forest, A, Zone::Library);
                }
                cast(&mut g, vec![]);
                resolve_stack_entry_with(&mut g, &mut First)
                    .unwrap()
                    .expect_complete();
                assert_eq!(g.battlefield.len(), 1);
                assert!(g.is_tapped(g.battlefield[0]));
                assert_eq!(g.players[0].hand.len(), if full { 2 } else { 1 });
            }
            57582..=57584 => {
                let x = creature(&mut g, "Legal", 3, 3);
                let y = creature(&mut g, "Other", 2, 2);
                if c.id == 57584 {
                    g.tap(x);
                }
                let mut targets = vec![Target::Object(x)];
                if c.id == 57583 {
                    targets.push(Target::Object(y));
                }
                cast(&mut g, targets);
                if c.id == 57583 {
                    g.move_object_by_effect(y, Zone::Exile).unwrap();
                }
                resolve_stack_entry_with(&mut g, &mut First)
                    .unwrap()
                    .expect_complete();
                assert!(g.is_tapped(x));
                let who = if c.id == 57582 {
                    g.set_current_controller(x, B).unwrap();
                    B
                } else {
                    A
                };
                g.turn.active_player = who;
                g.turn.phase = Phase::Beginning;
                g.turn.step = Some(Step::Untap);
                execute_untap_step(&mut g);
                assert_eq!(g.is_tapped(x), full);
                g.turn.turn_number += 1;
                execute_untap_step(&mut g);
                assert!(!g.is_tapped(x));
            }
            _ => panic!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "printed" => printed(c),
        "static" => passive(c),
        "zone" => zone(c),
        "target" => targeted(c),
        "alternate" => alternate(c),
        "grant" => granting(c),
        "mastery" => mastery(c),
        "threshold" => threshold(c),
        _ => panic!(),
    }
}
