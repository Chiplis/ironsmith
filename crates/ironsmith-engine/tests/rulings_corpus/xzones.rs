//! Keep the printed pips, vary the fixed part and independently choose X.
//! Shared rows exercise a zone-value or copy primitive as labelled.
use super::*;
use ironsmith::{
    AbilityKind,
    CardType::*,
    ChooseSpec, DecisionMaker, EffectContext, EffectExecutor, ManaCost,
    ManaSymbol::{Green, X},
    StackEntry, Subtype, Supertype, Target, UnifiedObjectSnapshot, Value,
    decision::{
        SelectFirstDecisionMaker as First,
        calculate_effective_mana_cost_with_chosen_targets as quote,
    },
    decisions::context::{BooleanContext, SelectObjectsContext, SelectOptionsContext},
    effects::CreateTokenCopyEffect,
    game_loop::resolve_stack_entry_with,
    object::{AttachmentTarget, ObjectKind},
};
struct Pick(ObjectId);
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        true
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(item) = c
            .options
            .iter()
            .find(|o| o.legal && o.object_id == Some(self.0))
        {
            return vec![item.index];
        }
        c.options
            .iter()
            .filter(|o| o.legal)
            .take(c.min)
            .map(|o| o.index)
            .collect()
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        assert!(c.candidates.iter().any(|o| o.legal && o.id == self.0));
        vec![self.0]
    }
}

fn donor(types: &[CardType], n: u32) -> CardDefinition {
    let mut d = CardDefinitionBuilder::new(CardId::new(), format!("Witness {n}"))
        .card_types(types.to_vec())
        .mana_cost(ManaCost::from_symbols(vec![X, X]).add_generic(n));
    if !types.iter().any(|t| matches!(t, Instant | Sorcery)) {
        // Make copied X independently observable at entry, even where a
        // permanent's snapshot would always ignore its remembered X.
        d = d.with_ability(ironsmith::Ability::static_ability(
            ironsmith::StaticAbility::enters_with_counters_value(CounterType::Charge, Value::X),
        ));
    }
    if types.contains(&Creature) {
        d = d.power_toughness(PowerToughness::fixed(2, 7));
    }
    d.build()
}
fn obj(g: &mut GameState, d: &CardDefinition, who: PlayerId, z: Zone) -> ObjectId {
    let x = g.create_object_from_definition(d, who, z);
    if z == Zone::Battlefield {
        g.object_mut(x).unwrap().x_value = Some(5);
    }
    x
}
fn mv(g: &GameState, x: ObjectId) -> u32 {
    UnifiedObjectSnapshot::from_object_id(g, x)
        .unwrap()
        .mana_value()
}
fn resolve(g: &mut GameState, mut e: StackEntry, t: Vec<Target>, x: Option<u32>) {
    if let Some(n) = x {
        e.x_value = Some(n);
        if !e.is_ability {
            g.object_mut(e.object_id).unwrap().x_value = Some(n);
        }
    }
    e.targets = t;
    g.push_to_stack(e);
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn spell(g: &mut GameState, c: &Case, t: Vec<Target>, x: Option<u32>) {
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    resolve(g, StackEntry::new(id, A), t, x);
}
fn ability(g: &mut GameState, id: ObjectId, trigger: bool, last: bool) -> StackEntry {
    let mut choices = g
        .object(id)
        .unwrap()
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Triggered(t) if trigger => Some(t.effects.clone()),
            AbilityKind::Activated(t) if !trigger => Some(t.effects.clone()),
            _ => None,
        });
    let program = if last { choices.last() } else { choices.next() }.expect("subject program");
    StackEntry::ability(id, A, program)
}
fn copy(g: &mut GameState, src: ObjectId, x: ObjectId) -> ObjectId {
    CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(x))
        .execute(g, &mut EffectContext::new_default(src, A))
        .unwrap()
        .first_output_object()
        .unwrap()
}
fn copied(g: &GameState, id: ObjectId, n: u32) {
    assert_eq!(mv(g, id), n);
    assert_eq!(
        g.counter_count(id, CounterType::Charge),
        0,
        "the copied entry used a nonzero X"
    );
    assert_eq!(
        // A layer-one copy like Shifting Woodland retains the printed
        // land's raw cost. Check the calculated characteristics instead.
        UnifiedObjectSnapshot::from_object_id(g, id)
            .unwrap()
            .mana_cost
            .as_ref(),
        Some(&ManaCost::from_symbols(vec![X, X]).add_generic(n))
    );
}
fn enter(c: &Case) {
    let mut g = game();
    let t = match c.id {
        13247 | 21451 => Enchantment,
        13256 => Land,
        _ => Creature,
    };
    let d = donor(&[t], 2);
    let mut x = obj(
        &mut g,
        &d,
        if c.id == 40571 { B } else { A },
        Zone::Battlefield,
    );
    if c.id == 489 {
        x = g.move_object_by_effect(x, Zone::Graveyard).unwrap();
    }
    if c.id == 43648 {
        x = copy(&mut g, x, x);
    }
    let hand = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let stable = g.object(hand).unwrap().stable_id;
    if matches!(c.id, 1877 | 72796) {
        let s = g.move_object_by_effect(hand, Zone::Stack).unwrap();
        let mut entry = StackEntry::new(s, A);
        if c.id == 1877 {
            g.object_mut(s).unwrap().x_value = Some(3);
            entry = entry.with_x(3);
        }
        g.push_to_stack(entry);
        resolve_stack_entry_with(&mut g, &mut Pick(x))
            .unwrap()
            .expect_complete();
    } else {
        let r = g
            .move_object_with_etb_processing_with_dm(hand, Zone::Battlefield, &mut Pick(x))
            .unwrap();
        assert!(!r.pending && r.programs.is_empty());
    }
    let y = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(y).unwrap().zone, Zone::Battlefield);
    assert_eq!(g.current_name(y), g.current_name(x));
    copied(&g, y, 2);
    if c.id == 1877 {
        assert_eq!(g.counter_count(y, CounterType::PlusOnePlusOne), 3);
    }
}
fn token(c: &Case) {
    let mut g = game();
    let types = if c.id == 76403 {
        vec![Enchantment]
    } else {
        vec![Creature, Artifact]
    };
    let mut x = obj(
        &mut g,
        &donor(&types, 2),
        if matches!(c.id, 17806 | 42609) { B } else { A },
        if c.id == 38207 {
            Zone::Graveyard
        } else {
            Zone::Battlefield
        },
    );
    if c.id == 39179 {
        x = copy(&mut g, x, x);
    }
    let targets = match c.id {
        11938 => vec![Target::Player(A)],
        41448 | 55680 => vec![],
        30692 => vec![Target::Player(A), Target::Object(x)],
        _ => vec![Target::Object(x)],
    };
    let n = match c.id {
        17806 => Some(1),
        30692 | 38207 => Some(2),
        _ => None,
    };
    if c.id == 30692 {
        for _ in 0..2 {
            g.create_object_from_definition(&donor(&[Land], 0), A, Zone::Library);
        }
    }
    let old = g.battlefield.clone();
    if matches!(c.id, 39179 | 41448 | 55680 | 66898 | 76403 | 38207) {
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        if c.id == 41448 {
            assert!(g.attach_object_to_target(src, AttachmentTarget::Object(x)));
        }
        let a = ability(&mut g, src, c.id == 41448, true);
        resolve(&mut g, a, targets, n);
    } else {
        spell(&mut g, c, targets, n);
    }
    let out: Vec<_> = g
        .battlefield
        .iter()
        .copied()
        .filter(|&y| !old.contains(&y) && g.object(y).unwrap().kind == ObjectKind::Token)
        .collect();
    assert!(!out.is_empty(), "expected a new copy");
    for y in out {
        copied(&g, y, 2);
    }
}
fn deck(c: &Case) {
    for n in [2, 3] {
        let mut g = game();
        let d = donor(&[Creature], n);
        assert_eq!(
            g.validate_companion_definition(&c.def, &[d.clone()], 1)
                .is_ok(),
            if c.id == 36552 { n == 3 } else { n == 2 }
        );
        if c.id == 36552 {
            obj(&mut g, &d, A, Zone::Battlefield);
            g.create_object_from_definition(&d, A, Zone::Library);
            let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            let a = ability(&mut g, x, true, true);
            resolve(&mut g, a, vec![], None);
            assert_eq!(g.players[0].hand.len(), usize::from(n == 3));
        }
    }
}
fn block(c: &Case) {
    let mut g = game();
    g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let atk = creature(&mut g, "Attacker", 2, 2);
    for n in [0, 1] {
        let def = donor(&[Creature], n);
        let b = obj(&mut g, &def, B, Zone::Battlefield);
        assert_eq!(
            ironsmith::can_block(g.object(atk).unwrap(), g.object(b).unwrap(), &g),
            n == 1
        );
    }
}
fn target(c: &Case) {
    for n in 0..=4 {
        let mut g = game();
        if matches!(c.id, 42914 | 52547) {
            let x = g.create_object_from_definition(&c.def, B, Zone::Battlefield);
            let mut d = donor(&[Sorcery], 1);
            d.card.mana_cost = Some(ManaCost::from_symbols(vec![X, ironsmith::ManaSymbol::Red]));
            let s = g.create_object_from_definition(&d, A, Zone::Stack);
            g.object_mut(s).unwrap().x_value = Some(n);
            g.push_to_stack(StackEntry::new(s, A).with_x(n));
            assert_eq!(mv(&g, s), 1 + n);
            assert_eq!(
                ironsmith::can_target_object(&g, x, s, A).is_legal(),
                if c.id == 42914 { n < 2 } else { n >= 3 }
            );
        } else {
            let d = donor(&[Artifact, Creature], n);
            let x = obj(&mut g, &d, B, Zone::Battlefield);
            let stable = g.object(x).unwrap().stable_id;
            spell(&mut g, c, vec![Target::Object(x)], None);
            assert_eq!(
                g.object(g.find_object_by_stable_id(stable).unwrap())
                    .unwrap()
                    .zone,
                if n <= 3 {
                    Zone::Graveyard
                } else {
                    Zone::Battlefield
                }
            );
        }
    }
}
fn value(c: &Case) {
    if c.id == 20294 {
        for different in [false, true] {
            let mut g = game();
            for i in 0..2 {
                let mut d = donor(&[Artifact], i);
                d.card.mana_cost = Some(if different && i == 1 {
                    ManaCost::from_symbols(vec![X])
                } else {
                    ManaCost::from_symbols(vec![ironsmith::ManaSymbol::Generic(0)])
                });
                let y = g.create_object_from_definition(&d, A, Zone::Graveyard);
                assert_eq!(mv(&g, y), 0);
            }
            // Let permanent resolution process the entry replacement,
            // rather than moving an object directly into the battlefield.
            let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let stable = g.object(x).unwrap().stable_id;
            resolve(&mut g, StackEntry::new(x, A), vec![], None);
            let y = g.find_object_by_stable_id(stable).unwrap();
            assert!(g.battlefield.contains(&y));
            assert_eq!(
                g.counter_count(y, CounterType::PlusOnePlusOne),
                if different { 2 } else { 1 }
            );
        }
        return;
    }
    for n in [2, 4] {
        let mut g = game();
        let z = if matches!(c.id, 43475 | 45627) {
            Zone::Graveyard
        } else {
            Zone::Battlefield
        };
        let d = if c.id == 77007 {
            donor(&[Enchantment], n)
        } else {
            donor(&[Artifact, Creature], n)
        };
        let x = obj(&mut g, &d, A, z);
        let id = g.create_object_from_definition(
            &c.def,
            A,
            if matches!(c.id, 22926 | 69592 | 45627) {
                Zone::Stack
            } else {
                Zone::Battlefield
            },
        );
        match c.id {
            27273 | 43475 => {
                let p = g.current_power(id).unwrap();
                if c.id == 43475 {
                    assert_eq!(p, n as i32);
                    assert_eq!(g.current_toughness(id), Some(n as i32));
                } else {
                    g.move_object_by_effect(x, Zone::Exile).unwrap();
                    assert_eq!(p, g.current_power(id).unwrap() + n as i32);
                }
            }
            69592 | 22926 => {
                for _ in 0..6 {
                    g.create_object_from_definition(&d, A, Zone::Library);
                }
                let t = if c.id == 22926 {
                    vec![Target::Object(x)]
                } else {
                    vec![]
                };
                resolve(&mut g, StackEntry::new(id, A), t, None);
                assert_eq!(g.players[0].hand.len(), n as usize);
                if c.id == 22926 {
                    assert_eq!(g.current_controller(x), Some(B));
                }
            }
            31202 | 77007 => {
                let p = g.current_power(id).unwrap();
                let e = ability(&mut g, id, false, true);
                resolve(&mut g, e, vec![Target::Object(x)], None);
                if c.id == 77007 {
                    assert!(g.current_is_creature(x));
                    assert_eq!(g.current_power(x), Some(n as i32));
                    assert_eq!(g.current_toughness(x), Some(n as i32));
                } else {
                    assert!(!g.battlefield.contains(&x));
                    assert_eq!(g.current_power(id), Some(p + n as i32));
                }
            }
            45627 => {
                let p = c.def.card.mana_cost.clone().unwrap();
                let cost = quote(&g, A, g.object(id).unwrap(), &p, &[Target::Object(x)]);
                assert_eq!(cost, p.reduce_generic(if n <= 3 { 3 } else { 0 }));
            }
            _ => panic!(),
        }
    }
}
fn damage(c: &Case) {
    for n in [0, 3] {
        let mut g = game();
        let victim = g.create_object_from_definition(&donor(&[Creature], 1), B, Zone::Battlefield);
        let x = match c.id {
            10536 => {
                g.create_object_from_definition(&donor(&[Creature], n), B, Zone::Library);
                Target::Player(B)
            }
            25119 => {
                g.create_object_from_definition(&donor(&[Creature], n), B, Zone::Hand);
                Target::Object(victim)
            }
            73734 => Target::Object(g.create_object_from_definition(
                &donor(&[Instant], n),
                A,
                Zone::Graveyard,
            )),
            _ => panic!(),
        };
        spell(&mut g, c, vec![x], None);
        assert_eq!(g.damage_on(victim), n);
        assert_eq!(
            g.players[1].life,
            if c.id == 73734 { 20 } else { 20 - n as i32 }
        );
    }
}
fn mass(c: &Case) {
    let mut g = game();
    let limit = if c.id == 31013 { 1 } else { 3 };
    let mut expected = vec![];
    for n in [limit, limit + 1] {
        for z in [Zone::Battlefield, Zone::Graveyard] {
            let x = obj(&mut g, &donor(&[Creature], n), A, z);
            let to = if n > limit {
                z
            } else {
                match (c.id, z) {
                    (3083, Zone::Graveyard) => Zone::Battlefield,
                    (31013, Zone::Battlefield) => Zone::Graveyard,
                    (17372, Zone::Battlefield) => Zone::Hand,
                    (58067, _) => Zone::Exile,
                    _ => z,
                }
            };
            expected.push((g.object(x).unwrap().stable_id, to));
        }
    }
    if matches!(c.id, 3083 | 31013) {
        let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let a = ability(&mut g, x, c.id == 31013, c.id == 3083);
        resolve(&mut g, a, vec![], None);
    } else {
        spell(&mut g, c, vec![], (c.id == 17372).then_some(limit));
    }
    for (key, to) in expected {
        assert_eq!(
            g.object(g.find_object_by_stable_id(key).unwrap())
                .unwrap()
                .zone,
            to
        );
    }
}
fn revive(c: &Case) {
    let mut g = game();
    let n = if matches!(c.id, 1064 | 15185 | 49746 | 58435) {
        2
    } else {
        3
    };
    let x = g.create_object_from_definition(&donor(&[Artifact, Creature], n), A, Zone::Graveyard);
    let key = g.object(x).unwrap().stable_id;
    let ts = vec![Target::Object(x)];
    if matches!(c.id, 1064 | 15185 | 49746) {
        spell(&mut g, c, ts, Some(n));
    } else {
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let a = ability(&mut g, src, true, true);
        resolve(&mut g, a, ts, None);
    }
    let y = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(
        g.object(y).unwrap().zone,
        if c.id == 52328 {
            Zone::Hand
        } else {
            Zone::Battlefield
        }
    );
    assert_eq!(mv(&g, y), n);
    assert_eq!(g.counter_count(y, CounterType::Charge), 0);
    if c.id == 52328 {
        assert_eq!(g.players[0].life, 23);
    }
}
fn search(c: &Case) {
    if c.id == 74271 {
        for variant in 0..=3 {
            let mut g = game();
            let mut d = donor(&[Artifact], 0);
            d.card.mana_cost = match variant {
                0 => None,
                1 => Some(ManaCost::from_symbols(vec![
                    ironsmith::ManaSymbol::Generic(0),
                ])),
                2 => Some(ManaCost::from_symbols(vec![X])),
                _ => Some(ManaCost::from_symbols(vec![X, Green])),
            };
            if variant == 0 {
                d.card.card_types = vec![Land];
            }
            let x = g.create_object_from_definition(&d, A, Zone::Library);
            let key = g.object(x).unwrap().stable_id;
            spell(&mut g, c, vec![], Some(0));
            let found = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(
                g.object(found).unwrap().zone,
                if variant == 3 {
                    Zone::Library
                } else {
                    Zone::Battlefield
                }
            );
        }
        return;
    }
    for z in if c.id == 23716 {
        vec![Zone::Library, Zone::Graveyard]
    } else {
        vec![Zone::Library]
    } {
        {
            let n = 2;
            let mut g = game();
            let mut keys = vec![];
            for k in if c.id == 23963 {
                vec![1, 2, 3]
            } else {
                vec![n]
            } {
                let mut d = match c.id {
                    23963 | 61416 => donor(&[Instant], k),
                    53339 => donor(&[Artifact], k),
                    _ => donor(&[Creature], k),
                };
                if c.id == 75852 {
                    d.card.mana_cost = Some(ManaCost::from_symbols(vec![X, Green]).add_generic(2));
                }
                if c.id == 35836 {
                    d = CardDefinitionBuilder::new(CardId::new(), "Legend")
                        .card_types(vec![Creature])
                        .supertypes(vec![Supertype::Legendary])
                        .mana_cost(ManaCost::from_symbols(vec![X]).add_generic(k))
                        .power_toughness(PowerToughness::fixed(2, 2))
                        .build();
                }
                let x = g.create_object_from_definition(&d, A, z);
                keys.push(g.object(x).unwrap().stable_id);
            }
            if matches!(c.id, 61416 | 75852) {
                let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                let a = ability(&mut g, src, true, true);
                resolve(&mut g, a, vec![], None);
            } else {
                spell(
                    &mut g,
                    c,
                    vec![],
                    (!matches!(c.id, 23963 | 57356)).then_some(n),
                );
            }
            for key in keys {
                let x = g.find_object_by_stable_id(key).unwrap();
                assert_eq!(
                    g.object(x).unwrap().zone,
                    if matches!(c.id, 23963 | 61416 | 71053) {
                        Zone::Hand
                    } else {
                        Zone::Battlefield
                    }
                );
                assert_eq!(g.object(x).unwrap().x_value.unwrap_or(0), 0);
                assert_eq!(g.counter_count(x, CounterType::Charge), 0);
            }
        }
    }
}
fn reveal(c: &Case) {
    for n in [1, 3] {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        if c.id == 70259 {
            g.grant_citys_blessing(A);
        }
        if c.id == 55108 {
            g.mark_creature_attacked_this_turn(id);
        }
        for _ in 0..4 {
            g.create_object_from_definition(&donor(&[Creature], n), A, Zone::Library);
        }
        let a = ability(&mut g, id, true, true);
        resolve(&mut g, a, vec![], None);
        assert_eq!(g.players[0].hand.len(), usize::from(c.id != 59007));
        let delta = match c.id {
            16518 => -1,
            59007 | 70259 => n as i32,
            _ => -(n as i32),
        };
        assert_eq!(g.players[0].life, 20 + delta);
        if c.id == 70259 {
            assert_eq!(g.players[1].life, 20 - n as i32);
        }
    }
}
fn nested(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let original = obj(
        &mut g,
        &donor(&[Creature, Artifact], 2),
        A,
        Zone::Battlefield,
    );
    let token = copy(&mut g, src, original);
    g.move_object_by_effect(original, Zone::Exile).unwrap();
    let a = ability(&mut g, src, c.id != 53235, true);
    resolve(
        &mut g,
        a,
        if c.id == 5572 {
            vec![]
        } else {
            vec![Target::Object(token)]
        },
        None,
    );
    let x = *g
        .battlefield
        .iter()
        .find(|&&x| x != src && x != token)
        .expect("token copied from token");
    assert_eq!(g.object(x).unwrap().kind, ObjectKind::Token);
    copied(&g, x, 2);
}
fn form(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let a = ability(&mut g, src, false, true);
    match c.id {
        58537 => {
            let target = obj(&mut g, &donor(&[Creature, Artifact], 2), A, Zone::Graveyard);
            for t in [Land, Instant] {
                obj(&mut g, &donor(&[t], 1), A, Zone::Graveyard);
            }
            resolve(&mut g, a, vec![Target::Object(target)], None);
            assert_eq!(g.current_name(src), g.current_name(target));
            copied(&g, src, 2);
        }
        18642 => {
            let first = obj(&mut g, &donor(&[Creature], 0), A, Zone::Battlefield);
            let second = obj(&mut g, &donor(&[Creature], 1), A, Zone::Battlefield);
            resolve(&mut g, a, vec![], Some(0));
            g.refresh_continuous_state().unwrap();
            assert!(!g.can_block(first));
            assert!(g.can_block(second));
        }
        _ => panic!(),
    }
}
fn shared(c: &Case, k: &str) {
    let mut g = game();
    let source = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let zones: &[Zone] = match k {
        "token" | "field" => &[Zone::Battlefield],
        "gycopy" | "grave" => &[Zone::Graveyard],
        "exilecopy" | "exile" => &[Zone::Exile],
        "libcopy" | "library" => &[Zone::Library],
        "hand" => &[Zone::Hand],
        "hand-field" => &[Zone::Hand, Zone::Battlefield],
        "hand-library" => &[Zone::Hand, Zone::Library],
        "library-field" => &[Zone::Library, Zone::Battlefield],
        "both" => &[Zone::Battlefield, Zone::Graveyard],
        "all" => &[
            Zone::Hand,
            Zone::Library,
            Zone::Battlefield,
            Zone::Graveyard,
            Zone::Exile,
            Zone::Command,
        ],
        _ => panic!(),
    };
    let mut d = donor(&[Artifact, Creature], 2);
    if matches!(c.id, 24019 | 29452) {
        d.card.subtypes = vec![Subtype::Equipment].into();
    }
    if c.id == 56164 {
        d.card.subtypes = vec![Subtype::Dragon].into();
    }
    if matches!(c.id, 46826 | 66101 | 68145 | 20853) {
        d = donor(&[Enchantment], 2);
    }
    let check = |g: &GameState, x: ObjectId, n: u32| {
        let v = Value::ManaValueOf(Box::new(ChooseSpec::SpecificObject(x)));
        let amount = ironsmith::effects::helpers::resolve_value(
            g,
            &v,
            &EffectContext::new_default(source, A),
        )
        .unwrap();
        assert_eq!(amount, n as i32, "live mana value");
        assert_eq!(mv(g, x), n, "snapshot mana value");
    };
    for n in [0, 2] {
        d.card.mana_cost = Some(ManaCost::from_symbols(vec![X, X]).add_generic(n));
        let spell = g.create_object_from_definition(&d, A, Zone::Stack);
        g.object_mut(spell).unwrap().x_value = Some(5);
        g.push_to_stack(StackEntry::new(spell, A).with_x(5));
        check(&g, spell, 10 + n);
        for &z in zones {
            let mut test = g.clone();
            let x = test.move_object_by_effect(spell, z).unwrap();
            assert_eq!(test.object(x).unwrap().zone, z);
            check(&test, x, n);
            if k == "token" || k.ends_with("copy") {
                let next = copy(&mut test, source, x);
                copied(&test, next, n);
                let again = copy(&mut test, source, next);
                copied(&test, again, n);
            }
            if matches!(c.id, 6431 | 19750 | 47337) {
                let o = test.object_mut(x).unwrap();
                o.caster_mana_spent_to_cast = Some(7);
                o.mana_spent_to_cast.blue = 7;
                check(&test, x, n);
                let mut free = d.clone();
                free.card.mana_cost = None;
                let y = test.create_object_from_definition(&free, A, z);
                check(&test, y, 0);
            }
            if c.id == 68917 {
                for len in 1..=3 {
                    let mut zero = d.clone();
                    zero.card.mana_cost = Some(ManaCost::from_symbols(vec![X; len]));
                    let x = test.create_object_from_definition(&zero, A, z);
                    check(&test, x, 0);
                }
            }
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "enter" => enter(c),
        "token" => token(c),
        "deck" => deck(c),
        "block" => block(c),
        "target" => target(c),
        "value" => value(c),
        "damage" => damage(c),
        "mass" => mass(c),
        "revive" => revive(c),
        "search" => search(c),
        "reveal" => reveal(c),
        "nested" => nested(c),
        "form" => form(c),
        s => shared(c, s.strip_prefix("shared:").unwrap()),
    }
}
